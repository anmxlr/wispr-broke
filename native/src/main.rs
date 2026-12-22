#[path = "../../src/activation.rs"]
mod activation;
mod audio;
mod cleanup;
#[path = "../../src/cleanup_text.rs"]
mod cleanup_text;
#[path = "../../src/engine.rs"]
mod engine;
#[path = "../../src/live_speech.rs"]
mod live_speech;
#[path = "../../src/preview.rs"]
mod preview;
#[path = "../../src/update_version.rs"]
mod update_version;
mod updater;
mod preferences {
    #[derive(Default)]
    pub struct Preferences {
        pub preferred_languages: Vec<String>,
        pub custom_words: Vec<String>,
        pub voice_activity_detection: bool,
        pub long_audio_chunking: bool,
    }
}
use activation::Activation;
use anyhow::Result;
use eframe::egui;
use global_hotkey::{
    GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState,
    hotkey::{Code, HotKey, Modifiers},
};
use std::{
    path::PathBuf,
    sync::mpsc,
    time::{Duration, Instant},
};
enum Update {
    Preview(String),
    Cleaning,
    Done(Result<String>),
    Original(String),
}
struct App {
    updater: updater::Updater,
    _manager: Option<GlobalHotKeyManager>,
    shortcut: bool,
    service: engine::Service,
    dir: PathBuf,
    model: PathBuf,
    stream: Option<cpal::Stream>,
    state: Activation,
    start: Instant,
    updates: Option<mpsc::Receiver<Update>>,
    text: String,
    status: String,
    paste: bool,
    insert: bool,
    auto_clean: bool,
    original: Option<String>,
}
impl App {
    fn begin(&mut self, paste: bool) -> Result<()> {
        if self.updates.is_some() {
            return Ok(());
        }
        let (tx, rx) = mpsc::channel();
        let stream = audio::capture(tx)?;
        let (events, updates) = mpsc::channel();
        let service = self.service.clone();
        let model = self.model.clone();
        let cleanup_dir = self.auto_clean.then(|| self.dir.clone());
        let worker = self.dir.join("wispr-broke-stt-worker");
        std::thread::spawn(move || {
            let previews = events.clone();
            let result = service
                .run(
                    worker,
                    model,
                    rx,
                    preferences::Preferences {
                        voice_activity_detection: true,
                        long_audio_chunking: true,
                        ..Default::default()
                    },
                    move |p| {
                        let _ =
                            previews.send(Update::Preview(format!("{} {}", p.settled, p.pending)));
                    },
                )
                .map(|r| r.text);
            if let (Some(dir), Ok(text)) = (cleanup_dir, &result)
                && !text.trim().is_empty()
            {
                let _ = events.send(Update::Cleaning);
                send_cleanup(&events, &dir, text);
            } else {
                let _ = events.send(Update::Done(result));
            }
        });
        self.original = None;
        self.text.clear();
        self.stream = Some(stream);
        self.updates = Some(updates);
        self.paste = paste;
        self.start = Instant::now();
        self.state = Activation::Pressed(0);
        self.status = "Recording".into();
        Ok(())
    }
    fn clean_text(&mut self) {
        let (events, updates) = mpsc::channel();
        let text = self.text.clone();
        let dir = self.dir.clone();
        self.paste = false;
        self.status = "Cleaning locally...".into();
        self.updates = Some(updates);
        std::thread::spawn(move || send_cleanup(&events, &dir, &text));
    }
    fn toggle(&mut self, paste: bool) {
        if self.stream.take().is_some() {
            self.status = "Finishing".into();
            self.state = Activation::Finished;
        } else if let Err(err) = self.begin(paste) {
            self.status = err.to_string()
        }
    }
}
fn send_cleanup(events: &mpsc::Sender<Update>, dir: &std::path::Path, text: &str) {
    let result = cleanup::clean(dir, text);
    let _ = events.send(Update::Original(text.to_owned()));
    let _ = events.send(Update::Done(result));
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        ctx.request_repaint_after(Duration::from_millis(40));
        while let Ok(e) = GlobalHotKeyEvent::receiver().try_recv() {
            if self.updater.busy() {
                continue;
            }
            if e.state == HotKeyState::Pressed {
                if !matches!(self.state, Activation::Pressed(_)) {
                    self.toggle(true)
                }
            } else if self.stream.is_some() && self.paste {
                self.state = self.state.released(self.start.elapsed().as_millis() as u32);
                if !self.state.recording() {
                    self.toggle(true)
                }
            }
        }
        if self.stream.is_some() && self.start.elapsed() > Duration::from_secs(300) {
            self.toggle(false)
        }
        while let Some(rx) = &self.updates {
            let update = match rx.try_recv() {
                Ok(update) => update,
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    Update::Done(Err(anyhow::anyhow!("Worker stopped")))
                }
            };
            match update {
                Update::Preview(s) => self.text = s,
                Update::Cleaning => self.status = "Cleaning locally...".into(),
                Update::Original(s) => self.original = Some(s),
                Update::Done(result) => {
                    self.stream = None;
                    self.state = Activation::Finished;
                    self.updates = None;
                    match result {
                        Err(e) => {
                            if let Some(text) = self.original.take() {
                                self.text = text;
                                self.status = "Cleanup failed. Original kept.".into();
                            } else {
                                self.status = e.to_string();
                            }
                        }
                        Ok(s) => {
                            self.text = s;
                            self.status = "Ready".into();
                            if self.insert && self.paste && !self.text.is_empty() {
                                use enigo::{Enigo, Keyboard, Settings};
                                self.status = match Enigo::new(&Settings::default())
                                    .ok()
                                    .and_then(|mut e| e.text(&self.text).ok())
                                {
                                    Some(()) => "Text sent".into(),
                                    None => {
                                        ctx.copy_text(self.text.clone());
                                        "Could not type. Copied instead.".into()
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add_space(14.);
            ui.horizontal_wrapped(|ui| {
                ui.heading("Wispr Broke");
                self.updater.show(
                    ui,
                    self.updates.is_none() && self.text.is_empty() && self.original.is_none(),
                );
            });
            if self.updater.busy() {
                if self.updater.installing() && ctx.input(|i| i.viewport().close_requested()) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                }
                return;
            }
            ui.label(if self.shortcut {
                "Tap or hold Ctrl + Shift + Space to dictate."
            } else {
                "Global shortcut unavailable. Use Record, then copy your text."
            });
            ui.add_space(14.);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        self.stream.is_some() || self.updates.is_none(),
                        egui::Button::new(if self.stream.is_some() {
                            "Stop"
                        } else {
                            "Record"
                        }),
                    )
                    .clicked()
                {
                    self.toggle(false)
                }
                if ui
                    .add_enabled(
                        self.updates.is_none() && !self.text.trim().is_empty(),
                        egui::Button::new("Clean text"),
                    )
                    .clicked()
                {
                    self.clean_text();
                }
                if self.original.is_some()
                    && self.updates.is_none()
                    && ui.button("Undo cleanup").clicked()
                {
                    self.text = self.original.take().unwrap();
                }
                if ui.button("Copy text").clicked() {
                    ctx.copy_text(self.text.clone())
                }
                if self.updates.is_none()
                    && (!self.text.is_empty() || self.original.is_some())
                    && ui.button("Clear").clicked()
                {
                    self.text.clear();
                    self.original = None;
                }
                ui.label(&self.status);
            });
            ui.add_enabled(
                self.updates.is_none(),
                egui::Checkbox::new(&mut self.auto_clean, "Clean up after dictation"),
            );
            if self.shortcut {
                ui.checkbox(
                    &mut self.insert,
                    "Type shortcut dictation into the active app when ready",
                );
            }
            ui.separator();
            ui.add_sized(
                ui.available_size(),
                egui::TextEdit::multiline(&mut self.text)
                    .interactive(self.updates.is_none())
                    .hint_text("Your transcript will appear here."),
            );
        });
    }
}
fn model_path(dir: &std::path::Path) -> PathBuf {
    if cfg!(target_os = "macos") {
        dir.join("../Resources/model.gguf")
    } else {
        dir.join("model.gguf")
    }
}

