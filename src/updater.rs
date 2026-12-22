//! User-initiated Windows updates. Release identity and paths stay in Rust.
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::Read,
    os::windows::{fs::OpenOptionsExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

const API: &str = "https://api.github.com/repos/anmxlr/wispr-broke/releases/latest";
pub const RELEASES: &str = "https://github.com/anmxlr/wispr-broke/releases";
const CACHE: &str = "wispr-broke-windows-x64.msi";
const MAX_SIZE: u64 = 2 * 1024 * 1024 * 1024;

#[derive(Debug)]
struct Release {
    version: String,
    size: u64,
    digest: String,
}

fn version(s: &str) -> Result<[u32; 3]> {
    let mut parts = s.split('.');
    let mut result = [0; 3];
    for n in &mut result {
        let part = parts.next().context("Incomplete release version.")?;
        *n = part.parse().context("Invalid release version.")?;
        ensure!(part == n.to_string(), "Invalid release version.");
    }
    ensure!(parts.next().is_none(), "Invalid release version.");
    Ok(result)
}

impl Release {
    fn name(&self) -> String {
        format!("wispr-broke-{}-windows-x64.msi", self.version)
    }

    fn url(&self) -> String {
        format!("{RELEASES}/download/v{}/{}", self.version, self.name())
    }

    fn parse(data: &Value, current: &str) -> Result<Option<Self>> {
        ensure!(
            data["draft"] == false && data["prerelease"] == false,
            "Expected a stable release."
        );
        let tag = data["tag_name"]
            .as_str()
            .and_then(|tag| tag.strip_prefix('v'))
            .context("Missing release version.")?;
        if version(tag)? <= version(current)? {
            return Ok(None);
        }
        let mut release = Self {
            version: tag.into(),
            size: 0,
            digest: String::new(),
        };
        let asset = data["assets"]
            .as_array()
            .and_then(|assets| assets.iter().find(|a| a["name"] == release.name()))
            .context("This release has no Windows x64 installer yet.")?;
        ensure!(
            asset["state"] == "uploaded" && asset["browser_download_url"] == release.url(),
            "Unexpected installer source."
        );
        release.size = asset["size"]
            .as_u64()
            .filter(|n| (1..=MAX_SIZE).contains(n))
            .context("Invalid installer size.")?;
        release.digest = asset["digest"]
            .as_str()
            .and_then(|d| d.strip_prefix("sha256:"))
            .filter(|d| d.len() == 64 && d.bytes().all(|b| b.is_ascii_hexdigit()))
            .context("GitHub has not provided a valid installer checksum.")?
            .to_ascii_lowercase();
        Ok(Some(release))
    }

    fn verify(&self, path: &Path) -> Result<File> {
        // Exclude other writers and deletion during verification and launch.
        let mut file = File::options()
            .read(true)
            .share_mode(1)
            .open(path)
            .context("Download the update again.")?;
        ensure!(
            file.metadata()?.len() == self.size,
            "Incomplete installer. Download it again."
        );
        let mut hash = Sha256::new();
        let mut buffer = vec![0; 256 * 1024];
        loop {
            let n = file.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            hash.update(&buffer[..n]);
        }
        ensure!(
            format!("{:x}", hash.finalize()) == self.digest,
            "Installer checksum mismatch. Download it again."
        );
        Ok(file)
    }
}

fn system(name: &str) -> Result<Command> {
    let path =
        PathBuf::from(std::env::var_os("SystemRoot").context("Windows folder unavailable.")?)
            .join("System32")
            .join(name);
    Ok(Command::new(path))
}

fn curl(limit: u64) -> Result<Command> {
    let mut cmd = system("curl.exe")?;
    cmd.creation_flags(CREATE_NO_WINDOW.0)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .args([
            "-q",
            "--silent",
            "--fail",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--connect-timeout",
            "12",
            "--max-filesize",
        ])
        .arg(limit.to_string());
    Ok(cmd)
}

fn latest(current: &str) -> Result<Option<Release>> {
    let output = curl(2 * 1024 * 1024)?
        .args(["--max-time", "25", API])
        .output()?;
    ensure!(
        output.status.success(),
        "Could not reach GitHub Releases. Check your connection or try again later."
    );
    Release::parse(&serde_json::from_slice(&output.stdout)?, current)
}

#[derive(Default)]
pub struct Updater {
    release: Mutex<Option<Release>>,
    bytes: AtomicU64,
    cancel: AtomicBool,
}

impl Updater {
    pub fn check(&self) -> Result<Value> {
        let mut state = self
            .release
            .try_lock()
            .map_err(|_| anyhow::anyhow!("An update is in progress."))?;
        *state = None;
        *state = latest(env!("CARGO_PKG_VERSION"))?;
        Ok(state
            .as_ref()
            .map_or(Value::Null, |r| json!({"version":r.version,"size":r.size})))
    }

    pub fn progress(&self) -> Value {
        json!(self.bytes.load(Ordering::Relaxed))
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn download(&self, root: &Path) -> Result<Value> {
        let state = self
            .release
            .try_lock()
            .map_err(|_| anyhow::anyhow!("An update is in progress."))?;
        let release = state.as_ref().context("Check for updates first.")?;
        let dir = root.join("updates");
        fs::create_dir_all(&dir)?;
        self.cancel.store(false, Ordering::Relaxed);
        self.bytes.store(0, Ordering::Relaxed);
        let path = dir.join(CACHE);
        if path.exists() && release.verify(&path).is_ok() {
            return Ok(Value::Null);
        }
        let part = path.with_extension("part");
        if part.exists() {
            fs::remove_file(&part)?;
        }
        let result = self.fetch(release, &part).and_then(|_| {
            fs::rename(&part, &path)?;
            Ok(Value::Null)
        });
        if result.is_err() {
            let _ = fs::remove_file(part);
        }
        result
    }

    fn fetch(&self, release: &Release, path: &Path) -> Result<()> {
        let file = File::create_new(path)?;
        let job = crate::child::Job::new()?;
        let mut child = curl(release.size)?
            .args([
                "--location",
                "--max-redirs",
                "5",
                "--speed-limit",
                "1024",
                "--speed-time",
                "45",
                "--max-time",
                "3600",
            ])
            .arg(release.url())
            .stdout(file)
            .spawn()?;
        job.attach(&mut child)?;
        loop {
            self.bytes
                .store(fs::metadata(path)?.len(), Ordering::Relaxed);
            if self.cancel.load(Ordering::Relaxed) {
                let _ = child.kill();
                let _ = child.wait();
                bail!("Download cancelled.");
            }
            if let Some(status) = child.try_wait()? {
                ensure!(
                    status.success(),
                    "Download failed. Check your connection and free disk space."
                );
                break;
            }
            std::thread::sleep(Duration::from_millis(150));
        }
        release.verify(path)?;
        ensure!(!self.cancel.load(Ordering::Relaxed), "Download cancelled.");
        Ok(())
    }

    pub fn install(&self, root: &Path) -> Result<()> {
        let state = self
            .release
            .try_lock()
            .map_err(|_| anyhow::anyhow!("An update is in progress."))?;
        let release = state.as_ref().context("Check for updates first.")?;
        let path = root.join("updates").join(CACHE);
        let _verified = release.verify(&path)?;
        system("msiexec.exe")?
            .arg("/i")
            .arg(&path)
            .arg("/norestart")
            .spawn()
            .context("Could not start Windows Installer.")?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Value {
        json!({"tag_name":"v0.10.0","draft":false,"prerelease":false,"assets":[{
            "name":"wispr-broke-0.10.0-windows-x64.msi",
            "state":"uploaded","size":3,
            "browser_download_url":format!("{RELEASES}/download/v0.10.0/wispr-broke-0.10.0-windows-x64.msi"),
            "digest":format!("sha256:{:x}",Sha256::digest(b"abc"))
        }]})
    }

    #[test]
    fn only_newer_stable_versions_are_offered() {
        assert!(Release::parse(&fixture(), "0.9.9").unwrap().is_some());
        assert!(Release::parse(&fixture(), "0.10.0").unwrap().is_none());
        assert!(Release::parse(&fixture(), "1.0.0").unwrap().is_none());
        for bad in ["1.2.3-alpha", "0.2.3/..", "01.2.3", "1.2", "1.2.3.4"] {
            assert!(version(bad).is_err());
        }
        for field in ["draft", "prerelease"] {
            let mut data = fixture();
            data[field] = json!(true);
            assert!(Release::parse(&data, "0.1.3").is_err());
        }
    }

    #[test]
    fn reject_unexpected_assets_and_corrupt_downloads() {
        for field in ["digest", "browser_download_url", "name", "size", "state"] {
            let mut data = fixture();
            data["assets"][0][field] = json!("unexpected");
            assert!(Release::parse(&data, "0.1.3").is_err());
        }
        let file = std::env::temp_dir().join(format!("wispr-update-test-{}", std::process::id()));
        let release = Release::parse(&fixture(), "0.1.3").unwrap().unwrap();
        fs::write(&file, b"abc").unwrap();
        assert!(release.verify(&file).is_ok());
        for bad in ["abd", "ab"] {
            fs::write(&file, bad).unwrap();
            assert!(release.verify(&file).is_err());
        }
        fs::remove_file(file).unwrap();
    }

    #[test]
    #[ignore = "Downloads and verifies the latest public Windows installer without running it"]
    fn download_public_installer() {
        let release = latest("0.0.0").unwrap().unwrap();
        let root =
            std::env::temp_dir().join(format!("wispr-update-download-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let updater = Updater::default();
        let size = release.size;
        *updater.release.lock().unwrap() = Some(release);
        let result = updater.download(&root);
        let path = root.join("updates").join(CACHE);
        if result.is_ok() {
            assert_eq!(fs::metadata(&path).unwrap().len(), size);
            fs::remove_file(path).unwrap();
        }
        fs::remove_dir(root.join("updates")).unwrap();
        fs::remove_dir(root).unwrap();
        result.unwrap();
    }

    #[test]
    #[ignore = "Contacts the public GitHub Releases API without downloading the package"]
    fn check_public_feed() {
        let release = latest("0.0.0").unwrap().unwrap();
        eprintln!("Found {} ({} bytes)", release.name(), release.size);
    }
}
