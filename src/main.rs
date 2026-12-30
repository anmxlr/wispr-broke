#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod activation;
mod app_icon;
mod audio;
mod child;
mod corrections;
mod data_dir;
mod desktop;
mod engine;
mod enhancer;
mod history;
mod integration;
mod live_speech;
mod logging;
mod model_worker;
mod models;
mod notch;
mod preferences;
mod preview;
mod selection;
mod settings;
mod settings_app;
mod shortcut_input;
mod snippets;
mod update_version;
mod updater;
mod voice_commands;

use activation::Activation;
use anyhow::{Context, Result, bail, ensure};
use desktop::{Focus, Mode};
use engine::Engine;
use enhancer::Enhancer;
use notch::{Display, Phase};
use preview::Preview;
use settings::Settings;
use std::{
    env, fs,
    mem::size_of,
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::*,
        System::Threading::CreateMutexW,
        UI::{Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
    core::w,
};

const SETTINGS_REQUEST: u32 = WM_APP + 3;
const SESSION_EVENT: u32 = WM_APP + 1;
const TRAY_EVENT: u32 = WM_APP + 2;
const TRAY_ACTION: u32 = WM_APP + 5;
const SHORTCUT_RELEASE: u32 = WM_APP + 6;
const INSTALL_STARTED: u32 = WM_APP + 8;
const RELEASE_TIMER: usize = 8;
const STATUS_TIMER: usize = 2;
const INSERT_TIMER: usize = 3;
const CANCEL_HOTKEY: i32 = 4;
const RESTORE_TIMER: usize = 5;
const SETTINGS_TIMER: usize = 6;
const REGISTRATION_TIMER: usize = 7;
pub(crate) const SETTINGS_CHANGED: u32 = WM_APP + 4;
pub(crate) const SETTINGS_SHORTCUT_CAPTURE: u32 = WM_APP + 7;

struct Assets {
    worker: PathBuf,
}

impl Assets {
    fn find() -> Result<Self> {
        let exe = env::current_exe()?;
        let adjacent = exe.with_file_name("wispr-broke-stt-worker.exe");
        let worker = if adjacent.is_file() {
            adjacent
        } else {
            exe.ancestors()
                .skip(1)
                .take(3)
                .map(|folder| folder.join("engine/bin/wispr-broke-stt-worker.exe"))
                .find(|worker| worker.is_file())
                .context("The Wispr Broke speech worker is missing. See the repository README.")?
        };
        Ok(Self { worker })
    }
}

enum Update {
    Spectrum(audio::Spectrum),
    SelectionFinished(Result<selection::Outcome>),
    Partial(Preview),
    CleanupPartial(String),
    RecordingEnded,
    Enhancing(String),
    Finished(Result<Transcript>),
}

struct Transcript {
    text: String,
    enhancement_error: Option<String>,
    audio: Vec<f32>,
    original: String,
}

struct SessionConfig<'a> {
    settings: &'a Settings,
    worker: PathBuf,
    model: PathBuf,
    speech: engine::Service,
    cleanup: enhancer::Service,
}

struct Session {
    id: u64,
    stop: Arc<audio::Event>,
    mode: Mode,
    cleanup_raw: Option<String>,
    target: Option<Focus>,
    editable: Option<mpsc::Receiver<bool>>,
    live: Preview,
    levels: [f32; notch::WAVEFORM_BARS],
    activation: Activation,
    selection_cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
}

struct ClipboardRestore {
    operation: u64,
    after: Instant,
    deadline: Instant,
    sequence: u32,
    backup: desktop::ClipboardBackup,
    verification: mpsc::Receiver<bool>,
    confirmed: bool,
    target: Option<Focus>,
    selection: bool,
}

struct PendingInsertion {
    target: Focus,
    deadline: Instant,
    editable: mpsc::Receiver<bool>,
}

impl Drop for Session {
    fn drop(&mut self) {
        self.stop.signal();
        if let Some(cancelled) = &self.selection_cancel {
            cancelled.store(true, std::sync::atomic::Ordering::Release);
        }
    }
}

struct App {
    window: HWND,
    assets: Assets,
    settings: Settings,
    speech: engine::Service,
    cleanup: enhancer::Service,
    shortcuts: [bool; Mode::ALL.len()],
    presses: shortcut_input::Presses,
    sender: mpsc::Sender<(u64, Update)>,
    receiver: mpsc::Receiver<(u64, Update)>,
    next_session: u64,
    session: Option<Session>,
    insert: Option<PendingInsertion>,
    last_text: String,
    enhancement_error: Option<String>,
    clipboard_restore: Option<ClipboardRestore>,
    tray: Option<Tray>,
    settings_process: Option<std::process::Child>,
    shortcut_capture: bool,
}

fn main() {
    let mut args = env::args_os().skip(1);
    let command = args.next();
    let check = command.as_deref().is_some_and(|arg| {
        matches!(
            arg.to_str(),
            Some("--check-worker" | "--check-enhancer" | "--check-settings")
        )
    });
    let result = (|| {
        if command
            .as_deref()
            .is_some_and(|arg| arg == "--apply-update")
        {
            return updater::apply();
        }
        if command
            .as_deref()
            .is_some_and(|arg| arg == "--settings-webview" || arg == "--check-settings")
        {
            return settings_app::run(check, args.next().is_some_and(|arg| arg == "--no-activate"));
        }
        let assets = Assets::find()?;
        if command
            .as_deref()
            .is_some_and(|arg| arg == "--check-worker")
        {
            return check_worker(
                &assets,
                &Settings::load()?,
                args.next().as_deref().map(Path::new),
            );
        }
        if check {
            let model = args
                .next()
                .context("Expected an enhancement model path.")?
                .into();
            let server = args
                .next()
                .context("Expected a llama-server executable path.")?
                .into();
            let raw = args.next().context("Expected a transcript to enhance.")?;
            println!(
                "{}",
                Enhancer {
                    model,
                    server,
                    ..Default::default()
                }
                .run(&raw.to_string_lossy(), |_| {})?
            );
            return Ok(());
        }
        let open_settings = command.as_deref().is_some_and(|arg| arg == "--settings");
        let hidden = command.as_deref().is_some_and(|arg| arg == "--hidden");
        if command.is_some() && !open_settings && !hidden {
            bail!("Use --settings to open settings, or --hidden to start in the tray.");
        }
        App::run(assets, open_settings, hidden)
    })();
    if let Err(error) = result {
        if check {
            eprintln!("{error:#}");
        } else {
            notch::message(&format!("{error:#}"));
        }
        std::process::exit(1);
    }
}