fn main() -> eframe::Result {
    if std::env::args().nth(1).as_deref() == Some("--smoke-test") {
        let dir = std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .to_owned();
        let mut worker = engine::Engine::start(&dir.join("wispr-broke-stt-worker"))
            .expect("start bundled worker");
        worker.load(&model_path(&dir)).expect("load bundled model");
        worker
            .run(&vec![0.0; audio::RATE])
            .expect("decode one second of silence");
        let cleaned =
            cleanup::clean(&dir, "um please move the meeting to friday").expect("offline cleanup");
        assert!(cleaned.to_lowercase().contains("friday"));
        if let Some(path) = std::env::args().nth(2) {
            let pcm = std::fs::read(path)
                .unwrap()
                .chunks_exact(2)
                .map(|pair| i16::from_le_bytes([pair[0], pair[1]]) as f32 / 32768.)
                .collect::<Vec<_>>();
            let text = worker.run(&pcm).unwrap();
            println!("Synthetic speech: {text}");
            assert!(
                text.to_lowercase().contains("meeting") || text.to_lowercase().contains("friday")
            );
        }
        return Ok(());
    }
    eframe::run_native(
        "Wispr Broke",
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default().with_inner_size([640., 380.]),
            ..Default::default()
        },
        Box::new(|_| {
            let dir = std::env::current_exe()?.parent().unwrap().to_owned();
            let model = model_path(&dir);
            let service = engine::Service::start()?;
            service.warm(dir.join("wispr-broke-stt-worker"), model.clone());
            let manager = GlobalHotKeyManager::new().ok();
            let shortcut = manager.as_ref().is_some_and(|m| {
                m.register(HotKey::new(
                    Some(Modifiers::CONTROL | Modifiers::SHIFT),
                    Code::Space,
                ))
                .is_ok()
            });
            Ok(Box::new(App {
                updater: updater::Updater::default(),
                _manager: manager,
                shortcut,
                service,
                dir,
                model,
                stream: None,
                state: Activation::Finished,
                start: Instant::now(),
                updates: None,
                text: String::new(),
                status: "Ready".into(),
                paste: false,
                insert: false,
                auto_clean: false,
                original: None,
            }))
        }),
    )
}
