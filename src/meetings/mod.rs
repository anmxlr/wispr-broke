//! Local meeting sessions are independent of clipboard dictation and its history limit.
mod capture;
pub mod models;
mod summary;

use crate::{audio::RATE, engine, settings::Settings};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[derive(Serialize, Deserialize, Clone)]
struct Turn {
    start: usize,
    end: usize,
    speaker: i32,
    text: String,
    #[serde(skip)]
    sample: Option<usize>,
}

#[derive(Default, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Meeting {
    id: String,
    title: String,
    duration: usize,
    speaker_model: String,
    summary_model: String,
    names: BTreeMap<i32, String>,
    turns: Vec<Turn>,
    // Text imports keep the original formatting without inventing voices or timing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    transcript: Option<String>,
    summary: String,
    complete: bool,
}

impl Meeting {
    fn name(&self, id: i32) -> String {
        self.names.get(&id).cloned().unwrap_or_else(|| match id {
            0 => "You".into(),
            -1 => "Overlapping voices".into(),
            -2 => "Uncertain".into(),
            _ => format!("Speaker {id}"),
        })
    }
    fn save(&self, dir: &Path) -> Result<()> {
        let part = dir.join("pending.json");
        fs::write(&part, serde_json::to_vec(self)?)?;
        fs::rename(part, dir.join("meeting.json"))?;
        Ok(())
    }
    fn load(dir: &Path) -> Result<Self> {
        Ok(serde_json::from_slice(&fs::read(
            dir.join("meeting.json"),
        )?)?)
    }
}

fn model_dir(settings: &Settings) -> PathBuf {
    settings.root.join("meeting-models")
}
fn new_id() -> Result<String> {
    Ok(SystemTime::now()
        .duration_since(UNIX_EPOCH)?
        .as_millis()
        .to_string())
}
fn session(root: &Path, id: &str) -> Result<PathBuf> {
    ensure!(
        id.len() == 13 && id.bytes().all(|b| b.is_ascii_digit()),
        "Invalid meeting."
    );
    Ok(root.join(id))
}
#[derive(Default)]
struct Control {
    stop: AtomicBool,
    paused: AtomicBool,
    muted: AtomicBool,
    started: AtomicBool,
    done: AtomicBool,
    samples: AtomicUsize,
}

