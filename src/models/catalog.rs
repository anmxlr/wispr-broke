//! Only the two public GGUF catalogs can be updated. No runtime or installer URLs.
use super::*;
use std::collections::HashSet;

const BASE: &str = "https://raw.githubusercontent.com/anmxlr/wispr-broke/main/models";
const LIMIT: usize = 2 * 1024 * 1024;

impl Kind {
    fn manifest(self) -> &'static str {
        match self {
            Self::Speech => "dictation-catalog.json",
            Self::Cleanup => "cleanup-catalog.json",
        }
    }
    fn bundled(self) -> &'static [u8] {
        match self {
            Self::Speech => include_bytes!("../../models/dictation-catalog.json"),
            Self::Cleanup => include_bytes!("../../models/cleanup-catalog.json"),
        }
    }
    fn cache(self, root: &Path) -> PathBuf {
        root.join("catalogs").join(self.manifest())
    }
}

fn segment(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 180
        && !s.starts_with('.')
        && !s.ends_with('.')
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
}

fn gguf(s: &str) -> bool {
    if !segment(s) || !s.ends_with(".gguf") {
        return false;
    }
    let base = s.split('.').next().unwrap_or_default().to_ascii_uppercase();
    !matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        && !(base.len() == 4
            && (base.starts_with("COM") || base.starts_with("LPT"))
            && base.as_bytes()[3].is_ascii_digit())
}

fn parse(kind: Kind, bytes: &[u8]) -> Result<Catalog> {
    ensure!(bytes.len() <= LIMIT, "Model list too large.");
    let catalog: Catalog = serde_json::from_slice(bytes).context("Invalid model list.")?;
    let engine = match kind {
        Kind::Speech => "0.4.0",
        Kind::Cleanup => "llama-server",
    };
    ensure!(
        catalog.schema == 1 && catalog.engine == engine,
        "This catalog needs a different app or engine version."
    );
    ensure!(
        (1..=1024).contains(&catalog.models.len()),
        "Invalid model count."
    );
    let mut ids = HashSet::new();
    let mut names = HashSet::new();
    for model in catalog.models.iter().chain(&catalog.retired) {
        ensure!(
            ids.insert(&model.id)
                && !model.id.is_empty()
                && model.source_url().is_some()
                && !model.name.trim().is_empty()
                && model.name.len() <= 200
                && model.description.len() <= 2048,
            "Invalid or duplicate model entry."
        );
        ensure!(
            (kind == Kind::Cleanup || !model.languages.is_empty())
                && model.languages.iter().all(|s| !s.is_empty()
                    && s.len() <= 24
                    && s.bytes().all(|b| b.is_ascii_alphabetic() || b == b'-')),
            "Invalid model languages."
        );
        ensure!(
            model.files.iter().any(|f| f.quant == model.default_quant) && model.files.len() <= 128,
            "Missing default model variant."
        );
        let prefix = format!(
            "https://huggingface.co/{}/resolve/{}/",
            model.repository, model.revision
        );
        let mut quants = HashSet::new();
        for file in &model.files {
            ensure!(
                !file.quant.is_empty()
                    && quants.insert(&file.quant)
                    && (1..=128 * 1024 * 1024 * 1024).contains(&file.size)
                    && file.sha256.len() == 64
                    && file.sha256.bytes().all(|c| c.is_ascii_hexdigit()),
                "Invalid model variant or checksum."
            );
            ensure!(
                names.insert(file.filename.to_ascii_lowercase()) && file.names().all(|s| gguf(s)),
                "Unsafe or duplicate model filename."
            );
            let url = model.url(file);
            let path = url
                .strip_prefix(&prefix)
                .context("Expected a pinned Hugging Face download.")?;
            ensure!(
                path.split('/').all(segment) && gguf(path.rsplit('/').next().unwrap_or_default()),
                "Unsupported Hugging Face file path."
            );
        }
    }
    Ok(catalog)
}

pub(super) fn load(kind: Kind, root: &Path) -> Catalog {
    let path = kind.cache(root);
    if let Ok(bytes) = fs::read(path)
        && let Ok(catalog) = parse(kind, &bytes)
    {
        return catalog;
    }
    serde_json::from_slice(kind.bundled()).expect("embedded model catalog")
}

pub(crate) fn write_cache(path: &Path, bytes: &[u8]) -> Result<()> {
    fs::create_dir_all(path.parent().unwrap())?;
    let temp = path.with_extension(format!("{}.part", std::process::id()));
    let result = fs::write(&temp, bytes).and_then(|_| fs::rename(&temp, path));
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result.context("Could not save the refreshed catalog.")
}

pub(crate) fn fetch_manifest(manifest: &str) -> Result<Vec<u8>> {
    static REFRESH: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = REFRESH
        .try_lock()
        .map_err(|_| anyhow::anyhow!("A model refresh is already in progress."))?;
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let output = curl()?
        .args([
            "-q",
            "--fail",
            "--silent",
            "--proto",
            "=https",
            "--connect-timeout",
            "10",
            "--max-time",
            "25",
            "--max-filesize",
        ])
        .arg(LIMIT.to_string())
        .arg(format!("{BASE}/{manifest}?refresh={stamp}"))
        .stdin(Stdio::null())
        .output()?;
    ensure!(
        output.status.success(),
        "Could not reach the model catalog. Your saved list is still available."
    );
    Ok(output.stdout)
}

