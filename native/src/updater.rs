pub const RELEASES: &str = "https://github.com/anmxlr/wispr-broke/releases";
// On-demand desktop updates. Keep recording controls responsive during network I/O.
use crate::egui;
use std::sync::{Arc, Mutex};
#[derive(Default, Clone, Copy)]
enum Progress {
    #[default]
    Starting,
    Download(u64),
    Cancelled,
    Applying,
}
type Transfer = Arc<Mutex<Progress>>;
use crate::update_version::version;
use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    fs, io,
    path::{Path, PathBuf},
    process::Command,
    sync::mpsc,
};

const REPO: &str = "anmxlr/wispr-broke";
const LIMIT: u64 = 2 * 1024 * 1024 * 1024;

#[derive(Debug)]
struct Release {
    version: String,
    url: String,
    digest: String,
    size: u64,
}

fn select(feed: &Value, current: &str, name: &str) -> Result<Option<Release>> {
    let mut best = version(current)?;
    let mut result = None;
    for entry in feed.as_array().context("Invalid update feed")? {
        if entry["draft"] != false || entry["prerelease"] != false {
            continue;
        }
        let Some(v) = entry["tag_name"]
            .as_str()
            .and_then(|tag| tag.strip_prefix("desktop-v"))
        else {
            continue;
        };
        let Ok(next) = version(v) else { continue };
        if next <= best {
            continue;
        }
        let Some(asset) = entry["assets"].as_array().and_then(|a| {
            a.iter()
                .find(|a| a["name"] == name && a["state"] == "uploaded")
        }) else {
            continue;
        };
        let url = format!("https://github.com/{REPO}/releases/download/desktop-v{v}/{name}");
        ensure!(
            asset["browser_download_url"] == url,
            "Unexpected update source"
        );
        let size = asset["size"]
            .as_u64()
            .filter(|n| (1..=LIMIT).contains(n))
            .context("Invalid update size")?;
        let digest = asset["digest"]
            .as_str()
            .and_then(|d| d.strip_prefix("sha256:"))
            .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
            .context("Missing update checksum")?;
        best = next;
        result = Some(Release {
            version: v.into(),
            url,
            size,
            digest: digest.to_ascii_lowercase(),
        });
    }
    Ok(result)
}

