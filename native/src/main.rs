#[path = "../../src/activation.rs"]
mod activation;
mod audio;
mod cleanup;
#[path = "../../src/cleanup_text.rs"]
mod cleanup_text;
#[path = "../../src/corrections.rs"]
mod corrections;
#[path = "../../src/engine.rs"]
mod engine;
#[path = "../../src/live_speech.rs"]
mod live_speech;
#[path = "../../src/model_worker.rs"]
mod model_worker;
mod platform;
#[path = "../../src/preview.rs"]
mod preview;
#[path = "../../src/update_version.rs"]
mod update_version;
mod updater;
use platform as data_dir;
use platform as logging;
use platform as integration;
#[path = "../../src/history.rs"]
mod history;
#[path = "../../src/models.rs"]
mod models;
#[path = "../../src/preferences.rs"]
mod preferences;
#[path = "../../src/settings.rs"]
mod settings;
#[path = "../../src/settings_app.rs"]
mod settings_app;
#[path = "../../src/snippets.rs"]
mod snippets;
#[path = "../../src/voice_commands.rs"]
mod voice_commands;
use activation::Activation;
use anyhow::Result;
use eframe::egui;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState, hotkey::HotKey};
use preferences::ShortcutBehavior;
use settings::Settings;
use std::{
    path::PathBuf,
    sync::mpsc,
    time::{Duration, Instant},
};
enum Update {
    Preview(String),
    Cleaning,
    CleanupFailed,
    Done(Result<String>),
    Original(String),
}
struct App {
    updater: updater::Updater,
    hotkeys: mpsc::Receiver<GlobalHotKeyEvent>,
    manager: Option<GlobalHotKeyManager>,
    shortcuts: Vec<(HotKey, bool)>,
    settings: Settings,
    settings_window: Option<std::process::Child>,
    revision: Option<std::time::SystemTime>,
    last_check: Instant,
    capturing: bool,
    held: Option<u32>,
    service: engine::Service,
    dir: PathBuf,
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
    fn bind(&mut self) {
        self.held = None;
        let Some(manager) = &self.manager else { return };
        for (key, _) in self.shortcuts.drain(..) {
            let _ = manager.unregister(key);
        }
        if self.capturing {
            return;
        }
        let p = &self.settings.preferences;
        for (shortcut, clean) in [(&p.transcribe_shortcut, false), (&p.cleanup_shortcut, true)] {
            if let Ok(key) = platform::hotkey(shortcut)
                && manager.register(key).is_ok()
            {
                self.shortcuts.push((key, clean));
            }
        }
    }
    fn sync_settings(&mut self) {
        if self
            .settings_window
            .as_mut()
            .is_some_and(|c| c.try_wait().ok().flatten().is_some())
        {
            self.settings_window = None;
            let _ = platform::capture_shortcut(false);
            self.revision = None;
        }
        if self.updates.is_some() {
            return;
        }
        let mut rebind = false;
        let capture =
            self.settings_window.is_some() && self.settings.root.join("shortcut-capture").exists();
        if capture != self.capturing {
            self.capturing = capture;
            rebind = true;
        }
        let modified = self
            .settings
            .root
            .join("settings.json")
            .metadata()
            .and_then(|m| m.modified())
            .ok();
        if modified != self.revision
            && let Ok(next) = Settings::load()
        {
            self.revision = modified;
            rebind |= next.preferences.transcribe_shortcut
                != self.settings.preferences.transcribe_shortcut
                || next.preferences.cleanup_shortcut != self.settings.preferences.cleanup_shortcut;
            let policy = next.preferences.model_policy();
            let prior = self.settings.preferences.model_policy();
            let changed = next.speech_path() != self.settings.speech_path();
            if changed || policy != prior {
                self.service.configure(policy.speech_seconds, changed);
                if next.speech_path().is_file()
                    && policy.preload_speech
                    && (changed || !prior.preload_speech)
                {
                    self.service
                        .warm(self.dir.join("wispr-broke-stt-worker"), next.speech_path());
                }
            }
            self.settings = next;
        }
        if rebind {
            self.bind();
        }
    }
    fn begin(&mut self, paste: bool, clean: bool) -> Result<()> {
        if self.updates.is_some() {
            return Ok(());
        }
        let (tx, rx) = mpsc::channel();
        let stream = audio::capture(tx, &self.settings.preferences)?;
        let (events, updates) = mpsc::channel();
        let service = self.service.clone();
        let model = self.settings.speech_path();
        let settings = self.settings.clone();
        let cleanup_dir = clean.then(|| self.dir.clone());
        let worker = self.dir.join("wispr-broke-stt-worker");
        std::thread::spawn(move || {
            let previews = events.clone();
            let matcher =
                voice_commands::Formatter::for_dictation(&settings.preferences, &settings.root);
            let live = matcher.clone();
            let draft = cleanup_dir
                .map(|dir| cleanup::Lookahead::start(dir, settings.enhancer_model.clone()));
            let pending = draft.clone();
            let mut history_entry = None;
            let result = service
                .run(
                    worker,
                    model,
                    engine::live_packets(rx),
                    settings.preferences.clone(),
                    move |p| {
                        let p = live.preview(p);
                        let text = format!("{}{}", p.settled, p.pending);
                        if let Some(draft) = &pending {
                            draft.update(&text, p.pending.is_empty());
                        }
                        let _ = previews.send(Update::Preview(text));
                    },
                )
                .map(|r| {
                    let formatted = matcher.finish(&r.text);
                    let original = formatted.text.clone();
                    let mut text = original.clone();
                    let mut enhanced = false;
                    if let Some(draft) = draft
                        && !formatted.literal_only()
                        && !text.trim().is_empty()
                    {
                        let _ = events.send(Update::Cleaning);
                        let _ = events.send(Update::Original(original.clone()));
                        if let Ok(cleaned) = draft.finish(&text)
                            && formatted.accepts(&cleaned)
                        {
                            text = cleaned;
                            enhanced = true;
                        } else {
                            let _ = events.send(Update::CleanupFailed);
                        }
                    }
                    if settings.preferences.history_limit > 0 {
                        history_entry = Some((text.clone(), original, r.audio, enhanced));
                    }
                    text
                });
            let _ = events.send(Update::Done(result));
            if let Some((text, original, audio, enhanced)) = history_entry
                && let Err(err) = history::record(
                    &settings.root,
                    settings.preferences.history_limit,
                    &text,
                    &original,
                    &audio,
                    enhanced,
                )
            {
                logging::error(&err.to_string());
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
        let model = self.settings.enhancer_model.clone();
        self.paste = false;
        self.status = "Cleaning locally...".into();
        self.updates = Some(updates);
        std::thread::spawn(move || send_cleanup(&events, &dir, &model, &text));
    }
    fn toggle(&mut self, paste: bool) {
        if self.stream.take().is_some() {
            self.status = "Finishing".into();
            self.state = Activation::Finished;
        } else if let Err(err) = self.begin(paste, self.auto_clean) {
            self.status = err.to_string()
        }
    }
}
fn send_cleanup(
    events: &mpsc::Sender<Update>,
    dir: &std::path::Path,
    model: &std::path::Path,
    text: &str,
) {
    let result = cleanup::clean(dir, model, text);
    let _ = events.send(Update::Original(text.to_owned()));
    let _ = events.send(Update::Done(result));
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if self.last_check.elapsed() > Duration::from_millis(150) {
            self.last_check = Instant::now();
            self.sync_settings();
        }
        while let Ok(e) = self.hotkeys.try_recv() {
            if self.updater.busy() {
                continue;
            }
            let Some(&(_, clean)) = self.shortcuts.iter().find(|(key, _)| key.id() == e.id) else {
                continue;
            };
            if e.state == HotKeyState::Pressed {
                if self.held.is_some() {
                    continue;
                }
                self.held = Some(e.id);
                if self.stream.is_some() {
                    self.toggle(true);
                } else if let Err(e) = self.begin(true, clean) {
                    self.status = e.to_string();
                }
            } else if self.held == Some(e.id) {
                self.held = None;
                if self.stream.is_some() && self.paste {
                    self.state = match self.settings.preferences.shortcut_behavior {
                        ShortcutBehavior::Auto => {
                            self.state.released(self.start.elapsed().as_millis() as u32)
                        }
                        ShortcutBehavior::Toggle => Activation::Latched,
                        ShortcutBehavior::Hold => Activation::Finished,
                    };
                    if !self.state.recording() {
                        self.toggle(true);
                    }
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
                Update::CleanupFailed => self.status = "Cleanup failed. Original kept.".into(),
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
                            if !self.status.starts_with("Cleanup failed") {
                                self.status = "Ready".into();
                            }
                            if self.insert && self.paste && !self.text.is_empty() {
                                use enigo::{Enigo, Keyboard, Settings};
                                let mut output = self.text.clone();
                                if self.settings.preferences.append_trailing_space {
                                    output.push(' ');
                                }
                                self.status = match Enigo::new(&Settings::default())
                                    .ok()
                                    .and_then(|mut e| e.text(&output).ok())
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
                if ui
                    .add_enabled(
                        !self.updater.busy() && self.settings_window.is_none(),
                        egui::Button::new("Settings"),
                    )
                    .clicked()
                {
                    match std::process::Command::new(self.dir.join("wispr-broke"))
                        .arg("--settings")
                        .spawn()
                    {
                        Ok(child) => self.settings_window = Some(child),
                        Err(err) => self.status = err.to_string(),
                    }
                }
                self.updater.show(
                    ui,
                    self.settings_window.is_none()
                        && self.updates.is_none()
                        && self.text.is_empty()
                        && self.original.is_none(),
                );
            });
            if self.updater.busy() {
                if self.updater.installing() && ctx.input(|i| i.viewport().close_requested()) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                }
                return;
            }
            ui.label(if self.shortcuts.len() == 2 {
                "Dictation shortcuts are active. Edit them in Settings."
            } else if self.capturing {
                "Recording a shortcut in Settings."
            } else {
                "Some global shortcuts are unavailable. Use Record and Copy text."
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
            if !self.shortcuts.is_empty() {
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
        // Global shortcuts wake the window directly. Poll only pending work at high frequency.
        let delay = if self.updates.is_some() || self.updater.pending() {
            32
        } else if self.settings_window.is_some() {
            160
        } else {
            2000
        };
        ctx.request_repaint_after(Duration::from_millis(delay));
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
    let command = std::env::args().nth(1);
    if matches!(command.as_deref(), Some("--settings" | "--check-settings")) {
        if let Err(error) = settings_app::run(command.as_deref() == Some("--check-settings"), false)
        {
            eprintln!("{error:#}");
            std::process::exit(1);
        }
        return Ok(());
    }
    if command.as_deref() == Some("--smoke-test") {
        let dir = std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .to_owned();
        let mut worker = engine::Engine::start(&dir.join("wispr-broke-stt-worker"))
            .expect("start bundled worker");
        let fixture = std::env::var_os("WISPR_SMOKE_MODELS")
            .map(PathBuf::from)
            .map(|root| root.join("model.gguf"))
            .unwrap_or_else(|| model_path(&dir));
        worker.load(&fixture).expect("load test model");
        worker
            .run(&vec![0.0; audio::RATE])
            .expect("decode one second of silence");
        let cleaned = cleanup::clean(
            &dir,
            &fixture.with_file_name("cleanup.gguf"),
            "um please move the meeting to friday",
        )
        .expect("offline cleanup");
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
        Box::new(|cc| {
            let (key_tx, hotkeys) = mpsc::channel();
            let wake = cc.egui_ctx.clone();
            GlobalHotKeyEvent::set_event_handler(Some(move |event| {
                if key_tx.send(event).is_ok() {
                    wake.request_repaint();
                }
            }));
            let dir = std::env::current_exe()?.parent().unwrap().to_owned();
            let settings = Settings::load()?;
            let service = engine::Service::start()?;
            let policy = settings.preferences.model_policy();
            service.configure(policy.speech_seconds, false);
            if policy.preload_speech && settings.speech_path().is_file() {
                service.warm(dir.join("wispr-broke-stt-worker"), settings.speech_path());
            }
            let mut app = App {
                hotkeys,
                updater: updater::Updater::default(),
                manager: GlobalHotKeyManager::new().ok(),
                shortcuts: Vec::new(),
                settings,
                settings_window: None,
                revision: None,
                last_check: Instant::now(),
                capturing: false,
                held: None,
                service,
                dir,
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
            };
            app.bind();
            if app.settings.needs_models() {
                match std::process::Command::new(app.dir.join("wispr-broke"))
                    .arg("--settings")
                    .spawn()
                {
                    Ok(child) => app.settings_window = Some(child),
                    Err(error) => app.status = error.to_string(),
                }
            }
            Ok(Box::new(app))
        }),
    )
}
