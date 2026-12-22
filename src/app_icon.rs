use std::sync::Mutex;
use windows::{
    Win32::{
        Foundation::{HINSTANCE, HWND, LPARAM, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
    core::{PCWSTR, Result},
};

// Select the matching frame from the executable's multi-size icon.
pub fn load(dpi: u32, metric: SYSTEM_METRICS_INDEX) -> Result<HICON> {
    let resource = tauri::utils::platform::WINDOWS_APP_ICON_RESOURCE_ID;
    unsafe {
        let size = GetSystemMetricsForDpi(metric, dpi);
        let module = GetModuleHandleW(None)?;
        let handle = LoadImageW(
            HINSTANCE(module.0),
            PCWSTR(resource as usize as *const u16),
            IMAGE_ICON,
            size,
            size,
            Default::default(),
        )?;
        Ok(HICON(handle.0))
    }
}

// WM_SETICON borrows each handle. Only release the icons we loaded ourselves.
struct OwnedIcon(isize);

impl Drop for OwnedIcon {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyIcon(HICON(self.0 as *mut _));
        }
    }
}

pub fn attach(window: &tauri::WebviewWindow, hwnd: HWND) {
    let address = hwnd.0 as usize;
    let icons = Mutex::new([None, None]);
    let refresh = move |dpi| {
        for (index, metric) in [SM_CXSMICON, SM_CXICON].into_iter().enumerate() {
            if let Ok(icon) = load(dpi, metric) {
                let icon = OwnedIcon(icon.0 as isize);
                unsafe {
                    SendMessageW(
                        HWND(address as *mut _),
                        WM_SETICON,
                        WPARAM(index),
                        LPARAM(icon.0),
                    );
                }
                icons.lock().unwrap()[index] = Some(icon);
            }
        }
    };
    refresh(unsafe { GetDpiForWindow(hwnd) });
    window.on_window_event(move |event| {
        if let tauri::WindowEvent::ScaleFactorChanged { scale_factor, .. } = event {
            refresh((scale_factor * 96.0).round() as u32);
        }
    });
}
