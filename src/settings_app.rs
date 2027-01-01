#[path = "meetings/mod.rs"]
mod meetings;
use crate::{
    audio, engine, history, integration, models, preferences::Preferences, settings::Settings,
};
#[cfg(windows)]
use crate::{desktop, enhancer};
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};
use tauri::Manager;
#[cfg(windows)]
use windows::{
    Win32::{Foundation::*, UI::WindowsAndMessaging::*},
    core::w,
};

struct Backend {
    meetings: meetings::Manager,
    smoke: bool,
    ready: AtomicBool,
    settings: Mutex<Settings>,
    #[cfg(windows)]
    updater: crate::updater::Updater,
    download: Mutex<Option<(models::Kind, models::Download)>>,
    speech: engine::Service,
    #[cfg(windows)]
    cleanup: enhancer::Service,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Draft {
    preferences: Preferences,
    speech_model: PathBuf,
    enhancer_model: PathBuf,
    llama_server: PathBuf,
}

#[cfg(windows)]
fn show_without_activation(window: HWND) {
    unsafe {
        let _ = ShowWindow(
            window,
            if IsIconic(window).as_bool() {
                SW_SHOWNOACTIVATE
            } else {
                SW_SHOWNA
            },
        );
        let _ = SetWindowPos(
            window,
            HWND_TOP,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

#[cfg(windows)]
pub fn show(preserve_focus: bool) {
    unsafe {
        if let Ok(window) = FindWindowW(None, w!("Wispr Broke · Settings")) {
            if preserve_focus {
                show_without_activation(window);
                return;
            }
            let _ = ShowWindow(window, SW_RESTORE);
            let _ = SetForegroundWindow(window);
        }
    }
}

#[cfg(windows)]
fn notify_engine() {
    unsafe {
        if let Ok(window) = FindWindowW(w!("WisprBroke.NativeNotch"), None) {
            let _ = PostMessageW(window, crate::SETTINGS_CHANGED, WPARAM(0), LPARAM(0));
        }
    }
}

pub fn run(smoke: bool, preserve_focus: bool) -> Result<()> {
    ensure!(
        !smoke || !tauri::is_dev(),
        "The Settings check requires an embedded-assets build."
    );
    let backend = Arc::new(Backend {
        meetings: Default::default(),
        smoke,
        ready: AtomicBool::new(false),
        settings: Mutex::new(Settings::load()?),
        download: Mutex::new(None),
        #[cfg(windows)]
        updater: Default::default(),
        speech: engine::Service::start()?,
        #[cfg(windows)]
        cleanup: enhancer::Service::start()?,
    });
    let mut context = tauri::generate_context!();
    if smoke || preserve_focus {
        for window in &mut context.config_mut().app.windows {
            window.visible = false;
            window.focus = false;
        }
    }
    let watchdog_backend = Arc::clone(&backend);
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(Arc::clone(&backend))
        .on_window_event(|window, event| {
            if window.label() == "settings"
                && let tauri::WindowEvent::CloseRequested { api, .. } = event
                && window.state::<Arc<Backend>>().meetings.busy()
            {
                api.prevent_close();
                let _ = window.minimize();
            }
        })
        .setup(move |app| {
            #[cfg(windows)]
            if let Some(window) = app.get_webview_window("settings") {
                let hwnd = HWND(window.hwnd()?.0);
                crate::app_icon::attach(&window, hwnd);
                if preserve_focus && !smoke {
                    show_without_activation(hwnd);
                }
            }
            if smoke {
                let handle = app.handle().clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(20));
                    if !watchdog_backend.ready.load(Ordering::Acquire) {
                        eprintln!("Embedded Settings did not become ready within 20 seconds.");
                        handle.exit(1);
                    }
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![settings_request])
        .run(context)?;
    ensure!(
        !smoke || backend.ready.load(Ordering::Acquire),
        "Embedded Settings failed to initialize."
    );
    Ok(())
}

#[tauri::command]
async fn settings_request(
    action: String,
    payload: Value,
    window: tauri::WebviewWindow,
    state: tauri::State<'_, Arc<Backend>>,
) -> std::result::Result<Value, String> {
    if action.starts_with("meeting_")
        || (action == "refresh_catalog" && payload["kind"] == "meetings")
    {
        return Err("Meeting notes are coming soon.".into());
    }
    let backend = Arc::clone(state.inner());
    if window.label() == "meeting-live" {
        if action == "meeting_popup_close" {
            window.destroy().map_err(|e| e.to_string())?;
            return Ok(Value::Null);
        }
        if !matches!(
            action.as_str(),
            "meeting_read" | "meeting_status" | "meeting_control"
        ) {
            return Err("Unavailable in transcript view.".into());
        }
    }
    if action == "meeting_popup" {
        if let Some(popup) = window.get_webview_window("meeting-live") {
            popup.show().map_err(|e| e.to_string())?;
            let _ = popup.unminimize();
        } else {
            tauri::WebviewWindowBuilder::new(
                window.app_handle(),
                "meeting-live",
                tauri::WebviewUrl::App("index.html".into()),
            )
            .title("Wispr Broke - Live transcript")
            .inner_size(334., 474.)
            .min_inner_size(300., 300.)
            .position(20., 120.)
            .always_on_top(true)
            .focused(false)
            .build()
            .map_err(|e| e.to_string())?;
        }
        return Ok(Value::Null);
    }
    if action == "ui_ready" {
        if backend.smoke {
            backend.ready.store(true, Ordering::Release);
            println!("Embedded Settings and Rust IPC check passed.");
            window.app_handle().exit(0);
        }
        return Ok(Value::Null);
    }
    #[cfg(windows)]
    let owner = window.hwnd().map_err(|error| error.to_string())?.0 as usize;
    #[cfg(unix)]
    let owner = 0;
    tauri::async_runtime::spawn_blocking(move || request(&backend, &action, payload, owner))
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| format!("{error:#}"))
}

fn open(owner: usize, target: &str) -> Result<()> {
    #[cfg(windows)]
    {
        integration::open(HWND(owner as *mut _), target)
    }
    #[cfg(unix)]
    {
        let _ = owner;
        crate::platform::open(target)
    }
}

fn kind(payload: &Value) -> Result<models::Kind> {
    match payload["kind"].as_str() {
        Some("speech") => Ok(models::Kind::Speech),
        Some("cleanup") => Ok(models::Kind::Cleanup),
        _ => bail!("Choose Transcriber or Cleanup."),
    }
}

fn snapshot(settings: &Settings) -> Value {
    #[cfg(windows)]
    let engines = json!({"cpu":models::runtime::installed(&settings.root,"cpu"),"gpu":models::runtime::installed(&settings.root,"gpu")});
    #[cfg(unix)]
    let engines = Value::Null;
    json!({
        "platform":std::env::consts::OS,
        "speechLanguages": models::speech_languages(&settings.root),
        "engines":engines,
        "preferences": settings.preferences, "speechModel": settings.speech_model,
        "enhancerModel": settings.enhancer_model, "llamaServer": settings.llama_server,
        "root": settings.root, "logs": crate::logging::directory(),
        "version": env!("CARGO_PKG_VERSION"), "systemLight": integration::system_is_light()
    })
}

#[cfg(windows)]
fn resources() -> Value {
    use windows::Win32::{
        Graphics::Dxgi::{CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIFactory1},
        System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
    };
    let mut memory = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    let mut gpu = None;
    // Only query device capacity. The settings process does not own the inference contexts.
    unsafe {
        if GlobalMemoryStatusEx(&mut memory).is_err() {
            return Value::Null;
        }
        if let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() {
            gpu=(0..).map_while(|i|factory.EnumAdapters1(i).ok())
                .filter_map(|adapter|adapter.GetDesc1().ok())
                .filter(|d|d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 ==0)
                .max_by_key(|d|d.DedicatedVideoMemory)
                .map(|d|json!({"name":String::from_utf16_lossy(&d.Description).trim_end_matches(char::from(0)), "capacity":d.DedicatedVideoMemory}));
        }
    }
    json!({"total":memory.ullTotalPhys,"available":memory.ullAvailPhys,"gpu":gpu})
}

#[cfg(target_os = "linux")]
fn resources() -> Value {
    let info = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let bytes = |key: &str| {
        info.lines()
            .find_map(|line| line.strip_prefix(key))?
            .split_whitespace()
            .next()?
            .parse::<u64>()
            .ok()?
            .checked_mul(1024)
    };
    json!({"total":bytes("MemTotal:"),"available":bytes("MemAvailable:")})
}

#[cfg(target_os = "macos")]
fn resources() -> Value {
    let total = std::process::Command::new("/usr/sbin/sysctl")
        .args(["-n", "hw.memsize"])
        .output()
        .ok()
        .and_then(|out| {
            String::from_utf8(out.stdout)
                .ok()?
                .trim()
                .parse::<u64>()
                .ok()
        });
    json!({"total":total})
}

fn request(backend: &Backend, action: &str, payload: Value, owner: usize) -> Result<Value> {
    let settings = backend
        .settings
        .lock()
        .map_err(|_| anyhow::anyhow!("Settings are busy."))?
        .clone();
    match action {
        op if op.starts_with("meeting_") => {
            backend
                .meetings
                .request(settings, backend.speech.clone(), op, payload)
        }
        "load" => {
            let mut value = snapshot(&settings);
            value["needsModels"] = json!(settings.needs_models());
            Ok(value)
        }
        "corrections" => crate::corrections::request(&settings.root, &payload),
        "voice_preview" => {
            let text = payload["text"].as_str().context("Enter text to preview.")?;
            ensure!(text.len() <= 8192, "Preview a shorter sentence.");
            let options = serde_json::from_value(payload["options"].clone())?;
            let formatter = crate::voice_commands::Formatter::from_options(
                options,
                &settings.preferences.snippets,
            );
            Ok(json!(formatter.finish(text).text))
        }
        "resources" => Ok(resources()),
        #[cfg(windows)]
        "install_engine" => Ok(json!(models::runtime::install(
            &settings.root,
            payload["backend"].as_str().context("Choose CPU or GPU.")?
        )?)),
        #[cfg(windows)]
        "update_check" => backend.updater.check(),
        #[cfg(windows)]
        "update_download" => backend.updater.download(&settings.root),
        #[cfg(windows)]
        "update_progress" => Ok(backend.updater.progress()),
        #[cfg(windows)]
        "update_cancel" => {
            backend.updater.cancel();
            Ok(Value::Null)
        }
        #[cfg(windows)]
        "update_install" => {
            ensure!(!backend.smoke, "Installation is disabled during checks.");
            ensure!(
                !backend.meetings.busy(),
                "Finish the meeting task before updating."
            );
            let download = backend
                .download
                .lock()
                .map_err(|_| anyhow::anyhow!("Downloads are busy."))?;
            ensure!(
                download.is_none(),
                "Finish the model download before updating."
            );
            let window = unsafe { FindWindowW(w!("WisprBroke.NativeNotch"), None)? };
            ensure!(
                !unsafe { IsWindowVisible(window) }.as_bool(),
                "Wait for the dictation notch to close before installing."
            );
            backend.updater.install(&settings.root, window, owner)?;
            Ok(Value::Null)
        }
        #[cfg(windows)]
        "shortcut_capture" => {
            let active = payload["active"]
                .as_bool()
                .context("Expected shortcut capture state.")?;
            if !backend.smoke {
                unsafe {
                    if let Ok(window) = FindWindowW(w!("WisprBroke.NativeNotch"), None) {
                        PostMessageW(
                            window,
                            crate::SETTINGS_SHORTCUT_CAPTURE,
                            WPARAM(owner),
                            LPARAM(active as isize),
                        )?;
                    }
                }
            }
            Ok(Value::Null)
        }
        #[cfg(unix)]
        "shortcut_capture" => {
            crate::platform::capture_shortcut(payload["active"].as_bool().unwrap_or(false))?;
            Ok(Value::Null)
        }
        "devices" => {
            Ok(json!({"inputs": audio::devices(true)?, "outputs": audio::devices(false)?}))
        }
        "save" => {
            let draft: Draft = serde_json::from_value(payload)?;
            // Only newly selected paths require files to exist. Preferences must still
            // save on first launch or after a previously selected file was moved.
            #[cfg(windows)]
            if draft.speech_model != settings.speech_model
                && draft
                    .speech_model
                    .extension()
                    .is_some_and(|ext| ext == "hindi")
            {
                models::hindi::selected(&settings.root, &draft.speech_model)?;
            } else if draft.speech_model != settings.speech_model {
                crate::settings::validate_file(&draft.speech_model, "gguf", "Speech model")?;
            }
            #[cfg(unix)]
            if draft.speech_model != settings.speech_model {
                crate::settings::validate_file(&draft.speech_model, "gguf", "Speech model")?;
            }
            for (selected, previous, extension, label) in [
                (
                    &draft.enhancer_model,
                    &settings.enhancer_model,
                    "gguf",
                    "Enhancement model",
                ),
                (
                    &draft.llama_server,
                    &settings.llama_server,
                    "exe",
                    "llama-server",
                ),
            ] {
                if selected != previous && !selected.as_os_str().is_empty() {
                    crate::settings::validate_file(selected, extension, label)?;
                }
            }
            let updated = Settings {
                root: settings.root,
                speech_model: draft.speech_model,
                enhancer_model: draft.enhancer_model,
                llama_server: draft.llama_server,
                preferences: draft.preferences,
            };
            updated.save()?;
            *backend
                .settings
                .lock()
                .map_err(|_| anyhow::anyhow!("Settings are busy."))? = updated.clone();
            #[cfg(windows)]
            notify_engine();
            Ok(snapshot(&updated))
        }
        "open" => {
            let target = match payload["target"].as_str() {
                Some("root") => settings.root.display().to_string(),
                Some("logs") => crate::logging::directory().display().to_string(),
                Some("recordings") => history::recordings(&settings.root).display().to_string(),
                Some("creator") => "https://anmxlr.dev".into(),
                Some("releases") => crate::updater::RELEASES.into(),
                Some("source") => "https://github.com/anmxlr/wispr-broke".into(),
                Some("donate") => "https://rzp.io/rzp/TfCONor".into(),
                _ => bail!("Unknown location."),
            };
            if matches!(
                payload["target"].as_str(),
                Some("root" | "logs" | "recordings")
            ) {
                std::fs::create_dir_all(&target)?;
            }
            open(owner, &target)?;
            Ok(Value::Null)
        }
        "history" => Ok(json!(
            history::load(&settings.root)?
                .iter()
                .map(|entry| json!({
                    "entry": entry, "audio": history::audio_path(&settings.root, entry)
                }))
                .collect::<Vec<_>>()
        )),
        "history_copy" | "history_favorite" | "history_delete" | "history_retry" => {
            let id = payload["id"].as_str().context("Choose a recording.")?;
            let mut entry = history::load(&settings.root)?
                .into_iter()
                .find(|entry| entry.id == id)
                .context("Recording no longer exists.")?;
            match action {
                #[cfg(unix)]
                "history_copy" => crate::platform::copy_text(&entry.text)?,
                #[cfg(windows)]
                "history_copy" => desktop::copy_text(HWND(owner as *mut _), &entry.text)?,
                "history_favorite" => {
                    entry.favorite = !entry.favorite;
                    history::update(&settings.root, &entry)?;
                }
                "history_delete" => history::delete(&settings.root, id)?,
                _ => {
                    return transcribe(
                        backend,
                        &settings,
                        &history::audio_path(&settings.root, &entry),
                        Some(entry),
                    );
                }
            }
            Ok(Value::Null)
        }
        "transcribe_file" => transcribe(
            backend,
            &settings,
            Path::new(payload["path"].as_str().context("Choose a WAV file.")?),
            None,
        ),
        "refresh_catalog" => {
            if payload["kind"].as_str() == Some("hindi") {
                #[cfg(windows)]
                {
                    let count = models::hindi::refresh(&settings.root)?;
                    return Ok(json!({"count": count}));
                }
                #[cfg(not(windows))]
                {
                    return Ok(json!({"count": 0}));
                }
            }
            if payload["kind"].as_str() == Some("meetings") {
                let count = meetings::models::refresh(&settings.root)?;
                return Ok(json!({"count": count}));
            }
            let kind = kind(&payload)?;
            let count = models::catalog::refresh(kind, &settings.root)?;
            Ok(json!({"count":count,"speechLanguages":models::speech_languages(&settings.root)}))
        }
        "models" => {
            let kind = kind(&payload)?;
            let configured = if kind == models::Kind::Speech {
                &settings.speech_model
            } else {
                &settings.enhancer_model
            };
            let configured = payload["configured"]
                .as_str()
                .map(Path::new)
                .unwrap_or(configured);
            let library = models::Library::open(kind, &settings.root, configured)?;
            let installed = library.installed();
            let catalog: Vec<_> = library.catalog.iter().enumerate().map(|(index, model)| json!({
                "index": index, "model": model, "sourceUrl": model.source_url(),
                "variants": model.files.iter().map(|file| json!({"sha256":file.sha256,"quant": file.quant, "size": file.size, "path": library.find_variant(file)})).collect::<Vec<_>>()
            })).collect();
            let downloading = backend
                .download
                .lock()
                .map_err(|_| anyhow::anyhow!("Download is busy."))?
                .as_ref()
                .is_some_and(|(active, _)| *active == kind);
            #[cfg(unix)]
            let hindi = Value::Null;
            #[cfg(windows)]
            let hindi = if kind == models::Kind::Speech {
                models::hindi::list(&settings.root)?
            } else {
                Value::Null
            };
            Ok(json!({
                "hindi": hindi, "installed": installed, "catalog": catalog,
                "directory": library.directory, "downloading": downloading
            }))
        }
        "uv_setup" => {
            open(
                owner,
                "https://docs.astral.sh/uv/getting-started/installation/",
            )?;
            Ok(Value::Null)
        }
        #[cfg(windows)]
        "hindi_source" | "hindi_delete" | "hindi_install" => {
            let model = models::hindi::find(
                &settings.root,
                payload["id"].as_str().context("Select a Hindi model.")?,
            )?;
            if action == "hindi_source" {
                integration::open(HWND(owner as *mut _), &model.source())?;
            } else {
                let mut slot = backend
                    .download
                    .lock()
                    .map_err(|_| anyhow::anyhow!("Download is busy."))?;
                ensure!(slot.is_none(), "A download is in progress.");
                if action == "hindi_delete" {
                    model.delete(&settings.root, &settings.speech_model)?;
                } else {
                    *slot = Some((models::Kind::Speech, model.download(&settings.root, &crate::Assets::find()?.worker)?));
                }
            }
            Ok(Value::Null)
        }
        "model_source" => {
            let library = models::Library::open(kind(&payload)?, &settings.root, Path::new(""))?;
            let model = library
                .catalog
                .get(payload["model"].as_u64().context("Choose a model.")? as usize)
                .context("Choose a model.")?;
            ensure!(
                payload["id"] == model.id,
                "Model list changed. Refresh the list and try again."
            );
            let url = model
                .source_url()
                .context("This model has no published source link.")?;
            open(owner, &url)?;
            Ok(Value::Null)
        }
        "download_start" => {
            let kind = kind(&payload)?;
            let mut slot = backend
                .download
                .lock()
                .map_err(|_| anyhow::anyhow!("Download is busy."))?;
            ensure!(slot.is_none(), "A model is already downloading.");
            let library = models::Library::open(kind, &settings.root, Path::new(""))?;
            let index = payload["model"].as_u64().context("Choose a model.")? as usize;
            let variant = payload["variant"]
                .as_u64()
                .context("Choose a quantization.")? as usize;
            ensure!(
                library
                    .catalog
                    .get(index)
                    .is_some_and(|m| payload["id"] == m.id
                        && m.files
                            .get(variant)
                            .is_some_and(|f| payload["sha256"] == f.sha256)),
                "Model list changed. Refresh the list and try again."
            );
            *slot = Some((kind, library.download(index, variant)?));
            Ok(Value::Null)
        }
        "download_poll" => {
            let mut slot = backend
                .download
                .lock()
                .map_err(|_| anyhow::anyhow!("Download is busy."))?;
            if let Some((active, download)) = slot.as_ref() {
                if *active != kind(&payload)? {
                    return Ok(Value::Null);
                }
                let (done, total) = download.progress();
                if let Some(result) = download.result() {
                    *slot = None;
                    return Ok(json!({"complete": true, "path": result?}));
                }
                Ok(json!({"complete": false, "done": done, "total": total}))
            } else {
                Ok(Value::Null)
            }
        }
        "download_cancel" => {
            backend
                .download
                .lock()
                .map_err(|_| anyhow::anyhow!("Download is busy."))?
                .take();
            Ok(Value::Null)
        }
        "model_delete" => {
            let kind = kind(&payload)?;
            let path = Path::new(payload["path"].as_str().context("Choose a model.")?);
            ensure!(
                !models::same_path(path, &settings.speech_model)
                    && !models::same_path(path, &settings.enhancer_model),
                "Select another model before deleting this one."
            );
            let directory = kind.folder(&settings.root).canonicalize()?;
            let path = path.canonicalize()?;
            ensure!(
                path.parent() == Some(directory.as_path())
                    && path
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("gguf")),
                "Only models downloaded into Wispr Broke's model folder can be deleted."
            );
            std::fs::remove_file(path)?;
            Ok(Value::Null)
        }
        _ => bail!("Unknown Settings action."),
    }
}

fn transcribe(
    backend: &Backend,
    settings: &Settings,
    path: &Path,
    entry: Option<history::Entry>,
) -> Result<Value> {
    let samples = Arc::new(history::read_wav(path)?);
    let input = Arc::clone(&samples);
    let chunks = (0..input.len())
        .step_by(audio::CHUNK)
        .map(move |i| Ok(input[i..(i + audio::CHUNK).min(input.len())].to_vec()));
    // We already own the recording for history. Only GPU fallback needs a replay buffer.
    let mut preferences = settings.preferences.clone();
    preferences.history_limit = 0;
    let recognized = backend.speech.run(
        #[cfg(windows)]
        crate::Assets::find()?.worker,
        #[cfg(unix)]
        std::env::current_exe()?.with_file_name("wispr-broke-stt-worker"),
        settings.speech_path(),
        chunks,
        preferences,
        |_| {},
    )?;
    let original = recognized.text;
    ensure!(
        !original.trim().is_empty(),
        "No speech detected in this audio file."
    );
    #[cfg(unix)]
    let (text, enhanced) = {
        let expanded = crate::snippets::Matcher::new(&settings.preferences.snippets)
            .expand(&original, 0)
            .0;
        if entry.as_ref().is_some_and(|item| item.enhanced) {
            let dir = std::env::current_exe()?;
            match crate::cleanup::clean(dir.parent().unwrap(), &settings.enhancer_model, &expanded)
            {
                Ok(text) => (text, true),
                Err(_) => (expanded, false),
            }
        } else {
            (expanded, false)
        }
    };
    #[cfg(windows)]
    let (text, enhanced) = {
        let clean = entry.as_ref().is_none_or(|entry| entry.enhanced)
            && settings.enhancer_model.is_file()
            && settings.llama_server.is_file();
        let (text, enhanced) = if clean {
            match backend.cleanup.run(
                enhancer::Enhancer::configured(settings),
                original.clone(),
                |_| {},
            ) {
                Ok(text) => (text, true),
                Err(error) => {
                    crate::logging::error(&format!("File cleanup failed: {error:#}"));
                    (original.clone(), false)
                }
            }
        } else {
            (original.clone(), false)
        };
        (text, enhanced)
    };
    if let Some(mut entry) = entry {
        entry.text = text.clone();
        entry.original = original;
        entry.enhanced = enhanced;
        history::update(&settings.root, &entry)?;
    } else {
        history::record(
            &settings.root,
            settings.preferences.history_limit,
            &text,
            &original,
            &samples,
            enhanced,
        )?;
    }
    Ok(json!({"text": text}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[cfg(feature = "custom-protocol")]
    fn normal_build_embeds_settings_without_a_development_server() {
        assert!(!tauri::is_dev());
        let context: tauri::Context<tauri::Wry> = tauri::generate_context!();
        let index = context
            .assets()
            .get(&"index.html".into())
            .expect("embedded Settings entry point");
        let html = std::str::from_utf8(&index).unwrap();
        assert!(html.contains("id=\"root\""));
        assert!(html.contains("/assets/"));
        assert!(!html.contains("localhost:1420"));
    }
    #[test]
    fn rejects_unknown_model_kinds() {
        assert!(kind(&json!({"kind": "../models"})).is_err());
        assert!(kind(&json!({"kind": "speech"})).is_ok());
    }

    #[test]
    fn bridge_updates_history_and_rejects_invalid_saves_without_mutating_settings() {
        let root = std::env::temp_dir().join(format!(
            "wispr-broke-settings-bridge-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let settings = Settings {
            root: root.clone(),
            speech_model: root.join("speech.gguf"),
            enhancer_model: PathBuf::new(),
            llama_server: PathBuf::new(),
            preferences: Preferences::default(),
        };
        let backend = Backend {
            meetings: Default::default(),
            smoke: false,
            ready: AtomicBool::new(false),
            settings: Mutex::new(settings),
            download: Mutex::new(None),
            #[cfg(windows)]
            updater: Default::default(),
            speech: engine::Service::start().unwrap(),
            #[cfg(windows)]
            cleanup: enhancer::Service::start().unwrap(),
        };
        history::record(
            &root,
            5,
            "A finished thought.",
            "a finished thought",
            &[0.1; 160],
            false,
        )
        .unwrap();
        let entries = request(&backend, "history", Value::Null, 0).unwrap();
        let id = entries[0]["entry"]["id"].as_str().unwrap();
        assert!(entries[0]["audio"].as_str().unwrap().ends_with(".wav"));
        request(&backend, "history_favorite", json!({"id": id}), 0).unwrap();
        assert!(history::load(&root).unwrap()[0].favorite);
        let mut invalid = request(&backend, "load", Value::Null, 0).unwrap();
        invalid["preferences"]["volume"] = json!(101);
        assert!(request(&backend, "save", invalid, 0).is_err());
        assert_eq!(
            request(&backend, "load", Value::Null, 0).unwrap()["preferences"]["volume"],
            70
        );
        assert!(!root.join("settings.json").exists());
        request(&backend, "history_delete", json!({"id": id}), 0).unwrap();
        assert!(history::load(&root).unwrap().is_empty());
        assert_eq!(
            std::fs::read_dir(history::recordings(&root))
                .unwrap()
                .count(),
            0
        );
        // Fresh profiles have no installed speech model yet; preferences still persist.
        let mut valid = request(&backend, "load", Value::Null, 0).unwrap();
        let preview = request(&backend, "voice_preview",
            json!({"options":valid["preferences"]["voiceCommands"],"text":"Hello comma new line alex"}),0).unwrap();
        assert_eq!(preview, "Hello,\nAlex");
        valid["preferences"]["voiceCommands"]["enabled"] = json!(false);
        valid["preferences"]["audioFeedback"] = json!(true);
        request(&backend, "save", valid, 0).unwrap();
        let saved = std::fs::read(root.join("settings.json")).unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&saved).unwrap()["audioFeedback"],
            true
        );
        assert_eq!(
            serde_json::from_slice::<Value>(&saved).unwrap()["voiceCommands"]["enabled"],
            false
        );
        // Invalid new model choices and shortcut conflicts must not replace that save.
        let mut invalid_path = request(&backend, "load", Value::Null, 0).unwrap();
        invalid_path["speechModel"] = json!(root.join("missing-other.gguf"));
        assert!(request(&backend, "save", invalid_path, 0).is_err());
        let mut conflicting = request(&backend, "load", Value::Null, 0).unwrap();
        conflicting["preferences"]["cleanupShortcut"] =
            conflicting["preferences"]["transcribeShortcut"].clone();
        assert!(request(&backend, "save", conflicting, 0).is_err());
        assert_eq!(std::fs::read(root.join("settings.json")).unwrap(), saved);
        assert!(request(&backend, "unknown", Value::Null, 0).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }
}