enum Package {
    Mac(PathBuf),
    Image(PathBuf),
    Archive(PathBuf),
    Deb,
    Rpm,
}
impl Package {
    fn detect() -> Result<Self> {
        let exe = std::env::current_exe()?;
        let dir = exe.parent().context("Missing application directory")?;
        if cfg!(target_os = "macos") {
            let app = dir.ancestors().nth(2).context("Run the installed app")?;
            ensure!(
                app.extension().is_some_and(|e| e == "app") && dir.ends_with("Contents/MacOS"),
                "Move Wispr Broke to Applications first."
            );
            return Ok(Self::Mac(app.into()));
        }
        if let Some(image) = std::env::var_os("APPIMAGE").map(PathBuf::from) {
            ensure!(
                image.is_absolute() && image.is_file() && std::env::var_os("APPDIR").is_some(),
                "Invalid AppImage path"
            );
            return Ok(Self::Image(image));
        }
        if dir == Path::new("/opt/wispr-broke") {
            for (tool, flag, kind) in [("dpkg-query", "-S", Self::Deb), ("rpm", "-qf", Self::Rpm)] {
                if Command::new(tool)
                    .arg(flag)
                    .arg(&exe)
                    .output()
                    .is_ok_and(|o| o.status.success())
                {
                    return Ok(kind);
                }
            }
            bail!("Could not identify the installed Linux package.");
        }
        ensure!(
            dir.ends_with("wispr-broke")
                && dir.join("wispr-broke-stt-worker").is_file()
                && dir.join("wispr-cleanup").is_file(),
            "Run the packaged app to update."
        );
        Ok(Self::Archive(dir.into()))
    }
    fn filename(&self) -> String {
        let arch = if cfg!(target_arch = "aarch64") {
            "arm64"
        } else {
            "x64"
        };
        let (os, ext) = match self {
            Self::Mac(_) => ("macos", "dmg"),
            Self::Image(_) => ("linux", "AppImage"),
            Self::Deb => ("linux", "deb"),
            Self::Rpm => ("linux", "rpm"),
            Self::Archive(_) => ("linux", "tar.gz"),
        };
        format!("wispr-broke-{os}-{arch}.{ext}")
    }
    fn install(&self, file: &Path) -> Result<PathBuf> {
        match self {
            Self::Deb | Self::Rpm => {
                let (program, flag) = if matches!(self, Self::Deb) {
                    ("/usr/bin/dpkg", "-i")
                } else {
                    ("/usr/bin/rpm", "-U")
                };
                run(Command::new("/usr/bin/pkexec")
                    .args([program, flag])
                    .arg(file))?;
                Ok("/opt/wispr-broke/wispr-broke".into())
            }
            Self::Image(target) | Self::Mac(target) | Self::Archive(target) => {
                let parent = target.parent().context("Missing application folder")?;
                let stage =
                    tempfile::tempdir_in(parent).context("The application folder is read-only.")?;
                let staged = stage.path().join("new");
                let relative = match self {
                    Self::Image(_) => {
                        fs::copy(file, &staged)?;
                        fs::set_permissions(&staged, fs::metadata(target)?.permissions())?;
                        ""
                    }
                    Self::Archive(_) => {
                        fs::create_dir(&staged)?;
                        run(Command::new("tar")
                            .arg("-xf")
                            .arg(file)
                            .arg("--strip-components=1")
                            .arg("-C")
                            .arg(&staged))?;
                        "wispr-broke"
                    }
                    _ => {
                        let mount = stage.path().join("mount");
                        run(Command::new("/usr/bin/hdiutil")
                            .args(["attach", "-readonly", "-nobrowse", "-mountpoint"])
                            .arg(&mount)
                            .arg(file))?;
                        let copy = run(Command::new("/usr/bin/ditto")
                            .arg(mount.join("Wispr Broke.app"))
                            .arg(&staged));
                        run(Command::new("/usr/bin/hdiutil").arg("detach").arg(&mount))?;
                        copy?;
                        run(Command::new("/usr/bin/codesign")
                            .args(["--verify", "--deep", "--strict"])
                            .arg(&staged))?;
                        "Contents/MacOS/wispr-broke"
                    }
                };
                if relative.is_empty() {
                    fs::rename(staged, target)?;
                    return Ok(target.clone());
                }
                ensure!(staged.join(relative).is_file(), "Missing updated app");
                // Keep the previous directory outside temporary storage, including user-added files.
                let backup = parent.join(format!(
                    "{}.previous-{}",
                    target.file_name().unwrap().to_string_lossy(),
                    env!("CARGO_PKG_VERSION")
                ));
                ensure!(
                    !backup.try_exists()?,
                    "Previous backup already exists. Move it before updating."
                );
                fs::rename(target, &backup)?;
                if let Err(err) = fs::rename(staged, target) {
                    fs::rename(backup, target)
                        .context("Restore the previous app from its backup.")?;
                    return Err(err.into());
                }
                Ok(target.join(relative))
            }
        }
    }
}

