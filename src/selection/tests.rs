use super::*;
use std::{
    fs,
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::Arc,
};
use windows::{
    Win32::{
        Foundation::*,
        System::Threading::{AttachThreadInput, CREATE_NO_WINDOW, GetCurrentThreadId},
        UI::{Controls::*, Input::KeyboardAndMouse::SetFocus, WindowsAndMessaging::*},
    },
    core::w,
};

const RAW: &str = "um hello this is a test";
const CLEAN: &str = "Hello, this is a test.";
const PREFIX: &str = "Before: ";
const SUFFIX: &str = " :after";

#[test]
fn empty_and_oversized_selections_are_rejected_without_truncation() {
    assert!(validate("").is_err());
    let unavailable = anyhow::Error::new(TextIssue::Unavailable);
    assert_eq!(
        failure_message(&unavailable, "Cleanup failed"),
        "No text available"
    );
    assert_eq!(
        failure_message(
            &anyhow::Error::new(TextIssue::NoSelection),
            "Cleanup failed"
        ),
        "No text selected"
    );
    assert!(validate(" \n\t").is_err());
    assert!(validate("A selected sentence.").is_ok());
    assert!(validate(&"a".repeat(MAX_UNITS)).is_ok());
    assert!(validate(&"a".repeat(MAX_UNITS + 1)).is_err());
    assert!(validate(&"\u{1f600}".repeat(MAX_UNITS / 2 + 1)).is_err());
}

#[test]
fn delayed_provider_selection_is_read_after_it_becomes_available() {
    let mut reads = 0;
    let selected = wait_for_selection(|| {
        reads += 1;
        if reads == 1 {
            anyhow::bail!("Provider is updating its selection");
        }
        // Electron can report the previous caret and then an empty selected range.
        Ok(if reads < 4 {
            None
        } else {
            Some("Actual selected text")
        })
    })
    .unwrap();
    assert_eq!(selected, "Actual selected text");
    assert_eq!(reads, 4);
}

#[test]
fn multi_selection_is_never_retried_as_a_whole_document() {
    let mut calls = 0;
    let result = wait_for_selection(|| {
        calls += 1;
        if calls == 1 {
            return Err(TextIssue::NoSelection.into());
        }
        Ok(Some("wrong document"))
    });
    assert_eq!(calls, 1);
    assert_eq!(
        failure_message(&result.unwrap_err(), "Cleanup failed"),
        "No text selected"
    );
}

#[test]
fn unavailable_provider_selection_has_a_bounded_short_error() {
    let started = Instant::now();
    let error = wait_for_selection::<String>(|| Ok(None)).unwrap_err();
    assert_eq!(
        failure_message(&error, "Cleanup failed"),
        "No text available"
    );
    assert!(started.elapsed() < Duration::from_secs(2));
    let error = wait_for_selection::<String>(|| Err(TextIssue::TooLong.into())).unwrap_err();
    assert_eq!(failure_message(&error, "Cleanup failed"), "Text too long");
}

