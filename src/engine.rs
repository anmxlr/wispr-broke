use crate::preview::Preview;
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::{
    io::{self, BufReader, BufWriter, Read, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::Duration,
};
#[cfg(windows)]
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

const MAX_JSON: usize = 4 * 1024 * 1024;

struct Loaded {
    model: PathBuf,
    worker: PathBuf,
    engine: Engine,
    streaming: bool,
}

#[derive(Clone)]
pub struct Service {
    tasks: crate::model_worker::Worker<Loaded>,
}

pub struct Recognition {
    pub text: String,
    pub audio: Vec<f32>,
}

// A slow inference or cold model can leave many queued microphone frames.
// Drain already available audio without waiting to fill a larger packet.
pub fn live_packets(
    rx: std::sync::mpsc::Receiver<crate::audio::AudioPacket>,
) -> impl Iterator<Item = crate::audio::AudioPacket> {
    std::iter::from_fn(move || {
        let mut packet = rx.recv().ok()?;
        while let Ok(samples) = &mut packet {
            if samples.len() >= crate::audio::RATE / 2 {
                break;
            }
            match rx.try_recv() {
                Ok(Ok(more)) => samples.extend(more),
                Ok(Err(err)) => return Some(Err(err)),
                Err(_) => break,
            }
        }
        Some(packet)
    })
}

impl Service {
    pub fn start() -> Result<Self> {
        Ok(Self {
            tasks: crate::model_worker::Worker::start("speech-engine")?,
        })
    }

    pub fn configure(&self, seconds: u64, reset: bool) {
        self.tasks.configure(seconds, reset);
    }

    pub fn warm(&self, worker: PathBuf, model: PathBuf) {
        let _ = self.tasks.send(Box::new(move |cached| {
            if model.is_file() {
                let _ = prepare(cached, &worker, &model);
            } else {
                *cached = None;
            }
        }));
    }

    pub fn run(
        &self,
        worker: PathBuf,
        model: PathBuf,
        packets: impl IntoIterator<Item = crate::audio::AudioPacket> + Send + 'static,
        preferences: crate::preferences::Preferences,
        mut update: impl FnMut(Preview) + Send + 'static,
    ) -> Result<Recognition> {
        let (sender, receiver) = mpsc::channel();
        self.tasks
            .send(Box::new(move |cached| {
                let save_audio = preferences.history_limit > 0;
                let mut audio = Vec::new();
                let mut packets = packets.into_iter();
                let mut capture_failed = false;
                let result = prepare(cached, &worker, &model)
                    .and_then(|loaded| {
                        loaded.engine.preferences = preferences;
                        let retain = save_audio || loaded.engine.gpu;
                        let capture = packets.by_ref().inspect(|packet| match packet {
                            Ok(samples) if retain => audio.extend_from_slice(samples),
                            Ok(_) => {}
                            Err(_) => capture_failed = true,
                        });
                        let result =
                            loaded
                                .engine
                                .transcribe(loaded.streaming, capture, &mut update);
                        if result.is_ok() || !loaded.engine.gpu || capture_failed {
                            return result;
                        }
                        // A driver failure must not lose speech already consumed by the worker.
                        let mut cpu = Engine::start(&worker)?;
                        loaded.streaming = cpu.load(&model)?;
                        cpu.preferences = std::mem::take(&mut loaded.engine.preferences);
                        loaded.engine = cpu;
                        // Keep the consumed prefix in place and append only fresh packets.
                        let (prefix, mut tail) = (std::mem::take(&mut audio), Vec::new());
                        let frames = prefix
                            .chunks(crate::audio::RATE / 2)
                            .map(|part| Ok(part.to_vec()));
                        let capture = frames.chain(packets.inspect(|packet| {
                            if save_audio && let Ok(samples) = packet {
                                tail.extend_from_slice(samples);
                            }
                        }));
                        let result = loaded.engine.transcribe(loaded.streaming, capture, update);
                        if save_audio {
                            audio = prefix;
                            audio.append(&mut tail);
                        }
                        result
                    })
                    .map(|text| Recognition {
                        text,
                        audio: if save_audio { audio } else { Vec::new() },
                    });
                if result.is_err() {
                    *cached = None;
                }
                let _ = sender.send(result);
            }))
            .map_err(|_| anyhow::anyhow!("Speech service stopped."))?;
        receiver.recv().context("Speech service stopped.")?
    }
}

fn prepare<'a>(
    cached: &'a mut Option<Loaded>,
    worker: &Path,
    model: &Path,
) -> Result<&'a mut Loaded> {
    let reuse = match cached.as_mut() {
        Some(loaded) if loaded.model == model && loaded.worker == worker => {
            loaded.engine.child.try_wait()?.is_none()
        }
        _ => false,
    };
    if !reuse {
        *cached = None;
        let (engine, streaming) = Engine::open(worker, model)?;
        *cached = Some(Loaded {
            model: model.to_owned(),
            worker: worker.to_owned(),
            engine,
            streaming,
        });
    }
    Ok(cached.as_mut().expect("prepared speech engine"))
}

