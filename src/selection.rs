use crate::{
    desktop::{self, Focus},
    shortcut_input,
};
use anyhow::{Context, Result, ensure};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};
use windows::Win32::{
    System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
        CoUninitialize,
    },
    UI::{
        Accessibility::*,
        Input::KeyboardAndMouse::{IsWindowEnabled, VIRTUAL_KEY},
    },
};

#[derive(Debug)]
pub enum TextIssue {
    NoSelection,
    Unavailable,
    TooLong,
}
impl std::fmt::Display for TextIssue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::NoSelection => "No text selected",
            Self::Unavailable => "No text available",
            Self::TooLong => "Text too long",
        })
    }
}
impl std::error::Error for TextIssue {}
pub fn failure_message(error: &anyhow::Error, fallback: &'static str) -> &'static str {
    match error.downcast_ref::<TextIssue>() {
        Some(TextIssue::NoSelection) => "No text selected",
        Some(TextIssue::Unavailable) => "No text available",
        Some(TextIssue::TooLong) => "Text too long",
        None => fallback,
    }
}

const MAX_UNITS: usize = 4000;

pub struct Outcome {
    pub text: String,
    pub can_replace: bool,
    pub generation: u64,
}

struct Com;
impl Drop for Com {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

struct Selected {
    text: String,
    editable: bool,
    source: Source,
}

enum Source {
    Automation {
        automation: IUIAutomation,
        element: IUIAutomationElement,
        pattern: IUIAutomationTextPattern,
        range: IUIAutomationTextRange,
    },
    Native {
        handle: usize,
        start: u32,
        end: u32,
    },
}

fn native_message(handle: usize, message: u32, wp: usize, lp: isize) -> Result<usize> {
    use windows::Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        UI::WindowsAndMessaging::*,
    };
    let mut result = 0;
    ensure!(
        unsafe {
            SendMessageTimeoutW(
                HWND(handle as *mut _),
                message,
                WPARAM(wp),
                LPARAM(lp),
                SMTO_ABORTIFHUNG,
                1000,
                Some(&mut result),
            )
        }
        .0 != 0,
        TextIssue::Unavailable
    );
    Ok(result)
}

fn native_selection(handle: usize, expand_empty: bool) -> Result<(String, u32, u32, bool)> {
    use windows::Win32::{
        Foundation::HWND,
        UI::{
            Controls::{EM_GETSEL, EM_SETSEL},
            WindowsAndMessaging::*,
        },
    };
    ensure!(
        unsafe { IsWindowEnabled(HWND(handle as *mut _)) }.as_bool(),
        TextIssue::Unavailable
    );
    let style = unsafe { GetWindowLongPtrW(HWND(handle as *mut _), GWL_STYLE) } as u32;
    ensure!(style & ES_PASSWORD as u32 == 0, TextIssue::Unavailable);
    let (mut start, mut end) = (0u32, 0u32);
    let packed = native_message(
        handle,
        EM_GETSEL,
        &mut start as *mut u32 as usize,
        &mut end as *mut u32 as isize,
    )?;
    if packed as u32 != u32::MAX {
        start = (packed & 0xffff) as u32;
        end = ((packed >> 16) & 0xffff) as u32;
    }
    let select_all = start == end && expand_empty;
    ensure!(end > start || select_all, TextIssue::NoSelection);
    ensure!((end - start) as usize <= MAX_UNITS, TextIssue::TooLong);
    let length = native_message(handle, WM_GETTEXTLENGTH, 0, 0)?;
    ensure!(
        length <= 1_000_000,
        "The selected text field is too large to read safely."
    );
    let mut buffer = vec![0u16; length + 1];
    let copied = native_message(
        handle,
        WM_GETTEXT,
        buffer.len(),
        buffer.as_mut_ptr() as isize,
    )?;
    if select_all {
        ensure!(copied <= MAX_UNITS, TextIssue::TooLong);
        start = 0;
        end = copied as u32;
        let text = String::from_utf16_lossy(&buffer[..copied]);
        validate(&text)?;
        native_message(handle, EM_SETSEL, 0, end as isize)?;
    }
    ensure!(
        end as usize <= copied && start <= end,
        TextIssue::NoSelection
    );
    let text = String::from_utf16_lossy(&buffer[start as usize..end as usize]);
    validate(&text)?;
    Ok((text, start, end, style & ES_READONLY as u32 == 0))
}

impl Selected {
    fn capture(origin: (usize, usize), generation: u64, cancelled: &AtomicBool) -> Result<Self> {
        use windows::Win32::{Foundation::HWND, UI::WindowsAndMessaging::GetClassNameW};
        let mut class = [0u16; 128];
        let count = unsafe { GetClassNameW(HWND(origin.1 as *mut _), &mut class) };
        let class = String::from_utf16_lossy(&class[..count.max(0) as usize]).to_ascii_uppercase();
        if class == "EDIT" || class.starts_with("WINDOWSFORMS10.EDIT.") {
            let (text, start, end, editable) = native_selection(origin.1, true)?;
            return Ok(Self {
                text,
                editable,
                source: Source::Native {
                    handle: origin.1,
                    start,
                    end,
                },
            });
        }
        unsafe {
            let automation: IUIAutomation =
                CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
            let element = automation
                .GetFocusedElement()
                .context(TextIssue::Unavailable)?;
            ensure!(
                !element.CurrentIsPassword()?.as_bool(),
                TextIssue::Unavailable
            );
            ensure!(
                element.CurrentIsEnabled()?.as_bool(),
                TextIssue::Unavailable
            );
            // A provider can be starting up when the shortcut wakes an editor.
            // Retry reads only, and never expand a stale range in another field.
            let same_field = || -> Result<bool> {
                Ok(!cancelled.load(Ordering::Acquire)
                    && generation == shortcut_input::generation()
                    && Focus::current().map(Focus::identity) == Some(origin)
                    && automation
                        .CompareElements(&element, &automation.GetFocusedElement()?)?
                        .as_bool()
                    && !element.CurrentIsPassword()?.as_bool()
                    && element.CurrentIsEnabled()?.as_bool())
            };
            let (pattern, mut range, text, empty) = wait_for_selection(|| {
                let pattern =
                    element.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)?;
                let ranges = pattern.GetSelection()?;
                let count = ranges.Length()?;
                ensure!(count <= 1, TextIssue::NoSelection);
                let current = if count == 1 {
                    Some(ranges.GetElement(0)?)
                } else {
                    None
                };
                let (range, empty) = match current {
                    Some(range)
                        if range.CompareEndpoints(
                            TextPatternRangeEndpoint_Start,
                            &range,
                            TextPatternRangeEndpoint_End,
                        )? != 0 =>
                    {
                        (range, false)
                    }
                    _ => (pattern.DocumentRange()?, true),
                };
                let text = range.GetText((MAX_UNITS + 1) as i32)?.to_string();
                if text.trim().is_empty() {
                    return Ok(None);
                }
                validate(&text)?;
                Ok(Some((pattern, range, text, empty)))
            })?;
            ensure!(same_field()?, TextIssue::Unavailable);
            let mut confirmed = true;
            if empty {
                // Electron applies Select asynchronously. Never issue it twice or
                // accept a partial selection as the whole document.
                let _ = range.Select();
                let selected = wait_for_selection(|| {
                    let selected = pattern.GetSelection()?;
                    let count = selected.Length()?;
                    ensure!(count <= 1, TextIssue::NoSelection);
                    if count != 1 {
                        return Ok(None);
                    }
                    let current = selected.GetElement(0)?;
                    let actual = current.GetText((MAX_UNITS + 1) as i32)?.to_string();
                    Ok((actual == text).then_some(current))
                });
                ensure!(same_field()?, TextIssue::Unavailable);
                match selected {
                    Ok(current) => range = current,
                    Err(error)
                        if matches!(
                            error.downcast_ref::<TextIssue>(),
                            Some(TextIssue::Unavailable)
                        ) =>
                    {
                        // If the editor won't confirm Select, clean the unchanged
                        // document for manual paste only, never replace blindly.
                        let actual = pattern
                            .DocumentRange()?
                            .GetText((MAX_UNITS + 1) as i32)?
                            .to_string();
                        ensure!(actual == text, TextIssue::Unavailable);
                        confirmed = false;
                    }
                    Err(error) => return Err(error),
                }
            }
            let editable = confirmed
                && range
                    .GetAttributeValue(UIA_IsReadOnlyAttributeId)
                    .ok()
                    .and_then(|value| bool::try_from(&value).ok())
                    .is_some_and(|read_only| !read_only);
            Ok(Self {
                text,
                editable,
                source: Source::Automation {
                    automation,
                    element,
                    pattern,
                    range,
                },
            })
        }
    }

    fn unchanged(&self) -> bool {
        (|| -> Result<bool> {
            match &self.source {
                Source::Native { handle, start, end } => {
                    let (text, current_start, current_end, editable) =
                        native_selection(*handle, false)?;
                    Ok(text == self.text
                        && current_start == *start
                        && current_end == *end
                        && editable)
                }
                Source::Automation {
                    automation,
                    element,
                    pattern,
                    range,
                } => unsafe {
                    let focused = automation.GetFocusedElement()?;
                    if !automation.CompareElements(element, &focused)?.as_bool() {
                        return Ok(false);
                    }
                    let ranges = pattern.GetSelection()?;
                    if ranges.Length()? != 1 {
                        return Ok(false);
                    }
                    let current = ranges.GetElement(0)?;
                    Ok(current.GetText((MAX_UNITS + 1) as i32)? == self.text
                        && current.CompareEndpoints(
                            TextPatternRangeEndpoint_Start,
                            range,
                            TextPatternRangeEndpoint_Start,
                        )? == 0
                        && current.CompareEndpoints(
                            TextPatternRangeEndpoint_End,
                            range,
                            TextPatternRangeEndpoint_End,
                        )? == 0)
                },
            }
        })()
        .unwrap_or(false)
    }
}

