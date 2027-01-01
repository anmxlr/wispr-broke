//! Opt-in Windows transcription backends. Only the compiled catalog can choose
//! a download, runtime, or adapter. No code is loaded from model repositories.
use super::*;
use serde_json::{Value, json};

#[derive(Deserialize)]
pub struct Entry {
    id: String,
    name: String,
    description: String,
    languages: Vec<String>,
    engine: String,
    repository: String,
    revision: String,
    files: Vec<Variant>,
}

const MANIFEST: &str = "hindi.json";
const LIMIT: usize = 2 * 1024 * 1024;
const ALLOWED_ENGINES: &[&str] = &["needle", "sherpa", "onnx", "transformers", "tinyasr"];

/// A catalog filename is one safe segment, optionally under `models/`
/// (where TinyASR publishes its packs). It is stored by its last segment.
fn is_safe_filename(filename: &str) -> bool {
    match filename.strip_prefix("models/") {
        Some(rest) => catalog::is_safe_segment(rest),
        None => catalog::is_safe_segment(filename),
    }
}

fn local_name(filename: &str) -> &str {
    filename.rsplit('/').next().unwrap_or(filename)
}

fn cache(root: &Path) -> PathBuf {
    root.join("catalogs").join(MANIFEST)
}

fn parse(bytes: &[u8]) -> Result<Vec<Entry>> {
    ensure!(bytes.len() <= LIMIT, "Hindi model list too large.");
    let list: Vec<Entry> = serde_json::from_slice(bytes).context("Invalid Hindi model list.")?;
    ensure!(
        (1..=128).contains(&list.len()),
        "Invalid Hindi model count."
    );
    let mut ids = std::collections::HashSet::new();
    for model in &list {
        ensure!(
            ids.insert(&model.id)
                && catalog::is_safe_id(&model.id)
                && !model.name.trim().is_empty()
                && model.name.len() <= 200
                && model.description.len() <= 2048
                && ALLOWED_ENGINES.contains(&model.engine.as_str()),
            "Invalid or duplicate Hindi model entry."
        );
        ensure!(
            !model.languages.is_empty()
                && model.languages.iter().all(|s| !s.is_empty()
                    && s.len() <= 24
                    && s.bytes().all(|b| b.is_ascii_alphabetic() || b == b'-')),
            "Invalid Hindi model languages."
        );
        let mut parts = model.repository.split('/');
        let (Some(owner), Some(repo), None) = (parts.next(), parts.next(), parts.next()) else {
            bail!("Invalid Hugging Face repository.");
        };
        ensure!(
            catalog::is_safe_segment(owner)
                && catalog::is_safe_segment(repo)
                && model.revision.len() == 40
                && model.revision.bytes().all(|c| c.is_ascii_hexdigit()),
            "Invalid Hindi model source or revision."
        );
        ensure!(
            !model.files.is_empty() && model.files.len() <= 128,
            "Invalid Hindi model files."
        );
        for file in &model.files {
            ensure!(
                is_safe_filename(&file.filename)
                    && (1..=128 * 1024 * 1024 * 1024).contains(&file.size)
                    && file.sha256.len() == 64
                    && file.sha256.bytes().all(|c| c.is_ascii_hexdigit()),
                "Invalid Hindi model file entry."
            );
        }
    }
    Ok(list)
}

fn entries(root: &Path) -> Vec<Entry> {
    if let Ok(bytes) = fs::read(cache(root))
        && let Ok(list) = parse(&bytes)
    {
        return list;
    }
    serde_json::from_str(include_str!("../../models/hindi.json")).expect("embedded Hindi catalog")
}

pub fn refresh(root: &Path) -> Result<usize> {
    let bytes = catalog::fetch_manifest(MANIFEST)?;
    let list = parse(&bytes)?;
    catalog::write_cache(&cache(root), &bytes)?;
    Ok(list.len())
}