/// Match language families in preferences, retaining the model's own tag for inference.
pub fn language_id(tag: &str) -> String {
    let base = tag
        .split(['-', '_'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    match base.as_str() {
        "no" => "nb".into(),
        "tl" => "fil".into(),
        "iw" => "he".into(),
        "jw" => "jv".into(),
        _ => base,
    }
}

fn language_hint<'a>(preferred: &[String], supported: &'a [String]) -> Option<&'a str> {
    let [language] = preferred else { return None };
    let id = language_id(language);
    supported
        .iter()
        .find(|tag| tag.eq_ignore_ascii_case(language))
        .or_else(|| supported.iter().find(|tag| language_id(tag) == id))
        .map(String::as_str)
}

pub struct Engine {
    languages: Vec<String>,
    unified: bool,
    gpu: bool,
    child: Child,
    #[cfg(windows)]
    _job: crate::child::Job,
    input: BufWriter<ChildStdin>,
    output: Receiver<Result<Value>>,
    batch_only: bool,
    inference_timeout: u64,
    preferences: crate::preferences::Preferences,
}

#[derive(Default)]
struct Utterance {
    audible: bool,
    total: usize,
    quiet: usize,
}
impl Utterance {
    fn observe(&mut self, pcm: &[f32]) {
        self.total += pcm.len();
        self.audible |= pcm.iter().any(|s| s.abs() >= 0.005);
        self.quiet = match pcm.iter().rposition(|s| s.abs() >= 0.001) {
            Some(i) => pcm.len() - i - 1,
            None => self.quiet + pcm.len(),
        }
    }
    fn paused(&self) -> bool {
        self.audible
            && self.total >= crate::audio::RATE * 3 / 4
            && self.quiet >= crate::audio::RATE * 220 / 1000
    }
}
fn append_utterance(out: &mut String, part: &str) {
    let part = part.trim();
    if part.is_empty() {
        return;
    }
    if !out.is_empty() {
        out.push(' ');
    }
    out.push_str(part);
}

impl Engine {
    pub fn transcribe(
        &mut self,
        streaming: bool,
        packets: impl IntoIterator<Item = crate::audio::AudioPacket>,
        mut update: impl FnMut(Preview),
    ) -> Result<String> {
        if !streaming {
            // CPU transformer workers split long recordings internally. Re-running
            // every partial preview would queue minutes of redundant work.
            if self.batch_only || !self.preferences.long_audio_chunking {
                let mut samples = Vec::new();
                for packet in packets {
                    samples.extend(packet?);
                }
                if self.preferences.voice_activity_detection
                    && !samples.iter().any(|sample| sample.abs() >= 0.005)
                {
                    return Ok(String::new());
                }
                return self.run(&samples);
            }
            let detect_voice = self.preferences.voice_activity_detection;
            return crate::live_speech::recognize(
                packets,
                |samples| self.run(samples),
                update,
                detect_voice,
            );
        }
        self.begin_stream()?;
        let vad = self.preferences.voice_activity_detection;
        let can_pause = self.unified && vad && self.preferences.long_audio_chunking;
        let mut committed = String::new();
        let mut active = true;
        let mut segment = Utterance::default();
        let mut previous = None;
        for packet in packets {
            let samples = packet?;
            if !active {
                if samples.iter().all(|v| v.abs() < 0.001) {
                    continue;
                }
                self.begin_stream()?;
                active = true;
                segment = Utterance::default();
            }
            segment.observe(&samples);
            if let Some(mut preview) = self.feed(&samples)? {
                if !committed.is_empty() {
                    preview.settled.insert(0, ' ');
                    preview.settled.insert_str(0, &committed);
                }
                if previous.as_ref() != Some(&preview) {
                    previous = Some(preview.clone());
                    update(preview);
                }
            }
            // Close a complete utterance while the shortcut is still held. A
            // subsequent utterance starts a new stream, never a second paste.
            if can_pause && segment.paused() {
                let text = self.finish()?;
                active = false;
                append_utterance(&mut committed, &text);
                let preview = Preview {
                    settled: committed.clone(),
                    pending: String::new(),
                };
                previous = Some(preview.clone());
                update(preview);
            }
        }
        if active {
            let text = self.finish()?;
            if segment.audible || !vad {
                append_utterance(&mut committed, &text);
            }
        }
        Ok(committed)
    }

