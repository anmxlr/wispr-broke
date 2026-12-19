use anyhow::Result;
use windows::{
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND},
        System::Registry::*,
    },
    core::{PCWSTR, w},
};

pub fn startup(enabled: bool) -> Result<()> {
    unsafe {
        if enabled {
            let command = format!("\"{}\"", std::env::current_exe()?.display());
            let command: Vec<u16> = command.encode_utf16().chain([0]).collect();
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run"),
                w!("WisprBroke"),
                REG_SZ.0,
                Some(command.as_ptr().cast()),
                (command.len() * 2) as u32,
            )
            .ok()?;
        } else {
            remove_startup(w!("WisprBroke"))?;
        }
        // Remove the previous product's entry only after applying the new one.
        remove_startup(w!("BeanDictation"))?;
    }
    Ok(())
}

fn remove_startup(name: PCWSTR) -> Result<()> {
    let result = unsafe {
        RegDeleteKeyValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run"),
            name,
        )
    };
    if result != ERROR_FILE_NOT_FOUND && result != ERROR_PATH_NOT_FOUND {
        result.ok()?;
    }
    Ok(())
}

pub fn system_is_light() -> bool {
    let mut value = 0u32;
    let mut size = 4u32;
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut value as *mut u32).cast()),
            Some(&mut size),
        )
        .is_ok()
            && value != 0
    }
}

pub fn open(owner: windows::Win32::Foundation::HWND, target: &str) -> Result<()> {
    let target: Vec<u16> = target.encode_utf16().chain([0]).collect();
    let result = unsafe {
        windows::Win32::UI::Shell::ShellExecuteW(
            owner,
            w!("open"),
            PCWSTR(target.as_ptr()),
            None,
            None,
            windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL,
        )
    };
    anyhow::ensure!(
        result.0 as isize > 32,
        "Could not open the selected location."
    );
    Ok(())
}
