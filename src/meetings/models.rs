use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    env, fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::{atomic::AtomicBool, mpsc},
    time::Duration,
};

#[derive(Deserialize, Clone)]
pub struct Model {
    pub id: String,
    pub kind: String,
    name: String,
    pub file: String,
    size: u64,
    sha256: String,
    url: String,
    pub system: Option<String>,
}

const MANIFEST: &str = "meetings.json";
const LIMIT: usize = 2 * 1024 * 1024;
const SEG: &str = "segmentation.tar.bz2";
const SEG_HASH: &str = "24615ee884c897d9d2ba09bb4d30da6bb1b15e685065962db5b02e76e4996488";
const SEG_SIZE: u64 = 6958444;

fn cache(app_root: &Path) -> PathBuf {
    app_root.join("catalogs").join(MANIFEST)
}

fn allowed_url(url: &str) -> bool {
    url.starts_with("https://huggingface.co/")
        || url.starts_with("https://github.com/k2-fsa/sherpa-onnx/releases/download/")
}

fn parse(bytes: &[u8]) -> Result<Vec<Model>> {
    ensure!(bytes.len() <= LIMIT, "Meeting model list too large.");
    let list: Vec<Model> = serde_json::from_slice(bytes).context("Invalid meeting model list.")?;
    ensure!(
        (1..=64).contains(&list.len()),
        "Invalid meeting model count."
    );
    let mut ids = std::collections::HashSet::new();
    let mut files = std::collections::HashSet::new();
    for model in &list {
        ensure!(
            ids.insert(&model.id)
                && crate::models::catalog::is_safe_id(&model.id)
                && matches!(model.kind.as_str(), "speaker" | "summary")
                && !model.name.trim().is_empty()
                && model.name.len() <= 200
                && model.system.as_ref().is_none_or(|s| s.len() <= 4096),
            "Invalid or duplicate meeting model entry."
        );
        ensure!(
            files.insert(model.file.to_ascii_lowercase())
                && crate::models::catalog::is_safe_segment(&model.file)
                && (model.file.ends_with(".onnx") || model.file.ends_with(".gguf"))
                && (1..=128 * 1024 * 1024 * 1024).contains(&model.size)
                && model.sha256.len() == 64
                && model.sha256.bytes().all(|c| c.is_ascii_hexdigit())
                && allowed_url(&model.url),
            "Invalid meeting model file, checksum, or URL."
        );
    }
    Ok(list)
}

fn catalog(app_root: &Path) -> Vec<Model> {
    if let Ok(bytes) = fs::read(cache(app_root))
        && let Ok(list) = parse(&bytes)
    {
        return list;
    }
    serde_json::from_str(include_str!("../../models/meetings.json"))
        .expect("embedded meeting catalog")
}

pub fn refresh(app_root: &Path) -> Result<usize> {
    let bytes = crate::models::catalog::fetch_manifest(MANIFEST)?;
    let list = parse(&bytes)?;
    crate::models::catalog::write_cache(&cache(app_root), &bytes)?;
    Ok(list.len())
}

pub fn find(app_root: &Path, id: &str) -> Result<Model> {
    catalog(app_root)
        .into_iter()
        .find(|m| m.id == id)
        .context("Unknown meeting model.")
}
fn python(root: &Path) -> PathBuf {
    root.join(if cfg!(windows) {
        "runtime-2/Scripts/python.exe"
    } else {
        "runtime-2/bin/python"
    })
}
fn sized(path: &Path, size: u64) -> bool {
    path.metadata()
        .is_ok_and(|m| m.is_file() && m.len() == size)
}
impl Model {
    pub fn installed(&self, root: &Path) -> bool {
        sized(&root.join(&self.file), self.size)
            && (self.kind != "speaker"
                || (sized(&root.join(SEG), SEG_SIZE)
                    && python(root).is_file()
                    && root.join("runtime-2/ready").is_file()))
    }
}
pub fn list(app_root: &Path, root: &Path) -> Vec<Value> {
    catalog(app_root).iter().map(|m|json!({"id":m.id,"kind":m.kind,"name":m.name,"size":m.size,
      "installed":m.installed(root),"bytes":root.join(format!("{}.part",m.file)).metadata().map(|m|m.len()).unwrap_or_default()})).collect()
}
fn quiet(path: &Path) -> Command {
    let mut c = Command::new(path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x08000000);
    }
    c.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    c
}
fn install_runtime(root: &Path) -> Result<()> {
    if python(root).is_file() && root.join("runtime-2/ready").is_file() {
        return Ok(());
    }
    let home = env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
    let uv = home
        .into_iter()
        .map(|h| h.join(".local/bin"))
        .chain(env::split_paths(&env::var_os("PATH").unwrap_or_default()))
        .filter(|d| d.is_absolute())
        .map(|d| d.join(if cfg!(windows) { "uv.exe" } else { "uv" }))
        .find(|p| p.is_file())
        .context("Install uv from astral.sh/uv, restart Wispr Broke and try again.")?;
    let dir = root.join("runtime-2");
    if !python(root).is_file() {
        ensure!(
            quiet(&uv)
                .args(["--no-config", "venv", "--python", "3.12"])
                .arg(&dir)
                .status()?
                .success(),
            "Could not set up Python 3.12 with uv."
        );
    }
    ensure!(
        quiet(&uv)
            .args(["--no-config", "pip", "install", "--python"])
            .arg(python(root))
            .args([
                "--only-binary",
                ":all:",
                "--default-index",
                "https://pypi.org/simple",
                "sherpa-onnx==2.0.4",
                "sherpa-onnx-core==2.0.4",
                "numpy==2.2.6"
            ])
            .status()?
            .success(),
        "Speaker runtime installation failed. Check your connection and uv installation."
    );
    ensure!(
        quiet(&python(root))
            .args(["-I", "-c", "import numpy,sherpa_onnx"])
            .status()?
            .success(),
        "Speaker runtime failed to load."
    );
    fs::write(dir.join("ready"), b"2.0.4")?;
    Ok(())
}

