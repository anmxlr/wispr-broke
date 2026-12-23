//! OS adapters for the shared Settings bridge.
use crate::preferences::Shortcut;
use anyhow::{Context, Result, ensure};
use global_hotkey::hotkey::{HotKey, Modifiers};
use std::{env, fs, path::PathBuf, process::Command};

pub fn root() -> Result<PathBuf> {
    let home = PathBuf::from(env::var_os("HOME").context("No home directory")?);
    let base = if cfg!(target_os = "macos") {
        home.join("Library/Application Support")
    } else {
        env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| home.join(".local/share"))
    };
    Ok(base.join("com.wisprbroke.desktop"))
}

pub fn directory() -> PathBuf {
    root().expect("application directory").join("logs")
}
pub fn error(message: &str) {
    eprintln!("{message}")
}
pub fn system_is_light() -> bool {
    false
}

pub fn open(target: &str) -> Result<()> {
    let tool = if cfg!(target_os = "macos") {
        "/usr/bin/open"
    } else {
        "xdg-open"
    };
    ensure!(
        Command::new(tool).arg(target).status()?.success(),
        "Could not open the requested location."
    );
    Ok(())
}

pub fn copy_text(text: &str) -> Result<()> {
    // On X11 the clipboard owner must remain alive after setting its contents.
    std::thread_local! {static CLIPBOARD: std::cell::RefCell<Option<arboard::Clipboard>>=const{std::cell::RefCell::new(None)};}
    CLIPBOARD.with(|cell| {
        let mut slot = cell.borrow_mut();
        if slot.is_none() {
            *slot = Some(arboard::Clipboard::new()?);
        }
        slot.as_mut().unwrap().set_text(text.to_owned())?;
        Ok(())
    })
}

pub fn capture_shortcut(active: bool) -> Result<()> {
    let path = root()?.join("shortcut-capture");
    if active {
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(path, std::process::id().to_string())?;
    } else if let Err(err) = fs::remove_file(path)
        && err.kind() != std::io::ErrorKind::NotFound
    {
        return Err(err.into());
    }
    Ok(())
}

pub fn hotkey(shortcut: &Shortcut) -> Result<HotKey> {
    let mut mods = Modifiers::empty();
    for (bit, flag) in [
        (1, Modifiers::ALT),
        (2, Modifiers::CONTROL),
        (4, Modifiers::SHIFT),
        (8, Modifiers::SUPER),
    ] {
        if shortcut.modifiers & bit != 0 {
            mods |= flag;
        }
    }
    let key = match shortcut.key {
        48..=57 | 65..=90 => char::from_u32(shortcut.key.into()).unwrap().to_string(),
        112..=135 => format!("F{}", shortcut.key - 111),
        key => match key {
            8 => "Backspace",
            9 => "Tab",
            13 => "Enter",
            27 => "Escape",
            32 => "Space",
            33 => "PageUp",
            34 => "PageDown",
            35 => "End",
            36 => "Home",
            37 => "ArrowLeft",
            38 => "ArrowUp",
            39 => "ArrowRight",
            40 => "ArrowDown",
            45 => "Insert",
            46 => "Delete",
            186 => "Semicolon",
            187 => "Equal",
            188 => "Comma",
            189 => "Minus",
            190 => "Period",
            191 => "Slash",
            192 => "Backquote",
            219 => "BracketLeft",
            220 => "Backslash",
            221 => "BracketRight",
            222 => "Quote",
            _ => anyhow::bail!("Choose a supported shortcut key."),
        }
        .to_owned(),
    };
    Ok(HotKey::new(Some(mods), key.parse::<HotKey>()?.key))
}

#[cfg(test)]
mod tests {
    use crate::preferences::{Preferences, Shortcut};

    #[test]
    fn native_shortcuts_validate_only_active_actions() {
        let mut prefs = Preferences::default();
        assert_eq!(prefs.history_limit, 0);
        prefs.validate().unwrap();
        prefs.transcribe_shortcut = Shortcut::selection();
        prefs.validate().unwrap();
        prefs.cleanup_shortcut = prefs.transcribe_shortcut.clone();
        assert!(prefs.validate().is_err());
        prefs.cleanup_shortcut.key = 1;
        assert!(prefs.validate().is_err());
    }
}