struct Helper {
    child: Child,
    root: PathBuf,
    window: usize,
    edit: usize,
}
impl Helper {
    fn start() -> Self {
        Self::start_kind(false)
    }
    fn start_kind(rich: bool) -> Self {
        Self::start_options(rich, false)
    }
    fn start_options(rich: bool, block_paste: bool) -> Self {
        let root = std::env::temp_dir().join(format!(
            "wispr-selection-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        let child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "selection::tests::native_selection_helper",
                "--nocapture",
            ])
            .env("WISPR_SELECTION_FIXTURE", &root)
            .env("WISPR_SELECTION_RICH", if rich { "1" } else { "0" })
            .env(
                "WISPR_SELECTION_BLOCK_PASTE",
                if block_paste { "1" } else { "0" },
            )
            .creation_flags(CREATE_NO_WINDOW.0)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut helper = Self {
            child,
            root,
            window: 0,
            edit: 0,
        };
        let deadline = Instant::now() + Duration::from_secs(10);
        while !helper.root.join("ready.json").is_file() {
            assert!(
                helper.child.try_wait().unwrap().is_none(),
                "Native edit helper exited"
            );
            assert!(Instant::now() < deadline, "Native edit helper timed out");
            thread::sleep(Duration::from_millis(10));
        }
        let handles: [usize; 2] =
            serde_json::from_slice(&fs::read(helper.root.join("ready.json")).unwrap()).unwrap();
        helper.window = handles[0];
        helper.edit = handles[1];
        helper
    }
    fn origin(&self) -> (usize, usize) {
        (self.window, self.edit)
    }
    fn set_text(&self, text: &str) {
        let text: Vec<_> = text.encode_utf16().chain([0]).collect();
        unsafe {
            assert_ne!(
                SendMessageW(
                    HWND(self.edit as *mut _),
                    WM_SETTEXT,
                    WPARAM(0),
                    LPARAM(text.as_ptr() as isize)
                )
                .0,
                0
            );
        }
    }
    fn reset(&self) {
        unsafe {
            let text = format!("{PREFIX}{RAW}{SUFFIX}\0")
                .encode_utf16()
                .collect::<Vec<_>>();
            assert_ne!(
                SendMessageW(
                    HWND(self.edit as *mut _),
                    WM_SETTEXT,
                    WPARAM(0),
                    LPARAM(text.as_ptr() as isize)
                )
                .0,
                0
            );
            SendMessageW(
                HWND(self.edit as *mut _),
                EM_SETSEL,
                WPARAM(PREFIX.len()),
                LPARAM((PREFIX.len() + RAW.len()) as isize),
            );
        }
    }
    fn text(&self) -> String {
        unsafe {
            let mut buffer = [0u16; 512];
            let count = SendMessageW(
                HWND(self.edit as *mut _),
                WM_GETTEXT,
                WPARAM(buffer.len()),
                LPARAM(buffer.as_mut_ptr() as isize),
            )
            .0;
            String::from_utf16_lossy(&buffer[..count as usize])
        }
    }
}
impl Drop for Helper {
    fn drop(&mut self) {
        if self.window != 0 {
            let _ = unsafe {
                PostMessageW(HWND(self.window as *mut _), WM_CLOSE, WPARAM(0), LPARAM(0))
            };
        }
        let deadline = Instant::now() + Duration::from_secs(3);
        while self.child.try_wait().ok().flatten().is_none() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
        }
        let _ = self.child.wait();
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn job(
    origin: (usize, usize),
    cleanup: impl FnOnce(&str) -> Result<String> + Send + 'static,
) -> Result<Outcome> {
    thread::spawn(move || {
        run(
            origin,
            0,
            shortcut_input::generation(),
            &AtomicBool::new(false),
            |_| {},
            cleanup,
        )
    })
    .join()
    .unwrap()
}

#[test]
#[ignore = "Opens an isolated native editor and tests cross-process selection, replacement, and guards; no microphone"]
fn native_selection_replaces_only_the_unchanged_editable_selection() {
    let helper = Helper::start();
    let focus_deadline = Instant::now() + Duration::from_secs(3);
    while Focus::current().map(Focus::identity) != Some(helper.origin()) {
        assert!(
            Instant::now() < focus_deadline,
            "Native test editor did not receive focus"
        );
        thread::sleep(Duration::from_millis(10));
    }
    helper.reset();
    let outcome = job(helper.origin(), |raw| {
        assert_eq!(raw, RAW);
        Ok(CLEAN.into())
    })
    .unwrap();
    assert!(
        outcome.can_replace,
        "Unchanged writable edit should permit replacement"
    );
    assert_eq!(outcome.text, CLEAN);
    assert!(
        Focus::current()
            .unwrap()
            .replace_selection_direct(&outcome.text)
            .unwrap_or(false)
    );
    let deadline = Instant::now() + Duration::from_secs(2);
    while helper.text() != format!("{PREFIX}{CLEAN}{SUFFIX}") {
        assert!(
            Instant::now() < deadline,
            "Replacement did not preserve surrounding text: {}",
            helper.text()
        );
        thread::sleep(Duration::from_millis(10));
    }
    helper.reset();
    let active = job(helper.origin(), |_| {
        shortcut_input::record_activity();
        Ok(CLEAN.into())
    })
    .unwrap();
    assert!(!active.can_replace);
    assert!(
        !desktop::verify_insertion(helper.origin(), CLEAN.to_owned())
            .recv_timeout(Duration::from_secs(3))
            .unwrap()
    );
    helper.reset();
    let edit = helper.edit;
    let changed = job(helper.origin(), move |_| {
        unsafe {
            SendMessageW(HWND(edit as *mut _), EM_SETSEL, WPARAM(0), LPARAM(2));
        }
        Ok(CLEAN.into())
    })
    .unwrap();
    assert!(!changed.can_replace);
    helper.reset();
    unsafe {
        SendMessageW(
            HWND(helper.edit as *mut _),
            EM_SETREADONLY,
            WPARAM(1),
            LPARAM(0),
        );
    }
    assert!(
        !job(helper.origin(), |_| Ok(CLEAN.into()))
            .unwrap()
            .can_replace
    );
    unsafe {
        SendMessageW(
            HWND(helper.edit as *mut _),
            EM_SETREADONLY,
            WPARAM(0),
            LPARAM(0),
        );
    }
    helper.reset();
    unsafe {
        SendMessageW(HWND(helper.edit as *mut _), EM_SETSEL, WPARAM(0), LPARAM(0));
    }
    let all = job(helper.origin(), |raw| {
        assert_eq!(raw, format!("{PREFIX}{RAW}{SUFFIX}"));
        Ok(CLEAN.into())
    })
    .unwrap();
    assert!(all.can_replace);
    helper.set_text("");
    let empty = job(helper.origin(), |_| {
        panic!("Empty field must not reach cleanup")
    })
    .err()
    .unwrap();
    assert_eq!(
        failure_message(&empty, "Cleanup failed"),
        "No text available"
    );
    helper.reset();
    assert!(job(helper.origin(), |_| Ok(String::new())).is_err());
    assert!(
        job(helper.origin(), |_| anyhow::bail!(
            "Synthetic cleanup failure"
        ))
        .is_err()
    );
    let origin = helper.origin();
    let cancelled = thread::spawn(move || {
        let cancel = Arc::new(AtomicBool::new(false));
        let inside = cancel.clone();
        run(
            origin,
            0,
            shortcut_input::generation(),
            &cancel,
            |_| {},
            move |_| {
                inside.store(true, Ordering::Release);
                Ok(CLEAN.into())
            },
        )
    })
    .join()
    .unwrap();
    assert!(cancelled.is_err());
    assert_eq!(helper.text(), format!("{PREFIX}{RAW}{SUFFIX}"));
    unsafe {
        SendMessageW(
            HWND(helper.edit as *mut _),
            EM_SETPASSWORDCHAR,
            WPARAM(42),
            LPARAM(0),
        );
    }
    assert!(
        job(helper.origin(), |_| panic!(
            "Password fields must not reach cleanup"
        ))
        .is_err()
    );
    unsafe {
        SendMessageW(
            HWND(helper.edit as *mut _),
            EM_SETPASSWORDCHAR,
            WPARAM(0),
            LPARAM(0),
        );
    }
}

#[test]
#[ignore = "Opens an isolated Windows RichEdit control to exercise UI Automation"]
fn rich_edit_selection_and_caret_cleanup() {
    let helper = Helper::start_kind(true);
    let deadline = Instant::now() + Duration::from_secs(3);
    while Focus::current().map(Focus::identity) != Some(helper.origin()) {
        assert!(
            Instant::now() < deadline,
            "Test editor did not receive focus"
        );
        thread::sleep(Duration::from_millis(10));
    }
    helper.reset();
    let selected = job(helper.origin(), |raw| {
        assert_eq!(raw, RAW);
        Ok(CLEAN.into())
    })
    .unwrap();
    assert!(selected.can_replace);
    unsafe {
        SendMessageW(HWND(helper.edit as *mut _), EM_SETSEL, WPARAM(0), LPARAM(0));
    }
    let all = job(helper.origin(), |raw| {
        assert_eq!(raw.trim_end(), format!("{PREFIX}{RAW}{SUFFIX}"));
        Ok(CLEAN.into())
    })
    .unwrap();
    assert!(all.can_replace);
}

#[test]
#[ignore = "Subprocess helper for the native selection test"]
fn native_selection_helper() {
    let Some(root) = std::env::var_os("WISPR_SELECTION_FIXTURE").map(PathBuf::from) else {
        return;
    };
    unsafe {
        let window = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            w!("STATIC"),
            w!("Wispr Broke selection test"),
            WS_OVERLAPPEDWINDOW,
            50,
            50,
            560,
            220,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        let rich = std::env::var("WISPR_SELECTION_RICH").as_deref() == Ok("1");
        if rich {
            windows::Win32::System::LibraryLoader::LoadLibraryW(w!("Msftedit.dll")).unwrap();
        }
        let edit = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            if rich { w!("RICHEDIT50W") } else { w!("EDIT") },
            w!(""),
            WS_CHILD | WS_VISIBLE | WINDOW_STYLE(ES_MULTILINE as u32),
            10,
            10,
            520,
            150,
            window,
            None,
            None,
            None,
        )
        .unwrap();
        if std::env::var("WISPR_SELECTION_BLOCK_PASTE").as_deref() == Ok("1") {
            let old = SetWindowLongPtrW(edit, GWLP_WNDPROC, block_paste_proc as *const () as isize);
            assert_ne!(old, 0);
            ORIGINAL_EDIT_PROC.set(old);
        }
        let _ = ShowWindow(window, SW_SHOWNORMAL);
        let foreground_thread = GetWindowThreadProcessId(GetForegroundWindow(), None);
        let current_thread = GetCurrentThreadId();
        let attached = AttachThreadInput(current_thread, foreground_thread, true).as_bool();
        let _ = SetForegroundWindow(window);
        let _ = SetFocus(edit);
        if attached {
            let _ = AttachThreadInput(current_thread, foreground_thread, false);
        }

        fs::write(
            root.join("ready.json"),
            serde_json::to_vec(&[window.0 as usize, edit.0 as usize]).unwrap(),
        )
        .unwrap();
        while IsWindow(window).as_bool() {
            let mut message = MSG::default();
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            thread::sleep(Duration::from_millis(2));
        }
    }
}
use windows::Win32::UI::Input::KeyboardAndMouse::*;

