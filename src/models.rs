#[path = "models/catalog.rs"]
pub mod catalog;
#[cfg(windows)]
#[path = "models/hindi.rs"]
pub mod hindi;
#[cfg(windows)]
#[path = "models/runtime.rs"]
pub mod runtime;
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::{
    env, fs,
    io::{BufReader, Read},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
#[cfg(windows)]
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Speech,
    Cleanup,
}

impl Kind {
    fn legacy_desktop_folder(self) -> &'static str {
        match self {
            Self::Speech => "local-stt",
            Self::Cleanup => "dictation-enhancer",
        }
    }

    pub fn folder(self, root: &Path) -> PathBuf {
        root.join(match self {
            Self::Speech => "models",
            Self::Cleanup => "cleanup-models",
        })
    }
}

#[derive(Deserialize, Serialize)]
struct Catalog {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    retired: Vec<Model>,
    schema: u32,
    engine: String,
    models: Vec<Model>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Model {
    pub id: String,
    pub name: String,
    pub description: String,
    pub license: String,
    pub default_quant: String,
    #[serde(default)]
    pub prompt_format: CleanupPrompt,
    #[serde(default)]
    pub recommended: bool,
    #[serde(default)]
    pub speed: Option<u32>,
    #[serde(default)]
    pub accuracy: Option<u32>,
    #[serde(default)]
    pub languages: Vec<String>,
    #[serde(default)]
    pub streaming: bool,
    #[serde(default)]
    pub translate: bool,
    pub files: Vec<Variant>,
    #[serde(default)]
    repository: String,
    #[serde(default)]
    revision: String,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Variant {
    #[serde(default)]
    pub quant: String,
    pub filename: String,
    pub size: u64,
    pub sha256: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    aliases: Vec<String>,
}

/// Catalog-specific input formatting; preserve the original enhancer for older weights.
#[derive(Clone, Copy, Default, Deserialize, Serialize, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum CleanupPrompt {
    #[default]
    Legacy,
    Chatml,
}

impl CleanupPrompt {
    pub fn format(self, raw: &str) -> String {
        match self {
            Self::Legacy => format!("<|user|>\n{raw}<|im_end|>\n<|assistant|>\n"),
            Self::Chatml => format!("<|im_start|>user\n{raw}<|im_end|>\n<|im_start|>assistant\n"),
        }
    }
}

pub fn cleanup_prompt_format(path: &Path) -> Result<CleanupPrompt> {
    let Catalog {
        mut models,
        retired,
        ..
    } = catalog::load(Kind::Cleanup, &crate::data_dir::root()?);
    models.extend(retired);
    // Keep recognizing bundled weights even after removal from the online list.
    let bundled: Catalog = serde_json::from_str(include_str!("../models/cleanup-catalog.json"))?;
    models.extend(bundled.models);
    resolve_cleanup_prompt(path, &models)
}

// This single-entry cache is only for prompt selection. The download path
// always computes a fresh digest before accepting a file.
fn prompt_digest(path: &Path) -> Result<String> {
    use std::sync::Mutex;
    struct Entry {
        path: PathBuf,
        modified: SystemTime,
        size: u64,
        digest: String,
    }
    static LAST: Mutex<Option<Entry>> = Mutex::new(None);
    let info = fs::metadata(path)?;
    let Ok(modified) = info.modified() else {
        return file_sha256(path, &AtomicBool::new(false));
    };
    // Avoid reusing timestamps in the write window of coarse filesystems.
    if modified.elapsed().is_ok_and(|age| age.as_secs() >= 2) {
        if let Ok(slot) = LAST.lock()
            && let Some(entry) = slot.as_ref()
            && entry.path == path
            && entry.size == info.len()
            && entry.modified == modified
        {
            return Ok(entry.digest.clone());
        }
        let digest = file_sha256(path, &AtomicBool::new(false))?;
        if let Ok(mut slot) = LAST.lock() {
            *slot = Some(Entry {
                path: path.to_owned(),
                modified,
                size: info.len(),
                digest: digest.clone(),
            });
        }
        Ok(digest)
    } else {
        file_sha256(path, &AtomicBool::new(false))
    }
}

fn resolve_cleanup_prompt(path: &Path, models: &[Model]) -> Result<CleanupPrompt> {
    let size = fs::metadata(path)?.len();
    let candidates: Vec<_> = models
        .iter()
        .filter(|model| model.prompt_format != CleanupPrompt::Legacy)
        .flat_map(|model| {
            model
                .files
                .iter()
                .map(move |file| (model.prompt_format, file))
        })
        .filter(|(_, file)| file.size == size)
        .collect();
    if !candidates.is_empty() {
        // Resolve by content once when loading the server, including renamed local GGUFs.
        let hash = prompt_digest(path)?;
        for (format, file) in candidates {
            if hash.eq_ignore_ascii_case(&file.sha256) {
                return Ok(format);
            }
        }
    }
    Ok(CleanupPrompt::Legacy)
}

impl Variant {
    fn names(&self) -> impl Iterator<Item = &String> {
        std::iter::once(&self.filename).chain(&self.aliases)
    }
}

impl Model {
    pub fn source_url(&self) -> Option<String> {
        let parts: Vec<_> = self.repository.split('/').collect();
        if parts.len() != 2
            || parts.iter().any(|part| {
                part.is_empty()
                    || matches!(*part, "." | "..")
                    || !part
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))
            })
            || self.revision.len() != 40
            || !self.revision.bytes().all(|byte| byte.is_ascii_hexdigit())
        {
            return None;
        }
        Some(format!(
            "https://huggingface.co/{}/tree/{}",
            self.repository, self.revision
        ))
    }

    fn url(&self, file: &Variant) -> String {
        if !file.url.is_empty() {
            return file.url.clone();
        }
        format!(
            "https://huggingface.co/{}/resolve/{}/{}",
            self.repository, self.revision, file.filename
        )
    }
}