pub(crate) fn is_safe_segment(s: &str) -> bool {
    segment(s)
}

pub(crate) fn is_safe_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
        && !s.starts_with('.')
        && !s.contains("..")
}

fn save(kind: Kind, root: &Path, bytes: &[u8]) -> Result<usize> {
    let mut catalog = parse(kind, bytes)?;
    ensure!(catalog.retired.is_empty(), "Unexpected local metadata.");
    // Retain labels and formatting for delisted weights without offering them for download.
    let previous = load(kind, root);
    let directory = kind.folder(root);
    let mut local = None;
    if kind == Kind::Cleanup {
        for model in previous.models.into_iter().chain(previous.retired) {
            if !catalog.models.iter().any(|current| current.id == model.id)
                && model.files.iter().any(|file| {
                    fs::metadata(directory.join(&file.filename))
                        .is_ok_and(|m| m.is_file() && m.len() == file.size)
                })
            {
                catalog.retired.push(model);
            }
        }
        if !catalog.retired.is_empty() {
            let updated = serde_json::to_vec(&catalog)?;
            parse(kind, &updated)?;
            local = Some(updated);
        }
    }
    let bytes = local.as_deref().unwrap_or(bytes);
    write_cache(&kind.cache(root), bytes)?;
    Ok(catalog.models.len())
}

pub fn refresh(kind: Kind, root: &Path) -> Result<usize> {
    let bytes = fetch_manifest(kind.manifest())?;
    save(kind, root, &bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bundled_lists_pass_remote_checks() {
        for kind in [Kind::Speech, Kind::Cleanup] {
            parse(kind, kind.bundled()).unwrap();
        }
    }
    #[test]
    fn only_valid_catalogs_replace_the_cached_list() {
        let root = env::temp_dir().join(format!(
            "catalog-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let kind = Kind::Cleanup;
        let mut data: serde_json::Value = serde_json::from_slice(kind.bundled()).unwrap();
        data["models"][0]["name"] = "New release".into();
        let bytes = serde_json::to_vec(&data).unwrap();
        save(kind, &root, &bytes).unwrap();
        assert!(
            Library::open(kind, &root, Path::new(""))
                .unwrap()
                .catalog
                .iter()
                .any(|m| m.name == "New release")
        );
        assert!(save(Kind::Speech, &root, &bytes).is_err());
        assert!(save(kind, &root, b"broken").is_err());
        for (field, value) in [
            ("filename", "../evil.gguf"),
            ("filename", "NUL.gguf"),
            ("aliases", "bad"),
            ("sha256", "x"),
            ("url", "https://huggingface.co/a/b/resolve/main/x.gguf"),
        ] {
            let mut bad = data.clone();
            bad["models"][0]["files"][0][field] = value.into();
            assert!(save(kind, &root, &serde_json::to_vec(&bad).unwrap()).is_err());
        }
        assert_eq!(load(kind, &root).models[0].name, "New release");
        fs::write(kind.cache(&root), b"broken").unwrap();
        assert_ne!(load(kind, &root).models[0].name, "New release");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn delisted_download_keeps_its_label_and_prompt_but_cannot_be_downloaded() {
        let root = env::temp_dir().join(format!(
            "retired-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let kind = Kind::Cleanup;
        let mut manifest: serde_json::Value = serde_json::from_slice(kind.bundled()).unwrap();
        let sample = b"downloaded";
        let file = &mut manifest["models"][0]["files"][0];
        file["size"] = sample.len().into();
        file["sha256"] = format!("{:x}", Sha256::digest(sample)).into();
        let path = kind.folder(&root).join(file["filename"].as_str().unwrap());
        fs::create_dir_all(kind.folder(&root)).unwrap();
        fs::write(&path, sample).unwrap();
        save(kind, &root, &serde_json::to_vec(&manifest).unwrap()).unwrap();
        let removed = manifest["models"].as_array_mut().unwrap().remove(0);
        save(kind, &root, &serde_json::to_vec(&manifest).unwrap()).unwrap();
        let library = Library::open(kind, &root, Path::new("")).unwrap();
        assert!(!library.catalog.iter().any(|m| m.id == removed["id"]));
        assert!(library.installed().iter().any(|i| i.path == path));
        assert_eq!(
            resolve_cleanup_prompt(&path, &library.retired).unwrap(),
            CleanupPrompt::Chatml
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[ignore = "Checks both public catalogs without downloading weights"]
    fn public_catalogs() {
        let root = env::temp_dir().join(format!(
            "live-catalog-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        for kind in [Kind::Speech, Kind::Cleanup] {
            println!("{}: {}", kind.manifest(), refresh(kind, &root).unwrap());
        }
        fs::remove_dir_all(root).unwrap();
    }
}
