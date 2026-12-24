use super::*;
use crate::audio::{MeetingInput, RATE};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
    time::Instant,
};

pub const BLOCK: usize = RATE * 12;

struct Track {
    input: MeetingInput,
    file: File,
    written: usize,
    buffer: Vec<i16>,
}
impl Track {
    fn new(path: &Path, mic: bool, id: &str, channel: usize) -> Result<Self> {
        Ok(Self {
            input: MeetingInput::open(mic, id, channel).context(if mic {
                "Microphone unavailable"
            } else {
                "Meeting audio unavailable"
            })?,
            file: File::create(path)?,
            written: 0,
            buffer: Vec::new(),
        })
    }
    fn pump(&mut self, now: usize, paused: bool, muted: bool) -> Result<()> {
        self.buffer.clear();
        self.input.drain(&mut self.buffer)?;
        if paused {
            return Ok(());
        }
        // Some loopback devices emit no packets at all when the output is silent.
        // Leave a small jitter buffer, padding long gaps on the shared clock.
        let gap = now.saturating_sub(self.written + self.buffer.len());
        if gap > RATE / 10 {
            let mut remaining = gap;
            while remaining > 0 {
                let n = remaining.min(RATE);
                self.file.write_all(&[0; RATE * 2][..n * 2])?;
                remaining -= n;
            }
            self.written += gap;
        }
        let keep = self
            .buffer
            .len()
            .min((now + RATE / 10).saturating_sub(self.written));
        if muted {
            self.buffer.fill(0)
        }
        let data: Vec<u8> = self.buffer[..keep]
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect();
        self.file.write_all(&data)?;
        self.written += keep;
        Ok(())
    }
}

pub fn record(dir: &Path, settings: &Settings, source: &str, control: &Control) -> Result<()> {
    let mut remote = Track::new(&dir.join("remote.pcm"), false, source, 0)?;
    let p = &settings.preferences;
    #[cfg(unix)]
    ensure!(
        source != p.microphone,
        "Use different inputs for microphone and meeting audio."
    );
    let mut mic = Track::new(&dir.join("mic.pcm"), true, &p.microphone, p.input_channel)?;
    let mut elapsed = Duration::ZERO;
    let mut last = Instant::now();
    control.started.store(true, Ordering::Release);
    loop {
        let paused = control.paused.load(Ordering::Acquire);
        let now = Instant::now();
        if !paused {
            elapsed += now - last
        }
        last = now;
        let samples = (elapsed.as_secs_f64() * RATE as f64) as usize;
        remote.pump(samples, paused, false)?;
        mic.pump(samples, paused, control.muted.load(Ordering::Acquire))?;
        control
            .samples
            .store(mic.written.min(remote.written), Ordering::Release);
        if control.stop.load(Ordering::Acquire) {
            break;
        }
        thread::sleep(Duration::from_millis(18));
    }
    remote.file.sync_data()?;
    mic.file.sync_data()?;
    control
        .samples
        .store(mic.written.max(remote.written), Ordering::Release);
    Ok(())
}

pub fn window(path: &Path, start: usize, count: usize) -> Result<Vec<u8>> {
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(start as u64 * 2))?;
    let mut bytes = Vec::with_capacity(count * 2);
    file.take(count as u64 * 2).read_to_end(&mut bytes)?;
    bytes.truncate(bytes.len() / 2 * 2);
    Ok(bytes)
}