fn check_worker(assets: &Assets, settings: &Settings, pcm: Option<&Path>) -> Result<()> {
    let Some(pcm) = pcm else {
        Engine::start(&assets.worker)?;
        println!("Speech worker handshake passed.");
        return Ok(());
    };
    let bytes = fs::read(pcm)?;
    ensure!(
        !bytes.is_empty() && bytes.len() % 4 == 0,
        "Expected headerless 16 kHz mono f32 PCM."
    );
    let pcm: Vec<_> = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|sample| f32::from_le_bytes(*sample))
        .collect();
    let packets = pcm.chunks(audio::CHUNK).map(|chunk| Ok(chunk.to_vec()));
    println!(
        "{}",
        recognize(&assets.worker, &settings.speech_path(), packets, |_| {})?
    );
    Ok(())
}

impl App {
    fn run(assets: Assets, open_settings: bool, hidden: bool) -> Result<()> {
        let _clipboard = desktop::ClipboardSession::new()?;
        let _instance = match Instance::acquire()? {
            Some(instance) => instance,
            None => {
                if open_settings {
                    unsafe {
                        if let Ok(window) = FindWindowW(w!("WisprBroke.NativeNotch"), None) {
                            let _ = PostMessageW(window, SETTINGS_REQUEST, WPARAM(0), LPARAM(0));
                        }
                    }
                }
                return Ok(());
            }
        };
        let window = notch::create()?;
        let _releases = shortcut_input::Releases::install(window)?;

        let (sender, receiver) = mpsc::channel();
        let mut app = Self {
            window,
            assets,
            settings: Settings::load()?,
            speech: engine::Service::start()?,
            cleanup: enhancer::Service::start()?,
            shortcuts: [false; Mode::ALL.len()],
            presses: shortcut_input::Presses::default(),
            sender,
            receiver,
            next_session: 0,
            session: None,
            insert: None,
            last_text: String::new(),
            enhancement_error: None,
            clipboard_restore: None,
            tray: None,
            settings_process: None,
            shortcut_capture: false,
        };
        // Explorer may still be starting when Windows runs the login entry.
        app.register_shortcuts(true);
        if let Err(error) = app.update_tray() {
            logging::error(&format!("Tray unavailable at startup, retrying: {error:#}"));
        }
        if let Err(error) = integration::startup(app.settings.preferences.launch_on_startup) {
            logging::error(&format!("Migrate startup entry: {error:#}"));
        }
        app.configure_engines(None);
        if open_settings
            || (!hidden && (!app.settings.preferences.start_hidden || app.settings.needs_models()))
        {
            app.open_settings();
        }
        let mut message = MSG::default();
        loop {
            let result = unsafe { GetMessageW(&mut message, None, 0, 0).0 };
            if result == 0 {
                break;
            }
            if result < 0 {
                return Err(windows::core::Error::from_win32().into());
            }
            match message.message {
                WM_HOTKEY => {
                    if message.wParam.0 == CANCEL_HOTKEY as usize {
                        app.cancel_session();
                        continue;
                    }
                    if app.shortcut_capture {
                        continue;
                    }
                    if let Some(mode) = Mode::ALL
                        .into_iter()
                        .find(|mode| mode.id() as usize == message.wParam.0)
                    {
                        app.start(mode, message.time);
                    }
                }
                SHORTCUT_RELEASE => {
                    app.shortcut_released(message.wParam.0 as u16, message.lParam.0 as u32);
                    app.try_insert();
                }
                WM_TIMER if message.wParam.0 == RELEASE_TIMER => {
                    for key in app
                        .presses
                        .missed_releases(|key| desktop::key_down(VIRTUAL_KEY(key)))
                    {
                        app.shortcut_released(key, message.time);
                    }
                }
                WM_TIMER if message.wParam.0 == INSERT_TIMER => app.try_insert(),
                WM_TIMER if message.wParam.0 == RESTORE_TIMER => app.restore_clipboard(),
                WM_TIMER if message.wParam.0 == STATUS_TIMER => {
                    app.stop_timer(STATUS_TIMER);
                    if app.session.is_none() && app.insert.is_none() {
                        notch::hide(app.window);
                    }
                }
                TRAY_ACTION if message.lParam.0 as u32 == WM_LBUTTONUP => app.open_settings(),
                TRAY_ACTION if message.lParam.0 as u32 == WM_RBUTTONUP => {
                    if app.tray_menu()? {
                        break;
                    }
                }
                INSTALL_STARTED
                    if app.settings_owns_window(HWND(message.wParam.0 as *mut _))
                        && app.session.is_none()
                        && app.insert.is_none()
                        && app.clipboard_restore.is_none() =>
                {
                    break;
                }
                SETTINGS_REQUEST => app.open_settings(),
                SETTINGS_CHANGED => app.reload_settings(),
                SETTINGS_SHORTCUT_CAPTURE => {
                    app.capture_settings_shortcut(
                        HWND(message.wParam.0 as *mut _),
                        message.lParam.0 != 0,
                    );
                }
                WM_TIMER if message.wParam.0 == REGISTRATION_TIMER => {
                    if !app.shortcut_capture {
                        app.register_missing_shortcuts();
                    }
                    let _ = app.update_tray();
                    if app.shortcuts.iter().all(|registered| *registered)
                        && (!app.settings.preferences.show_tray_icon || app.tray.is_some())
                    {
                        app.stop_timer(REGISTRATION_TIMER);
                    }
                }
                WM_TIMER if message.wParam.0 == SETTINGS_TIMER => app.watch_settings(),
                SESSION_EVENT => {}
                _ => unsafe {
                    let _ = TranslateMessage(&message);
                    DispatchMessageW(&message);
                },
            }
            let mut updated = false;
            while let Ok((id, update)) = app.receiver.try_recv() {
                let Some(session) = app.session.as_mut().filter(|s| s.id == id) else {
                    continue;
                };
                if let Update::Spectrum(bands) = update {
                    if session.activation.recording() {
                        session.levels = bands;
                        if !updated
                            && app.settings.preferences.overlay != preferences::OverlayMode::Hidden
                        {
                            updated = !notch::update_meter(bands);
                        }
                    }
                } else {
                    app.on_update(update);
                    updated = true;
                }
            }
            if updated && app.session.is_some() {
                app.render_session(false);
            }
        }
        for mode in Mode::ALL {
            if app.shortcuts[mode.index()] {
                let _ = unsafe { UnregisterHotKey(window, mode.id()) };
            }
        }
        if let Some(mut child) = app.settings_process.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        Ok(())
    }