pub fn find(root: &Path, id: &str) -> Result<Entry> {
    entries(root)
        .into_iter()
        .find(|m| m.id == id)
        .context("Unknown Hindi model.")
}

fn uv() -> Option<PathBuf> {
    let local =
        env::var_os("USERPROFILE").map(|home| PathBuf::from(home).join(".local/bin/uv.exe"));
    local
        .into_iter()
        .chain(
            env::split_paths(&env::var_os("PATH").unwrap_or_default())
                .filter(|dir| dir.is_absolute())
                .map(|dir| dir.join("uv.exe")),
        )
        .find(|path| path.is_file())
}

impl Entry {
    fn dir(&self, root: &Path) -> PathBuf {
        root.join("models/hindi").join(&self.id)
    }
    fn marker(&self, root: &Path) -> PathBuf {
        self.dir(root).join(format!("{}.hindi", self.name))
    }
    fn runtime(&self, root: &Path) -> PathBuf {
        root.join("runtimes").join(format!("{}-v1", self.engine))
    }
    fn python(&self, root: &Path) -> PathBuf {
        self.runtime(root).join("Scripts/python.exe")
    }
    fn size(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }
    pub fn source(&self) -> String {
        format!(
            "https://huggingface.co/{}/tree/{}",
            self.repository, self.revision
        )
    }
    fn native(&self) -> bool {
        self.engine == "tinyasr"
    }
    fn ready(&self, root: &Path) -> bool {
        (self.native() || self.python(root).is_file())
            && fs::read_to_string(self.marker(root)).is_ok_and(|rev| rev == self.revision)
            && self.files.iter().all(|file| {
                fs::metadata(self.dir(root).join(local_name(&file.filename)))
                    .is_ok_and(|info| info.len() == file.size)
            })
    }

    pub fn delete(&self, root: &Path, selected: &Path) -> Result<()> {
        ensure!(
            !same_path(&self.marker(root), selected),
            "Select another model first."
        );
        // Remove only known files. Leave shared runtimes and unrelated files alone.
        let dir = self.dir(root);
        ensure!(
            dir.canonicalize()?.parent()
                == Some(root.join("models/hindi").canonicalize()?.as_path()),
            "Invalid model folder."
        );
        fs::remove_file(self.marker(root))?;
        for f in &self.files {
            fs::remove_file(dir.join(local_name(&f.filename)))?;
        }
        let _ = fs::remove_dir(dir);
        Ok(())
    }

    fn setup(&self, root: &Path, cancel: &AtomicBool) -> Result<()> {
        if self.native() {
            // TinyASR runs in the bundled speech worker; no Python runtime.
            return Ok(());
        }
        let python = self.python(root);
        let runtime = self.runtime(root);
        if runtime.join("ready").is_file() && python.is_file() {
            return Ok(());
        }
        let uv = uv().context("Install uv from astral.sh/uv, then restart Wispr Broke.")?;
        run(
            Command::new(&uv)
                .args([
                    "venv",
                    "--no-config",
                    "--python",
                    "3.11",
                    "--allow-existing",
                ])
                .arg(&runtime),
            cancel,
        )?;
        let packages: &[&str] = match self.engine.as_str() {
            "needle" => &["cactus-needle==3.2.8"],
            "sherpa" => &["sherpa-onnx==2.0.4"],
            "onnx" => &[
                "onnxruntime==1.32.0",
                "sentencepiece==0.2.3",
                "torch==2.15.0",
            ],
            "transformers" => &[
                "transformers==5.20.2",
                "torch==2.15.0",
                "soundfile==0.14.0",
                "librosa==0.11.0",
            ],
            _ => bail!("Unsupported Hindi runtime."),
        };
        run(
            Command::new(&uv)
                .args([
                    "pip",
                    "install",
                    "--no-config",
                    "--only-binary",
                    ":all:",
                    "--python",
                ])
                .arg(&python)
                .arg("numpy==2.3.5")
                .args(packages),
            cancel,
        )?;
        if self.engine == "needle" {
            // The Python client otherwise tries to fetch a missing binary at inference time.
            let wheel = Variant {
                quant: String::new(),
                filename: "needle.whl".into(),
                size: 700215,
                sha256: "c99f8590a54e589db27fc4d2d1808ce4e2e46b17daf3738a014403caefedf9dc".into(),
                url: String::new(),
                aliases: vec![],
            };
            let archive = runtime.join(&wheel.filename);
            fetch(
                "https://huggingface.co/Cactus-Compute/needle3/resolve/3391a1007e7db31d2fe5c69c734bbe93a9c1ce79/python/cactus_needle-3.3.2-py3-none-win_amd64.whl",
                &runtime.join("needle.part"),
                &archive,
                wheel.size,
                &wheel.sha256,
                cancel,
            )?;
            let extract = "import sys,zipfile,sysconfig;zipfile.ZipFile(sys.argv[1]).extract('needle/libneedle3.dll',sysconfig.get_path('purelib'))";
            run(
                Command::new(&python)
                    .args(["-I", "-c", extract])
                    .arg(archive),
                cancel,
            )?;
        }
        fs::write(runtime.join("ready"), b"1")?;
        Ok(())
    }