pub struct Library {
    kind: Kind,
    pub catalog: Vec<Model>,
    retired: Vec<Model>,
    pub directory: PathBuf,
    directories: Vec<PathBuf>,
    configured: PathBuf,
    legacy_selection: Option<PathBuf>,
}

#[derive(Serialize)]
pub struct Installed {
    pub path: PathBuf,
    pub label: String,
    pub size: u64,
}

fn normalize_languages(tags: &mut Vec<String>) {
    for tag in tags.iter_mut() {
        *tag = crate::engine::language_id(tag);
    }
    tags.sort();
    tags.dedup();
}

pub fn speech_languages(root: &Path) -> Vec<String> {
    let mut tags: Vec<_> = catalog::load(Kind::Speech, root)
        .models
        .into_iter()
        .flat_map(|m| m.languages)
        .collect();
    normalize_languages(&mut tags);
    tags
}

impl Library {
    pub fn open(kind: Kind, root: &Path, configured: &Path) -> Result<Self> {
        let Catalog {
            mut models,
            retired,
            ..
        } = catalog::load(kind, root);
        for model in &mut models {
            normalize_languages(&mut model.languages);
            if matches!(
                model.id.as_str(),
                "parakeet-unified-en-0.6b" | "wisprbroke-qwen3-0-6b-15dae81baf618ee4"
            ) {
                model.recommended = true;
            }
        }
        models.sort_by_key(|model| (!model.recommended, model.name.to_lowercase()));
        let directory = kind.folder(root);
        let mut directories = vec![directory.clone()];
        #[cfg(unix)]
        for model in &mut models {
            for file in &mut model.files {
                if file.filename == crate::settings::DEFAULT_MODEL {
                    file.aliases.push("model.gguf".into());
                }
                if file.filename == crate::settings::DEFAULT_CLEANUP {
                    file.aliases.push("cleanup.gguf".into());
                }
            }
        }
        if let Some(bundled) = crate::settings::bundled_model(kind) {
            directories.push(bundled.parent().unwrap().to_owned());
        }
        let legacy_desktop = env::var_os("APPDATA")
            .map(PathBuf::from)
            .map(|root| root.join("bean-desktop").join(kind.legacy_desktop_folder()));
        let mut legacy_selection = None;
        if let Some(legacy_desktop) = legacy_desktop {
            directories.push(legacy_desktop.join("models"));
            if kind == Kind::Cleanup {
                let data = fs::read(legacy_desktop.join("settings.json"))
                    .ok()
                    .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok());
                legacy_selection = data.and_then(|settings| {
                    settings["selectedModel"]
                        .as_str()
                        .and_then(|id| id.strip_prefix("file:"))
                        .or_else(|| settings["customModelPath"].as_str())
                        .map(PathBuf::from)
                        .filter(|path| path.is_absolute())
                });
            }
        }
        for path in [Some(configured), legacy_selection.as_deref()]
            .into_iter()
            .flatten()
        {
            if let Some(folder) = path.parent().filter(|path| path.is_absolute()) {
                directories.push(folder.to_owned());
            }
        }
        Ok(Self {
            kind,
            catalog: models,
            retired,
            directory,
            directories,
            configured: configured.to_owned(),
            legacy_selection,
        })
    }

    pub fn installed(&self) -> Vec<Installed> {
        let mut items = Vec::<Installed>::new();
        let configured =
            std::iter::once(self.configured.clone()).chain(self.legacy_selection.clone());
        let discovered = self
            .directories
            .iter()
            .filter_map(|dir| fs::read_dir(dir).ok())
            .flatten()
            .filter_map(|entry| entry.ok().map(|entry| entry.path()));
        for path in configured.chain(discovered) {
            #[cfg(unix)]
            if self.kind == Kind::Speech
                && crate::settings::bundled_model(Kind::Cleanup).as_deref() == Some(&path)
            {
                continue;
            }
            if !path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("gguf"))
            {
                continue;
            }
            let Ok(info) = fs::metadata(&path) else {
                continue;
            };
            if !info.is_file()
                || info.len() == 0
                || items.iter().any(|item| same_path(&item.path, &path))
            {
                continue;
            }
            // Cleanup downloads are curated. Do not advertise arbitrary GGUFs found
            // in legacy/shared folders; an explicitly selected local file still works.
            if self.kind == Kind::Cleanup
                && !same_path(&path, &self.configured)
                && !self
                    .catalog
                    .iter()
                    .chain(&self.retired)
                    .flat_map(|model| &model.files)
                    .any(|file| {
                        file.size == info.len()
                            && path.file_name().is_some_and(|name| {
                                file.names().any(|value| name.eq_ignore_ascii_case(value))
                            })
                    })
            {
                continue;
            }
            items.push(Installed {
                label: self.label(&path),
                path,
                size: info.len(),
            });
        }
        items.sort_by_key(|item| item.label.to_lowercase());
        items
    }

    pub fn label(&self, path: &Path) -> String {
        let name = model_label(path);
        let size = fs::metadata(path).ok().map(|info| info.len());
        for model in self.catalog.iter().chain(&self.retired) {
            if let Some(file) = model.files.iter().find(|file| {
                size == Some(file.size)
                    && path.file_name().is_some_and(|name| {
                        file.names().any(|value| name.eq_ignore_ascii_case(value))
                    })
            }) {
                return format!("{} · {}", model.name, file.quant);
            }
        }
        name
    }

    pub fn find_variant(&self, file: &Variant) -> Option<PathBuf> {
        self.directories
            .iter()
            .flat_map(|dir| file.names().map(move |name| dir.join(name)))
            .find(|path| {
                fs::metadata(path).is_ok_and(|info| info.is_file() && info.len() == file.size)
            })
    }

    pub fn download(&self, model: usize, variant: usize) -> Result<Download> {
        let model = self.catalog.get(model).context("Choose a model first.")?;
        let file = model
            .files
            .get(variant)
            .context("Choose a quantization first.")?
            .clone();
        let url = model.url(&file);
        Download::start(&self.directory, file, url)
    }
}

