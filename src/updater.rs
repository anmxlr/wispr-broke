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

use crate::update_version::version;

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

    pub fn install(
        &self,
        root: &Path,
        window: windows::Win32::Foundation::HWND,
        owner: usize,
    ) -> Result<()> {
        use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
        let state = self
            .release
            .try_lock()
            .map_err(|_| anyhow::anyhow!("An update is in progress."))?;
        let release = state.as_ref().context("Check for updates first.")?;
        let dir = root.join("updates");
        let _verified = release.verify(&dir.join(CACHE))?;
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
        ensure!(pid != 0, "Could not locate the running app.");
        // Run outside Program Files so MSI can replace both desktop processes.
        let helper = dir.join("wispr-update.exe");
        fs::copy(std::env::current_exe()?, &helper)?;
        let mut child = Command::new(&helper)
            .current_dir(&dir)
            .arg("--apply-update")
            .stdin(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW.0)
            .spawn()
            .context("Could not start the update helper.")?;
        let input = child.stdin.take().context("Update handoff failed.")?;
        serde_json::to_writer(
            input,
            &(pid, owner, &release.digest, std::env::current_exe()?),
        )?;
        // On a successful handoff the tray process closes Settings. If it
        // refuses, keep the retry action available in this window.
        child.wait()?;
        bail!("Update interrupted. Finish any dictation and retry.")
    }
}

fn install_result(code: u32) -> Result<bool> {
    match code {
        0 => Ok(false),
        3010 => Ok(true),
        1602 | 1223 => bail!("Installation cancelled."),
        1618 => bail!("Another installation is running. Try again once it finishes."),
        _ => bail!("Windows could not install the update (code {code})."),
    }
}

fn quiet_install(path: &Path) -> Result<bool> {
    use windows::{
        Win32::{
            Foundation::{CloseHandle, WAIT_OBJECT_0},
            System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject},
            UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW},
        },
        core::{HSTRING, PCWSTR, w},
    };
    let installer = HSTRING::from(system("msiexec.exe")?.get_program());
    let args = HSTRING::from(format!(
        r#"/i "{}" /qn /norestart"#,
        path.to_str().context("Invalid installer path.")?
    ));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(installer.as_ptr()),
        lpParameters: PCWSTR(args.as_ptr()),
        nShow: 1,
        ..Default::default()
    };
    unsafe {
        ShellExecuteExW(&mut info).context("Windows did not approve the installation.")?;
        let process = info.hProcess;
        ensure!(!process.is_invalid(), "Windows Installer did not start.");
        let wait = WaitForSingleObject(process, INFINITE);
        let mut code = 0;
        let result = GetExitCodeProcess(process, &mut code);
        let _ = CloseHandle(process);
        ensure!(
            wait == WAIT_OBJECT_0,
            "Could not wait for Windows Installer."
        );
        result?;
        install_result(code)
    }
}

pub fn apply() -> Result<()> {
    use windows::Win32::{
        Foundation::{CloseHandle, LPARAM, WAIT_OBJECT_0, WPARAM},
        System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
        UI::WindowsAndMessaging::{FindWindowW, GetWindowThreadProcessId, PostMessageW},
    };
    use windows::core::w;
    let (pid, owner, digest, original): (u32, usize, String, PathBuf) =
        serde_json::from_reader(std::io::stdin().lock().take(8192))?;
    // Never accept an installer digest solely from the helper command or stdin.
    let release = latest(env!("CARGO_PKG_VERSION"))?.context("No stable update found.")?;
    ensure!(
        release.digest == digest,
        "Release changed. Check for updates again."
    );
    let path = std::env::current_exe()?.with_file_name(CACHE);
    let verified = release.verify(&path)?;
    let window = unsafe { FindWindowW(w!("WisprBroke.NativeNotch"), None)? };
    let mut actual = 0;
    unsafe { GetWindowThreadProcessId(window, Some(&mut actual)) };
    ensure!(
        actual == pid,
        "The running app changed. Try updating again."
    );
    unsafe {
        let process = OpenProcess(PROCESS_SYNCHRONIZE, false, pid)?;
        let sent = PostMessageW(window, crate::INSTALL_STARTED, WPARAM(owner), LPARAM(0));
        let exited = sent.is_ok() && WaitForSingleObject(process, 15000) == WAIT_OBJECT_0;
        let _ = CloseHandle(process);
        ensure!(
            exited,
            "Wispr Broke is busy. Finish dictation and try updating again."
        );
    }
    let result = quiet_install(&path);
    drop(verified);
    if result.is_ok() {
        let _ = fs::remove_file(&path);
    }
    let installed =
        PathBuf::from(std::env::var_os("ProgramFiles").context("Program Files unavailable.")?)
            .join("Wispr Broke")
            .join("wispr-broke.exe");
    let target = match result {
        Ok(true) => {
            crate::notch::message("Update installed. Restart Windows when convenient to finish.");
            return Ok(());
        }
        Ok(false) => installed,
        Err(error) => {
            crate::notch::message(&format!("{error:#}"));
            original
        }
    };
    Command::new(&target)
        .current_dir(target.parent().context("Missing app directory.")?)
        .arg("--settings")
        .spawn()
        .context("Open Wispr Broke again from Start.")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installer_results_do_not_force_a_reboot() {
        assert!(!install_result(0).unwrap());
        assert!(install_result(3010).unwrap());
        for code in [1602, 1223, 1618, 1603] {
            assert!(install_result(code).is_err());
        }
    }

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
