use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

use crate::models::Kind;

pub(crate) const DEFAULT_MODEL: &str = "canary-180m-flash-Q8_0.gguf";
pub(crate) const DEFAULT_CLEANUP: &str = "wispr-broke-lfm2.5-230m-q8_0.gguf";

#[cfg(unix)]
pub fn bundled_model(kind: Kind) -> Option<PathBuf> {
    let path = crate::model_path(env::current_exe().ok()?.parent()?);
    let path = if kind == Kind::Cleanup {
        path.with_file_name("cleanup.gguf")
    } else {
        path
    };
    path.canonicalize().ok().filter(|p| p.is_file())
}

#[cfg(windows)]
pub fn bundled_model(kind: Kind) -> Option<PathBuf> {
    let filename = match kind {
        Kind::Speech => DEFAULT_MODEL,
        Kind::Cleanup => DEFAULT_CLEANUP,
    };
    let path = kind
        .folder(env::current_exe().ok()?.parent()?)
        .join(filename);
    path.is_file().then_some(path)
}

#[derive(Clone)]
pub struct Settings {
    pub root: PathBuf,
    pub speech_model: PathBuf,
    pub enhancer_model: PathBuf,
    pub llama_server: PathBuf,
    pub preferences: crate::preferences::Preferences,
}

impl Settings {
    pub fn needs_models(&self) -> bool {
        if self.speech_path().is_file() || self.enhancer_model.is_file() {
            return false;
        }
        #[cfg(windows)]
        if crate::models::hindi::list(&self.root).is_ok_and(|list| {
            list["items"]
                .as_array()
                .is_some_and(|items| items.iter().any(|item| item["path"].is_string()))
        }) {
            return false;
        }
        [Kind::Speech, Kind::Cleanup].into_iter().all(|kind| {
            crate::models::Library::open(kind, &self.root, Path::new(""))
                .is_ok_and(|library| library.installed().is_empty())
        })
    }

    pub fn load() -> Result<Self> {
        let root = crate::data_dir::root()?;
        let data: Value = match fs::read(root.join("settings.json")) {
            Ok(bytes) => {
                serde_json::from_slice(&bytes).context("Could not read Wispr Broke settings.")?
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => Value::Null,
            Err(error) => return Err(error.into()),
        };
        let path = |key: &str| {
            data[key]
                .as_str()
                .filter(|value| !value.trim().is_empty())
                .map(PathBuf::from)
        };
        let local = root.join("models").join(DEFAULT_MODEL);
        let speech_model = path("speechModel")
            .filter(|file| file.is_file())
            .or_else(|| local.is_file().then(|| local.clone()))
            .or_else(|| bundled_model(Kind::Speech))
            .or_else(|| path("speechModel"))
            .unwrap_or_default();
        #[cfg(windows)]
        let managed = crate::models::runtime::installed(&root, "cpu")
            .or_else(|| crate::models::runtime::installed(&root, "gpu"));
        Ok(Self {
            root,
            speech_model,
            enhancer_model: path("enhancerModel")
                .filter(|file| file.is_file())
                .or_else(|| bundled_model(Kind::Cleanup))
                .or_else(|| path("enhancerModel"))
                .unwrap_or_default(),
            #[cfg(unix)]
            llama_server: PathBuf::new(),
            #[cfg(windows)]
            llama_server: path("llamaServer")
                .filter(|path| path.is_file())
                .or_else(find_llama_server)
                .or(managed)
                .unwrap_or_default(),
            preferences: {
                let existing_timer =
                    data.get("unloadMinutes").is_some() && data.get("performanceProfile").is_none();
                let legacy = data.get("selectionCleanupShortcut").is_none();
                let mut preferences: crate::preferences::Preferences = if data.is_null() {
                    Default::default()
                } else {
                    serde_json::from_value(data)?
                };
                if existing_timer {
                    preferences.performance_profile =
                        crate::preferences::PerformanceProfile::Custom;
                }
                let mut seen = std::collections::HashSet::new();
                preferences.preferred_languages.retain_mut(|tag| {
                    *tag = crate::engine::language_id(tag);
                    !tag.is_empty() && seen.insert(tag.clone())
                });
                if legacy {
                    preferences.migrate_selection_shortcut();
                }
                preferences
            },
        })
    }

    pub fn speech_path(&self) -> PathBuf {
        env::var_os("WISPR_BROKE_MODEL")
            .or_else(|| env::var_os("BEAN_DICTATION_MODEL"))
            .map_or_else(
                || self.speech_model.clone(),
                |path| {
                    #[cfg(windows)]
                    {
                        crate::data_dir::relocated_path(Path::new(&path), &self.root)
                    }
                    #[cfg(unix)]
                    {
                        PathBuf::from(path)
                    }
                },
            )
    }

    pub fn save(&self) -> Result<()> {
        self.preferences.validate()?;
        // The Settings bridge validates changed model paths before persistence.
        fs::create_dir_all(&self.root)?;
        let previous = fs::read(self.root.join("settings.json")).ok();
        let previous_data = previous
            .as_deref()
            .and_then(|bytes| serde_json::from_slice::<Value>(bytes).ok());
        #[cfg(all(windows, not(test)))]
        let startup_was_enabled = previous_data
            .as_ref()
            .and_then(|data| data["launchOnStartup"].as_bool())
            .unwrap_or(false);
        let staged = self
            .root
            .join(format!("settings.{}.tmp", std::process::id()));
        let mut data = serde_json::to_value(&self.preferences)?;
        data["speechModel"] = json!(self.speech_model);
        data["enhancerModel"] = json!(self.enhancer_model);
        data["llamaServer"] = json!(self.llama_server);
        let data = serde_json::to_vec_pretty(&data)?;
        fs::write(&staged, data)?;
        if let Err(error) = fs::rename(&staged, self.root.join("settings.json")) {
            let _ = fs::remove_file(staged);
            return Err(error.into());
        }
        #[cfg(all(windows, not(test)))]
        if startup_was_enabled != self.preferences.launch_on_startup
            && let Err(error) = crate::integration::startup(self.preferences.launch_on_startup)
        {
            if let Some(previous) = previous {
                let _ = fs::write(&staged, previous);
                let _ = fs::rename(&staged, self.root.join("settings.json"));
            } else {
                let _ = fs::remove_file(self.root.join("settings.json"));
            }
            return Err(error.context("Could not update launch-on-startup."));
        }
        if previous_data
            .as_ref()
            .and_then(|data| data["historyLimit"].as_u64())
            != Some(self.preferences.history_limit as u64)
            && let Err(error) = crate::history::prune(&self.root, self.preferences.history_limit)
        {
            crate::logging::error(&format!("Apply history retention: {error:#}"));
        }
        Ok(())
    }
}

pub fn validate_file(path: &Path, extension: &str, label: &str) -> Result<()> {
    ensure!(
        path.is_absolute()
            && path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case(extension))
            && path.is_file(),
        "{label}: choose an existing .{extension} file.",
    );
    Ok(())
}

#[cfg(windows)]
fn find_llama_server() -> Option<PathBuf> {
    env::var_os("PATH")
        .into_iter()
        .flat_map(|paths| env::split_paths(&paths).collect::<Vec<_>>())
        .filter(|path| path.is_absolute())
        .map(|path| path.join("llama-server.exe"))
        .find(|path| path.is_file())
}