    fn register_shortcuts(&mut self, announce_ready: bool) {
        if self.shortcut_capture {
            return;
        }
        self.register_missing_shortcuts();
        let mut conflicts = Vec::new();
        for mode in Mode::ALL {
            if !self.shortcuts[mode.index()] {
                conflicts.push(mode.shortcut(&self.settings.preferences).label());
            }
        }
        if !conflicts.is_empty() {
            self.retry_registration();
            self.status(
                "Shortcut unavailable",
                &format!("{} in use by another app.", conflicts.join(" and ")),
            );
        } else if announce_ready {
            self.status(
                "Wispr Broke",
                &format!(
                    "{}  Dictate    {}  Clean up    {}  Selection",
                    self.settings.preferences.transcribe_shortcut.label(),
                    self.settings.preferences.cleanup_shortcut.label(),
                    self.settings.preferences.selection_cleanup_shortcut.label()
                ),
            );
        }
    }

    fn retry_registration(&self) {
        unsafe {
            SetTimer(self.window, REGISTRATION_TIMER, 2000, None);
        }
    }

    fn register_missing_shortcuts(&mut self) {
        for mode in Mode::ALL {
            let registered = &mut self.shortcuts[mode.index()];
            if !*registered {
                *registered = mode
                    .register(self.window, &self.settings.preferences)
                    .is_ok();
            }
        }
    }

    fn unregister_shortcuts(&mut self) {
        for mode in Mode::ALL {
            let _ = unsafe { UnregisterHotKey(self.window, mode.id()) };
            self.shortcuts[mode.index()] = false;
        }
    }

    fn settings_owns_window(&self, window: HWND) -> bool {
        let mut process_id = 0;
        unsafe { GetWindowThreadProcessId(window, Some(&mut process_id)) };
        self.settings_process
            .as_ref()
            .is_some_and(|child| child.id() == process_id)
    }

    fn capture_settings_shortcut(&mut self, owner: HWND, active: bool) {
        if !self.settings_owns_window(owner)
            || (active && !self.settings_owns_window(unsafe { GetForegroundWindow() }))
        {
            return;
        }
        self.shortcut_capture = active;
        if active {
            self.unregister_shortcuts();
        } else {
            self.register_shortcuts(false);
        }
    }

    fn open_settings(&mut self) {
        let active = self.session.is_some() || self.insert.is_some();
        if self.settings_process.is_some() {
            settings_app::show(active);
            return;
        }
        if !active {
            self.stop_timer(STATUS_TIMER);
            notch::hide(self.window);
        }

        match env::current_exe().and_then(|executable| {
            let mut command = std::process::Command::new(executable);
            command.arg("--settings-webview");
            if active {
                command.arg("--no-activate");
            }
            command.spawn()
        }) {
            Ok(child) => {
                self.settings_process = Some(child);
                unsafe {
                    SetTimer(self.window, SETTINGS_TIMER, 250, None);
                }
            }
            Err(error) => {
                notch::message(&format!("Could not open Settings: {error}"));
                self.register_shortcuts(false);
            }
        }
    }

    fn watch_settings(&mut self) {
        let exited = self
            .settings_process
            .as_mut()
            .is_some_and(|child| child.try_wait().is_ok_and(|status| status.is_some()));
        if exited {
            self.shortcut_capture = false;
            self.settings_process = None;
            self.stop_timer(SETTINGS_TIMER);
            self.reload_settings();
            self.register_shortcuts(false);
        } else if self.shortcut_capture
            && !self.settings_owns_window(unsafe { GetForegroundWindow() })
        {
            self.shortcut_capture = false;
            self.register_shortcuts(false);
        }
    }

