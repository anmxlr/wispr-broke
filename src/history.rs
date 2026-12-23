use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
#[cfg(windows)]
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};
#[cfg(windows)]
use windows::{
    Win32::{
        Foundation::*,
        System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject},
    },
    core::PCWSTR,
};

static NEXT_ID: AtomicU64 = AtomicU64::new(0);

#[cfg(unix)]
struct HistoryLock {
    _file: fs::File,
}
#[cfg(unix)]
impl HistoryLock {
    fn acquire(root: &Path) -> Result<Self> {
        fs::create_dir_all(root)?;
        let file = fs::File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(root.join(".history.lock"))?;
        file.lock()?;
        Ok(Self { _file: file })
    }
}
#[cfg(windows)]
struct HistoryLock(HANDLE);

#[cfg(windows)]
impl HistoryLock {
    fn acquire(root: &Path) -> Result<Self> {
        fs::create_dir_all(root)?;
        let path = root.canonicalize()?.to_string_lossy().to_lowercase();
        let name: Vec<u16> = format!(
            r"Local\WisprBroke.History.{:x}",
            Sha256::digest(path.as_bytes())
        )
        .encode_utf16()
        .chain([0])
        .collect();
        let handle = unsafe { CreateMutexW(None, false, PCWSTR(name.as_ptr()))? };
        let status = unsafe { WaitForSingleObject(handle, u32::MAX) };
        if status != WAIT_OBJECT_0 && status != WAIT_ABANDONED {
            unsafe {
                let _ = CloseHandle(handle);
            }
            anyhow::bail!("Could not lock recording history.");
        }
        Ok(Self(handle))
    }
}

