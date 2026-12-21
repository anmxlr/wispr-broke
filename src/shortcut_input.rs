use std::{
    cell::Cell,
    collections::BTreeMap,
    sync::atomic::{AtomicU64, Ordering},
};

static INPUT_GENERATION: AtomicU64 = AtomicU64::new(0);

pub fn generation() -> u64 {
    INPUT_GENERATION.load(Ordering::Acquire)
}

pub(crate) fn record_activity() {
    INPUT_GENERATION.fetch_add(1, Ordering::AcqRel);
}
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    UI::WindowsAndMessaging::*,
};

/// A shortcut can activate only once until its main key has been released.
/// This survives recording completion, cancellation, and modifier changes.
#[derive(Default)]
pub struct Presses(BTreeMap<u16, u32>);

impl Presses {
    pub fn press(&mut self, key: u16, timestamp: u32) -> bool {
        if self.0.contains_key(&key) {
            return false;
        }
        self.0.insert(key, timestamp);
        true
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn missed_releases(&self, mut down: impl FnMut(u16) -> bool) -> Vec<u16> {
        self.0.keys().copied().filter(|key| !down(*key)).collect()
    }

    pub fn release(&mut self, key: u16, timestamp: u32) {
        if self
            .0
            .get(&key)
            .is_some_and(|pressed| after(timestamp, *pressed))
        {
            self.0.remove(&key);
        }
    }
}

pub fn after(timestamp: u32, earlier: u32) -> bool {
    timestamp.wrapping_sub(earlier) < (1 << 31)
}

thread_local! {
    static RELEASE_WINDOW: Cell<usize> = const { Cell::new(0) };
}

/// Runs on the UI thread. The hook only queues releases and never consumes input.
pub struct Releases(HHOOK, HHOOK);

impl Releases {
    pub fn install(window: HWND) -> windows::core::Result<Self> {
        let hook = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook), None, 0)? };
        let mouse = match unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), None, 0) } {
            Ok(mouse) => mouse,
            Err(error) => {
                let _ = unsafe { UnhookWindowsHookEx(hook) };
                return Err(error);
            }
        };
        RELEASE_WINDOW.set(window.0 as usize);
        Ok(Self(hook, mouse))
    }
}

impl Drop for Releases {
    fn drop(&mut self) {
        let _ = unsafe { UnhookWindowsHookEx(self.0) };
        let _ = unsafe { UnhookWindowsHookEx(self.1) };
        RELEASE_WINDOW.set(0);
    }
}

unsafe extern "system" fn keyboard_hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && matches!(wp.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN) {
        record_activity();
    }
    if code == HC_ACTION as i32 && matches!(wp.0 as u32, WM_KEYUP | WM_SYSKEYUP) {
        let event = unsafe { &*(lp.0 as *const KBDLLHOOKSTRUCT) };
        let window = RELEASE_WINDOW.get();
        if window != 0 {
            let _ = unsafe {
                PostMessageW(
                    HWND(window as *mut _),
                    crate::SHORTCUT_RELEASE,
                    WPARAM(event.vkCode as usize),
                    LPARAM(event.time as isize),
                )
            };
        }
    }
    unsafe { CallNextHookEx(None, code, wp, lp) }
}