    fn reload_settings(&mut self) {
        corrections::observer::cancel();
        match Settings::load() {
            Ok(settings) => {
                let shortcuts_changed = Mode::ALL.into_iter().any(|mode| {
                    mode.shortcut(&self.settings.preferences)
                        != mode.shortcut(&settings.preferences)
                });
                if shortcuts_changed {
                    self.unregister_shortcuts();
                }
                let previous = std::mem::replace(&mut self.settings, settings);
                self.configure_engines(Some(&previous));
                if self.session.is_some()
                    && (previous.preferences.overlay != self.settings.preferences.overlay
                        || previous.preferences.overlay_position
                            != self.settings.preferences.overlay_position)
                {
                    if self.settings.preferences.overlay == preferences::OverlayMode::Hidden {
                        notch::hide(self.window);
                    } else {
                        self.render_session(false);
                    }
                }
                if shortcuts_changed {
                    self.register_shortcuts(false);
                }
            }
            Err(error) => {
                logging::error(&format!("Reload settings: {error:#}"));
                return;
            }
        }
        if let Err(error) = self.update_tray() {
            logging::error(&format!("Update tray: {error:#}"));
        }
    }

    fn update_tray(&mut self) -> Result<()> {
        if self.settings.preferences.show_tray_icon {
            if self.tray.is_none() {
                self.tray =
                    Some(Tray::add(self.window).inspect_err(|_| self.retry_registration())?);
            }
        } else {
            self.tray = None;
        }
        Ok(())
    }

    fn configure_engines(&self, previous: Option<&Settings>) {
        notch::set_transparency(self.settings.preferences.notch_transparency);
        notch::set_position(self.settings.preferences.overlay_position);
        let policy = self.settings.preferences.model_policy();
        let prior = previous.map(|s| s.preferences.model_policy());
        let model = self.settings.speech_path();
        let speech_changed = previous.is_none_or(|s| s.speech_path() != model);
        if speech_changed || prior != Some(policy) {
            self.speech.configure(policy.speech_seconds, speech_changed);
            if model.is_file()
                && policy.preload_speech
                && (speech_changed || prior.is_some_and(|p| !p.preload_speech))
            {
                self.speech.warm(self.assets.worker.clone(), model);
            }
        }
        let cleanup_changed = previous.is_none_or(|s| {
            s.enhancer_model != self.settings.enhancer_model
                || s.llama_server != self.settings.llama_server
                || s.preferences.cleanup_mode != self.settings.preferences.cleanup_mode
        });
        if cleanup_changed || prior != Some(policy) {
            self.cleanup
                .configure(policy.cleanup_seconds, cleanup_changed);
            if policy.preload_cleanup
                && (cleanup_changed || prior.is_some_and(|p| !p.preload_cleanup))
            {
                self.cleanup.warm(Enhancer::configured(&self.settings));
            }
        }
    }

    fn start(&mut self, mode: Mode, pressed_at: u32) {
        corrections::observer::cancel();
        let key = mode.shortcut(&self.settings.preferences).key;
        if !self.presses.press(key, pressed_at) {
            return;
        }
        // Windows can drop the low-level hook. Check only latched keys and
        // keep checking after a session ends if the user is still holding one.
        unsafe {
            SetTimer(self.window, RELEASE_TIMER, 50, None);
        }
        if self.session.is_some() {
            if mode != Mode::Selection {
                self.stop_recording();
            }
            return;
        }
        if self.insert.is_some() {
            return;
        }
        if mode == Mode::Selection && !self.settings.llama_server.is_file() {
            self.status("Download llama.cpp", "Settings > Models > Cleanup");
            return;
        }
        let model = self.settings.speech_path();
        if mode != Mode::Selection && !model.is_file() {
            self.status("Speech model needed", "Choose a speech model in Settings.");
            return;
        }
        self.stop_timer(STATUS_TIMER);
        let cancel = &self.settings.preferences.cancel_shortcut;
        if unsafe {
            RegisterHotKey(
                self.window,
                CANCEL_HOTKEY,
                HOT_KEY_MODIFIERS(cancel.modifiers) | MOD_NOREPEAT,
                u32::from(cancel.key),
            )
        }
        .is_err()
        {
            self.status(
                "Cancel shortcut unavailable",
                &format!("{} is in use by another app.", cancel.label()),
            );
            return;
        }
        self.next_session += 1;
        let target = Focus::current();
        if mode == Mode::Selection {
            self.start_selection(target, key);
            return;
        }
        match begin_session(
            self.window,
            SessionConfig {
                settings: &self.settings,
                worker: self.assets.worker.clone(),
                model,
                speech: self.speech.clone(),
                cleanup: self.cleanup.clone(),
            },
            &self.sender,
            target,
            (
                mode,
                if self.settings.preferences.shortcut_behavior
                    == preferences::ShortcutBehavior::Toggle
                {
                    Activation::Latched
                } else {
                    Activation::Pressed(pressed_at)
                },
                self.next_session,
            ),
        ) {
            Ok(session) => {
                self.session = Some(session);
                self.render_session(true);
            }
            Err(error) => {
                let _ = unsafe { UnregisterHotKey(self.window, CANCEL_HOTKEY) };
                self.status("Could not start dictation", &error.to_string());
            }
        }
    }