    pub fn download(self, root: &Path, worker: &Path) -> Result<Download> {
        let root = root.to_owned();
        let worker = worker.to_owned();
        let dir = self.dir(&root);
        ensure!(!self.ready(&root), "Already installed.");
        fs::create_dir_all(&dir)?;
        let size = self.size();
        Download::spawn(dir.clone(), size, move |cancel| {
            self.setup(&root, cancel)?;
            for file in &self.files {
                let dest = dir.join(local_name(&file.filename));
                if dest.is_file() && file_sha256(&dest, cancel)? == file.sha256 {
                    continue;
                }
                let url = format!(
                    "https://huggingface.co/{}/resolve/{}/{}?download=true",
                    self.repository, self.revision, file.filename
                );
                let nonce = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
                let part = dir.join(format!("{}-{nonce}.part", std::process::id()));
                if let Err(error) = fetch(&url, &part, &dest, file.size, &file.sha256, cancel) {
                    let _ = fs::remove_file(&part);
                    return Err(error.context(format!("Could not download {}", file.filename)));
                }
            }
            ensure!(!cancel.load(Ordering::Relaxed), "Download canceled.");
            let marker = self.marker(&root);
            // Smoke-test model loading before exposing a selectable installation.
            run(
                &mut self.check_command(&root, &worker, &dir),
                cancel,
            )
                .context("The downloaded model could not load in the local runtime.")?;
            fs::write(&marker, &self.revision)?;
            Ok(marker)
        })
    }

    fn pack_files(&self, root: &Path) -> (PathBuf, PathBuf) {
        let dir = self.dir(root);
        let find = |suffix: &str| {
            self.files
                .iter()
                .map(|f| dir.join(local_name(&f.filename)))
                .find(|path| {
                    path.file_name()
                        .is_some_and(|name| name.to_string_lossy().ends_with(suffix))
                })
                .unwrap_or_default()
        };
        (find(".tzf.gz"), find("silero_vad.onnx.gz"))
    }
    fn check_command(&self, root: &Path, worker: &Path, dir: &Path) -> Command {
        if self.native() {
            let (pack, vad) = self.pack_files(root);
            let mut command = Command::new(worker);
            command
                .arg("--tinyasr-check")
                .arg(pack)
                .arg(vad)
                .arg(&self.languages[0]);
            return command;
        }
        let mut command = self.command(root);
        command.arg("--check").arg(dir);
        command
    }
    fn command(&self, root: &Path) -> Command {
        let mut command = Command::new(self.python(root));
        command
            .args(["-I", "-c", include_str!("hindi_worker.py"), &self.id])
            .env("HF_HUB_OFFLINE", "1")
            .env("DO_NOT_TRACK", "1")
            .env("NEEDLE_TELEMETRY", "0");
        command
    }
}