fn press(shortcut: &crate::preferences::Shortcut) {
    let mut keys = Vec::new();
    for (flag, key) in [
        (MOD_CONTROL.0, VK_CONTROL),
        (MOD_SHIFT.0, VK_SHIFT),
        (MOD_ALT.0, VK_MENU),
        (MOD_WIN.0, VK_LWIN),
    ] {
        if shortcut.modifiers & flag != 0 {
            keys.push(key);
        }
    }
    keys.push(VIRTUAL_KEY(shortcut.key));
    let inputs: Vec<_> = keys
        .iter()
        .map(|key| (*key, false))
        .chain(keys.iter().rev().map(|key| (*key, true)))
        .map(|(key, up)| INPUT {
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
    assert_eq!(
        unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) } as usize,
        inputs.len()
    );
}

fn clipboard_text() -> String {
    use windows::Win32::{
        Foundation::HGLOBAL,
        System::{DataExchange::*, Memory::*},
    };
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        unsafe {
            if OpenClipboard(None).is_ok() {
                if let Ok(handle) = GetClipboardData(13) {
                    let pointer = GlobalLock(HGLOBAL(handle.0)) as *const u16;
                    if !pointer.is_null() {
                        let mut length = 0;
                        while length < 10000 && *pointer.add(length) != 0 {
                            length += 1;
                        }
                        let text =
                            String::from_utf16_lossy(std::slice::from_raw_parts(pointer, length));
                        let _ = GlobalUnlock(HGLOBAL(handle.0));
                        CloseClipboard().unwrap();
                        return text;
                    }
                }
                CloseClipboard().unwrap();
            }
        }
        assert!(
            Instant::now() < deadline,
            "Cleaned text was not available on the clipboard"
        );
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
#[ignore = "Requires the updated app running with a configured cleanup model; edits only an isolated native editor; restores clipboard on success and keeps read-only results"]
fn native_selection_shortcut_runs_the_real_model_and_restores_the_clipboard() {
    assert_eq!(
        std::env::var("WISPR_SELECTION_APP_TEST").as_deref(),
        Ok("1"),
        "Set WISPR_SELECTION_APP_TEST=1 with the updated app running"
    );
    let helper = Helper::start_kind(true);
    let deadline = Instant::now() + Duration::from_secs(3);
    while Focus::current().map(Focus::identity) != Some(helper.origin()) {
        assert!(
            Instant::now() < deadline,
            "Test editor did not receive focus"
        );
        thread::sleep(Duration::from_millis(10));
    }
    helper.set_text("first\r\nsecond");
    unsafe {
        SendMessageW(
            HWND(helper.edit as *mut _),
            EM_SETSEL,
            WPARAM(13),
            LPARAM(13),
        );
    }
    assert!(
        desktop::verify_insertion(helper.origin(), "first\nsecond".into())
            .recv_timeout(Duration::from_secs(3))
            .unwrap()
    );
    helper.reset();
    let shortcut = crate::settings::Settings::load()
        .unwrap()
        .preferences
        .selection_cleanup_shortcut;
    desktop::copy_text(HWND(helper.window as *mut _), "Previous clipboard").unwrap();
    set_extra_clipboard_format(HWND(helper.window as *mut _));
    assert_eq!(
        Focus::current().map(Focus::identity),
        Some(helper.origin()),
        "Editor lost focus before cleanup trigger"
    );
    press(&shortcut);
    let deadline = Instant::now() + Duration::from_secs(60);
    let text = loop {
        let text = helper.text();
        if text != format!("{PREFIX}{RAW}{SUFFIX}") {
            break text;
        }
        assert!(
            Instant::now() < deadline,
            "The app did not replace the unchanged selection"
        );
        thread::sleep(Duration::from_millis(20));
    };
    let cleaned = text
        .strip_prefix(PREFIX)
        .and_then(|text| text.strip_suffix(SUFFIX))
        .expect("Surrounding text must remain unchanged");
    assert!(!cleaned.trim().is_empty());
    assert!(!cleaned.to_ascii_lowercase().starts_with("um "));
    thread::sleep(Duration::from_millis(700));
    assert_eq!(clipboard_text(), "Previous clipboard");
    assert_extra_clipboard_format();
    unsafe {
        SendMessageW(HWND(helper.edit as *mut _), EM_UNDO, WPARAM(0), LPARAM(0));
    }
    assert_eq!(helper.text(), format!("{PREFIX}{RAW}{SUFFIX}"));
    helper.set_text(RAW);
    unsafe {
        use windows::Win32::System::DataExchange::*;
        OpenClipboard(HWND(helper.window as *mut _)).unwrap();
        EmptyClipboard().unwrap();
        CloseClipboard().unwrap();
    }
    unsafe {
        SendMessageW(
            HWND(helper.edit as *mut _),
            EM_SETSEL,
            WPARAM(RAW.len()),
            LPARAM(RAW.len() as isize),
        );
    }
    press(&shortcut);
    let deadline = Instant::now() + Duration::from_secs(60);
    while helper.text() == RAW {
        assert!(
            Instant::now() < deadline,
            "The app did not clean all text with only a caret"
        );
        thread::sleep(Duration::from_millis(20));
    }
    assert!(!helper.text().trim().is_empty());
    assert!(!helper.text().to_ascii_lowercase().starts_with("um "));
    thread::sleep(Duration::from_millis(700));
    assert!(
        !unsafe { windows::Win32::System::DataExchange::IsClipboardFormatAvailable(13) }.is_ok()
    );
    helper.reset();
    unsafe {
        SendMessageW(
            HWND(helper.edit as *mut _),
            EM_SETREADONLY,
            WPARAM(1),
            LPARAM(0),
        );
    }
    desktop::copy_text(HWND(helper.window as *mut _), "Selection test marker").unwrap();
    press(&shortcut);
    let deadline = Instant::now() + Duration::from_secs(60);
    while clipboard_text() == "Selection test marker" {
        assert!(
            Instant::now() < deadline,
            "The app did not copy cleaned read-only text"
        );
        thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(helper.text(), format!("{PREFIX}{RAW}{SUFFIX}"));
    assert!(!clipboard_text().to_ascii_lowercase().starts_with("um "));
}

fn set_extra_clipboard_format(owner: HWND) {
    use windows::Win32::System::{DataExchange::*, Memory::*};
    unsafe {
        OpenClipboard(owner).unwrap();
        let kind = RegisterClipboardFormatW(w!("WisprBroke.TestSnapshot"));
        let data = b"saved\0";
        let handle = GlobalAlloc(GMEM_MOVEABLE, data.len()).unwrap();
        let pointer = GlobalLock(handle).cast::<u8>();
        std::ptr::copy_nonoverlapping(data.as_ptr(), pointer, data.len());
        let _ = GlobalUnlock(handle);
        SetClipboardData(kind, HANDLE(handle.0)).unwrap();
        CloseClipboard().unwrap();
    }
}

fn assert_extra_clipboard_format() {
    use windows::Win32::System::{DataExchange::*, Memory::*};
    unsafe {
        OpenClipboard(None).unwrap();
        let kind = RegisterClipboardFormatW(w!("WisprBroke.TestSnapshot"));
        let handle = GetClipboardData(kind).unwrap();
        let pointer = GlobalLock(HGLOBAL(handle.0)).cast::<u8>();
        assert_eq!(std::slice::from_raw_parts(pointer, 6), b"saved\0");
        let _ = GlobalUnlock(HGLOBAL(handle.0));
        CloseClipboard().unwrap();
    }
}

thread_local! { static ORIGINAL_EDIT_PROC: std::cell::Cell<isize> = const { std::cell::Cell::new(0) }; }
unsafe extern "system" fn block_paste_proc(
    window: HWND,
    message: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    if matches!(message, WM_PASTE | WM_CHAR | WM_UNICHAR)
        || (matches!(message, WM_KEYDOWN | WM_SYSKEYDOWN) && wp.0 == usize::from(VK_V.0))
    {
        return LRESULT(0);
    }
    let original = ORIGINAL_EDIT_PROC.get();
    let procedure: WNDPROC = unsafe { std::mem::transmute(original) };
    unsafe { CallWindowProcW(procedure, window, message, wp, lp) }
}

#[test]
#[ignore = "Requires the updated app with a cleanup model; verifies a blocked paste keeps cleaned text for manual pasting"]
fn native_selection_blocked_paste_keeps_cleaned_text_on_the_clipboard() {
    assert_eq!(
        std::env::var("WISPR_SELECTION_APP_TEST").as_deref(),
        Ok("1")
    );
    let helper = Helper::start_options(true, true);
    let deadline = Instant::now() + Duration::from_secs(3);
    while Focus::current().map(Focus::identity) != Some(helper.origin()) {
        assert!(
            Instant::now() < deadline,
            "Test editor did not receive focus"
        );
        thread::sleep(Duration::from_millis(10));
    }
    helper.reset();
    desktop::copy_text(HWND(helper.window as *mut _), "Blocked paste marker").unwrap();
    let shortcut = crate::settings::Settings::load()
        .unwrap()
        .preferences
        .selection_cleanup_shortcut;
    press(&shortcut);
    let deadline = Instant::now() + Duration::from_secs(60);
    while clipboard_text() == "Blocked paste marker" {
        assert!(Instant::now() < deadline, "No cleaned text was produced");
        thread::sleep(Duration::from_millis(20));
    }
    thread::sleep(Duration::from_millis(1000));
    assert_eq!(helper.text(), format!("{PREFIX}{RAW}{SUFFIX}"));
    let text = clipboard_text();
    assert_ne!(text, "Blocked paste marker");
    assert!(!text.trim().is_empty());
    assert!(!text.to_ascii_lowercase().starts_with("um "));
}

#[test]
#[ignore = "Requires the updated app and cleanup model; verifies cleanup and clipboard restoration with Settings open"]
fn native_selection_works_while_settings_is_open() {
    assert_eq!(
        std::env::var("WISPR_SELECTION_APP_TEST").as_deref(),
        Ok("1")
    );
    let title = w!("Wispr Broke \u{b7} Settings");
    let existing = unsafe { FindWindowW(None, title) }.ok();
    if existing.is_none() {
        let app = unsafe { FindWindowW(w!("WisprBroke.NativeNotch"), None) }.unwrap();
        unsafe { PostMessageW(app, crate::SETTINGS_REQUEST, WPARAM(0), LPARAM(0)) }.unwrap();
    }
    let deadline = Instant::now() + Duration::from_secs(15);
    let window = loop {
        if let Ok(window) = unsafe { FindWindowW(None, title) }
            && unsafe { IsWindowVisible(window) }.as_bool()
        {
            break window;
        }
        assert!(Instant::now() < deadline, "Settings did not open");
        thread::sleep(Duration::from_millis(20));
    };
    struct SettingsWindow(Option<HWND>);
    impl Drop for SettingsWindow {
        fn drop(&mut self) {
            if let Some(window) = self.0 {
                let _ = unsafe { PostMessageW(window, WM_CLOSE, WPARAM(0), LPARAM(0)) };
            }
        }
    }
    let _close = SettingsWindow(existing.is_none().then_some(window));
    thread::sleep(Duration::from_millis(750));
    native_selection_shortcut_runs_the_real_model_and_restores_the_clipboard();
    assert!(
        unsafe { IsWindow(window) }.as_bool(),
        "Settings closed during cleanup"
    );
}
