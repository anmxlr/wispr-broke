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

type SpeechTask = Box<dyn FnOnce(&mut Option<Loaded>) + Send>;

struct Loaded {
    model: PathBuf,
    worker: PathBuf,
    engine: Engine,
    streaming: bool,
}

#[derive(Clone)]
pub struct Service {
    tasks: mpsc::Sender<SpeechTask>,
    idle_seconds: std::sync::Arc<std::sync::atomic::AtomicU64>,
}

pub struct Recognition {
    pub text: String,
    pub audio: Vec<f32>,
}

impl Service {
    pub fn start() -> Result<Self> {
        let (tasks, receiver) = mpsc::channel::<SpeechTask>();
        let idle_seconds = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        let idle = idle_seconds.clone();
        thread::Builder::new()
            .name("speech-engine".into())
            .spawn(move || {
                let mut cached = None;
                let mut last_use = std::time::Instant::now();
                loop {
                    match receiver.recv_timeout(Duration::from_secs(1)) {
                        Ok(task) => {
                            task(&mut cached);
                            last_use = std::time::Instant::now();
                        }
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        Err(mpsc::RecvTimeoutError::Timeout) => {
                            let seconds = idle.load(std::sync::atomic::Ordering::Relaxed);
                            if seconds > 0 && last_use.elapsed().as_secs() >= seconds {
                                cached = None;
                            }
                        }
                    }
                }
            })?;
        Ok(Self {
            tasks,
            idle_seconds,
        })
    }

    pub fn set_idle_minutes(&self, minutes: u32) {
        self.idle_seconds.store(
            u64::from(minutes) * 60,
            std::sync::atomic::Ordering::Relaxed,
        );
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
        packets: Receiver<crate::audio::AudioPacket>,
        preferences: crate::preferences::Preferences,
        mut update: impl FnMut(Preview) + Send + 'static,
    ) -> Result<Recognition> {
        let (sender, receiver) = mpsc::channel();
        self.tasks
            .send(Box::new(move |cached| {
                let mut audio = Vec::new();
                let mut packets = packets.into_iter();
                let mut capture_failed = false;
                let result = prepare(cached, &worker, &model)
                    .and_then(|loaded| {
                        loaded.engine.preferences = preferences;
                        let capture = packets.by_ref().inspect(|packet| match packet {
                            Ok(samples) => audio.extend_from_slice(samples),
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
                        let replay = std::mem::take(&mut audio);
                        audio.reserve(replay.len());
                        let frames = replay
                            .chunks(crate::audio::RATE / 2)
                            .map(|part| Ok(part.to_vec()));
                        let capture = frames.chain(packets).inspect(|packet| {
                            if let Ok(samples) = packet {
                                audio.extend_from_slice(samples);
                            }
                        });
                        loaded.engine.transcribe(loaded.streaming, capture, update)
                    })
                    .map(|text| Recognition { text, audio });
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
                let samples = packets.into_iter().collect::<Result<Vec<_>>>()?.concat();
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
        let mut audible = false;
        for packet in packets {
            let samples = packet?;
            audible |= samples.iter().any(|sample| sample.abs() >= 0.005);
            if let Some(preview) = self.feed(&samples)? {
                update(preview);
            }
        }
        // Finalize even silence so the cached engine has no active stream on reuse.
        let text = self.finish()?;
        Ok(if audible || !self.preferences.voice_activity_detection {
            text
        } else {
            String::new()
        })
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
            return Self::spawn(crate::models::hindi::worker(model)?);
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
            let stream = json!({"family":{"ParakeetBuffered":{"chunk_ms":chunk,"right_ms":240}}});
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
        for sample in pcm {
            self.input.write_all(&sample.to_le_bytes())?;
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
                cpu.unified = false;
                (cpu, streaming)
            } else {
                Engine::open(&worker, &model).unwrap()
            };
            engine.preferences = settings.preferences.clone();
            let chunk = if baseline {
                crate::audio::RATE / 20
            } else {
                crate::audio::CHUNK
            };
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
                "baseline={baseline} gpu={} first={first:?} tail={tail:?} text={result}",
                engine.gpu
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
