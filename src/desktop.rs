mod clipboard;
pub use clipboard::{ClipboardBackup, verify_insertion};

use anyhow::{Context, Result, ensure};
use std::{mem::size_of, ptr::copy_nonoverlapping};
use windows::Win32::{
    Foundation::{GlobalFree, HANDLE, HWND},
    System::{
        Com::{
            CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
            CoUninitialize,
        },
        DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData},
        Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
        Ole::{OleInitialize, OleUninitialize},
    },
    UI::{
        Accessibility::{
            CUIAutomation, IUIAutomation, IUIAutomationTextEditPattern, IUIAutomationValuePattern,
            UIA_TextEditPatternId, UIA_ValuePatternId,
        },
        Input::KeyboardAndMouse::*,
        WindowsAndMessaging::{GUITHREADINFO, GetForegroundWindow, GetGUIThreadInfo},
    },
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Dictate,
    Enhance,
    Selection,
}

pub struct ClipboardSession;

impl ClipboardSession {
    pub fn new() -> Result<Self> {
        unsafe {
            OleInitialize(None)?;
        }
        Ok(Self)
    }
}

impl Drop for ClipboardSession {
    fn drop(&mut self) {
        unsafe { OleUninitialize() };
    }
}

impl Mode {
    pub const ALL: [Self; 3] = [Self::Dictate, Self::Enhance, Self::Selection];

    pub fn shortcut(
        self,
        preferences: &crate::preferences::Preferences,
    ) -> &crate::preferences::Shortcut {
        match self {
            Self::Dictate => &preferences.transcribe_shortcut,
            Self::Enhance => &preferences.cleanup_shortcut,
            Self::Selection => &preferences.selection_cleanup_shortcut,
        }
    }

    pub fn index(self) -> usize {
        match self {
            Self::Dictate => 0,
            Self::Enhance => 1,
            Self::Selection => 2,
        }
    }

    pub fn id(self) -> i32 {
        self.index() as i32 + 1
    }

    pub fn register(
        self,
        window: HWND,
        preferences: &crate::preferences::Preferences,
    ) -> windows::core::Result<()> {
        let shortcut = self.shortcut(preferences);
        unsafe {
            RegisterHotKey(
                window,
                self.id(),
                HOT_KEY_MODIFIERS(shortcut.modifiers) | MOD_NOREPEAT,
                u32::from(shortcut.key),
            )
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Focus {
    pub window: HWND,
    control: HWND,
}

impl Focus {
    pub fn current() -> Option<Self> {
        let mut info = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        unsafe { GetGUIThreadInfo(0, &mut info).ok()? };
        let window = unsafe { GetForegroundWindow() };
        if window.0.is_null() || window != info.hwndActive || info.hwndFocus.0.is_null() {
            return None;
        }
        Some(Self {
            window,
            control: info.hwndFocus,
        })
    }

    pub fn identity(self) -> (usize, usize) {
        (self.window.0 as usize, self.control.0 as usize)
    }

    pub fn insert(self, text: &str) -> bool {
        let inputs: Vec<_> = text
            .encode_utf16()
            .flat_map(|code| [unicode_key(code, false), unicode_key(code, true)])
            .collect();
        if Some(self) != Self::current() || modifiers_down() {
            return false;
        }
        let sent = unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) };
        sent as usize == inputs.len()
    }

    pub fn replace_selection_direct(self, text: &str) -> Option<bool> {
        if modifiers_down() {
            return Some(false);
        }
        self.replace_native_edit(text)
    }

    pub fn replace_native_edit(self, text: &str) -> Option<bool> {
        use windows::Win32::UI::{Controls::EM_REPLACESEL, WindowsAndMessaging::*};
        if Some(self) != Self::current() {
            return Some(false);
        }
        let mut class = [0u16; 128];
        let count = unsafe { GetClassNameW(self.control, &mut class) };
        let class = String::from_utf16_lossy(&class[..count.max(0) as usize]).to_ascii_uppercase();
        if class == "EDIT" || class.starts_with("WINDOWSFORMS10.EDIT.") {
            let style = unsafe { GetWindowLongPtrW(self.control, GWL_STYLE) } as u32;
            if style & (ES_READONLY | ES_PASSWORD) as u32 != 0
                || !unsafe { IsWindowEnabled(self.control) }.as_bool()
            {
                return Some(false);
            }
            let text: Vec<_> = text.encode_utf16().chain([0]).collect();
            return Some(
                unsafe {
                    SendMessageTimeoutW(
                        self.control,
                        EM_REPLACESEL,
                        windows::Win32::Foundation::WPARAM(1),
                        windows::Win32::Foundation::LPARAM(text.as_ptr() as isize),
                        SMTO_ABORTIFHUNG,
                        500,
                        None,
                    )
                }
                .0 != 0,
            );
        }
        None
    }

    pub fn paste(self) -> bool {
        if Some(self) != Self::current() || modifiers_down() {
            return false;
        }
        send_keys(&[
            (VK_CONTROL, false),
            (VK_V, false),
            (VK_V, true),
            (VK_CONTROL, true),
        ])
    }

    pub fn submit(self, mode: crate::preferences::AutoSubmit) {
        if Some(self) != Self::current() || modifiers_down() {
            return;
        }
        match mode {
            crate::preferences::AutoSubmit::Off => {}
            crate::preferences::AutoSubmit::Enter => {
                send_keys(&[(VK_RETURN, false), (VK_RETURN, true)]);
            }
            crate::preferences::AutoSubmit::ControlEnter => {
                send_keys(&[
                    (VK_CONTROL, false),
                    (VK_RETURN, false),
                    (VK_RETURN, true),
                    (VK_CONTROL, true),
                ]);
            }
        }
    }
}

fn send_keys(keys: &[(VIRTUAL_KEY, bool)]) -> bool {
    let inputs: Vec<_> = keys
        .iter()
        .map(|&(key, up)| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: key,
                    dwFlags: if up {
                        KEYEVENTF_KEYUP
                    } else {
                        KEYBD_EVENT_FLAGS(0)
                    },
                    ..Default::default()
                },
            },
        })
        .collect();
    unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) as usize == inputs.len() }
}