    fn start_selection(&mut self, target: Option<Focus>, trigger: u16) {
        corrections::observer::cancel();
        let generation = shortcut_input::generation();
        let result = (|| -> Result<Session> {
            let target = target.context(selection::TextIssue::Unavailable)?;
            let enhancer = Enhancer::configured(&self.settings);
            settings::validate_file(&enhancer.model, "gguf", "Cleanup model")?;
            settings::validate_file(&enhancer.server, "exe", "llama-server")?;
            let cancelled = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let worker_cancelled = cancelled.clone();
            let stop = Arc::new(audio::Event::new()?);
            let origin = target.identity();
            let window = self.window.0 as usize;
            let id = self.next_session;
            let sender = self.sender.clone();
            let cleanup = self.cleanup.clone();
            cleanup.warm(enhancer.clone());
            thread::Builder::new()
                .name("selection-cleanup".into())
                .spawn(move || {
                    let result = selection::run(
                        origin,
                        trigger,
                        generation,
                        &worker_cancelled,
                        |raw| post(window, &sender, id, Update::Enhancing(raw.to_owned())),
                        |raw| {
                            let previews = sender.clone();
                            cleanup.run(enhancer, raw.to_owned(), move |text| {
                                post(
                                    window,
                                    &previews,
                                    id,
                                    Update::CleanupPartial(text.to_owned()),
                                )
                            })
                        },
                    );
                    post(window, &sender, id, Update::SelectionFinished(result));
                })?;
            Ok(Session {
                id,
                stop,
                mode: Mode::Selection,
                target: Some(target),
                editable: None,
                cleanup_raw: Some(String::new()),
                live: Preview::default(),
                levels: [0.0; notch::WAVEFORM_BARS],
                activation: Activation::Finished,
                selection_cancel: Some(cancelled),
            })
        })();
        match result {
            Ok(session) => {
                self.session = Some(session);
                self.render_session(true);
            }
            Err(error) => {
                let _ = unsafe { UnregisterHotKey(self.window, CANCEL_HOTKEY) };
                self.status(
                    selection::failure_message(&error, "Cleanup unavailable"),
                    "",
                );
            }
        }
    }

    fn finish_selection(&mut self, result: Result<selection::Outcome>) {
        let target = self.session.as_ref().and_then(|session| session.target);
        self.session = None;
        let _ = unsafe { UnregisterHotKey(self.window, CANCEL_HOTKEY) };
        match result {
            Ok(outcome) => {
                self.last_text = outcome.text;
                self.enhancement_error = None;
                let target = target.filter(|_| {
                    outcome.can_replace && outcome.generation == shortcut_input::generation()
                });
                self.deliver_output(target, true);
            }
            Err(error) => {
                logging::error(&format!("Selection cleanup: {error:#}"));
                self.status(selection::failure_message(&error, "Cleanup failed"), "");
            }
        }
    }

    fn shortcut_released(&mut self, key: u16, timestamp: u32) {
        let was_pressed = !self.presses.is_empty();
        self.presses.release(key, timestamp);
        if was_pressed && self.presses.is_empty() {
            self.stop_timer(RELEASE_TIMER);
        }
        let Some(session) = self.session.as_mut() else {
            return;
        };
        let Activation::Pressed(pressed_at) = session.activation else {
            return;
        };
        if !shortcut_input::after(timestamp, pressed_at)
            || !session
                .mode
                .shortcut(&self.settings.preferences)
                .contains_key(key)
        {
            return;
        }
        let next =
            if self.settings.preferences.shortcut_behavior == preferences::ShortcutBehavior::Hold {
                Activation::Finished
            } else {
                session.activation.released(timestamp)
            };
        if next == Activation::Finished {
            self.stop_recording();
        } else {
            session.activation = next;
            self.render_session(false);
        }
    }

    fn stop_recording(&mut self) {
        let Some(session) = self.session.as_ref() else {
            return;
        };
        if session.activation.recording() {
            session.stop.signal();
            self.recording_ended();
        }
    }

    fn cancel_session(&mut self) {
        if self.session.take().is_some() {
            let _ = unsafe { UnregisterHotKey(self.window, CANCEL_HOTKEY) };
            self.status("Cancelled", "");
        }
    }

    fn recording_ended(&mut self) {
        if let Some(session) = self.session.as_mut() {
            session.activation = Activation::Finished;
        }
        self.render_session(false);
    }

    fn on_update(&mut self, update: Update) {
        let Some(session) = self.session.as_mut() else {
            return;
        };
        match update {
            Update::Spectrum(_) => unreachable!("handled directly by the meter"),
            Update::Partial(preview) => {
                session.live = preview;
            }
            Update::CleanupPartial(cleaned) => {
                if let Some(raw) = &session.cleanup_raw {
                    session.live = Preview::cleanup(raw, &cleaned);
                }
            }
            Update::RecordingEnded => self.recording_ended(),
            Update::Enhancing(text) => {
                session.live = Preview::cleanup(&text, "");
                session.cleanup_raw = Some(text);
            }
            Update::SelectionFinished(result) => self.finish_selection(result),
            Update::Finished(result) => {
                let target = session.target;
                let enhanced = session.mode == Mode::Enhance;
                let editable = session.editable.take();
                self.session = None;
                let _ = unsafe { UnregisterHotKey(self.window, CANCEL_HOTKEY) };
                match result {
                    Ok(transcript) if transcript.text.is_empty() => {
                        notch::hide(self.window);
                    }
                    Ok(mut transcript) => {
                        if self.settings.preferences.append_trailing_space
                            && !transcript.text.ends_with(char::is_whitespace)
                        {
                            transcript.text.push(' ');
                        }
                        let root = self.settings.root.clone();
                        let limit = self.settings.preferences.history_limit;
                        let text = transcript.text.clone();
                        let original = transcript.original;
                        let audio = transcript.audio;
                        self.last_text = transcript.text;
                        self.enhancement_error = transcript.enhancement_error;
                        if let (Some(target), Some(editable)) = (target, editable) {
                            self.insert = Some(PendingInsertion {
                                target,
                                deadline: Instant::now() + Duration::from_secs(1),
                                editable,
                            });
                            self.try_insert();
                            if self.insert.is_some() {
                                unsafe {
                                    SetTimer(self.window, INSERT_TIMER, 10, None);
                                }
                            }
                        } else {
                            self.deliver_text(None);
                        }
                        if limit > 0
                            && let Err(error) = thread::Builder::new()
                                .name("save-recording".into())
                                .spawn(move || {
                                    if let Err(error) = history::record(
                                        &root, limit, &text, &original, &audio, enhanced,
                                    ) {
                                        logging::error(&format!("Save history: {error:#}"));
                                    }
                                })
                        {
                            logging::error(&format!("Start history writer: {error:#}"));
                        }
                    }
                    Err(error) => self.status("Dictation failed", &format!("{error:#}")),
                }
            }
        }
    }