pub fn model_label(path: &Path) -> String {
    path.file_stem()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

pub fn same_path(left: &Path, right: &Path) -> bool {
    #[cfg(windows)]
    {
        left.as_os_str().eq_ignore_ascii_case(right.as_os_str())
    }
    #[cfg(unix)]
    {
        left == right
    }
}

pub struct Download {
    cancel: Arc<AtomicBool>,
    result: Receiver<Result<PathBuf>>,
    staging: PathBuf,
    size: u64,
}

impl Download {
    fn start(directory: &Path, file: Variant, url: String) -> Result<Self> {
        ensure!(
            file.sha256.len() == 64 && file.sha256.bytes().all(|b| b.is_ascii_hexdigit()),
            "The catalog is missing this model's checksum."
        );
        ensure!(
            url.starts_with("https://huggingface.co/"),
            "The catalog download URL is unsupported."
        );
        ensure!(
            Path::new(&file.filename)
                .file_name()
                .is_some_and(|name| name == file.filename.as_str())
                && file.filename.ends_with(".gguf"),
            "Invalid catalog filename."
        );
        fs::create_dir_all(directory)?;
        let destination = directory.join(&file.filename);
        let timestamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let staging = directory.join(format!(
            "{}.{}.{timestamp}.part",
            file.filename,
            std::process::id()
        ));
        let part = staging.clone();
        Self::spawn(staging, file.size, move |cancel| {
            let result = fetch(&url, &part, &destination, file.size, &file.sha256, cancel);
            if result.is_err() {
                let _ = fs::remove_file(&part);
            }
            result.map(|()| destination)
        })
    }

    fn spawn(
        staging: PathBuf,
        size: u64,
        task: impl FnOnce(&AtomicBool) -> Result<PathBuf> + Send + 'static,
    ) -> Result<Self> {
        let cancel = Arc::new(AtomicBool::new(false));
        let (sender, result) = mpsc::channel();
        let signal = cancel.clone();
        thread::Builder::new()
            .name("wispr-broke-model-download".into())
            .spawn(move || {
                let _ = sender.send(task(&signal));
            })?;
        Ok(Self {
            cancel,
            result,
            staging,
            size,
        })
    }

    pub fn progress(&self) -> (u64, u64) {
        let done = if self.staging.is_dir() {
            fs::read_dir(&self.staging)
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|e| e.metadata().ok())
                .filter(|m| m.is_file())
                .map(|m| m.len())
                .sum()
        } else {
            fs::metadata(&self.staging).map_or(0, |info| info.len())
        };
        (done.min(self.size), self.size)
    }

    pub fn result(&self) -> Option<Result<PathBuf>> {
        match self.result.try_recv() {
            Ok(value) => Some(value),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                Some(Err(anyhow::anyhow!("The download stopped unexpectedly.")))
            }
        }
    }
}