// Wait only on the selection worker, without issuing another selection request.
fn wait_for_selection<T>(mut read: impl FnMut() -> Result<Option<T>>) -> Result<T> {
    let deadline = Instant::now() + Duration::from_millis(500);
    let mut last_error = None;
    loop {
        match read() {
            Ok(Some(selected)) => return Ok(selected),
            Ok(None) => {}
            Err(error)
                if matches!(
                    error.downcast_ref::<TextIssue>(),
                    Some(TextIssue::TooLong | TextIssue::NoSelection)
                ) =>
            {
                return Err(error);
            }
            Err(error) => last_error = Some(error),
        }
        if Instant::now() >= deadline {
            return match last_error {
                Some(error) => Err(error.context(TextIssue::Unavailable)),
                None => Err(TextIssue::Unavailable.into()),
            };
        }
        thread::sleep(Duration::from_millis(10));
    }
}

fn validate(text: &str) -> Result<()> {
    ensure!(!text.trim().is_empty(), TextIssue::Unavailable);
    ensure!(text.encode_utf16().count() <= MAX_UNITS, TextIssue::TooLong);
    Ok(())
}

pub fn run(
    origin: (usize, usize),
    trigger: u16,
    generation: u64,
    cancelled: &AtomicBool,
    captured: impl FnOnce(&str),
    cleanup: impl FnOnce(&str) -> Result<String>,
) -> Result<Outcome> {
    let deadline = Instant::now() + Duration::from_secs(5);
    while desktop::modifiers_down() || desktop::key_down(VIRTUAL_KEY(trigger)) {
        ensure!(
            !cancelled.load(Ordering::Acquire),
            "Selection cleanup cancelled."
        );
        ensure!(
            Instant::now() < deadline,
            "Release the shortcut keys and try again."
        );
        thread::sleep(Duration::from_millis(5));
    }
    ensure!(
        !cancelled.load(Ordering::Acquire),
        "Selection cleanup cancelled."
    );
    ensure!(
        Focus::current().map(Focus::identity) == Some(origin),
        TextIssue::Unavailable
    );
    ensure!(
        generation == shortcut_input::generation(),
        "The selection changed. Select text and try again."
    );
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
    let _com = Com;
    let selected = Selected::capture(origin, generation, cancelled)?;
    ensure!(
        generation == shortcut_input::generation(),
        "The selection changed. Select text and try again."
    );
    ensure!(
        !cancelled.load(Ordering::Acquire),
        "Selection cleanup cancelled."
    );
    captured(&selected.text);
    let text = cleanup(&selected.text)?;
    ensure!(
        !text.trim().is_empty(),
        "The cleanup model returned no text. Your selection was left unchanged."
    );
    ensure!(
        !cancelled.load(Ordering::Acquire),
        "Selection cleanup cancelled."
    );
    let can_replace = selected.editable
        && generation == shortcut_input::generation()
        && Focus::current().map(Focus::identity) == Some(origin)
        && selected.unchanged();
    Ok(Outcome {
        text,
        can_replace,
        generation,
    })
}

#[cfg(test)]
mod tests;