fn run(command: &mut Command) -> Result<()> {
    let output = command
        .output()
        .with_context(|| format!("Could not run {}", command.get_program().to_string_lossy()))?;
    ensure!(
        output.status.success(),
        "{} failed. Check permissions and try again.",
        command.get_program().to_string_lossy()
    );
    Ok(())
}
fn curl(limit: u64, seconds: u32) -> Command {
    let mut cmd = Command::new("curl");
    cmd.args([
        "-q",
        "-fsSL",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--connect-timeout",
        "15",
        "--max-time",
    ])
    .arg(seconds.to_string())
    .arg("--max-filesize")
    .arg(limit.to_string());
    cmd
}
fn check() -> Result<State> {
    let package = Package::detect()?;
    let response = curl(8 * 1024 * 1024, 30)
        .arg(format!(
            "https://api.github.com/repos/{REPO}/releases?per_page=50"
        ))
        .output()
        .context("Install curl to check for updates.")?;
    ensure!(
        response.status.success(),
        "Could not check GitHub Releases."
    );
    Ok(
        match select(
            &serde_json::from_slice(&response.stdout)?,
            env!("CARGO_PKG_VERSION"),
            &package.filename(),
        )? {
            Some(release) => State::Available(package, release),
            None => State::Note("Up to date".into()),
        },
    )
}
fn install(package: Package, release: Release, progress: Transfer) -> Result<State> {
    let temp = tempfile::tempdir()?;
    let file = temp.path().join(package.filename());
    let mut child = curl(release.size, 3600)
        .arg("-o")
        .arg(&file)
        .arg(&release.url)
        .spawn()?;
    loop {
        if let Some(status) = child.try_wait()? {
            ensure!(status.success(), "Update download failed.");
            break;
        }
        {
            let mut state = progress.lock().unwrap();
            if matches!(*state, Progress::Cancelled) {
                let _ = child.kill();
                let _ = child.wait();
                bail!("Download cancelled.");
            }
            let received = fs::metadata(&file).map_or(0, |m| m.len());
            *state = Progress::Download(received.saturating_mul(100) / release.size);
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    {
        let mut state = progress.lock().unwrap();
        ensure!(
            !matches!(*state, Progress::Cancelled),
            "Download cancelled."
        );
        *state = Progress::Applying;
    }
    let mut hash = Sha256::new();
    let size = io::copy(&mut fs::File::open(&file)?, &mut hash)?;
    ensure!(
        size == release.size && format!("{:x}", hash.finalize()) == release.digest,
        "Invalid update download. Try again."
    );
    Ok(State::Restart(package.install(&file)?))
}

enum State {
    Note(String),
    Available(Package, Release),
    Restart(PathBuf),
}
#[derive(Default)]
pub struct Updater {
    state: Option<State>,
    pending: Option<mpsc::Receiver<Result<State>>>,
    installing: bool,
    progress: Transfer,
}

impl Updater {
    fn start(&mut self, task: impl FnOnce() -> Result<State> + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(task());
        });
    }
    pub fn show(&mut self, ui: &mut egui::Ui, idle: bool) {
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {
                    ui.spinner();
                    if self.installing {
                        let mut state = self.progress.lock().unwrap();
                        match *state {
                            Progress::Starting => {
                                ui.label("Starting download...");
                            }
                            Progress::Download(percent) => {
                                ui.label(format!("Downloading {percent}%"));
                                if ui.button("Cancel").clicked() {
                                    *state = Progress::Cancelled;
                                }
                            }
                            Progress::Cancelled => {
                                ui.label("Cancelling...");
                            }
                            Progress::Applying => {
                                ui.label("Verifying and installing...");
                            }
                        }
                    } else {
                        ui.label("Checking for updates...");
                    }
                    return;
                }
                result => {
                    self.pending = None;
                    self.installing = false;
                    self.state = Some(
                        result
                            .unwrap_or_else(|_| Err(anyhow::anyhow!("Update interrupted")))
                            .unwrap_or_else(|e| State::Note(e.to_string())),
                    );
                }
            }
        }
        match &self.state {
            Some(State::Available(_, release)) => {
                let label = format!(
                    "Download and install v{} ({} MB)",
                    release.version,
                    release.size / 1_000_000
                );
                if ui.add_enabled(idle, egui::Button::new(label)).clicked() {
                    let Some(State::Available(package, release)) = self.state.take() else {
                        return;
                    };
                    self.installing = true;
                    self.progress = Transfer::default();
                    let transfer = self.progress.clone();
                    self.start(move || install(package, release, transfer));
                }
                if !idle {
                    ui.label("Finish recording and save or clear your transcript first.");
                }
            }
            Some(State::Restart(path)) => {
                if ui
                    .add_enabled(idle, egui::Button::new("Restart to finish update"))
                    .clicked()
                {
                    use std::os::unix::process::CommandExt;
                    let err = Command::new(path).exec();
                    self.state = Some(State::Note(format!(
                        "Reopen Wispr Broke to finish updating. {err}"
                    )));
                }
            }
            other => {
                if ui.button("Check for updates").clicked() {
                    self.start(check);
                } else if let Some(State::Note(msg)) = other {
                    ui.label(msg);
                }
            }
        }
    }
    pub fn installing(&self) -> bool {
        self.installing
    }
    pub fn pending(&self) -> bool {
        self.pending.is_some()
    }
    pub fn busy(&self) -> bool {
        self.installing || matches!(self.state, Some(State::Restart(_)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn appimage_swap_preserves_executable_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let folder = tempfile::tempdir().unwrap();
        let target = folder.path().join("app");
        let incoming = folder.path().join("download");
        fs::write(&target, b"installed").unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o755)).unwrap();
        fs::write(&incoming, b"new").unwrap();
        let image = Package::Image(target.clone());
        assert!(image.install(&folder.path().join("missing")).is_err());
        assert_eq!(fs::read(&target).unwrap(), b"installed");
        assert_eq!(image.install(&incoming).unwrap(), target);
        assert_eq!(fs::read(&target).unwrap(), b"new");
        assert_eq!(
            fs::metadata(&target).unwrap().permissions().mode() & 0o777,
            0o755
        );
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn archive_update_keeps_original_and_rejects_missing_executable() {
        let folder = tempfile::tempdir().unwrap();
        let target = folder.path().join("wispr-broke");
        fs::create_dir(&target).unwrap();
        fs::write(target.join("wispr-broke"), b"old").unwrap();
        let source = folder.path().join("source");
        fs::create_dir(&source).unwrap();
        let file = folder.path().join("download.tar.gz");
        let pack = || {
            run(Command::new("tar")
                .arg("-czf")
                .arg(&file)
                .arg("-C")
                .arg(folder.path())
                .arg("source"))
            .unwrap()
        };
        let package = Package::Archive(target.clone());
        pack();
        assert!(package.install(&file).is_err());
        assert_eq!(fs::read(target.join("wispr-broke")).unwrap(), b"old");
        fs::write(source.join("wispr-broke"), b"new").unwrap();
        pack();
        let installed = package.install(&file).unwrap();
        assert_eq!(fs::read(installed).unwrap(), b"new");
        let previous = folder.path().join(format!(
            "wispr-broke.previous-{}",
            env!("CARGO_PKG_VERSION")
        ));
        assert_eq!(fs::read(previous.join("wispr-broke")).unwrap(), b"old");
    }

    #[test]
    fn selects_only_the_correct_stable_desktop_asset() {
        let name = "wispr-broke-macos-arm64.dmg";
        let mut feed = json!([{"tag_name":"v9.0.0","draft":false,"prerelease":false},{"tag_name":"desktop-v0.2.0","draft":false,"prerelease":false,"assets":[{
            "name":name,"state":"uploaded","size":1,"digest":format!("sha256:{}","a".repeat(64)),
            "browser_download_url":format!("https://github.com/{REPO}/releases/download/desktop-v0.2.0/{name}")
        }]}]);
        assert_eq!(
            select(&feed, "0.1.5", name).unwrap().unwrap().version,
            "0.2.0"
        );
        assert!(select(&feed, "0.2.0", name).unwrap().is_none());
        assert!(select(&feed, "0.1.5", "other").unwrap().is_none());
        feed[1]["draft"] = json!(true);
        assert!(select(&feed, "0.1.5", name).unwrap().is_none());
        feed[1]["draft"] = json!(false);
        feed[1]["assets"][0]["browser_download_url"] = json!("https://example.invalid/");
        assert!(select(&feed, "0.1.5", name).is_err());
    }
}