    fn try_insert(&mut self) {
        let Some(pending) = self.insert.as_ref() else {
            return;
        };
        // Native edit controls can replace the selection in one message.
        // This does not synthesize keys, so it is safe before Ctrl+Space is
        // released. Keep the usual release guard for paste and auto-submit.
        if self.settings.preferences.paste_method == preferences::PasteMethod::Direct
            && self.settings.preferences.auto_submit == preferences::AutoSubmit::Off
            && !self.last_text.contains(['\r', '\n'])
            && let Some(inserted) = pending.target.replace_native_edit(&self.last_text)
        {
            let target = pending.target;
            self.insert = None;
            self.stop_timer(INSERT_TIMER);
            if inserted {
                self.output_status(true, Some(target), false);
            } else {
                // Never retry a timed-out cross-process edit: it may have landed.
                self.deliver_text(None);
            }
            return;
        }
        if (desktop::modifiers_down() || desktop::key_down(VK_SPACE))
            && Instant::now() < pending.deadline
        {
            return;
        }
        let editable = match pending.editable.try_recv() {
            Ok(editable) => editable,
            Err(mpsc::TryRecvError::Empty) if Instant::now() < pending.deadline => return,
            Err(_) => false,
        };
        let target = editable.then_some(pending.target);
        self.insert = None;
        self.stop_timer(INSERT_TIMER);
        self.deliver_text(target);
    }

    fn deliver_text(&mut self, target: Option<Focus>) {
        self.deliver_output(target, false);
    }

    fn deliver_output(&mut self, target: Option<Focus>, selection: bool) {
        // Complete any earlier paste restoration before starting a new delivery.
        if let Some(pending) = self.clipboard_restore.as_mut() {
            pending.after = Instant::now();
        }
        self.restore_clipboard();
        // Paste multiline dictation as one block. Synthetic line feeds may be
        // dropped or interpreted as submit by the focused application.
        let multiline = !selection && self.last_text.contains(['\r', '\n']);
        let direct = target.filter(|_| !multiline).and_then(|target| {
            if selection {
                target.replace_selection_direct(&self.last_text)
            } else if self.settings.preferences.paste_method == preferences::PasteMethod::Direct {
                Some(target.insert(&self.last_text))
            } else {
                None
            }
        });
        if direct == Some(true) {
            self.output_status(true, target, selection);
            return;
        }
        let paste_target = target.filter(|_| direct.is_none());
        let backup = paste_target.and_then(|_| match desktop::ClipboardBackup::capture() {
            Ok(backup) => Some(backup),
            Err(error) => {
                logging::error(&format!("Snapshot clipboard: {error:#}"));
                None
            }
        });
        if !multiline
            && paste_target.is_some()
            && backup.is_none()
            && paste_target.is_some_and(|target| target.insert(&self.last_text))
        {
            self.output_status(true, target, selection);
            return;
        }
        match desktop::copy_text(self.window, &self.last_text) {
            Ok(()) => {
                let inserted = backup.is_some() && paste_target.is_some_and(Focus::paste);
                if inserted && let Some(backup) = backup {
                    let sequence = unsafe {
                        windows::Win32::System::DataExchange::GetClipboardSequenceNumber()
                    };
                    let verification = desktop::verify_insertion(
                        paste_target.unwrap().identity(),
                        self.last_text.clone(),
                    );
                    self.clipboard_restore = Some(ClipboardRestore {
                        operation: self.next_session,
                        after: Instant::now() + Duration::from_millis(100),
                        deadline: Instant::now() + Duration::from_secs(2),
                        sequence,
                        backup,
                        verification,
                        confirmed: false,
                        target,
                        selection,
                    });
                    unsafe {
                        SetTimer(self.window, RESTORE_TIMER, 50, None);
                    }
                }
                if !inserted {
                    self.output_status(false, target, selection);
                }
            }
            Err(error) => {
                logging::error(&format!("Deliver clipboard: {error:#}"));
                self.status("Clipboard unavailable", "");
            }
        }
    }

    fn output_status(&self, inserted: bool, target: Option<Focus>, selection: bool) {
        if self.session.is_some() {
            return;
        }
        if inserted {
            if !selection {
                if let Some(target) = target {
                    if self.settings.preferences.learn_corrections
                        && self.settings.preferences.auto_submit == preferences::AutoSubmit::Off
                    {
                        corrections::observer::start(
                            self.settings.root.clone(),
                            target.identity(),
                            &self.last_text,
                        );
                    }
                    target.submit(self.settings.preferences.auto_submit);
                }
                if let Some(error) = self.enhancement_error.as_deref() {
                    if self.settings.llama_server.is_file() {
                        self.status("Inserted original", error);
                    } else {
                        self.status(
                            "Inserted original",
                            "Download llama.cpp in Models > Cleanup",
                        );
                    }
                    return;
                }
            }
            self.status("Inserted", "");
        } else if !selection
            && self.enhancement_error.is_some()
            && !self.settings.llama_server.is_file()
        {
            self.status("Copied original", "Download llama.cpp in Models > Cleanup");
        } else {
            self.status("Copied", "");
        }
    }