#[derive(Default)]
struct Activity {
    control: Arc<Control>,
    phase: &'static str,
    id: String,
    error: String,
    revision: u64,
}
#[derive(Default, Clone)]
pub struct Manager(Arc<Mutex<Activity>>);
impl Manager {
    pub fn busy(&self) -> bool {
        !self.0.lock().unwrap().phase.is_empty()
    }
    fn phase(&self, phase: &'static str) {
        let mut state = self.0.lock().unwrap();
        state.phase = phase;
        state.revision += 1;
    }
    fn start(
        &self,
        phase: &'static str,
        id: String,
        task: impl FnOnce(Manager, Arc<Control>) -> Result<()> + Send + 'static,
    ) -> Result<Value> {
        let mut state = self.0.lock().unwrap();
        ensure!(
            state.phase.is_empty(),
            "Finish the active meeting task first."
        );
        let control = Arc::new(Control::default());
        let result = json!(id);
        *state = Activity {
            control: control.clone(),
            phase,
            id,
            revision: state.revision + 1,
            error: String::new(),
        };
        let manager = self.clone();
        thread::spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                task(manager.clone(), control)
            }));
            let mut state = manager.0.lock().unwrap();
            state.error = match result {
                Ok(Ok(())) => String::new(),
                Ok(Err(e)) => format!("{e:#}"),
                Err(_) => "Meeting worker stopped unexpectedly.".into(),
            };
            state.phase = "";
            state.revision += 1;
        });
        Ok(result)
    }

    pub fn request(
        &self,
        settings: Settings,
        speech: engine::Service,
        action: &str,
        payload: Value,
    ) -> Result<Value> {
        let root = settings.root.join("meetings");
        let models = model_dir(&settings);
        let field = |k: &str| payload[k].as_str().unwrap_or_default();
        let id = field("id");
        match action {
            "meeting_status" => {
                let state = self.0.lock().unwrap();
                let c = &state.control;
                Ok(
                    json!({"id":state.id,"phase":state.phase,"error":state.error,"revision":state.revision,
                    "seconds":c.samples.load(Ordering::Acquire)/RATE,"paused":c.paused.load(Ordering::Acquire),
                    "muted":c.muted.load(Ordering::Acquire),"models":models::list(&settings.root, &models)}),
                )
            }
            "meeting_list" => {
                let mut meetings = Vec::new();
                if root.exists() {
                    for entry in fs::read_dir(&root)?.flatten() {
                        let id = entry.file_name().to_string_lossy().into_owned();
                        if session(&root, &id).is_err() {
                            continue;
                        }
                        if let Ok(m) = Meeting::load(&entry.path()) {
                            meetings.push(json!({"id":id,"title":m.title,"duration":m.duration,"complete":m.complete,"imported":m.transcript.is_some()}));
                        }
                    }
                }
                meetings.sort_by(|a, b| b["id"].as_str().cmp(&a["id"].as_str()));
                Ok(json!(meetings))
            }
            "meeting_read" => {
                let dir = session(&root, id)?;
                let mut value = serde_json::to_value(Meeting::load(&dir)?)?;
                value["audio"] = json!(dir.join("remote.pcm").is_file());
                Ok(value)
            }
            "meeting_clip" => {
                let dir = session(&root, id)?;
                let note = Meeting::load(&dir)?;
                let index = payload["index"]
                    .as_u64()
                    .context("Choose a transcript turn.")?;
                let turn = note
                    .turns
                    .get(index as usize)
                    .context("Missing speaker sample.")?;
                let path = dir.join(if turn.speaker == 0 {
                    "mic.pcm"
                } else {
                    "remote.pcm"
                });
                let pcm = capture::window(
                    &path,
                    turn.start * RATE / 1000,
                    (turn.end - turn.start).min(4000) * RATE / 1000,
                )?;
                Ok(json!(
                    pcm.as_chunks::<2>()
                        .0
                        .iter()
                        .map(|s| i16::from_le_bytes(*s))
                        .collect::<Vec<_>>()
                ))
            }
            "meeting_refresh_catalog" => {
                let count = models::refresh(&settings.root)?;
                Ok(json!({"count": count}))
            }
            "meeting_install" => {
                let model = models::find(&settings.root, id)?;
                self.start("installing", id.to_owned(), move |_, c| {
                    models::install(&models, &model, &c.stop)
                })
            }
            "meeting_import_transcript" => {
                let summary = models::find(&settings.root, field("summary"))?;
                ensure!(summary.kind == "summary", "Choose a meeting summarizer.");
                let text = field("transcript");
                ensure!(!text.trim().is_empty(), "Enter a transcript first.");
                ensure!(text.len() <= 512 * 1024, "Use a transcript up to 512 KB.");
                ensure!(!text.contains('\0'), "Use a plain text transcript.");
                let title = field("title").trim().chars().take(120).collect::<String>();
                let mut state = self.0.lock().unwrap();
                ensure!(
                    state.phase.is_empty(),
                    "Finish the active meeting task first."
                );
                let note = Meeting {
                    id: new_id()?,
                    title: if title.is_empty() {
                        "Imported transcript".into()
                    } else {
                        title
                    },
                    summary_model: summary.id,
                    transcript: Some(text.to_owned()),
                    complete: true,
                    ..Default::default()
                };
                let dir = session(&root, &note.id)?;
                fs::create_dir_all(&root)?;
                fs::create_dir(&dir)?;
                note.save(&dir)?;
                state.error.clear();
                state.revision += 1;
                Ok(json!(note.id))
            }
            "meeting_begin" => {
                let speaker = models::find(&settings.root, field("speaker"))?;
                let summary = models::find(&settings.root, field("summary"))?;
                ensure!(
                    speaker.kind == "speaker" && speaker.installed(&models),
                    "Install a speaker model first."
                );
                ensure!(summary.kind == "summary", "Choose a meeting summarizer.");
                ensure!(
                    settings.speech_path().is_file(),
                    "Install and select a transcriber in Models first."
                );
                let auto = payload["automatic"] == true;
                ensure!(
                    !auto || summary.installed(&models),
                    "Download the summary model first."
                );
                #[cfg(windows)]
                ensure!(
                    !auto || settings.llama_server.is_file(),
                    "Install llama.cpp in Models > Cleanup first."
                );
                let now = new_id()?;
                let dir = session(&root, &now)?;
                let source = field("source").to_owned();
                let wav = field("wav").to_owned();
                let title = field("title").trim().chars().take(120).collect::<String>();
                let mut note = Meeting {
                    id: now.clone(),
                    title: if title.is_empty() {
                        "New meeting".into()
                    } else {
                        title
                    },
                    speaker_model: speaker.id,
                    summary_model: summary.id,
                    ..Default::default()
                };
                let own = field("name").trim().chars().take(64).collect::<String>();
                if !own.is_empty() {
                    note.names.insert(0, own);
                }
                self.start(
                    if wav.is_empty() {
                        "starting"
                    } else {
                        "importing"
                    },
                    now,
                    move |manager, c| {
                        fs::create_dir_all(&root)?;
                        fs::create_dir(&dir)?;
                        note.save(&dir)?;
                        if !wav.is_empty() {
                            let path = Path::new(&wav);
                            crate::settings::validate_file(path, "wav", "Meeting audio")?;
                            models::import(&models, path, &dir)?;
                        }
                        manager.process(
                            &dir,
                            &mut note,
                            Processing {
                                settings: &settings,
                                speech,
                                control: c,
                                source: wav.is_empty().then_some(source),
                                automatic: auto,
                            },
                        )
                    },
                )
            }
            "meeting_control" => {
                let state = self.0.lock().unwrap();
                ensure!(id == state.id, "Meeting changed.");
                let c = &state.control;
                match field("op") {
                    "stop" if matches!(state.phase, "starting" | "recording" | "installing") => {
                        c.stop.store(true, Ordering::Release)
                    }
                    "pause" if state.phase == "recording" => {
                        c.paused.fetch_xor(true, Ordering::AcqRel);
                    }
                    "mute" if state.phase == "recording" => {
                        c.muted.fetch_xor(true, Ordering::AcqRel);
                    }
                    _ => bail!("Meeting task changed."),
                }
                Ok(Value::Null)
            }
            "meeting_retry" | "meeting_summarize" => {
                let dir = session(&root, id)?;
                let retry = action == "meeting_retry";
                self.start(
                    if retry { "transcribing" } else { "summarizing" },
                    id.to_owned(),
                    move |manager, c| {
                        let mut note = Meeting::load(&dir)?;
                        if retry {
                            ensure!(note.transcript.is_none(), "This meeting has no recording.");
                            manager.process(
                                &dir,
                                &mut note,
                                Processing {
                                    settings: &settings,
                                    speech,
                                    control: c,
                                    source: None,
                                    automatic: false,
                                },
                            )
                        } else {
                            ensure!(note.complete, "Finish transcription first.");
                            summary::run(&settings, &dir, &mut note)
                        }
                    },
                )
            }
            "meeting_reassign" | "meeting_rename" | "meeting_delete" | "meeting_remove_audio" => {
                let mut state = self.0.lock().unwrap();
                ensure!(state.phase.is_empty(), "Finish the active task first.");
                let dir = session(&root, id)?;
                let mut note = Meeting::load(&dir)?;
                if action == "meeting_reassign" {
                    ensure!(note.complete, "Finish transcription first.");
                    let index = payload["index"]
                        .as_u64()
                        .context("Choose a transcript turn.")?
                        as usize;
                    let speaker = payload["speaker"]
                        .as_i64()
                        .and_then(|i| i32::try_from(i).ok())
                        .context("Choose a speaker.")?;
                    let next = note
                        .turns
                        .iter()
                        .map(|t| t.speaker)
                        .max()
                        .unwrap_or_default()
                        .max(0)
                        .saturating_add(1);
                    ensure!(
                        speaker > 0
                            && (speaker == next || note.turns.iter().any(|t| t.speaker == speaker)),
                        "Unknown speaker."
                    );
                    let t = note
                        .turns
                        .get_mut(index)
                        .context("Unknown transcript turn.")?;
                    ensure!(t.speaker != 0, "Your microphone is a separate track.");
                    t.speaker = speaker;
                    note.names
                        .retain(|&id, _| id == 0 || note.turns.iter().any(|t| t.speaker == id));
                    note.summary.clear();
                    note.save(&dir)?;
                } else if action == "meeting_rename" {
                    let key = payload["speaker"].as_i64().context("Choose a speaker.")? as i32;
                    ensure!(
                        key >= 0 && note.turns.iter().any(|t| t.speaker == key),
                        "Unknown speaker."
                    );
                    let value = field("name").trim();
                    ensure!(
                        value.len() <= 128 && !value.contains(['\r', '\n']),
                        "Choose a shorter name."
                    );
                    if value.is_empty() {
                        note.names.remove(&key);
                    } else {
                        note.names.insert(key, value.into());
                    }
                    note.summary.clear();
                    note.save(&dir)?;
                } else {
                    ensure!(
                        action == "meeting_delete" || note.complete,
                        "Finish transcription before removing audio."
                    );
                    for name in ["mic.pcm", "remote.pcm", "pending.json", "incoming.pcm"] {
                        let path = dir.join(name);
                        if path.exists() {
                            fs::remove_file(path)?
                        }
                    }
                    if action == "meeting_delete" {
                        fs::remove_file(dir.join("meeting.json"))?;
                        fs::remove_dir(dir)?;
                    }
                }
                state.error.clear();
                state.revision += 1;
                Ok(Value::Null)
            }
            _ => bail!("Unknown meeting request."),
        }
    }
}

