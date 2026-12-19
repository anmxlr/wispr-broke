use anyhow::{Result, ensure};
use windows::Win32::{
    Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND},
    Graphics::Gdi::*,
    System::{
        DataExchange::*,
        Memory::{GMEM_MOVEABLE, GlobalLock, GlobalSize, GlobalUnlock},
        Ole::*,
    },
};

struct ClipboardLock;
impl Drop for ClipboardLock {
    fn drop(&mut self) {
        let _ = unsafe { CloseClipboard() };
    }
}

struct Format {
    kind: u32,
    handle: HANDLE,
}
impl Drop for Format {
    fn drop(&mut self) {
        if self.handle.is_invalid() {
            return;
        }
        unsafe {
            match self.kind {
                2 | 9 | 130 => {
                    let _ = DeleteObject(HGDIOBJ(self.handle.0));
                }
                14 | 142 => {
                    let _ = DeleteEnhMetaFile(HENHMETAFILE(self.handle.0));
                }
                3 | 131 => {
                    let pointer = GlobalLock(HGLOBAL(self.handle.0)).cast::<METAFILEPICT>();
                    if !pointer.is_null() {
                        let _ = DeleteMetaFile((*pointer).hMF);
                        let _ = GlobalUnlock(HGLOBAL(self.handle.0));
                    }
                    let _ = GlobalFree(HGLOBAL(self.handle.0));
                }
                _ => {
                    let _ = GlobalFree(HGLOBAL(self.handle.0));
                }
            }
        }
    }
}

/// Own frozen copies of clipboard formats; no live OLE clipboard proxy is retained.
pub struct ClipboardBackup {
    formats: Vec<Format>,
}
impl ClipboardBackup {
    pub fn capture() -> Result<Self> {
        unsafe {
            OpenClipboard(None)?;
        }
        let _lock = ClipboardLock;
        let mut formats = Vec::new();
        let mut kind = 0;
        let mut bytes = 0usize;
        loop {
            kind = unsafe { EnumClipboardFormats(kind) };
            if kind == 0 {
                break;
            }
            ensure!(
                formats.len() < 128
                    && kind <= u16::MAX as u32
                    && kind != 128
                    && !(0x200..0x400).contains(&kind),
                "Clipboard format cannot be preserved safely."
            );
            let original = unsafe { GetClipboardData(kind)? };
            bytes = bytes.saturating_add(unsafe { GlobalSize(HGLOBAL(original.0)) });
            ensure!(
                bytes <= 64 * 1024 * 1024,
                "Clipboard is too large to preserve safely."
            );
            let handle =
                unsafe { OleDuplicateData(original, CLIPBOARD_FORMAT(kind as u16), GMEM_MOVEABLE) };
            ensure!(
                !handle.is_invalid(),
                "Clipboard format cannot be preserved safely."
            );
            formats.push(Format { kind, handle });
        }
        Ok(Self { formats })
    }

    /// A busy clipboard is retried by the UI timer without losing the snapshot.
    pub fn try_restore(&mut self, owner: HWND) -> Result<bool> {
        if unsafe { OpenClipboard(owner) }.is_err() {
            return Ok(false);
        }
        let _lock = ClipboardLock;
        unsafe {
            EmptyClipboard()?;
        }
        for format in &mut self.formats {
            unsafe {
                SetClipboardData(format.kind, format.handle)?;
            }
            format.handle = HANDLE::default(); // Ownership transfers to Windows.
        }
        Ok(true)
    }
}