    pub fn open(worker: &Path, model: &Path) -> Result<(Self, bool)> {
        #[cfg(windows)]
        if model
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("gguf"))
        {
            let accelerated = worker.with_file_name("wispr-broke-stt-worker-vulkan.exe");
            if accelerated.is_file() {
                let attempt = Self::spawn(Command::new(accelerated)).and_then(|mut engine| {
                    engine.gpu = true;
                    let streaming = engine.load(model)?;
                    if streaming && engine.unified {
                        // Trigger lazy shader compilation while the service warms up.
                        // Finalize the synthetic stream before accepting real microphone data.
                        engine.begin_stream()?;
                        engine.feed(&vec![0.0; crate::audio::RATE * 2 / 5])?;
                        engine.finish()?;
                    }
                    Ok((engine, streaming))
                });
                if let Ok(loaded) = attempt {
                    return Ok(loaded);
                }
            }
        }
        let mut engine = Self::for_model(worker, model)?;
        let streaming = engine.load(model)?;
        Ok((engine, streaming))
    }

    pub fn for_model(worker: &Path, model: &Path) -> Result<Self> {
        #[cfg(windows)]
        if model.extension().is_some_and(|ext| ext == "hindi") {
            return Self::spawn(crate::models::hindi::worker(worker, model)?);
        }
        #[cfg(not(windows))]
        let _ = model;
        Self::start(worker)
    }

    pub fn start(worker: &Path) -> Result<Self> {
        #[cfg(windows)]
        ensure!(
            is_x86_feature_detected!("avx2")
                && is_x86_feature_detected!("fma")
                && is_x86_feature_detected!("bmi2")
                && is_x86_feature_detected!("f16c"),
            "The bundled speech engine requires an x64 CPU with AVX2, FMA, BMI2 and F16C."
        );
        let mut command = Command::new(worker);
        command.arg("--cpu-only");
        Self::spawn(command)
    }

    fn spawn(mut command: Command) -> Result<Self> {
        #[cfg(windows)]
        let job = crate::child::Job::new()?;
        #[cfg(windows)]
        command.creation_flags(CREATE_NO_WINDOW.0);
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .context("Could not start the speech worker.")?;
        #[cfg(windows)]
        job.attach(&mut child)?;
        let input = BufWriter::new(child.stdin.take().expect("piped worker input"));
        let mut stdout = BufReader::new(child.stdout.take().expect("piped worker output"));
        let (sender, output) = mpsc::sync_channel(1);
        let mut engine = Self {
            child,
            #[cfg(windows)]
            _job: job,
            input,
            output,
            languages: Vec::new(),
            unified: false,
            gpu: false,
            batch_only: false,
            inference_timeout: 90,
            preferences: Default::default(),
        };
        thread::Builder::new()
            .name("speech-worker-output".into())
            .spawn(move || {
                loop {
                    let response = read_response(&mut stdout);
                    let terminal = response.is_err();
                    if sender.send(response).is_err() || terminal {
                        break;
                    }
                }
            })?;
        let hello = engine.request(json!({"Hello": {"list_devices": false}}), &[], 15)?;
        ensure!(hello.get("Hello").is_some(), "Incompatible speech worker.");
        Ok(engine)
    }

    pub fn load(&mut self, model: &Path) -> Result<bool> {
        let optional = model.extension().is_some_and(|ext| ext == "hindi");
        let backend = if self.gpu { "Vulkan" } else { "Cpu" };
        let loaded = self.request(
            json!({"Load": {"path": model, "backend": backend, "device": "Auto"}}),
            &[],
            if optional { 180 } else { 90 },
        )?;
        let info = &loaded["Loaded"];
        // A driver can silently bind the Vulkan worker to CPU. In that case
        // use the CPU cadence so the encoder cannot build a long backlog.
        self.gpu &= info["on_gpu"].as_bool().unwrap_or(false);
        self.unified = info["arch"] == "parakeet" && info["variant"] == "unified-en-0.6b";
        let capabilities = &info["capabilities"];
        self.languages = capabilities["languages"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|code| code.as_str().map(str::to_owned))
            .collect();
        self.batch_only = optional && capabilities["batch_only"].as_bool().unwrap_or(false);
        self.inference_timeout = if self.batch_only { 360 } else { 90 };
        loaded["Loaded"]["capabilities"]["supports_streaming"]
            .as_bool()
            .context("Unexpected response when loading the speech model.")
    }

    pub fn run(&mut self, pcm: &[f32]) -> Result<String> {
        let chunks = if self.batch_only {
            pcm.len().div_ceil(30 * crate::audio::RATE).max(1) as u64
        } else {
            1
        };
        let response = self.request(
            json!({"Run": {"options": self.run_options()}}),
            pcm,
            self.inference_timeout * chunks,
        )?;
        let text = response["Transcript"]["text"]
            .as_str()
            .context("Unexpected speech transcript response.")?;
        Ok(text.trim().to_owned())
    }

    pub fn begin_stream(&mut self) -> Result<()> {
        // Only Unified supports this training menu. Keep its full 5.6 s history.
        if self.unified {
            let chunk = if self.gpu {
                160
            } else if thread::available_parallelism().is_ok_and(|n| n.get() >= 12) {
                560
            } else {
                1040
            };
            // One trained 80 ms frame of lookahead. Zero can clip word endings.
            let stream = json!({"family":{"ParakeetBuffered":{"chunk_ms":chunk,"right_ms":80}}});
            if self
                .request(
                    json!({"StreamBegin":{"run": self.run_options(),"stream":stream}}),
                    &[],
                    15,
                )
                .is_ok_and(|reply| reply == "Ok")
            {
                return Ok(());
            }
            // Older workers may not accept this profile. Retry with model defaults.
            self.unified = false;
        }
        let response = self.request(
            json!({"StreamBegin": {"run": self.run_options(), "stream": {}}}),
            &[],
            15,
        )?;
        ensure!(
            response == "Ok",
            "Unexpected response when starting dictation."
        );
        Ok(())
    }

    fn run_options(&self) -> Value {
        json!({
            "language": language_hint(&self.preferences.preferred_languages, &self.languages),
            "vocabulary": self.preferences.custom_words,
        })
    }

    pub fn feed(&mut self, samples: &[f32]) -> Result<Option<Preview>> {
        let response = self.request(json!("Feed"), samples, 30)?;
        let text = response
            .get("Fed")
            .context("Unexpected speech stream response.")?;
        Ok(text["text"].as_object().map(|text| Preview {
            settled: text
                .get("committed")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            pending: text
                .get("tentative")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
        }))
    }

    pub fn finish(&mut self) -> Result<String> {
        let response = self.request(json!({"Finalize": {"want_language": false}}), &[], 30)?;
        let text = response["Finalized"]["text"]["full"]
            .as_str()
            .context("Unexpected final transcript response.")?;
        Ok(text.trim().to_owned())
    }

    fn request(&mut self, message: Value, pcm: &[f32], timeout: u64) -> Result<Value> {
        let bytes = serde_json::to_vec(&message)?;
        self.input.write_all(&(bytes.len() as u32).to_le_bytes())?;
        self.input.write_all(&bytes)?;
        self.input
            .write_all(&((pcm.len() * 4) as u32).to_le_bytes())?;
        // One buffered write per frame instead of one write per sample.
        for block in pcm.chunks(512) {
            let mut encoded = [0u8; 512 * 4];
            for (dst, sample) in encoded.as_chunks_mut::<4>().0.iter_mut().zip(block) {
                dst.copy_from_slice(&sample.to_le_bytes());
            }
            self.input.write_all(&encoded[..block.len() * 4])?;
        }
        self.input.flush()?;
        let response = self
            .output
            .recv_timeout(Duration::from_secs(timeout))
            .context("The speech worker stopped responding.")??;
        if let Some(message) = response["Error"].as_str() {
            bail!("{message}");
        }
        Ok(response)
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn read_response(reader: &mut impl Read) -> Result<Value> {
    let mut length = [0; 4];
    reader
        .read_exact(&mut length)
        .context("The speech worker closed its output.")?;
    let size = u32::from_le_bytes(length) as usize;
    ensure!(size <= MAX_JSON, "Invalid speech worker frame length.");
    let mut bytes = vec![0; size];
    reader.read_exact(&mut bytes)?;
    reader.read_exact(&mut length)?;
    if u32::from_le_bytes(length) != 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "unexpected audio in worker response",
        )
        .into());
    }
    Ok(serde_json::from_slice(&bytes)?)
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn early_finalize_needs_a_continuous_quiet_tail_and_real_speech() {
        use crate::audio::RATE;
        let mut u = Utterance::default();
        u.observe(&vec![0.; RATE]);
        assert!(!u.paused());
        u.observe(&vec![0.1; RATE]);
        u.observe(&vec![0.; RATE / 5]);
        assert!(!u.paused());
        u.observe(&[0.002]);
        u.observe(&vec![0.; RATE / 5]);
        assert!(!u.paused());
        u.observe(&vec![0.; RATE / 50]);
        assert!(u.paused());
        let mut text = String::new();
        for part in ["first", "", " second "] {
            append_utterance(&mut text, part);
        }
        assert_eq!(text, "first second");
    }
    #[test]
    fn queued_frames_are_drained_in_order_and_capture_errors_survive() {
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(Ok(vec![1.0])).unwrap();
        tx.send(Ok(vec![2.0, 3.0])).unwrap();
        let mut packets = live_packets(rx);
        assert_eq!(packets.next().unwrap().unwrap(), [1.0, 2.0, 3.0]);
        tx.send(Err(anyhow::anyhow!("microphone"))).unwrap();
        drop(tx);
        assert!(packets.next().unwrap().is_err());
        assert!(packets.next().is_none());
    }

    #[test]
    fn language_hints_use_supported_codes_only() {
        let supported = ["hi-IN", "en-US", "no", "tl", "jw", "iw"].map(String::from);
        for (pref, expected) in [
            ("hi", "hi-IN"),
            ("nb", "no"),
            ("fil", "tl"),
            ("jv", "jw"),
            ("he", "iw"),
        ] {
            assert_eq!(language_hint(&[pref.into()], &supported), Some(expected));
        }
        assert_eq!(language_hint(&["fr".into()], &supported), None);
        assert_eq!(language_hint(&["hi".into(), "en".into()], &supported), None);
        assert_eq!(language_hint(&[], &supported), None);
    }

    #[cfg(windows)]
    #[cfg(windows)]
    #[test]
    #[ignore = "Requires installed speech and cleanup models and 16kHz mono WISPR_TEST_PCM"]
    fn local_release_to_ready() {
        use crate::{
            enhancer::{Enhancer, Lookahead, Service as Cleanup},
            voice_commands::Formatter,
        };
        use std::time::Instant;
        let settings = crate::settings::Settings::load().unwrap();
        let pcm = std::fs::read(std::env::var_os("WISPR_TEST_PCM").unwrap()).unwrap();
        let samples = pcm
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect::<Vec<_>>();
        let worker =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("engine/bin/wispr-broke-stt-worker.exe");
        let (mut engine, streaming) = Engine::open(&worker, &settings.speech_path()).unwrap();
        engine.preferences = settings.preferences.clone();
        let formatter = Formatter::for_dictation(&settings.preferences, &settings.root);
        let service = Cleanup::start().unwrap();
        let model = Enhancer::configured(&settings);
        service
            .run(model.clone(), "please warm the model".into(), |_| {})
            .unwrap();
        let ahead = Lookahead::default();
        let (tx, rx) = std::sync::mpsc::channel();
        let producer = thread::spawn(move || {
            let start = Instant::now();
            for (i, part) in samples.chunks(crate::audio::CHUNK).enumerate() {
                thread::sleep(
                    Duration::from_millis(20 * (i as u64 + 1)).saturating_sub(start.elapsed()),
                );
                tx.send(Ok(part.to_vec())).unwrap();
            }
            Instant::now()
        });
        let final_text = engine
            .transcribe(streaming, live_packets(rx), |preview| {
                let p = formatter.preview(preview);
                ahead.update(
                    &service,
                    &model,
                    format!("{}{}", p.settled, p.pending),
                    p.pending.is_empty(),
                );
            })
            .unwrap();
        let released = producer.join().unwrap();
        let formatted = formatter.finish(&final_text);
        assert!(!formatted.text.is_empty());
        let speech = released.elapsed();
        let cached = ahead.finish(&formatted.text, |_| {});
        let reused = cached.is_some();
        let answer = cached.unwrap_or_else(|| {
            service
                .complete(&ahead, model, formatted.text.clone(), |_| {})
                .unwrap()
        });
        assert!(!answer.trim().is_empty());
        eprintln!(
            "speech={speech:?} draft={reused} total={:?} accepted={}",
            released.elapsed(),
            formatted.accepts(&answer)
        );
    }
    #[test]
    #[ignore = "Requires a local speech model and WISPR_TEST_PCM (16 kHz mono f32)"]
    fn local_transcription_latency() {
        use std::time::Instant;
        let path = std::env::var_os("WISPR_TEST_PCM").expect("WISPR_TEST_PCM");
        let bytes = std::fs::read(path).unwrap();
        let samples = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|x| f32::from_le_bytes(*x))
            .collect::<Vec<_>>();
        let settings = crate::settings::Settings::load().unwrap();
        let worker =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("engine/bin/wispr-broke-stt-worker.exe");
        for baseline in [true, false] {
            let model = settings.speech_path();
            let (mut engine, streaming) = if baseline {
                let mut cpu = Engine::for_model(&worker, &model).unwrap();
                let streaming = cpu.load(&model).unwrap();
                (cpu, streaming)
            } else {
                Engine::open(&worker, &model).unwrap()
            };
            engine.preferences = settings.preferences.clone();
            let chunk = crate::audio::CHUNK;
            let start = Instant::now();
            let elapsed = |n| Duration::from_secs_f64(n as f64 / crate::audio::RATE as f64);
            let packets = samples.chunks(chunk).enumerate().map(|(i, part)| {
                thread::sleep(elapsed(i * chunk + part.len()).saturating_sub(start.elapsed()));
                Ok(part.to_vec())
            });
            let mut first = None;
            let result = engine
                .transcribe(streaming, packets, |preview| {
                    if !preview.is_empty() {
                        first.get_or_insert(start.elapsed());
                    }
                })
                .unwrap();
            let tail = start.elapsed().saturating_sub(elapsed(samples.len()));
            eprintln!(
                "streaming={streaming} unified={} baseline={baseline} gpu={} first={first:?} tail={tail:?} text={result}",
                engine.unified, engine.gpu
            );
            assert!(!result.is_empty());
        }
    }

    #[test]
    #[ignore = "Requires the locally configured speech model and bundled worker"]
    fn local_speech_reuses_engine_after_silence_and_recovers_from_exit() {
        let settings = crate::settings::Settings::load().unwrap();
        let worker =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("engine/bin/wispr-broke-stt-worker.exe");
        let model = settings.speech_path();
        let mut cached = None;
        let started = std::time::Instant::now();
        let loaded = prepare(&mut cached, &worker, &model).unwrap();
        let pid = loaded.engine.child.id();
        let silent = || [Ok(vec![0.0; crate::audio::RATE / 10])];
        assert_eq!(
            loaded
                .engine
                .transcribe(loaded.streaming, silent(), |_| {})
                .unwrap(),
            ""
        );
        eprintln!(
            "Speech cold load and silent session: {:?}",
            started.elapsed()
        );
        let started = std::time::Instant::now();
        let loaded = prepare(&mut cached, &worker, &model).unwrap();
        assert_eq!(loaded.engine.child.id(), pid);
        assert_eq!(
            loaded
                .engine
                .transcribe(loaded.streaming, silent(), |_| {})
                .unwrap(),
            ""
        );
        eprintln!("Speech warm silent session: {:?}", started.elapsed());
        loaded.engine.child.kill().unwrap();
        loaded.engine.child.wait().unwrap();
        let loaded = prepare(&mut cached, &worker, &model).unwrap();
        assert_ne!(loaded.engine.child.id(), pid);
    }
}
