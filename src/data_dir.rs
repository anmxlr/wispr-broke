use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
};
use windows::{
    Win32::{
        Foundation::*,
        System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject},
    },
    core::w,
};

pub const DIRECTORY: &str = "WisprBroke";
const LEGACY_DIRECTORY: &str = "BeanDictation";

pub fn root() -> Result<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")
        .context("Windows local app data directory is unavailable.")?;
    migrate_serialized(Path::new(&local))
}

struct MigrationLock(HANDLE);

impl Drop for MigrationLock {
    fn drop(&mut self) {
        unsafe {
            let _ = ReleaseMutex(self.0);
            let _ = CloseHandle(self.0);
        }
    }
}

fn migrate_serialized(local: &Path) -> Result<PathBuf> {
    let handle = unsafe { CreateMutexW(None, false, w!(r"Local\WisprBroke.DataMigration"))? };
    let status = unsafe { WaitForSingleObject(handle, u32::MAX) };
    if status != WAIT_OBJECT_0 && status != WAIT_ABANDONED {
        unsafe {
            let _ = CloseHandle(handle);
        }
        anyhow::bail!("Could not lock the app data migration.");
    }
    let _guard = MigrationLock(handle);
    migrate(local)
}

pub fn relocated_path(path: &Path, current: &Path) -> PathBuf {
    // A surviving old file was not moved, for example because its name collided.
    // Keep the selected file rather than switching to a different model.
    if path.exists() {
        return path.to_owned();
    }
    let Some(local) = current.parent() else {
        return path.to_owned();
    };
    let legacy = local.join(LEGACY_DIRECTORY);
    if let Ok(relative) = path.strip_prefix(legacy) {
        let relocated = current.join(relative);
        if relocated.exists() {
            return relocated;
        }
    }
    path.to_owned()
}

fn migrate(local: &Path) -> Result<PathBuf> {
    let current = local.join(DIRECTORY);
    let legacy = local.join(LEGACY_DIRECTORY);
    // Move only missing entries. Existing Wispr Broke settings and recordings win.
    if legacy.is_dir() {
        merge_missing(&legacy, &current).context("Could not migrate the previous app data.")?;
    }
    let config = current.join("settings.json");
    if config.is_file() {
        let bytes = fs::read(&config)?;
        let mut data: Value = serde_json::from_slice(&bytes)?;
        let mut changed = false;
        for key in ["speechModel", "enhancerModel", "llamaServer"] {
            let Some(value) = data[key].as_str() else {
                continue;
            };
            let old = Path::new(value);
            let relocated = relocated_path(old, &current);
            if relocated != old {
                data[key] = serde_json::to_value(relocated)?;
                changed = true;
            }
        }
        if changed {
            let backup = current.join("settings.before-rename.json");
            if !backup.exists() {
                fs::write(backup, &bytes)?;
            }
            let staging = current.join(format!("settings.migration.{}.tmp", std::process::id()));
            fs::write(&staging, serde_json::to_vec_pretty(&data)?)?;
            fs::rename(staging, config)?;
        }
    }
    Ok(current)
}