struct Processing<'a> {
    settings: &'a Settings,
    speech: engine::Service,
    control: Arc<Control>,
    source: Option<String>,
    automatic: bool,
}
impl Manager {
    fn process(&self, dir: &Path, note: &mut Meeting, job: Processing<'_>) -> Result<()> {
        let Processing {
            settings,
            speech,
            control,
            source,
            automatic,
        } = job;
        let mic = dir.join("mic.pcm");
        let remote = dir.join("remote.pcm");
        let capture = source.is_some();
        if !capture {
            ensure!(remote.is_file(), "This meeting's audio has been removed.");
            let size = |p: &Path| {
                p.metadata()
                    .map(|m| m.len() as usize / 2)
                    .unwrap_or_default()
            };
            control
                .samples
                .store(size(&remote).max(size(&mic)), Ordering::Release);
            control.done.store(true, Ordering::Release);
        }
        let result = thread::scope(|scope| -> Result<()> {
            let recording = source.map(|source| {
                let c = control.clone();
                scope.spawn(move || {
                    // Signal end even on capture errors so outstanding speech can drain.
                    let outcome =
                        std::panic::catch_unwind(|| capture::record(dir, settings, &source, &c))
                            .unwrap_or_else(|_| {
                                Err(anyhow::anyhow!("Audio capture stopped unexpectedly."))
                            });
                    c.done.store(true, Ordering::Release);
                    outcome
                })
            });
            if capture {
                while !control.started.load(Ordering::Acquire)
                    && !control.done.load(Ordering::Acquire)
                {
                    thread::sleep(Duration::from_millis(20));
                }
                if control.started.load(Ordering::Acquire) {
                    self.phase("recording");
                }
            }
            let run = || -> Result<()> {
                let speaker = models::find(&settings.root, &note.speaker_model)?;
                let mut diarizer = models::Diarizer::open(&model_dir(settings), &speaker)?;
                #[cfg(all(windows, not(test)))]
                let worker = crate::Assets::find()?.worker;
                #[cfg(all(windows, test))]
                let worker = Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("engine/bin/wispr-broke-stt-worker.exe");
                #[cfg(unix)]
                let worker = std::env::current_exe()?.with_file_name("wispr-broke-stt-worker");
                let mut prefs = settings.preferences.clone();
                prefs.history_limit = 0;
                prefs.long_audio_chunking = false;
                let mut offset = 0;
                let mut finalizing = false;
                while !control.done.load(Ordering::Acquire)
                    || offset < control.samples.load(Ordering::Acquire)
                {
                    let done = control.done.load(Ordering::Acquire);
                    if done && !finalizing {
                        self.phase("transcribing");
                        finalizing = true
                    }
                    let available = control
                        .samples
                        .load(Ordering::Acquire)
                        .saturating_sub(offset);
                    if !done && available < capture::BLOCK {
                        thread::sleep(Duration::from_millis(100));
                        continue;
                    }
                    // Keep a short final tail together with the previous sentence.
                    let last = done && available <= capture::BLOCK + RATE * 2;
                    let mut len = if last {
                        available
                    } else {
                        available.min(capture::BLOCK)
                    };
                    let remote_bytes = capture::window(&remote, offset, len)?;
                    let mic_bytes = if mic.exists() {
                        capture::window(&mic, offset, len)?
                    } else {
                        Vec::new()
                    };
                    if !last && len == capture::BLOCK {
                        len = capture::boundary(&remote_bytes, &mic_bytes);
                    }
                    let mut batch = Vec::new();
                    for (mut bytes, local) in [(remote_bytes, false), (mic_bytes, true)] {
                        bytes.truncate(len * 2);
                        let spans = diarizer.turns(&bytes, local)?;
                        for (a, b, speaker, sample) in spans {
                            let pcm = bytes[2 * a..2 * b]
                                .as_chunks::<2>()
                                .0
                                .iter()
                                .map(|s| i16::from_le_bytes([s[0], s[1]]) as f32 / 32768.)
                                .collect::<Vec<_>>();
                            let result = speech.run(
                                worker.clone(),
                                settings.speech_path(),
                                [Ok(pcm)],
                                prefs.clone(),
                                |_| {},
                            )?;
                            let text = result.text.trim();
                            if text.is_empty() {
                                continue;
                            }
                            batch.push(Turn {
                                start: (offset + a) * 1000 / RATE,
                                end: (offset + b) * 1000 / RATE,
                                speaker,
                                sample,
                                text: text.to_owned(),
                            });
                        }
                    }
                    if offset == 0 {
                        note.summary.clear();
                        note.names.retain(|k, _| *k == 0);
                        note.turns.clear();
                        note.complete = false;
                    }
                    batch.sort_by_key(|t| t.start);
                    note.turns.extend(batch);
                    offset += len;
                    note.duration = offset * 1000 / RATE;
                    note.save(dir)?;
                    self.0.lock().unwrap().revision += 1;
                }
                let ids = diarizer.finish()?;
                for turn in &mut note.turns {
                    if let Some(key) = turn.sample.and_then(|i| ids.get(i)) {
                        turn.speaker = *key
                    }
                }
                Ok(())
            };
            // If inference fails, keep recording to disk. The user can retry from the saved audio.
            let analysis = std::panic::catch_unwind(std::panic::AssertUnwindSafe(run))
                .unwrap_or_else(|_| Err(anyhow::anyhow!("Meeting analysis interrupted.")));
            if let Err(err) = &analysis {
                self.0.lock().unwrap().error =
                    format!("Live transcription stopped. Audio is saved separately. {err:#}");
            }
            if let Some(handle) = recording {
                handle
                    .join()
                    .map_err(|_| anyhow::anyhow!("Audio thread failed."))??;
            }
            analysis
        });
        speech.configure(15, true);
        result?;
        ensure!(
            !note.turns.is_empty(),
            "No speech detected. Check the audio sources."
        );
        note.complete = true;
        note.save(dir)?;
        if automatic {
            self.phase("summarizing");
            summary::run(settings, dir, note)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn meeting_review_survives_reload_and_cannot_modify_active_recordings() {
        let root = std::env::temp_dir().join(format!(
            "wispr-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let settings = Settings {
            root: root.clone(),
            speech_model: root.join("speech.gguf"),
            enhancer_model: PathBuf::new(),
            llama_server: PathBuf::new(),
            preferences: Default::default(),
        };
        let m = Manager::default();
        let speech = engine::Service::start().unwrap();
        let ask =
            |action: &str, data: Value| m.request(settings.clone(), speech.clone(), action, data);
        let id = "1797909900000";
        let dir = root.join("meetings").join(id);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("remote.pcm"), [1, 0, 2, 0]).unwrap();
        fs::write(dir.join("mic.pcm"), [3, 0]).unwrap();
        let turn = |speaker| Turn {
            start: 0,
            end: 5000,
            speaker,
            text: "Project update".into(),
            sample: None,
        };
        let mut note = Meeting {
            id: id.into(),
            title: "Fixture".into(),
            summary: "Previous names".into(),
            turns: vec![turn(1), turn(0), turn(-2)],
            ..Default::default()
        };
        note.save(&dir).unwrap();
        let target = json!({"id":id});
        assert!(ask("meeting_remove_audio", target.clone()).is_err());
        assert_eq!(
            ask("meeting_list", Value::Null).unwrap()[0]["complete"],
            false
        );
        note.complete = true;
        note.save(&dir).unwrap();
        assert_eq!(
            ask("meeting_clip", json!({"id":id,"index":0})).unwrap(),
            json!([1, 2])
        );
        assert_eq!(
            ask("meeting_clip", json!({"id":id,"index":1})).unwrap(),
            json!([3])
        );
        let change = json!({"id":id,"speaker":1,"name":"Maya"});
        m.phase("recording");
        assert!(ask("meeting_rename", change.clone()).is_err());
        assert!(ask("meeting_delete", target.clone()).is_err());
        m.phase("");
        ask("meeting_rename", change).unwrap();
        assert!(ask("meeting_reassign", json!({"id":id,"index":1,"speaker":1})).is_err());
        assert!(ask("meeting_reassign", json!({"id":id,"index":2,"speaker":0})).is_err());
        ask("meeting_reassign", json!({"id":id,"index":2,"speaker":1})).unwrap();
        ask("meeting_remove_audio", target.clone()).unwrap();
        let detail = ask("meeting_read", target.clone()).unwrap();
        assert_eq!(detail["names"]["1"], "Maya");
        assert_eq!(detail["turns"][2]["speaker"], 1);
        assert_eq!(detail["summary"], "");
        assert_eq!(detail["audio"], false);
        assert!(!dir.join("mic.pcm").exists());
        ask("meeting_delete", target).unwrap();
        assert!(!dir.exists());
        fs::remove_dir(root.join("meetings")).unwrap();
        fs::remove_dir(root).unwrap();
    }
    fn text_settings(root: PathBuf) -> Settings {
        Settings {
            root,
            speech_model: PathBuf::new(),
            enhancer_model: PathBuf::new(),
            llama_server: PathBuf::new(),
            preferences: Default::default(),
        }
    }

    #[test]
    fn transcript_import_needs_no_audio_and_survives_failed_generation() {
        let root = std::env::temp_dir().join(format!(
            "wispr-import-{}-{}",
            std::process::id(),
            new_id().unwrap()
        ));
        let settings = text_settings(root.clone());
        let m = Manager::default();
        let speech = engine::Service::start().unwrap();
        let ask =
            |action: &str, data: Value| m.request(settings.clone(), speech.clone(), action, data);
        let import = |text: &str| {
            ask(
                "meeting_import_transcript",
                json!({
                    "title":" Design ", "summary":"lfm-transcript", "transcript": text
                }),
            )
        };
        assert!(import("  \r\n").is_err());
        assert!(import("binary\0data").is_err());
        assert!(import(&"é".repeat(256 * 1024 + 1)).is_err());
        assert!(
            ask(
                "meeting_import_transcript",
                json!({"summary":"wespeaker","transcript":"Hello"})
            )
            .is_err()
        );
        m.phase("recording");
        assert!(import("busy").is_err());
        m.phase("");
        assert!(!root.join("meetings").exists());

        let text = "  Alex: Hello\r\n\r\n  Priya: Hi!\n";
        let id = import(text).unwrap();
        let target = json!({"id": id});
        let listing = ask("meeting_list", Value::Null).unwrap();
        assert_eq!(listing[0]["imported"], true);
        assert_eq!(listing[0]["title"], "Design");
        assert!(listing[0].get("transcript").is_none());
        ask("meeting_summarize", target.clone()).unwrap();
        while m.busy() {
            thread::sleep(Duration::from_millis(10));
        }
        assert!(
            ask("meeting_status", Value::Null).unwrap()["error"]
                .as_str()
                .unwrap()
                .contains("summarizer")
        );
        let note = ask("meeting_read", target.clone()).unwrap();
        assert_eq!(note["complete"], true);
        assert_eq!(note["transcript"], text);
        assert_eq!(note["audio"], false);
        assert_eq!(note["turns"], json!([]));
        assert_eq!(note["summaryModel"], "lfm-transcript");
        ask("meeting_delete", target).unwrap();
        assert_eq!(ask("meeting_list", Value::Null).unwrap(), json!([]));
        fs::remove_dir(root.join("meetings")).unwrap();
        fs::remove_dir(root).unwrap();
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "Requires a disposable meeting root with LFM2 Transcript and a local llama-server"]
    fn local_transcript_summary() {
        let mut settings =
            text_settings(std::env::var_os("WISPR_MEETING_TEST_ROOT").unwrap().into());
        settings.llama_server = std::env::var_os("WISPR_MEETING_TEST_SERVER")
            .unwrap()
            .into();
        let manager = Manager::default();
        let service = engine::Service::start().unwrap();
        let ask = |action: &str, data: Value| {
            manager
                .request(settings.clone(), service.clone(), action, data)
                .unwrap()
        };
        let transcript = "[00:01] Alex: We agreed to launch on Friday.\n[00:07] Priya: I'll email the release notes to the team on Thursday.\n[00:15] Alex: Great. I will test the installer before the launch.";
        let id = ask(
            "meeting_import_transcript",
            json!({
                "title":"Launch review", "summary":"lfm-transcript", "transcript": transcript
            }),
        );
        let target = json!({"id":id});
        ask("meeting_summarize", target.clone());
        while manager.busy() {
            thread::sleep(Duration::from_millis(150));
        }
        let status = ask("meeting_status", Value::Null);
        let note = ask("meeting_read", target.clone());
        ask("meeting_delete", target);
        assert_eq!(status["error"], "", "{status}");
        assert_eq!(note["transcript"], transcript);
        let summary = note["summary"].as_str().unwrap();
        println!("Generated notes: {summary}");
        assert!(!summary.trim().is_empty());
    }

    #[test]
    fn ids_cannot_escape_the_meetings_directory() {
        for id in ["../2020123456", "", "127.0.0.1", "20260101120000"] {
            assert!(session(Path::new("."), id).is_err());
        }
    }
    #[test]
    fn catalog_has_two_speaker_options_and_one_prompt_free_summary() {
        let root = Path::new("missing");
        let entries = models::list(root, root);
        assert_eq!(entries.iter().filter(|x| x["kind"] == "speaker").count(), 2);
        assert_eq!(entries.iter().filter(|x| x["kind"] == "summary").count(), 1);
        assert!(
            models::find(root, "lfm-transcript")
                .unwrap()
                .system
                .is_none()
        );
        assert!(models::find(root, "../file").is_err());
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "Requires synthetic WAV, installed uv and verified meeting models in a disposable directory"]
    fn local_meeting_pipeline() {
        let mut settings = Settings::load().unwrap();
        settings.root = PathBuf::from(std::env::var_os("WISPR_MEETING_TEST_ROOT").unwrap());
        let models = model_dir(&settings);
        for id in ["wespeaker", "campplus", "lfm-transcript"] {
            models::install(
                &models,
                &models::find(&settings.root, id).unwrap(),
                &AtomicBool::new(false),
            )
            .unwrap();
        }
        let service = engine::Service::start().unwrap();
        let manager = Manager::default();
        let wav = settings.root.join("fixture.wav");
        for id in ["wespeaker", "campplus"] {
            let run=manager.request(settings.clone(),service.clone(),"meeting_begin",json!({
                "speaker":id,"summary":"lfm-transcript","title":"Design review","automatic":id=="wespeaker","wav":wav
            })).unwrap();
            while manager.busy() {
                std::thread::sleep(Duration::from_millis(200))
            }
            let status = manager
                .request(
                    settings.clone(),
                    service.clone(),
                    "meeting_status",
                    Value::Null,
                )
                .unwrap();
            assert_eq!(status["error"], "", "{status}");
            let note =
                Meeting::load(&settings.root.join("meetings").join(run.as_str().unwrap())).unwrap();
            assert!(note.complete && !note.turns.is_empty());
            let mut speakers = note.turns.iter().map(|t| t.speaker).collect::<Vec<_>>();
            speakers.dedup();
            assert_eq!(
                speakers,
                [1, 2, 1, 2],
                "speaker identities must survive block boundaries"
            );
            // Feed the same fixture into the microphone path without opening any device.
            let remote = settings
                .root
                .join("meetings")
                .join(run.as_str().unwrap())
                .join("remote.pcm");
            let pcm = capture::window(&remote, 0, RATE * 6).unwrap();
            let mut local =
                models::Diarizer::open(&models, &models::find(&settings.root, id).unwrap())
                    .unwrap();
            let spans = local.turns(&pcm, true).unwrap();
            assert!(!spans.is_empty() && spans.iter().all(|s| s.2 == 0 && s.3.is_none()));
            assert!(local.turns(&vec![0; RATE * 2], false).unwrap().is_empty());
            assert!(local.finish().unwrap().is_empty());
            for t in note.turns {
                println!("{} {} {}", t.start, t.speaker, t.text)
            }
            if id == "wespeaker" {
                assert!(!note.summary.is_empty());
                println!("Summary: {}", note.summary);
            }
        }
    }
}