pub fn install(root: &Path, model: &Model, cancel: &AtomicBool) -> Result<()> {
    fs::create_dir_all(root)?;
    let download = |name: &str, url: &str, size: u64, digest: &str| -> Result<()> {
        let dest = root.join(name);
        if sized(&dest, size) && crate::models::file_sha256(&dest, cancel)? == digest {
            return Ok(());
        }
        let temp = root.join(format!("{name}.part"));
        let result = crate::models::fetch(url, &temp, &dest, size, digest, cancel);
        if result.is_err() {
            let _ = fs::remove_file(temp);
        }
        result
    };
    if model.kind == "speaker" {
        install_runtime(root)?;
        download(
            SEG,
            "https://github.com/k2-fsa/sherpa-onnx/releases/download/speaker-segmentation-models/sherpa-onnx-pyannote-segmentation-3-0.tar.bz2",
            SEG_SIZE,
            SEG_HASH,
        )?;
    }
    download(&model.file, &model.url, model.size, &model.sha256)
}

pub type Span = (usize, usize, i32, Option<usize>);
pub struct Diarizer {
    child: Child,
    input: ChildStdin,
    lines: mpsc::Receiver<String>,
}
impl Drop for Diarizer {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl Diarizer {
    pub fn open(root: &Path, model: &Model) -> Result<Self> {
        ensure!(
            model.kind == "speaker" && model.installed(root),
            "Install a speaker model first."
        );
        let mut child = quiet(&python(root))
            .args(["-I", "-u", "-c", include_str!("speakers.py")])
            .arg(root)
            .arg(root.join(&model.file))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .context("Could not start the speaker engine.")?;
        let input = child.stdin.take().unwrap();
        let output = child.stdout.take().unwrap();
        let (tx, lines) = mpsc::sync_channel(1);
        let worker = Self {
            child,
            input,
            lines,
        };
        std::thread::spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        ensure!(worker.read::<bool>()?, "Could not load speaker models.");
        Ok(worker)
    }
    fn read<T: serde::de::DeserializeOwned>(&self) -> Result<T> {
        let line = self.lines.recv_timeout(Duration::from_secs(90)).context(
            "Speaker engine unavailable. Check the runtime or reinstall your speaker model.",
        )?;
        Ok(serde_json::from_str(&line)?)
    }
    pub fn turns(&mut self, bytes: &[u8], mic: bool) -> Result<Vec<Span>> {
        if bytes.is_empty() {
            return Ok(vec![]);
        }
        writeln!(self.input, "[{},{}]", bytes.len() / 2, mic)?;
        self.input.write_all(bytes)?;
        self.input.flush()?;
        let spans: Vec<Span> = self.read()?;
        if spans
            .iter()
            .any(|(a, b, _, _)| a >= b || b * 2 > bytes.len())
        {
            bail!("Invalid speaker interval.")
        }
        Ok(spans)
    }
    pub fn finish(&mut self) -> Result<Vec<i32>> {
        writeln!(self.input, "\"final\"")?;
        self.input.flush()?;
        self.read()
    }
}

pub fn import(root: &Path, source: &Path, dir: &Path) -> Result<()> {
    // Use the pinned Python 3.12 standard library. Stream one second at a time.
    let result = quiet(&python(root))
        .args([
            "-I",
            "-c",
            r#"
import audioop, wave, sys
with wave.open(sys.argv[1],"rb") as wav, open(sys.argv[2],"wb") as out:
    rate = wav.getframerate()
    n = wav.getnchannels()
    width = wav.getsampwidth()
    if n not in (1, 2) or not 8000 <= rate <= 192000:
        raise ValueError()
    state = None
    while data := wav.readframes(rate):
        if width == 1:
            data = audioop.bias(data, 1, -128)
        data = audioop.lin2lin(data, width, 2)
        if n == 2:
            data = audioop.tomono(data, 2, 0.5, 0.5)
        data, state = audioop.ratecv(data, 2, 1, rate, 16000, state)
        out.write(data)
    if not out.tell() or wav.tell() != wav.getnframes():
        raise ValueError()
"#,
        ])
        .arg(source)
        .arg(dir.join("incoming.pcm"))
        .status()?;
    ensure!(
        result.success(),
        "Choose an intact mono or stereo PCM WAV recording."
    );
    fs::rename(dir.join("incoming.pcm"), dir.join("remote.pcm"))?;
    Ok(())
}