fn merge_missing(source: &Path, destination: &Path) -> Result<()> {
    fs::create_dir_all(destination)?;
    for item in fs::read_dir(source)? {
        let item = item?;
        let target = destination.join(item.file_name());
        let kind = item.file_type()?;
        if kind.is_symlink() {
            continue;
        }
        if !target.exists() {
            fs::rename(item.path(), target)?;
        } else if kind.is_dir() {
            ensure!(target.is_dir(), "An existing file blocks data migration.");
            merge_missing(&item.path(), &target)?;
        }
    }
    // Conflicts and links remain intact in the old directory.
    let _ = fs::remove_dir(source);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rename_preserves_recordings_models_and_custom_settings() {
        let base = std::env::temp_dir().join(format!(
            "wispr-broke-migrate-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let old = base.join(LEGACY_DIRECTORY);
        fs::create_dir_all(old.join("models")).unwrap();
        fs::create_dir_all(old.join("recordings")).unwrap();
        fs::write(old.join("models/custom.gguf"), b"model").unwrap();
        fs::write(old.join("recordings/123.wav"), b"audio").unwrap();
        fs::write(old.join("history.json"), b"[]").unwrap();
        let external = base.join("external/cleanup.gguf");
        fs::write(
            old.join("settings.json"),
            serde_json::to_vec(&json!({
                "speechModel": old.join("models/custom.gguf"), "enhancerModel": external,
                "customWords": ["my-word"], "volume": 42
            }))
            .unwrap(),
        )
        .unwrap();
        let current = migrate(&base).unwrap();
        let settings: Value =
            serde_json::from_slice(&fs::read(current.join("settings.json")).unwrap()).unwrap();
        assert_eq!(
            settings["speechModel"],
            json!(current.join("models/custom.gguf"))
        );
        assert_eq!(settings["enhancerModel"], json!(external));
        assert_eq!(settings["volume"], 42);
        assert_eq!(settings["customWords"], json!(["my-word"]));
        assert_eq!(
            fs::read(current.join("recordings/123.wav")).unwrap(),
            b"audio"
        );
        assert!(current.join("history.json").exists());
        assert!(current.join("settings.before-rename.json").exists());
        assert_eq!(migrate(&base).unwrap(), current);
        // A second migration must preserve newer settings and collision files.
        fs::write(current.join("models/custom.gguf"), b"new-model").unwrap();
        fs::create_dir_all(old.join("models")).unwrap();
        fs::write(old.join("models/custom.gguf"), b"old-model").unwrap();
        migrate(&base).unwrap();
        assert_eq!(
            fs::read(current.join("models/custom.gguf")).unwrap(),
            b"new-model"
        );
        assert_eq!(
            fs::read(old.join("models/custom.gguf")).unwrap(),
            b"old-model"
        );
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn existing_new_settings_are_kept_while_old_recordings_are_migrated() {
        let base = std::env::temp_dir().join(format!(
            "wispr-broke-merge-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let old = base.join(LEGACY_DIRECTORY);
        let current = base.join(DIRECTORY);
        fs::create_dir_all(old.join("recordings")).unwrap();
        fs::create_dir_all(&current).unwrap();
        fs::write(old.join("settings.json"), b"{\"volume\":10}").unwrap();
        fs::write(current.join("settings.json"), b"{\"volume\":80}").unwrap();
        fs::write(old.join("recordings/123.wav"), b"audio").unwrap();
        migrate(&base).unwrap();
        assert_eq!(
            fs::read(current.join("settings.json")).unwrap(),
            b"{\"volume\":80}"
        );
        assert_eq!(
            fs::read(old.join("settings.json")).unwrap(),
            b"{\"volume\":10}"
        );
        assert_eq!(
            fs::read(current.join("recordings/123.wav")).unwrap(),
            b"audio"
        );
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn conflicting_model_names_keep_the_original_selected_model() {
        let base = std::env::temp_dir().join(format!(
            "wispr-broke-model-conflict-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let old = base.join(LEGACY_DIRECTORY);
        let current = base.join(DIRECTORY);
        fs::create_dir_all(old.join("models")).unwrap();
        fs::create_dir_all(current.join("models")).unwrap();
        let selected = old.join("models/custom.gguf");
        fs::write(&selected, b"original-selected-model").unwrap();
        fs::write(current.join("models/custom.gguf"), b"different-model").unwrap();
        fs::write(
            old.join("settings.json"),
            serde_json::to_vec(&json!({"speechModel": selected})).unwrap(),
        )
        .unwrap();
        migrate(&base).unwrap();
        let settings: Value =
            serde_json::from_slice(&fs::read(current.join("settings.json")).unwrap()).unwrap();
        assert_eq!(settings["speechModel"], json!(selected));
        assert_eq!(fs::read(selected).unwrap(), b"original-selected-model");
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn concurrent_settings_loads_share_one_migration() {
        let base = std::env::temp_dir().join(format!(
            "wispr-broke-parallel-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let old = base.join(LEGACY_DIRECTORY);
        fs::create_dir_all(old.join("recordings")).unwrap();
        fs::write(old.join("settings.json"), b"{\"volume\":80}").unwrap();
        fs::write(old.join("recordings/123.wav"), b"audio").unwrap();
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(4));
        let workers: Vec<_> = (0..4)
            .map(|_| {
                let base = base.clone();
                let barrier = barrier.clone();
                std::thread::spawn(move || {
                    barrier.wait();
                    migrate_serialized(&base).unwrap()
                })
            })
            .collect();
        for worker in workers {
            assert_eq!(worker.join().unwrap(), base.join(DIRECTORY));
        }
        assert_eq!(
            fs::read(base.join(DIRECTORY).join("recordings/123.wav")).unwrap(),
            b"audio"
        );
        fs::remove_dir_all(base).unwrap();
    }
}