pub fn probe_editable_focus() -> std::sync::mpsc::Receiver<bool> {
    // UI Automation uses its own MTA thread to query controls in other applications.
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || unsafe {
        if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
            return;
        }
        let editable = (|| -> windows::core::Result<bool> {
            let automation: IUIAutomation =
                CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
            let element = automation.GetFocusedElement()?;
            if !element.CurrentIsEnabled()?.as_bool() {
                return Ok(false);
            }
            if let Ok(value) =
                element.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
            {
                return Ok(!value.CurrentIsReadOnly()?.as_bool());
            }
            if element
                .GetCurrentPatternAs::<IUIAutomationTextEditPattern>(UIA_TextEditPatternId)
                .is_ok()
            {
                return Ok(true);
            }
            let mut info = GUITHREADINFO {
                cbSize: size_of::<GUITHREADINFO>() as u32,
                ..Default::default()
            };
            GetGUIThreadInfo(0, &mut info)?;
            Ok(!info.hwndCaret.0.is_null())
        })()
        .unwrap_or(false);
        CoUninitialize();
        let _ = sender.send(editable);
    });
    receiver
}

fn unicode_key(code: u16, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wScan: code,
                dwFlags: if up {
                    KEYEVENTF_UNICODE | KEYEVENTF_KEYUP
                } else {
                    KEYEVENTF_UNICODE
                },
                ..Default::default()
            },
        },
    }
}

pub fn key_down(key: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(i32::from(key.0)) < 0 }
}

pub fn modifiers_down() -> bool {
    [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN]
        .into_iter()
        .any(key_down)
}

pub fn copy_text(owner: HWND, text: &str) -> Result<()> {
    // CF_UNICODETEXT expects CRLF, including blank lines in snippets.
    let normalized;
    let text = if text.contains(['\r', '\n']) {
        normalized = text
            .replace("\r\n", "\n")
            .replace('\r', "\n")
            .replace('\n', "\r\n");
        normalized.as_str()
    } else {
        text
    };
    let data: Vec<u16> = text.encode_utf16().chain([0]).collect();
    unsafe {
        OpenClipboard(owner).context("The clipboard is busy. Try again.")?;
        let result = (|| {
            let memory = GlobalAlloc(GMEM_MOVEABLE, data.len() * size_of::<u16>())?;
            let result = (|| {
                let destination = GlobalLock(memory).cast::<u16>();
                ensure!(!destination.is_null(), "Could not allocate clipboard text.");
                copy_nonoverlapping(data.as_ptr(), destination, data.len());
                let _ = GlobalUnlock(memory);
                EmptyClipboard()?;
                SetClipboardData(13, HANDLE(memory.0))?; // CF_UNICODETEXT
                Ok(())
            })();
            if result.is_err() {
                let _ = GlobalFree(memory);
            }
            result
        })();
        let _ = CloseClipboard();
        result
    }
}