/// Confirm that an async paste reached the intended field before restoring the clipboard.
pub fn verify_insertion(origin: (usize, usize), text: String) -> std::sync::mpsc::Receiver<bool> {
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(75));
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(600);
        let confirmed = loop {
            let observed = (|| -> Result<bool> {
                use windows::Win32::{
                    System::Com::*,
                    UI::{Accessibility::*, Controls::EM_GETSEL, WindowsAndMessaging::*},
                };
                if super::Focus::current().map(super::Focus::identity) != Some(origin) {
                    return Ok(false);
                }
                unsafe {
                    CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
                }
                struct Com;
                impl Drop for Com {
                    fn drop(&mut self) {
                        unsafe { CoUninitialize() };
                    }
                }
                let _com = Com;
                let mut class = [0u16; 128];
                let count = unsafe { GetClassNameW(HWND(origin.1 as *mut _), &mut class) };
                let class =
                    String::from_utf16_lossy(&class[..count.max(0) as usize]).to_ascii_uppercase();
                if class == "EDIT" || class.starts_with("WINDOWSFORMS10.EDIT.") {
                    let style =
                        unsafe { GetWindowLongPtrW(HWND(origin.1 as *mut _), GWL_STYLE) } as u32;
                    if style & ES_PASSWORD as u32 != 0 {
                        return Ok(false);
                    }
                    let send = |message, wp, lp| -> Result<usize> {
                        let mut result = 0;
                        ensure!(
                            unsafe {
                                SendMessageTimeoutW(
                                    HWND(origin.1 as *mut _),
                                    message,
                                    windows::Win32::Foundation::WPARAM(wp),
                                    windows::Win32::Foundation::LPARAM(lp),
                                    SMTO_ABORTIFHUNG,
                                    500,
                                    Some(&mut result),
                                )
                            }
                            .0 != 0,
                            "Text field unavailable"
                        );
                        Ok(result)
                    };
                    let length = send(WM_GETTEXTLENGTH, 0, 0)?;
                    ensure!(length <= 1_000_000, "Text field too large");
                    let mut data = vec![0u16; length + 1];
                    let copied = send(WM_GETTEXT, data.len(), data.as_mut_ptr() as isize)?;
                    let (mut start, mut end) = (0u32, 0u32);
                    let packed = send(
                        EM_GETSEL,
                        &mut start as *mut u32 as usize,
                        &mut end as *mut u32 as isize,
                    )?;
                    if packed as u32 != u32::MAX {
                        start = (packed & 0xffff) as u32;
                        end = ((packed >> 16) & 0xffff) as u32;
                    }
                    let (start, end) = (start as usize, end as usize);
                    let expected = text.replace("\r\n", "\n").replace('\r', "\n");
                    if end > copied || start > end {
                        return Ok(false);
                    }
                    if start != end {
                        return Ok(String::from_utf16_lossy(&data[start..end])
                            .replace("\r\n", "\n")
                            .replace('\r', "\n")
                            == expected);
                    }
                    for length in [
                        text.encode_utf16().count(),
                        expected.replace('\n', "\r\n").encode_utf16().count(),
                    ] {
                        let from = start.saturating_sub(length);
                        if String::from_utf16_lossy(&data[from..end])
                            .replace("\r\n", "\n")
                            .replace('\r', "\n")
                            == expected
                        {
                            return Ok(true);
                        }
                    }
                    return Ok(false);
                }
                unsafe {
                    let automation: IUIAutomation =
                        CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
                    let element = automation.GetFocusedElement()?;
                    if element.CurrentIsPassword()?.as_bool() {
                        return Ok(false);
                    }
                    let pattern = element
                        .GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)?;
                    let ranges = pattern.GetSelection()?;
                    if ranges.Length()? != 1 {
                        return Ok(false);
                    }
                    let current = ranges.GetElement(0)?;
                    let expected = text.replace("\r\n", "\n").replace('\r', "\n");
                    let collapsed = current.CompareEndpoints(
                        TextPatternRangeEndpoint_Start,
                        &current,
                        TextPatternRangeEndpoint_End,
                    )? == 0;
                    for length in [
                        text.chars().count(),
                        text.encode_utf16().count(),
                        expected.replace('\n', "\r\n").chars().count(),
                    ] {
                        let range = current.Clone()?;
                        if collapsed {
                            range.MoveEndpointByUnit(
                                TextPatternRangeEndpoint_Start,
                                TextUnit_Character,
                                -(length as i32),
                            )?;
                        }
                        if range
                            .GetText((text.encode_utf16().count() * 2 + 8) as i32)?
                            .to_string()
                            .replace("\r\n", "\n")
                            .replace('\r', "\n")
                            == expected
                        {
                            return Ok(true);
                        }
                        if !collapsed {
                            break;
                        }
                    }
                    Ok(false)
                }
            })()
            .unwrap_or(false);
            if observed {
                break true;
            }
            if std::time::Instant::now() >= deadline
                || super::Focus::current().map(super::Focus::identity) != Some(origin)
            {
                break false;
            }
            std::thread::sleep(std::time::Duration::from_millis(40));
        };
        let _ = sender.send(confirmed);
    });
    receiver
}