unsafe extern "system" fn mouse_hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32
        && matches!(
            wp.0 as u32,
            WM_LBUTTONDOWN
                | WM_RBUTTONDOWN
                | WM_MBUTTONDOWN
                | WM_XBUTTONDOWN
                | WM_MOUSEWHEEL
                | WM_MOUSEHWHEEL
        )
    {
        record_activity();
    }
    unsafe { CallNextHookEx(None, code, wp, lp) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editing_keys_and_mouse_actions_invalidate_selection_replacement() {
        let before = generation();
        unsafe {
            keyboard_hook(HC_ACTION as i32, WPARAM(WM_KEYDOWN as usize), LPARAM(0));
        }
        assert!(generation() > before);
        let before = generation();
        unsafe {
            mouse_hook(HC_ACTION as i32, WPARAM(WM_LBUTTONDOWN as usize), LPARAM(0));
        }
        assert!(generation() > before);
    }

    #[test]
    fn repeated_notifications_and_modifier_changes_cannot_retrigger_a_hold() {
        let mut keys = Presses::default();
        assert!(keys.press(32, 1000));
        for time in 1001..5000 {
            keys.release(0xa0, time); // Changing Shift must not rearm Space.
            assert!(!keys.press(32, time));
        }
        // Completion or cancellation does not reset the physical key latch.
        assert!(!keys.press(32, 6000));
        keys.release(32, 6001);
        assert!(keys.press(32, 6002));
    }

    #[test]
    fn missed_space_release_rearms_all_space_shortcuts_without_repeating_a_hold() {
        let mut keys = Presses::default();
        assert!(keys.press(32, 1000));
        assert!(keys.missed_releases(|key| key == 32).is_empty());
        assert!(!keys.press(32, 1200));
        for key in keys.missed_releases(|_| false) {
            keys.release(key, 1250);
        }
        assert!(keys.is_empty());
        assert!(keys.press(32, 1300));
        keys.release(32, 1230);
        assert!(!keys.press(32, 1320));
    }

    #[test]
    fn quick_taps_rearm_and_stale_releases_do_not_clear_a_new_press() {
        let mut keys = Presses::default();
        assert!(keys.press(32, 1000));
        keys.release(32, 1010);
        assert!(keys.press(32, 1020));
        keys.release(32, 1010);
        assert!(!keys.press(32, 1021));
        keys.release(32, 1030);
        assert!(keys.press(32, 1040));
    }

    #[test]
    fn release_order_handles_windows_clock_wrap() {
        let mut keys = Presses::default();
        assert!(keys.press(32, u32::MAX - 5));
        keys.release(32, 5);
        assert!(keys.press(32, 6));
        keys.release(32, u32::MAX);
        assert!(!keys.press(32, 7));
    }
    #[test]
    #[ignore = "Sends F24 to an isolated test window; no microphone capture"]
    fn native_hold_ignores_repeats_and_rearms_on_key_up() {
        use std::{
            mem::size_of,
            thread,
            time::{Duration, Instant},
        };
        use windows::{Win32::UI::Input::KeyboardAndMouse::*, core::w};
        fn key(up: bool) {
            let input = INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VK_F24,
                        dwFlags: if up {
                            KEYEVENTF_KEYUP
                        } else {
                            KEYBD_EVENT_FLAGS(0)
                        },
                        ..Default::default()
                    },
                },
            };
            assert_eq!(unsafe { SendInput(&[input], size_of::<INPUT>() as i32) }, 1);
        }
        struct TestWindow(HWND);
        impl Drop for TestWindow {
            fn drop(&mut self) {
                key(true);
                let _ = unsafe { UnregisterHotKey(self.0, 42) };
                let _ = unsafe { DestroyWindow(self.0) };
            }
        }
        let window = TestWindow(unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!("Wispr Broke shortcut test"),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                None,
                None,
                None,
                None,
            )
            .unwrap()
        });
        let _releases = Releases::install(window.0).unwrap();
        unsafe { RegisterHotKey(window.0, 42, MOD_NOREPEAT, u32::from(VK_F24.0)) }.unwrap();
        let mut keys = Presses::default();
        let mut activations = 0;
        let mut releases = 0;
        let mut pump = |duration: Duration| {
            let until = Instant::now() + duration;
            while Instant::now() < until {
                let mut msg = MSG::default();
                while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
                    if msg.message == WM_HOTKEY && msg.wParam.0 == 42 {
                        if keys.press(VK_F24.0, msg.time) {
                            activations += 1;
                        }
                    } else if msg.message == crate::SHORTCUT_RELEASE
                        && msg.wParam.0 == usize::from(VK_F24.0)
                    {
                        keys.release(VK_F24.0, msg.lParam.0 as u32);
                        releases += 1;
                    } else {
                        unsafe {
                            let _ = TranslateMessage(&msg);
                            DispatchMessageW(&msg);
                        }
                    }
                }
                thread::sleep(Duration::from_millis(1));
            }
            (activations, releases)
        };
        key(false);
        assert_eq!(pump(Duration::from_millis(100)), (1, 0));
        for _ in 0..20 {
            key(false);
            unsafe { PostMessageW(window.0, WM_HOTKEY, WPARAM(42), LPARAM(0)) }.unwrap();
        }
        assert_eq!(pump(Duration::from_millis(400)), (1, 0));
        key(true);
        assert_eq!(pump(Duration::from_millis(50)), (1, 1));
        key(false);
        assert_eq!(pump(Duration::from_millis(50)), (2, 1));
        key(true);
        assert_eq!(pump(Duration::from_millis(50)), (2, 2));
    }
}