fn run(command: &mut Command, cancel: &AtomicBool) -> Result<()> {
    let job = crate::child::Job::new()?;
    let mut child = command
        .env("UV_HTTP_TIMEOUT", "180")
        .creation_flags(CREATE_NO_WINDOW.0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    job.attach(&mut child)?;
    loop {
        ensure!(!cancel.load(Ordering::Relaxed), "Download canceled.");
        if let Some(status) = child.try_wait()? {
            ensure!(
                status.success(),
                "Hindi model setup failed. Check network access, disk space and available memory, then retry."
            );
            return Ok(());
        }
        thread::sleep(Duration::from_millis(150));
    }
}

pub fn list(root: &Path) -> Result<Value> {
    let rows = entries(root)
        .into_iter()
        .map(|m| {
            json!({
                "id":m.id,"name":m.name,"languages":m.languages,"description":m.description,"size":m.size(),"native":m.native(),
                "path":m.ready(root).then(||m.marker(root)),
            })
        })
        .collect::<Vec<_>>();
    Ok(json!({"items":rows,"hasUv":uv().is_some()}))
}

pub fn selected(root: &Path, path: &Path) -> Result<Entry> {
    entries(root)
        .into_iter()
        .find(|m| same_path(&m.marker(root), path) && m.ready(root))
        .context("Reinstall the Hindi model from Settings.")
}

pub fn worker(stt_worker: &Path, path: &Path) -> Result<Command> {
    let root = crate::data_dir::root()?;
    let entry = selected(&root, path)?;
    if entry.native() {
        let (pack, vad) = entry.pack_files(&root);
        let mut command = Command::new(stt_worker);
        command
            .arg("--tinyasr")
            .arg(pack)
            .arg(vad)
            .arg(&entry.languages[0]);
        return Ok(command);
    }
    Ok(entry.command(&root))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_is_pinned_and_hindi_selection_requires_complete_files() {
        let root = env::temp_dir().join(format!("hindi-test-{}", std::process::id()));
        let catalog = entries(&root);
        assert_eq!(catalog.len(), 21);
        for m in catalog {
            assert_eq!(m.revision.len(), 40);
            assert!(!m.files.is_empty());
            for f in &m.files {
                assert_eq!(f.sha256.len(), 64);
                assert!(is_safe_filename(&f.filename));
                assert!(f.size > 0);
            }
            assert!(selected(&root, &m.marker(&root)).is_err());
        }
        assert!(find(&root, "../other").is_err());
        assert!(parse(include_bytes!("../../models/hindi.json")).is_ok());
    }

    #[test]
    #[ignore = "Downloads a pinned model and its runtime into the test profile"]
    fn install_and_run_hindi_model() -> Result<()> {
        let root = crate::data_dir::root()?;
        ensure!(
            root.starts_with(Path::new(env!("CARGO_MANIFEST_DIR")).join(".artifacts")),
            "Use an isolated test profile"
        );
        let model = find(&root, &env::var("TEST_HINDI_MODEL")?)?;
        let path = model.marker(&root);
        if !model.ready(&root) {
            let task = model.download(&root, Path::new("wispr-broke-stt-worker.exe"))?;
            loop {
                if let Some(result) = task.result() {
                    result?;
                    break;
                }
                thread::sleep(Duration::from_millis(250));
            }
        }
        let mut engine = crate::engine::Engine::for_model(Path::new("unused"), &path)?;
        assert!(!engine.load(&path)?);
        let samples = fs::read(env::var("TEST_HINDI_PCM")?)?
            .as_chunks::<4>()
            .0
            .iter()
            .map(|v| f32::from_le_bytes(*v))
            .collect::<Vec<_>>();
        let text = engine.run(&samples)?;
        assert!(!text.is_empty());
        println!("{text}");
        Ok(())
    }
}