    fn restore_clipboard(&mut self) {
        let Some(mut pending) = self.clipboard_restore.take() else {
            return;
        };
        let current = unsafe { windows::Win32::System::DataExchange::GetClipboardSequenceNumber() };
        if current != pending.sequence {
            self.stop_timer(RESTORE_TIMER);
            if pending.operation == self.next_session
                && self.session.is_none()
                && self.insert.is_none()
            {
                notch::hide(self.window);
            }
            return;
        }
        if Instant::now() < pending.after {
            self.clipboard_restore = Some(pending);
            return;
        }
        if !pending.confirmed {
            match pending.verification.try_recv() {
                Ok(true) => {
                    pending.confirmed = true;
                    if pending.operation == self.next_session {
                        self.output_status(true, pending.target, pending.selection);
                    }
                }
                Err(mpsc::TryRecvError::Empty) if Instant::now() < pending.deadline => {
                    self.clipboard_restore = Some(pending);
                    return;
                }
                _ => {
                    self.stop_timer(RESTORE_TIMER);
                    if pending.operation == self.next_session {
                        self.output_status(false, pending.target, pending.selection);
                    }
                    return;
                }
            }
        }
        match pending.backup.try_restore(self.window) {
            Ok(false) => {
                self.clipboard_restore = Some(pending);
            }
            result => {
                self.stop_timer(RESTORE_TIMER);
                if let Err(error) = result {
                    logging::error(&format!("Restore clipboard: {error:#}"));
                }
            }
        }
    }

    fn render_session(&self, reposition: bool) {
        if self.settings.preferences.overlay == preferences::OverlayMode::Hidden {
            return;
        }
        let Some(session) = self.session.as_ref() else {
            return;
        };
        let phase = if session.activation.recording() {
            Phase::Listening
        } else if session.cleanup_raw.is_some() {
            Phase::Cleaning
        } else {
            Phase::Working
        };
        let transcript = (self.settings.preferences.overlay == preferences::OverlayMode::Live
            && !session.live.is_empty())
        .then(|| session.live.clone());
        let anchor = session.target.map(|focus| focus.window).unwrap_or_default();
        notch::show(
            self.window,
            anchor,
            Display {
                phase,
                label: String::new(),
                detail: String::new(),
                transcript,
                levels: session.levels,
            },
            reposition,
        );
    }

    fn status(&self, label: &str, detail: &str) {
        if self.settings.preferences.overlay == preferences::OverlayMode::Hidden {
            return;
        }
        let anchor = unsafe { GetForegroundWindow() };
        notch::show(
            self.window,
            anchor,
            Display {
                phase: if matches!(label, "Inserted" | "Copied") {
                    Phase::Success
                } else {
                    Phase::Status
                },
                label: label.into(),
                detail: detail.into(),
                transcript: None,
                levels: [0.0; notch::WAVEFORM_BARS],
            },
            false,
        );
        let duration = match (label, detail.is_empty()) {
            ("Cancelled", true) => 400,
            ("No text selected" | "No text available", true) => 900,
            ("Inserted" | "Copied", true) => 650,
            _ => 4_000,
        };
        unsafe {
            SetTimer(self.window, STATUS_TIMER, duration, None);
        }
    }

    fn stop_timer(&self, timer: usize) {
        let _ = unsafe { KillTimer(self.window, timer) };
    }

    fn tray_menu(&mut self) -> Result<bool> {
        const COPY: usize = 1;
        const QUIT: usize = 2;
        const SETTINGS: usize = 3;
        let command = unsafe {
            let menu = CreatePopupMenu()?;
            let result = (|| -> Result<i32> {
                let copy_flags = if self.last_text.is_empty() {
                    MF_STRING | MF_GRAYED
                } else {
                    MF_STRING
                };
                let settings_flags = if self.session.is_some() || self.insert.is_some() {
                    MF_STRING | MF_GRAYED
                } else {
                    MF_STRING
                };
                AppendMenuW(menu, settings_flags, SETTINGS, w!("Settings…"))?;
                AppendMenuW(menu, copy_flags, COPY, w!("Copy last text"))?;
                AppendMenuW(menu, MF_SEPARATOR, 0, None)?;
                AppendMenuW(menu, MF_STRING, QUIT, w!("Quit Wispr Broke"))?;
                let mut point = POINT::default();
                GetCursorPos(&mut point)?;
                let _ = SetForegroundWindow(self.window);
                Ok(TrackPopupMenu(
                    menu,
                    TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
                    point.x,
                    point.y,
                    0,
                    self.window,
                    None,
                )
                .0)
            })();
            let _ = DestroyMenu(menu);
            let _ = PostMessageW(self.window, WM_NULL, WPARAM(0), LPARAM(0));
            result?
        };
        if command == SETTINGS as i32 {
            self.open_settings();
        } else if command == COPY as i32 && !self.last_text.is_empty() {
            match desktop::copy_text(self.window, &self.last_text) {
                Ok(()) => self.status("Copied", ""),
                Err(error) => self.status("Clipboard unavailable", &error.to_string()),
            }
        }
        Ok(command == QUIT as i32)
    }
}

struct Instance(HANDLE);

impl Instance {
    fn acquire() -> Result<Option<Self>> {
        unsafe {
            let handle = CreateMutexW(None, false, w!(r"Local\WisprBroke.DesktopInstance"))?;
            let existed = GetLastError() == ERROR_ALREADY_EXISTS;
            let instance = Self(handle);
            Ok((!existed).then_some(instance))
        }
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

struct Tray(NOTIFYICONDATAW, Option<HICON>);

impl Tray {
    fn add(window: HWND) -> Result<Self> {
        let dpi = unsafe { windows::Win32::UI::HiDpi::GetDpiForSystem() };
        let custom = app_icon::load(dpi, SM_CXSMICON).ok();
        let image = match custom {
            Some(icon) => icon,
            None => unsafe { LoadIconW(None, IDI_APPLICATION)? },
        };
        let mut icon = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: window,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: TRAY_EVENT,
            hIcon: image,
            ..Default::default()
        };
        for (dst, src) in icon
            .szTip
            .iter_mut()
            .zip("Wispr Broke · Ctrl+Space".encode_utf16())
        {
            *dst = src;
        }
        let tray = Self(icon, custom);
        ensure!(
            unsafe { Shell_NotifyIconW(NIM_ADD, &tray.0) }.as_bool(),
            "Could not create the Wispr Broke tray icon."
        );
        Ok(tray)
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &self.0) };
        if let Some(icon) = self.1 {
            let _ = unsafe { DestroyIcon(icon) };
        }
    }
}

