//! Windows UIA providers track text ranges as edits move their endpoints.
//! Never fall back to reading the entire control, a keyboard hook or clipboard.
use crate::desktop::Focus;
use anyhow::{Result, ensure};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};
use windows::Win32::{System::Com::*, UI::Accessibility::*};

static SESSION: AtomicU64 = AtomicU64::new(0);
pub fn cancel() {
    SESSION.fetch_add(1, Ordering::SeqCst);
}

pub fn start(root: PathBuf, origin: (usize, usize), text: &str) {
    cancel();
    if text.len() > 2048 || text.trim().is_empty() || text.contains(['\r', '\n']) {
        return;
    }
    let ticket = SESSION.load(Ordering::SeqCst);
    let original = text.to_owned();
    let _ = std::thread::Builder::new()
        .name("watch-dictation".into())
        .spawn(move || unsafe {
            if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
                return;
            }
            let _ = observe(root, origin, original, ticket);
            CoUninitialize();
        });
}

fn observe(root: PathBuf, origin: (usize, usize), original: String, ticket: u64) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(30);
    let current = || {
        SESSION.load(Ordering::SeqCst) == ticket
            && Instant::now() < deadline
            && Focus::current().map(Focus::identity) == Some(origin)
    };
    ensure!(current(), "Focus changed");
    unsafe {
        let automation: IUIAutomation =
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
        let field = automation.GetFocusedElement()?;
        let focused = || -> Result<bool> {
            Ok(current()
                && automation
                    .CompareElements(&field, &automation.GetFocusedElement()?)?
                    .as_bool()
                && field.CurrentHasKeyboardFocus()?.as_bool()
                && !field.CurrentIsPassword()?.as_bool()
                && field.CurrentIsEnabled()?.as_bool())
        };
        ensure!(focused()?, "Unavailable field");
        let pattern = field.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)?;
        let selection = || -> Result<IUIAutomationTextRange> {
            let ranges = pattern.GetSelection()?;
            ensure!(ranges.Length()? == 1, "Multiple selections");
            Ok(ranges.GetElement(0)?)
        };
        let start = TextPatternRangeEndpoint_Start;
        let end = TextPatternRangeEndpoint_End;
        let range = selection()?.Clone()?;
        ensure!(
            range.CompareEndpoints(start, &range, end)? == 0,
            "Expected caret"
        );
        let units = original.chars().count() as i32;
        ensure!(
            range.MoveEndpointByUnit(start, TextUnit_Character, -units)? == -units,
            "Untracked range"
        );
        let limit = original.encode_utf16().count() as i32 + 96;
        ensure!(range.GetText(limit)? == original, "Unconfirmed insertion");
        let mut previous = original.clone();
        let mut last_change = Instant::now();
        loop {
            std::thread::sleep(Duration::from_millis(400));
            if !focused()? {
                break;
            }
            let caret = selection()?;
            if caret.CompareEndpoints(start, &range, start)? < 0
                || caret.CompareEndpoints(end, &range, end)? > 0
            {
                break;
            }
            let text = range.GetText(limit)?.to_string();
            if text.encode_utf16().count() >= limit as usize || text.contains(['\r', '\n']) {
                break;
            }
            if text != previous {
                last_change = Instant::now();
                previous = text;
                continue;
            }
            if previous == original || last_change.elapsed() < Duration::from_secs(2) {
                continue;
            }
            if let Some((a, b)) = super::change(&original, &previous)
                && focused()?
            {
                super::modify(&root, |all| {
                    if current() {
                        super::record(all, a, b);
                    }
                    Ok(())
                })?;
            }
            break;
        }
    }
    Ok(())
}