#[cfg(windows)]
impl Drop for HistoryLock {
    fn drop(&mut self) {
        unsafe {
            let _ = ReleaseMutex(self.0);
            let _ = CloseHandle(self.0);
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: String,
    pub created: u64,
    pub text: String,
    pub original: String,
    pub duration_ms: u64,
    pub favorite: bool,
    pub enhanced: bool,
}

pub fn recordings(root: &Path) -> PathBuf {
    root.join("recordings")
}

pub fn audio_path(root: &Path, entry: &Entry) -> PathBuf {
    recordings(root).join(format!("{}.wav", entry.id))
}

pub fn load(root: &Path) -> Result<Vec<Entry>> {
    let bytes = match fs::read(root.join("history.json")) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    let entries: Vec<Entry> =
        serde_json::from_slice(&bytes).context("Could not read recording history.")?;
    ensure!(
        entries.iter().all(|entry| !entry.id.is_empty()
            && entry.id.bytes().all(|c| c.is_ascii_digit() || c == b'-')),
        "History contains an invalid recording ID."
    );
    Ok(entries)
}

fn save(root: &Path, entries: &[Entry]) -> Result<()> {
    fs::create_dir_all(root)?;
    let staging = root.join("history.json.tmp");
    fs::write(&staging, serde_json::to_vec_pretty(entries)?)?;
    fs::rename(staging, root.join("history.json"))?;
    Ok(())
}

pub fn record(
    root: &Path,
    limit: usize,
    text: &str,
    original: &str,
    audio: &[f32],
    enhanced: bool,
) -> Result<()> {
    if limit == 0 || text.is_empty() {
        return Ok(());
    }
    let _lock = HistoryLock::acquire(root)?;
    // A queued writer must respect a retention reduction saved after dictation ended.
    let saved_limit = fs::read(root.join("settings.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .and_then(|settings| settings["historyLimit"].as_u64())
        .and_then(|limit| usize::try_from(limit).ok());
    let limit = saved_limit.map_or(limit, |saved| saved.min(limit));
    if limit == 0 {
        return Ok(());
    }
    let created = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis() as u64;
    let id = format!(
        "{created}-{}-{}",
        std::process::id(),
        NEXT_ID.fetch_add(1, Ordering::Relaxed)
    );
    let entry = Entry {
        id,
        created,
        text: text.to_owned(),
        original: original.to_owned(),
        duration_ms: audio.len() as u64 * 1000 / crate::audio::RATE as u64,
        favorite: false,
        enhanced,
    };
    let mut entries = load(root)?;
    fs::create_dir_all(recordings(root))?;
    let path = audio_path(root, &entry);
    if let Err(error) = write_wav(&path, audio) {
        let _ = fs::remove_file(&path);
        return Err(error);
    }
    entries.insert(0, entry);
    let removed = entries.split_off(limit.min(entries.len()));
    if let Err(error) = save(root, &entries) {
        let _ = fs::remove_file(path);
        return Err(error);
    }
    remove_audio(root, &removed);
    Ok(())
}

pub fn prune(root: &Path, limit: usize) -> Result<()> {
    let _lock = HistoryLock::acquire(root)?;
    let mut entries = load(root)?;
    let removed = entries.split_off(limit.min(entries.len()));
    save(root, &entries)?;
    remove_audio(root, &removed);
    Ok(())
}

fn remove_audio(root: &Path, entries: &[Entry]) {
    for entry in entries {
        if let Err(error) = fs::remove_file(audio_path(root, entry))
            && error.kind() != std::io::ErrorKind::NotFound
        {
            crate::logging::error(&format!("Remove recording: {error}"));
        }
    }
}

pub fn update(root: &Path, entry: &Entry) -> Result<()> {
    let _lock = HistoryLock::acquire(root)?;
    let mut entries = load(root)?;
    let stored = entries
        .iter_mut()
        .find(|item| item.id == entry.id)
        .context("This recording is no longer in history.")?;
    *stored = entry.clone();
    save(root, &entries)
}

pub fn delete(root: &Path, id: &str) -> Result<()> {
    let _lock = HistoryLock::acquire(root)?;
    let mut entries = load(root)?;
    let removed: Vec<_> = entries
        .iter()
        .filter(|entry| entry.id == id)
        .cloned()
        .collect();
    entries.retain(|entry| entry.id != id);
    save(root, &entries)?;
    remove_audio(root, &removed);
    Ok(())
}

fn write_wav(path: &Path, audio: &[f32]) -> Result<()> {
    let mut file = fs::File::create(path)?;
    let length = u32::try_from(
        audio
            .len()
            .checked_mul(2)
            .context("Recording is too large.")?,
    )?;
    file.write_all(b"RIFF")?;
    file.write_all(&(length + 36).to_le_bytes())?;
    file.write_all(b"WAVEfmt ")?;
    file.write_all(&16u32.to_le_bytes())?;
    file.write_all(&1u16.to_le_bytes())?;
    file.write_all(&1u16.to_le_bytes())?;
    file.write_all(&(crate::audio::RATE as u32).to_le_bytes())?;
    file.write_all(&(crate::audio::RATE as u32 * 2).to_le_bytes())?;
    file.write_all(&2u16.to_le_bytes())?;
    file.write_all(&16u16.to_le_bytes())?;
    file.write_all(b"data")?;
    file.write_all(&length.to_le_bytes())?;
    let mut buffer = Vec::with_capacity(audio.len() * 2);
    for sample in audio {
        buffer.extend_from_slice(&((sample.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    file.write_all(&buffer)?;
    file.sync_all()?;
    Ok(())
}

const MAX_WAV_BYTES: u64 = 512 * 1024 * 1024;

fn decoded_sample_count(frames: usize, rate: u32) -> Result<usize> {
    ensure!(rate > 0, "Invalid WAV sample rate.");
    let count = (frames as u64)
        .checked_mul(crate::audio::RATE as u64)
        .context("The decoded audio is too large.")?
        / u64::from(rate);
    let limit = MAX_WAV_BYTES / std::mem::size_of::<f32>() as u64;
    ensure!(
        frames as u64 <= limit && count <= limit,
        "Decoded audio exceeds 512 MB. Split the WAV into shorter files."
    );
    ensure!(count > 0, "The audio file is empty or too short.");
    Ok(usize::try_from(count)?)
}

pub fn read_wav(path: &Path) -> Result<Vec<f32>> {
    let mut file = fs::File::open(path)?;
    let file_length = file.metadata()?.len();
    ensure!(
        file_length <= MAX_WAV_BYTES,
        "Choose a WAV file smaller than 512 MB."
    );
    let mut header = [0u8; 12];
    file.read_exact(&mut header)?;
    ensure!(
        &header[..4] == b"RIFF" && &header[8..] == b"WAVE",
        "Choose a WAV audio file."
    );
    let mut format = None;
    let mut data = Vec::new();
    loop {
        let remaining = file_length.saturating_sub(file.stream_position()?);
        if remaining == 0 {
            break;
        }
        ensure!(remaining >= 8, "Truncated WAV chunk header.");
        let mut chunk = [0u8; 8];
        file.read_exact(&mut chunk)?;
        let size = u32::from_le_bytes(chunk[4..].try_into()?) as usize;
        let padded_size = size as u64 + (size % 2) as u64;
        ensure!(
            padded_size <= remaining - 8,
            "WAV chunk extends past the end of the file."
        );
        if !matches!(&chunk[..4], b"fmt " | b"data") {
            file.seek(SeekFrom::Current(padded_size as i64))?;
            continue;
        }
        let mut bytes = vec![0; size];
        file.read_exact(&mut bytes)?;
        match &chunk[..4] {
            b"fmt " => {
                ensure!(bytes.len() >= 16, "Invalid WAV format.");
                let mut encoding = u16::from_le_bytes(bytes[..2].try_into()?);
                if encoding == 0xfffe {
                    ensure!(bytes.len() >= 40, "Invalid extensible WAV format.");
                    encoding = u16::from_le_bytes(bytes[24..26].try_into()?);
                }
                let channels = u16::from_le_bytes(bytes[2..4].try_into()?) as usize;
                let rate = u32::from_le_bytes(bytes[4..8].try_into()?);
                let bits = u16::from_le_bytes(bytes[14..16].try_into()?);
                format = Some((encoding, channels, rate, bits));
            }
            b"data" => data = bytes,
            _ => {}
        }
        if !size.is_multiple_of(2) {
            let mut padding = [0];
            file.read_exact(&mut padding)?;
        }
    }
    let (encoding, channels, rate, bits) = format.context("Missing WAV format.")?;
    ensure!(
        channels > 0
            && rate > 0
            && ((encoding == 1 && matches!(bits, 8 | 16 | 24 | 32))
                || (encoding == 3 && bits == 32)),
        "Use a PCM or float32 WAV file."
    );
    let bytes_per_sample = bits as usize / 8;
    ensure!(
        data.len().is_multiple_of(bytes_per_sample * channels),
        "The audio data ends inside a sample."
    );
    let count = decoded_sample_count(data.len() / (bytes_per_sample * channels), rate)?;
    let mono: Vec<f32> = data
        .chunks_exact(bytes_per_sample * channels)
        .map(|frame| {
            frame
                .chunks_exact(bytes_per_sample)
                .map(|sample| match (encoding, bits) {
                    (3, 32) => {
                        let value = f32::from_le_bytes(sample.try_into().expect("float32 sample"));
                        if value.is_finite() {
                            value.clamp(-1.0, 1.0)
                        } else {
                            f32::NAN
                        }
                    }
                    (_, 8) => (sample[0] as f32 - 128.0) / 128.0,
                    (_, 16) => {
                        i16::from_le_bytes(sample.try_into().expect("16-bit sample")) as f32
                            / 32768.0
                    }
                    (_, 24) => {
                        ((i32::from(sample[0])
                            | i32::from(sample[1]) << 8
                            | i32::from(sample[2]) << 16)
                            << 8
                            >> 8) as f32
                            / 8388608.0
                    }
                    _ => {
                        i32::from_le_bytes(sample.try_into().expect("32-bit sample")) as f32
                            / 2147483648.0
                    }
                })
                .sum::<f32>()
                / channels as f32
        })
        .collect();
    ensure!(
        !mono.is_empty() && mono.iter().all(|sample| sample.is_finite()),
        "The audio file is empty or contains invalid samples."
    );
    Ok((0..count)
        .map(|index| {
            let position = index as f64 * f64::from(rate) / crate::audio::RATE as f64;
            let left = position as usize;
            let a = mono[left.min(mono.len() - 1)];
            let b = mono[(left + 1).min(mono.len() - 1)];
            a + (b - a) * (position - left as f64) as f32
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "Subprocess helper for the cross-process history lock test"]
    fn history_writer_process() {
        let Some(root) = std::env::var_os("WISPR_BROKE_TEST_HISTORY_ROOT") else {
            return;
        };
        let root = Path::new(&root);
        fs::write(root.join("writer.ready"), b"ready").unwrap();
        record(root, 5, "A separate process", "original", &[0.0; 16], false).unwrap();
    }

    #[test]
    fn history_writes_wait_for_other_processes() {
        use std::{
            process::{Command, Stdio},
            thread,
            time::{Duration, Instant},
        };
        let root = std::env::temp_dir().join(format!(
            "wispr-broke-history-process-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let lock = HistoryLock::acquire(&root).unwrap();
        #[cfg(windows)]
        let job = crate::child::Job::new().unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "history::tests::history_writer_process",
                "--ignored",
                "--nocapture",
            ])
            .env("WISPR_BROKE_TEST_HISTORY_ROOT", &root)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        #[cfg(windows)]
        job.attach(&mut child).unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while !root.join("writer.ready").exists() {
            assert!(Instant::now() < deadline, "History helper did not start");
            thread::sleep(Duration::from_millis(10));
        }
        thread::sleep(Duration::from_millis(300));
        let early_exit = child.try_wait().unwrap();
        drop(lock);
        let status = loop {
            if let Some(status) = child.try_wait().unwrap() {
                break status;
            }
            assert!(Instant::now() < deadline, "History helper did not finish");
            thread::sleep(Duration::from_millis(10));
        };
        let entries = load(&root).unwrap();
        fs::remove_dir_all(&root).unwrap();
        assert!(
            early_exit.is_none(),
            "A second process wrote history while its lock was held"
        );
        assert!(status.success());
        assert_eq!(entries.len(), 1);
    }

    fn wav_fixture(encoding: u16, rate: u32, bits: u16, data: &[u8]) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "wispr-broke-wav-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        let path = root.join("sample.wav");
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&encoding.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&rate.to_le_bytes());
        bytes.extend_from_slice(&(rate * u32::from(bits / 8)).to_le_bytes());
        bytes.extend_from_slice(&(bits / 8).to_le_bytes());
        bytes.extend_from_slice(&bits.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&(data.len() as u32).to_le_bytes());
        bytes.extend_from_slice(data);
        fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn decoded_audio_budget_rejects_expansion_before_allocation() {
        assert!(decoded_sample_count(10_000, 1).is_err());
        assert!(decoded_sample_count(usize::MAX, 16_000).is_err());
        assert!(decoded_sample_count(1, 48_000).is_err());
        assert!(decoded_sample_count(100, 0).is_err());
        assert_eq!(decoded_sample_count(48_000, 48_000).unwrap(), 16_000);
    }

    #[test]
    fn truncated_wav_chunks_are_rejected_before_allocation() {
        let path = wav_fixture(1, 16_000, 16, &[0; 8]);
        let mut bytes = fs::read(&path).unwrap();
        bytes[40..44].copy_from_slice(&(32u32 * 1024 * 1024).to_le_bytes());
        fs::write(&path, bytes).unwrap();
        let error = read_wav(&path).unwrap_err();
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
        assert!(error.to_string().contains("past the end"));
    }

    #[test]
    fn nonfinite_float_wav_input_is_rejected() {
        for sample in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let path = wav_fixture(3, 16_000, 32, &sample.to_le_bytes());
            assert!(read_wav(&path).is_err());
            fs::remove_dir_all(path.parent().unwrap()).unwrap();
        }
    }

    #[test]
    fn float_wav_resampling_cannot_overflow_on_finite_input() {
        let data: Vec<_> = [f32::MAX, -f32::MAX]
            .into_iter()
            .flat_map(f32::to_le_bytes)
            .collect();
        let path = wav_fixture(3, 8_000, 32, &data);
        let result = read_wav(&path).unwrap();
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
        assert_eq!(result.len(), 4);
        assert!(
            result
                .iter()
                .all(|sample| sample.is_finite() && sample.abs() <= 1.0)
        );
    }

    #[test]
    fn retention_updates_metadata_and_removes_audio_together() {
        let root = std::env::temp_dir().join(format!(
            "wispr-broke-history-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        record(&root, 1, "First", "first", &[0.25; 160], false).unwrap();
        let first = load(&root).unwrap().remove(0);
        record(&root, 1, "Second", "second", &[0.5; 320], true).unwrap();
        let entries = load(&root).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].text, "Second");
        assert!(!audio_path(&root, &first).exists());
        assert_eq!(
            read_wav(&audio_path(&root, &entries[0])).unwrap().len(),
            320
        );
        prune(&root, 0).unwrap();
        assert!(load(&root).unwrap().is_empty());
        fs::remove_dir_all(root).unwrap();
    }
}