fn begin_session(
    window: HWND,
    config: SessionConfig<'_>,
    notify: &mpsc::Sender<(u64, Update)>,
    target: Option<Focus>,
    (mode, activation, id): (Mode, Activation, u64),
) -> Result<Session> {
    let SessionConfig {
        settings,
        worker,
        model,
        speech: speech_service,
        cleanup: cleanup_service,
    } = config;
    let stop = Arc::new(audio::Event::new()?);
    let (audio_tx, audio_rx) = mpsc::channel();
    let event_window = window.0 as usize;
    let capture_notify = notify.clone();
    let capture_preferences = audio::CaptureOptions::from(&settings.preferences);
    let capture_stop = Arc::clone(&stop);
    let recognize_notify = notify.clone();
    let recognize_stop = Arc::clone(&stop);
    // Open the microphone and load the model in parallel, preserving speech from the first packet.
    let capture = thread::Builder::new()
        .name("dictation-microphone".into())
        .spawn(move || {
            audio::capture(
                &capture_stop,
                audio_tx,
                capture_preferences,
                |bands| post(event_window, &capture_notify, id, Update::Spectrum(bands)),
                || post(event_window, &capture_notify, id, Update::RecordingEnded),
            )
        })?;
    let settings = settings.clone();
    let editable = target.map(|_| desktop::probe_editable_focus());
    let speech = thread::Builder::new()
        .name("dictation-recognition".into())
        .spawn(move || {
            // Resolve optional executables off the UI thread so the notch can
            // open while the mic and cleanup engine are starting.
            let enhancer = (mode == Mode::Enhance).then(|| Enhancer::configured(&settings));
            if let Some(config) = &enhancer {
                cleanup_service.warm(config.clone());
            }
            let preferences = settings.preferences;
            let formatter = voice_commands::Formatter::for_dictation(&preferences, &settings.root);
            let live = formatter.clone();
            let preview_notify = recognize_notify.clone();
            let lookahead = enhancer::Lookahead::default();
            let tentative = lookahead.clone();
            let preview_engine = enhancer.clone();
            let preview_service = cleanup_service.clone();
            let result = speech_service.run(
                worker,
                model,
                engine::live_packets(audio_rx),
                preferences,
                move |text| {
                    let preview = live.preview(text);
                    if let Some(config) = &preview_engine {
                        let raw = format!("{}{}", preview.settled, preview.pending);
                        tentative.update(&preview_service, config, raw, preview.pending.is_empty());
                    }
                    post(event_window, &preview_notify, id, Update::Partial(preview))
                },
            );
            recognize_stop.signal();
            let result = match capture.join() {
                Ok(captured) => captured.and(result),
                Err(_) => Err(anyhow::anyhow!(
                    "The microphone thread stopped unexpectedly."
                )),
            };
            let transcript = result.map(|recognized| {
                let engine::Recognition { text, audio } = recognized;
                let original = text;
                let formatted = formatter.finish(&original);
                let text = formatted.text.clone();
                let Some(enhancer) =
                    enhancer.filter(|_| !text.trim().is_empty() && !formatted.literal_only())
                else {
                    return Transcript {
                        text,
                        enhancement_error: None,
                        original,
                        audio,
                    };
                };
                post(
                    event_window,
                    &recognize_notify,
                    id,
                    Update::Enhancing(text.clone()),
                );
                let cleanup_notify = recognize_notify.clone();
                let protect_commands = formatted.commanded;
                let publish = move |preview: &str| {
                    if protect_commands {
                        return;
                    }
                    post(
                        event_window,
                        &cleanup_notify,
                        id,
                        Update::CleanupPartial(preview.to_owned()),
                    );
                };
                let result = match lookahead.finish(&text, publish.clone()) {
                    Some(cleaned) => Ok(cleaned),
                    None => cleanup_service.complete(&lookahead, enhancer, text.clone(), publish),
                };
                match result {
                    Ok(cleaned) => Transcript {
                        // Preserve literal URLs, addresses and custom formatting if the model rewrites them.
                        text: if formatted.accepts(&cleaned) {
                            cleaned
                        } else {
                            text
                        },
                        enhancement_error: None,
                        original,
                        audio,
                    },
                    Err(error) => Transcript {
                        text,
                        enhancement_error: Some(error.to_string()),
                        original,
                        audio,
                    },
                }
            });
            post(
                event_window,
                &recognize_notify,
                id,
                Update::Finished(transcript),
            );
        });
    if let Err(error) = speech {
        stop.signal();
        return Err(error.into());
    }
    Ok(Session {
        id,
        stop,
        mode,
        cleanup_raw: None,
        target,
        editable,
        live: Preview::default(),
        levels: [0.0; notch::WAVEFORM_BARS],
        activation,
        selection_cancel: None,
    })
}

fn recognize(
    worker: &Path,
    model: &Path,
    packets: impl IntoIterator<Item = audio::AudioPacket>,
    update: impl FnMut(Preview),
) -> Result<String> {
    let (mut engine, streaming) = Engine::open(worker, model)?;
    engine.transcribe(streaming, packets, update)
}

fn post(window: usize, sender: &mpsc::Sender<(u64, Update)>, id: u64, update: Update) {
    if sender.send((id, update)).is_ok() {
        let _ =
            unsafe { PostMessageW(HWND(window as *mut _), SESSION_EVENT, WPARAM(0), LPARAM(0)) };
    }
}