impl Drop for Download {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

pub(crate) fn curl() -> Result<Command> {
    #[cfg(windows)]
    {
        let path =
            PathBuf::from(env::var_os("SystemRoot").context("Windows system folder unavailable.")?)
                .join("System32/curl.exe");
        let mut command = Command::new(path);
        command.creation_flags(CREATE_NO_WINDOW.0);
        Ok(command)
    }
    #[cfg(unix)]
    {
        Ok(Command::new("curl"))
    }
}

pub(crate) fn fetch(
    url: &str,
    staging: &Path,
    destination: &Path,
    size: u64,
    sha256: &str,
    cancel: &AtomicBool,
) -> Result<()> {
    #[cfg(windows)]
    let job = crate::child::Job::new()?;
    let mut child = curl()?
        .args([
            "-q",
            "--fail",
            "--silent",
            "--location",
            "--max-redirs",
            "6",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--connect-timeout",
            "15",
            "--speed-time",
            "45",
            "--speed-limit",
            "1024",
            "--max-filesize",
        ])
        .arg(size.to_string())
        .arg("--output")
        .arg(staging)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .context("Could not start curl for the model download.")?;
    #[cfg(windows)]
    job.attach(&mut child)?;
    loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            bail!("Download canceled.");
        }
        if let Some(status) = child.try_wait()? {
            ensure!(
                status.success(),
                "Download failed. Check the connection and try again."
            );
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    ensure!(
        fs::metadata(staging)?.len() == size,
        "Downloaded file has the wrong size."
    );
    ensure!(
        file_sha256(staging, cancel)?.eq_ignore_ascii_case(sha256),
        "File checksum did not match."
    );
    ensure!(!cancel.load(Ordering::Relaxed), "Download canceled.");
    fs::rename(staging, destination).context("Could not install the verified file.")?;
    Ok(())
}

pub(crate) fn file_sha256(path: &Path, cancel: &AtomicBool) -> Result<String> {
    let mut digest = Sha256::new();
    let mut input = BufReader::new(fs::File::open(path)?);
    let mut buffer = [0; 128 * 1024];
    loop {
        ensure!(!cancel.load(Ordering::Relaxed), "Download canceled.");
        let count = input.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        digest.update(&buffer[..count]);
    }
    Ok(format!("{:x}", digest.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speech_catalog_covers_all_languages_and_downloads() {
        let library = Library::open(Kind::Speech, &env::temp_dir(), Path::new("")).unwrap();
        let expected: Catalog =
            serde_json::from_str(include_str!("../models/dictation-catalog.json")).unwrap();
        assert_eq!(library.catalog.len(), expected.models.len());
        assert_eq!(
            library.catalog.iter().map(|m| m.files.len()).sum::<usize>(),
            expected.models.iter().map(|m| m.files.len()).sum::<usize>()
        );
        assert!(speech_languages(&env::temp_dir()).contains(&"en".to_string()));
        assert!(
            library
                .catalog
                .iter()
                .all(|m| !m.languages.is_empty()
                    && m.files.iter().any(|f| f.quant == m.default_quant))
        );
        assert!(
            library
                .catalog
                .iter()
                .find(|m| m.name == "Nemotron Streaming 3.5")
                .unwrap()
                .languages
                .iter()
                .any(|code| code == "hi")
        );
    }

    #[test]
    fn setup_recommendations_have_downloadable_q8_variants() {
        for (kind, id) in [
            (Kind::Speech, "parakeet-unified-en-0.6b"),
            (Kind::Cleanup, "wisprbroke-qwen3-0-6b-15dae81baf618ee4"),
        ] {
            let library = Library::open(kind, &env::temp_dir(), Path::new("")).unwrap();
            let model = library.catalog.iter().find(|m| m.id == id).unwrap();
            assert!(model.recommended);
            let file = model.files.iter().find(|f| f.quant == "Q8_0").unwrap();
            assert!(file.size > 0 && file.sha256.len() == 64);
            assert!(model.url(file).starts_with("https://huggingface.co/"));
        }
    }

    #[test]
    fn legacy_manifest_matches_the_catalog_and_default_settings() {
        let manifest: serde_json::Value =
            serde_json::from_str(include_str!("../models/default.json")).unwrap();
        let library = Library::open(Kind::Speech, &env::temp_dir(), Path::new("")).unwrap();
        let model = library
            .catalog
            .iter()
            .find(|model| {
                model.repository == manifest["repository"].as_str().unwrap()
                    && model.revision == manifest["revision"].as_str().unwrap()
            })
            .unwrap();
        let file = model
            .files
            .iter()
            .find(|file| file.filename == crate::settings::DEFAULT_MODEL)
            .unwrap();
        assert_eq!(manifest["filename"], crate::settings::DEFAULT_MODEL);
        assert_eq!(manifest["size"], file.size);
        assert_eq!(manifest["sha256"], file.sha256);
        assert_eq!(manifest["url"], model.url(file));

        let cleanup = Library::open(Kind::Cleanup, &env::temp_dir(), Path::new("")).unwrap();
        assert!(cleanup.catalog.iter().any(|model| {
            model.repository == "anmxlr/wisprbroke_lfm2.5-230m"
                && model
                    .files
                    .iter()
                    .any(|file| file.filename == crate::settings::DEFAULT_CLEANUP)
        }));
    }

    #[test]
    fn cleanup_discovery_only_lists_catalog_models_and_explicit_local_choices() {
        let root = env::temp_dir().join(format!(
            "wispr-broke-curated-cleanup-{}",
            std::process::id()
        ));
        let folder = Kind::Cleanup.folder(&root);
        fs::create_dir_all(&folder).unwrap();
        let old = folder.join("lfm2.5-1.2b.gguf");
        let other = folder.join("lfm3-1.7b.gguf");
        fs::write(&old, b"old local model").unwrap();
        fs::write(&other, b"other local model").unwrap();
        let mut library = Library::open(Kind::Cleanup, &root, Path::new("")).unwrap();
        library.directories = vec![folder.clone()];
        let variant = &mut library.catalog[0].files[0];
        variant.size = 13;
        let current = folder.join(&variant.filename);
        fs::write(&current, b"current model").unwrap();
        // Legacy settings must not reintroduce a removed model as an option.
        library.legacy_selection = Some(old.clone());
        let installed = library.installed();
        assert_eq!(installed.len(), 1);
        assert_eq!(installed[0].path, current);
        // A model explicitly chosen with Add local model remains usable.
        library.configured = old.clone();
        let installed = library.installed();
        assert_eq!(installed.len(), 2);
        assert!(installed.iter().any(|item| item.path == old));
        // The restriction must not apply to transcription discovery.
        library.kind = Kind::Speech;
        assert_eq!(library.installed().len(), 3);
        assert!(old.is_file() && other.is_file());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn shared_upstream_filenames_use_size_to_identify_installed_models() {
        let root = env::temp_dir().join(format!("wispr-broke-model-labels-{}", std::process::id()));
        let folder = Kind::Cleanup.folder(&root);
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("model_Q8_0.gguf");
        let mut library = Library::open(Kind::Cleanup, &root, Path::new("")).unwrap();
        library.directories = vec![folder];
        for (index, model) in library.catalog.iter_mut().enumerate() {
            model.files[0].size = (index + 1) as u64;
        }
        let cases: Vec<_> = library
            .catalog
            .iter()
            .filter(|model| {
                model.files[0]
                    .aliases
                    .iter()
                    .any(|alias| alias == "model_Q8_0.gguf")
            })
            .map(|model| (model.files[0].size, model.name.clone()))
            .collect();
        assert!(cases.len() >= 2);
        for (size, name) in cases {
            fs::write(&path, vec![0; size as usize]).unwrap();
            let installed = library.installed();
            assert_eq!(installed.len(), 1);
            assert!(installed[0].label.starts_with(&name));
        }
        fs::write(&path, b"unrecognized model size").unwrap();
        assert!(library.installed().is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn both_catalogs_resolve_verified_downloads() {
        let root = env::temp_dir();
        for kind in [Kind::Speech, Kind::Cleanup] {
            let library = Library::open(kind, &root, Path::new("")).unwrap();
            assert!(!library.catalog.is_empty());
            for model in library.catalog {
                assert!(
                    model
                        .source_url()
                        .unwrap()
                        .starts_with("https://huggingface.co/")
                );
                assert!(
                    model
                        .files
                        .iter()
                        .any(|file| file.quant == model.default_quant)
                );
                for file in &model.files {
                    assert_eq!(file.sha256.len(), 64);
                    assert!(file.sha256.bytes().all(|b| b.is_ascii_hexdigit()));
                    assert!(model.url(file).starts_with("https://huggingface.co/"));
                }
            }
        }
    }

    #[test]
    fn cleanup_prompt_uses_verified_content_including_renamed_local_files() {
        let path = env::temp_dir().join(format!("wispr-broke-prompt-{}.gguf", std::process::id()));
        let fixture = b"test model bytes";
        fs::write(&path, fixture).unwrap();
        let Catalog { mut models, .. } =
            serde_json::from_str(include_str!("../models/cleanup-catalog.json")).unwrap();
        let model = models
            .iter_mut()
            .find(|model| model.prompt_format == CleanupPrompt::Chatml)
            .unwrap();
        model.files[0].size = fixture.len() as u64;
        model.files[0].sha256 = format!("{:x}", Sha256::digest(fixture));
        assert_eq!(
            resolve_cleanup_prompt(&path, &models).unwrap(),
            CleanupPrompt::Chatml
        );
        // Same size, different contents must retain the legacy format.
        fs::write(&path, b"fake model bytes").unwrap();
        assert_eq!(
            resolve_cleanup_prompt(&path, &models).unwrap(),
            CleanupPrompt::Legacy
        );
        fs::write(&path, b"unknown local weights").unwrap();
        assert_eq!(
            resolve_cleanup_prompt(&path, &models).unwrap(),
            CleanupPrompt::Legacy
        );
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn cleanup_templates_have_no_system_prompt_and_preserve_transcript() {
        let raw = "um hello\nworld";
        assert_eq!(
            CleanupPrompt::Legacy.format(raw),
            "<|user|>\num hello\nworld<|im_end|>\n<|assistant|>\n"
        );
        assert_eq!(
            CleanupPrompt::Chatml.format(raw),
            "<|im_start|>user\num hello\nworld<|im_end|>\n<|im_start|>assistant\n"
        );
    }

    #[test]
    fn source_links_reject_invalid_repository_paths_and_unpinned_revisions() {
        let mut library = Library::open(Kind::Cleanup, &env::temp_dir(), Path::new("")).unwrap();
        let model = &mut library.catalog[0];
        assert_eq!(
            model.source_url().unwrap(),
            format!(
                "https://huggingface.co/{}/tree/{}",
                model.repository, model.revision
            )
        );
        for repository in [
            "../model",
            "user/model/extra",
            "user/model?redirect=other",
            "user/",
            "user\\model",
        ] {
            model.repository = repository.into();
            assert!(model.source_url().is_none());
        }
        model.repository = "user/model".into();
        model.revision = "main".into();
        assert!(model.source_url().is_none());
    }
}
