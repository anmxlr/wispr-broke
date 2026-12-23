mod animation;
use animation::{FRAME_MESSAGE, FrameClock, Levels};
mod renderer;
use crate::preview::Preview;
use anyhow::{Result, ensure};
use renderer::Canvas;
use std::{
    cell::RefCell,
    mem::size_of,
    sync::{Mutex, OnceLock},
    time::Instant,
};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::LibraryLoader::GetModuleHandleW,
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
    core::{PCWSTR, w},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Listening,
    Working,
    Cleaning,
    Success,
    Status,
}

impl Phase {
    fn pulsing(self) -> bool {
        matches!(self, Self::Working | Self::Cleaning)
    }
}

#[derive(PartialEq)]
pub struct Display {
    pub phase: Phase,
    pub label: String,
    pub detail: String,
    pub transcript: Option<Preview>,
    pub levels: [f32; WAVEFORM_BARS],
}

pub(crate) const WAVEFORM_BARS: usize = crate::audio::SPECTRUM_BANDS;
const NOTCH_SCALE: f32 = 0.704;
const HEIGHT: f32 = 44.0;
const TRANSCRIPT_WIDTH: f32 = 780.0;
const TRANSCRIPT_HEIGHT: f32 = 60.0;
const COMPACT_WIDTH: f32 = 144.0;
const COMPACT_HEIGHT: f32 = 44.0;
const TOPMOST_TIMER: usize = 0x5742;
static FRAME_CLOCK: OnceLock<FrameClock> = OnceLock::new();
const WHITE: COLORREF = COLORREF(0xffffff);
const MUTED: COLORREF = COLORREF(0xa3a3a3);
static SURFACE: Mutex<Option<Surface>> = Mutex::new(None);
thread_local! {
    // GDI objects stay on the drawing thread and are reused between animation frames.
    static TRANSPARENCY: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
    static CANVAS: RefCell<Option<Canvas>> = const { RefCell::new(None) };
}
static BOTTOM: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_transparency(percent: u8) {
    if TRANSPARENCY.replace(percent) != percent {
        let mut surface = SURFACE.lock().expect("notch state");
        if let Some(frame) = surface.as_mut() {
            frame.dirty = true;
            if let Some(clock) = FRAME_CLOCK.get() {
                clock.set_active(true);
            }
        }
    }
}

pub fn set_position(position: crate::preferences::OverlayPosition) {
    BOTTOM.store(
        position == crate::preferences::OverlayPosition::Bottom,
        std::sync::atomic::Ordering::Relaxed,
    );
}

struct Surface {
    display: Display,
    position: POINT,
    size: SIZE,
    scale: f32,
    phase_since: Instant,
    scroll: Scroll,
    levels: Levels,
    dirty: bool,
}

struct Scroll {
    revealing: bool,
    opening: Option<Instant>,
    velocity: f32,
    offset: f32,
    target: f32,
    updated: Instant,
}

impl Default for Scroll {
    fn default() -> Self {
        Self {
            revealing: false,
            opening: None,
            velocity: 0.0,
            offset: 0.0,
            target: 0.0,
            updated: Instant::now(),
        }
    }
}

impl Scroll {
    fn moving(&self) -> bool {
        (self.target - self.offset).abs() > 0.05
    }

    fn retarget(&mut self, target: f32) {
        if !self.moving() && target != self.target {
            self.updated = Instant::now();
        }
        self.target = target;
    }

    fn track_text(&mut self, width: f32, viewport: f32) {
        // Reserve space for the next partial before it arrives. Track the actual
        // advance of the glyphs rather than waiting for a page to fill.
        let desired = (width - viewport * 0.72).max(0.0);
        let minimum = (width - viewport * 0.98).max(0.0);
        if self.offset < minimum {
            // A first long result or a burst can exceed the available runway.
            // Expose the tail immediately, then ease into the reading position.
            self.offset = minimum;
            self.velocity = 0.0;
        }
        // Minor recognition revisions should not pull the line back and forth.
        let target = desired.max(self.target.min((width - viewport * 0.62).max(0.0)));
        self.retarget(target);
    }

    fn follow(&mut self) -> f32 {
        let elapsed = self.updated.elapsed().as_secs_f32().min(0.033);
        self.updated = Instant::now();
        self.advance(elapsed);
        self.offset
    }

    fn advance(&mut self, elapsed: f32) {
        // Exact critically damped spring preserves momentum across incoming partials.
        let delta = self.offset - self.target;
        let rate = 11.5;
        let decay = (-rate * elapsed).exp();
        let change = (self.velocity + rate * delta) * elapsed;
        self.offset = self.target + (delta + change) * decay;
        self.velocity = (self.velocity - rate * change) * decay;
        if !self.moving() {
            self.offset = self.target;
            self.velocity = 0.0;
        }
    }
}

pub fn create() -> Result<HWND> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let instance = HINSTANCE(GetModuleHandleW(None)?.0);
        let class = w!("WisprBroke.NativeNotch");
        let window_class = WNDCLASSW {
            lpszClassName: class,
            hCursor: LoadCursorW(None, IDC_HAND)?,
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            ..Default::default()
        };
        ensure!(
            RegisterClassW(&window_class) != 0,
            "Could not register the dictation notch."
        );
        let window = CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT | WS_EX_LAYERED,
            class,
            w!("Wispr Broke"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            instance,
            None,
        )?;
        ensure!(
            FRAME_CLOCK.set(FrameClock::new(window)?).is_ok(),
            "The notch frame clock is already running."
        );
        Ok(window)
    }
}

// Meter packets arrive far more often than transcript or geometry changes.
// Preserve the layout, transcript and animation state until real content changes.
pub fn update_meter(levels: [f32; WAVEFORM_BARS]) -> bool {
    let mut state = SURFACE.lock().expect("notch state");
    let Some(frame) = state
        .as_mut()
        .filter(|f| f.display.phase == Phase::Listening)
    else {
        return false;
    };
    if frame.display.levels != levels {
        if !frame.levels.moving(frame.display.levels) {
            frame.levels.resume();
        }
        frame.display.levels = levels;
        if let Some(clock) = FRAME_CLOCK.get() {
            clock.set_active(true);
        }
    }
    true
}

pub fn show(window: HWND, anchor: HWND, display: Display, reposition: bool) {
    keep_on_top(window);
    unsafe {
        let visible = IsWindowVisible(window).as_bool();
        let monitor = if reposition || !visible {
            MonitorFromWindow(anchor, MONITOR_DEFAULTTOPRIMARY)
        } else {
            MonitorFromWindow(window, MONITOR_DEFAULTTOPRIMARY)
        };
        let mut bounds = MONITORINFOEXW {
            monitorInfo: MONITORINFO {
                cbSize: size_of::<MONITORINFOEXW>() as u32,
                ..Default::default()
            },
            ..Default::default()
        };
        if !GetMonitorInfoW(monitor, (&mut bounds as *mut MONITORINFOEXW).cast()).as_bool() {
            return;
        }
        let work = bounds.monitorInfo.rcWork;
        let center = work.left + (work.right - work.left) / 2;
        if MonitorFromWindow(window, MONITOR_DEFAULTTOPRIMARY) != monitor {
            let _ = SetWindowPos(
                window,
                None,
                center,
                work.top,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER,
            );
        }
        let dpi_scale = GetDpiForWindow(window).max(96) as f32 / 96.0;
        let scale = dpi_scale * NOTCH_SCALE;
        let width = ((display.width() * scale).round() as i32).min(work.right - work.left);
        let size = SIZE {
            cx: width,
            cy: (display.height() * scale).round() as i32,
        };
        let position = POINT {
            x: center - width / 2,
            y: if BOTTOM.load(std::sync::atomic::Ordering::Relaxed) {
                work.bottom - size.cy - (12.0 * dpi_scale).round() as i32
            } else {
                work.top + (4.0 * dpi_scale).round() as i32
            },
        };
        let mut surface = SURFACE.lock().expect("notch state");
        if visible
            && !reposition
            && surface.as_ref().is_some_and(|old| {
                old.display == display
                    && old.position == position
                    && old.size == size
                    && old.scale == scale
            })
        {
            return;
        }
        let old_phase = surface.as_ref().map(|old| old.display.phase);
        let phase_since = surface
            .as_ref()
            .filter(|old| {
                old.display.phase == display.phase
                    || (old.display.phase.pulsing() && display.phase.pulsing())
            })
            .map_or_else(Instant::now, |old| old.phase_since);
        let animated = matches!(
            display.phase,
            Phase::Listening | Phase::Working | Phase::Cleaning
        );
        if old_phase != Some(display.phase) {
            set_clickable(window, animated);
        }
        let mut scroll = surface
            .as_mut()
            .filter(|old| {
                old.scale == scale
                    && (old.display.phase == display.phase || display.phase == Phase::Working)
            })
            .map(|old| std::mem::take(&mut old.scroll))
            .unwrap_or_default();
        if display.phase == Phase::Listening && display.has_transcript() {
            if surface.as_ref().is_some_and(|old| {
                old.display.phase == Phase::Listening && !old.display.has_transcript()
            }) {
                scroll.opening = Some(Instant::now());
            }
        } else {
            scroll.opening = None;
        }
        let levels = surface
            .as_mut()
            .filter(|old| {
                old.display.phase == display.phase
                    || (animated
                        && display.phase.pulsing()
                        && old.display.phase == Phase::Listening)
            })
            .map(|old| {
                let resting = !old.levels.moving(old.display.levels);
                let mut levels = std::mem::take(&mut old.levels);
                if resting {
                    levels.resume();
                }
                levels
            })
            .unwrap_or_default();
        let immediate = reposition || !visible || old_phase != Some(display.phase) || !animated;
        let mut frame = Surface {
            display,
            position,
            size,
            scale,
            phase_since,
            scroll,
            levels,
            dirty: true,
        };
        let rendered = if immediate {
            frame.dirty = paint(window, &mut frame).is_err();
            !frame.dirty
        } else {
            true
        };
        *surface = Some(frame);
        drop(surface);
        if let Some(clock) = FRAME_CLOCK.get() {
            if immediate {
                clock.set_refresh_rate(refresh_rate(&bounds.szDevice));
            }
            clock.set_active(animated || !rendered);
        }
        if rendered && !visible {
            let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
            keep_on_top(window);
            SetTimer(window, TOPMOST_TIMER, 250, None);
        }
    }
}

fn refresh_rate(device: &[u16]) -> f64 {
    unsafe {
        let mut mode = DEVMODEW {
            dmSize: size_of::<DEVMODEW>() as u16,
            ..Default::default()
        };
        let hz = if EnumDisplaySettingsW(PCWSTR(device.as_ptr()), ENUM_CURRENT_SETTINGS, &mut mode)
            .as_bool()
        {
            f64::from(mode.dmDisplayFrequency)
        } else {
            60.0
        };
        let mut timing = DWM_TIMING_INFO {
            cbSize: size_of::<DWM_TIMING_INFO>() as u32,
            ..Default::default()
        };
        if DwmGetCompositionTimingInfo(HWND::default(), &mut timing).is_ok()
            && timing.rateRefresh.uiDenominator > 0
        {
            let composition_hz = f64::from(timing.rateRefresh.uiNumerator)
                / f64::from(timing.rateRefresh.uiDenominator);
            if (composition_hz - hz).abs() < 1.1 {
                return composition_hz;
            }
        }
        hz
    }
}

// Windows handles hit testing for the layered window's transparent pixels.
fn set_clickable(window: HWND, active: bool) {
    unsafe {
        let style = GetWindowLongPtrW(window, GWL_EXSTYLE);
        let pass = WS_EX_TRANSPARENT.0 as isize;
        let next = if active { style & !pass } else { style | pass };
        if next != style {
            SetWindowLongPtrW(window, GWL_EXSTYLE, next);
        }
    }
}

fn keep_on_top(window: HWND) {
    let _ = unsafe {
        SetWindowPos(
            window,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOOWNERZORDER,
        )
    };
}

pub fn hide(window: HWND) {
    if let Some(clock) = FRAME_CLOCK.get() {
        clock.set_active(false);
    }
    unsafe {
        let _ = KillTimer(window, TOPMOST_TIMER);
        let _ = ShowWindow(window, SW_HIDE);
    }
    *SURFACE.lock().expect("notch state") = None;
    // Drop the previous transcript and GPU/GDI resources while hidden.
    CANVAS.with_borrow_mut(|canvas| *canvas = None);
}

impl Display {
    fn has_transcript(&self) -> bool {
        self.transcript.as_ref().is_some_and(|preview| {
            !preview.settled.trim().is_empty() || !preview.pending.trim().is_empty()
        })
    }

    fn height(&self) -> f32 {
        match self.phase {
            Phase::Listening | Phase::Working | Phase::Cleaning if self.has_transcript() => {
                TRANSCRIPT_HEIGHT
            }
            Phase::Listening | Phase::Working | Phase::Cleaning => COMPACT_HEIGHT,
            Phase::Success | Phase::Status => HEIGHT,
        }
    }

    fn width(&self) -> f32 {
        match self.phase {
            Phase::Listening | Phase::Working | Phase::Cleaning => {
                if self.has_transcript() {
                    TRANSCRIPT_WIDTH
                } else {
                    COMPACT_WIDTH
                }
            }
            Phase::Success => 130.0,
            Phase::Status => {
                let chars = self.label.chars().count().max(self.detail.chars().count());
                (50.0 + chars as f32 * 7.0).clamp(230.0, 520.0)
            }
        }
    }
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    match message {
        WM_TIMER if wp.0 == TOPMOST_TIMER => {
            if unsafe { IsWindowVisible(window) }.as_bool() {
                keep_on_top(window);
            } else {
                let _ = unsafe { KillTimer(window, TOPMOST_TIMER) };
            }
            LRESULT(0)
        }
        FRAME_MESSAGE => {
            let mut active = false;
            if let Some(surface) = SURFACE.lock().expect("notch state").as_mut() {
                let meter = surface.display.phase == Phase::Listening
                    && surface.levels.moving(surface.display.levels);
                if surface.dirty
                    || surface.scroll.revealing
                    || surface.scroll.opening.is_some()
                    || surface.display.phase.pulsing()
                    || surface.scroll.moving()
                    || meter
                {
                    surface.dirty = paint(window, surface).is_err();
                }
                active = surface.dirty
                    || surface.scroll.revealing
                    || surface.scroll.opening.is_some()
                    || surface.display.phase.pulsing()
                    || surface.scroll.moving()
                    || (surface.display.phase == Phase::Listening
                        && surface.levels.moving(surface.display.levels));
            }
            if let Some(clock) = FRAME_CLOCK.get() {
                clock.set_active(active);
                clock.complete();
            }
            LRESULT(0)
        }
        crate::TRAY_EVENT => {
            // Shell callbacks can be sent directly to the window procedure, bypassing
            // GetMessage. Queue a distinct action so the app handles both delivery paths.
            if matches!(lp.0 as u32, WM_LBUTTONUP | WM_RBUTTONUP) {
                let _ = unsafe { PostMessageW(window, crate::TRAY_ACTION, wp, lp) };
            }
            LRESULT(0)
        }
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_LBUTTONUP => {
            unsafe {
                if GetWindowLongPtrW(window, GWL_EXSTYLE) & WS_EX_TRANSPARENT.0 as isize == 0 {
                    let _ = PostMessageW(window, crate::SETTINGS_REQUEST, WPARAM(0), LPARAM(0));
                }
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            if let Some(clock) = FRAME_CLOCK.get() {
                clock.stop();
            }
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(window, message, wp, lp) },
    }
}

fn paint(window: HWND, surface: &mut Surface) -> Result<()> {
    CANVAS.with_borrow_mut(|cached| {
        if cached
            .as_ref()
            .is_none_or(|canvas| canvas.size != surface.size)
        {
            *cached = Some(Canvas::new(surface.size)?);
        }
        let canvas = cached.as_mut().expect("notch canvas");
        draw(canvas, surface);
        let result = canvas.present(window, surface.position);
        if result.is_err() {
            *cached = None;
        }
        result
    })
}

// A smooth rise and landing, staggered left to right with a brief rest per loop.
fn dot_lift(seconds: f32, dot: usize) -> f32 {
    let local = (seconds - dot as f32 * 0.14).rem_euclid(0.9);
    if local >= 0.48 {
        return 0.0;
    }
    7.0 * (std::f32::consts::PI * local / 0.48).sin().powi(2)
}

fn draw(canvas: &mut Canvas, surface: &mut Surface) {
    let scale = surface.scale;
    let width = surface.size.cx as f32 / scale;
    let mut center = surface.size.cy as f32 / scale * 0.5;
    let display = &surface.display;
    // Keep one full-size surface as the pill expands around its center.
    let mut inset = 0.0;
    let mut opening_remaining = 0.0;
    if let Some(start) = surface.scroll.opening {
        let t = (start.elapsed().as_secs_f32() / 0.22).min(1.0);
        if t >= 1.0 {
            surface.scroll.opening = None;
        }
        let remaining = (1.0 - t).powi(3);
        opening_remaining = remaining;
        inset = (width - COMPACT_WIDTH).max(0.0) * 0.5 * remaining;
        let height = TRANSCRIPT_HEIGHT - (TRANSCRIPT_HEIGHT - COMPACT_HEIGHT) * remaining;
        let y = if BOTTOM.load(std::sync::atomic::Ordering::Relaxed) {
            TRANSCRIPT_HEIGHT - height
        } else {
            0.0
        };
        center = y + height * 0.5;
        canvas.begin_pill(scale, [inset, y, width - 2.0 * inset, height]);
    } else {
        canvas.begin_frame(scale);
    }
    match display.phase {
        Phase::Listening | Phase::Working | Phase::Cleaning => {
            const BAR: f32 = 4.6;
            const PITCH: f32 = 8.0;
            // Pool adjacent frequency bins without losing narrow peaks.
            const EDGES: [usize; 10] = [0, 2, 3, 4, 5, 7, 8, 10, 11, 12];
            const BARS: usize = EDGES.len() - 1;
            const METER: f32 = PITCH * (BARS - 1) as f32 + BAR;
            // Move from the center to the trailing edge along with the expanding pill.
            let centered = (width - METER) * 0.5;
            let left = if display.has_transcript() {
                let trailing = width - METER - 20.0;
                trailing + (centered - trailing) * opening_remaining
            } else {
                centered
            };
            let busy = display.phase.pulsing();
            let levels = surface.levels.follow(if busy {
                [0.0; WAVEFORM_BARS]
            } else {
                display.levels
            });
            // Keep the preview boundary fixed as three bars become the loading dots.
            let elapsed = surface.phase_since.elapsed().as_secs_f32();
            let blend = if busy { (elapsed / 0.12).min(1.0) } else { 0.0 };
            for (index, pair) in EDGES.windows(2).enumerate() {
                let level = levels[pair[0]..pair[1]].iter().copied().fold(0.0, f32::max);
                let mut x = left + PITCH * index as f32 + BAR * 0.5;
                let mut y = center;
                let mut diameter = BAR;
                if busy {
                    if matches!(index, 2 | 4 | 6) {
                        let dot = index / 2 - 1;
                        diameter += (6.5 - BAR) * blend;
                        x += (1.0 - dot as f32) * 3.0 * blend;
                        y += (2.0 - dot_lift(elapsed, dot)) * blend;
                    } else if blend >= 1.0 {
                        continue;
                    } else {
                        diameter *= 1.0 - blend;
                    }
                }
                let height = diameter + 10.0 * level * (1.0 - blend);
                canvas.rounded(
                    [x - diameter * 0.5, y - height * 0.5, diameter, height],
                    diameter * 0.5,
                    255,
                    scale,
                );
            }
            if let Some(transcript) = display
                .transcript
                .as_ref()
                .filter(|_| display.has_transcript())
            {
                canvas.preview(
                    transcript,
                    [26.0 + inset, left - 14.0],
                    display.phase,
                    scale,
                    &mut surface.scroll,
                );
            }
        }
        Phase::Success => {
            canvas.text(
                &display.label,
                [16.0, 0.0, width - 16.0, HEIGHT],
                (14, false, WHITE, DT_CENTER),
                scale,
            );
        }
        Phase::Status => {
            if display.detail.is_empty() {
                canvas.text(
                    &display.label,
                    [18.0, 0.0, width - 18.0, HEIGHT],
                    (14, false, WHITE, DT_CENTER),
                    scale,
                );
            } else {
                canvas.text(
                    &display.label,
                    [18.0, 6.0, width - 18.0, 23.0],
                    (12, true, WHITE, DT_LEFT),
                    scale,
                );
                canvas.text(
                    &display.detail,
                    [18.0, 23.0, width - 18.0, 38.0],
                    (11, false, MUTED, DT_LEFT),
                    scale,
                );
            }
        }
    }
}

pub fn message(text: &str) {
    let text: Vec<u16> = text.encode_utf16().chain([0]).collect();
    unsafe {
        let _ = MessageBoxW(
            None,
            PCWSTR::from_raw(text.as_ptr()),
            w!("Wispr Broke"),
            MB_OK | MB_ICONERROR,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_notch_opens_settings_without_activation_and_badges_ignore_clicks() {
        unsafe {
            let instance = HINSTANCE(GetModuleHandleW(None).unwrap().0);
            let class = w!("WisprBroke.NotchClick.Test");
            assert_ne!(
                RegisterClassW(&WNDCLASSW {
                    lpszClassName: class,
                    lpfnWndProc: Some(window_proc),
                    hInstance: instance,
                    ..Default::default()
                }),
                0
            );
            let window = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
                class,
                w!("Notch click test"),
                WS_POPUP,
                0,
                0,
                92,
                36,
                None,
                None,
                instance,
                None,
            )
            .unwrap();
            for active in [true, false, true] {
                set_clickable(window, active);
                assert_eq!(
                    SendMessageW(window, WM_MOUSEACTIVATE, WPARAM(0), LPARAM(0)).0,
                    MA_NOACTIVATE as isize
                );
                SendMessageW(window, WM_LBUTTONUP, WPARAM(0), LPARAM(0));
                let mut msg = MSG::default();
                assert_eq!(
                    PeekMessageW(
                        &mut msg,
                        window,
                        crate::SETTINGS_REQUEST,
                        crate::SETTINGS_REQUEST,
                        PM_REMOVE
                    )
                    .as_bool(),
                    active
                );
            }
            DestroyWindow(window).unwrap();
            let _ = PeekMessageW(&mut MSG::default(), None, WM_QUIT, WM_QUIT, PM_REMOVE);
            UnregisterClassW(class, instance).unwrap();
        }
    }

    #[test]
    fn sent_and_posted_tray_callbacks_queue_one_app_action() {
        unsafe {
            let instance = HINSTANCE(GetModuleHandleW(None).unwrap().0);
            let class = w!("WisprBroke.TrayCallback.Test");
            let window_class = WNDCLASSW {
                lpszClassName: class,
                lpfnWndProc: Some(window_proc),
                hInstance: instance,
                ..Default::default()
            };
            assert_ne!(RegisterClassW(&window_class), 0);
            let window = CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                class,
                w!("Tray callback test"),
                WINDOW_STYLE::default(),
                0,
                0,
                1,
                1,
                HWND_MESSAGE,
                None,
                instance,
                None,
            )
            .unwrap();
            let mut message = MSG::default();
            for click in [WM_LBUTTONUP, WM_RBUTTONUP] {
                for posted in [false, true] {
                    if posted {
                        PostMessageW(window, crate::TRAY_EVENT, WPARAM(1), LPARAM(click as isize))
                            .unwrap();
                        assert!(
                            PeekMessageW(
                                &mut message,
                                window,
                                crate::TRAY_EVENT,
                                crate::TRAY_EVENT,
                                PM_REMOVE
                            )
                            .as_bool()
                        );
                        DispatchMessageW(&message);
                    } else {
                        SendMessageW(window, crate::TRAY_EVENT, WPARAM(1), LPARAM(click as isize));
                    }
                    assert!(
                        PeekMessageW(
                            &mut message,
                            window,
                            crate::TRAY_ACTION,
                            crate::TRAY_ACTION,
                            PM_REMOVE
                        )
                        .as_bool()
                    );
                    assert_eq!(message.wParam.0, 1);
                    assert_eq!(message.lParam.0, click as isize);
                    // Dispatching an action must not queue the callback again.
                    DispatchMessageW(&message);
                    assert!(
                        !PeekMessageW(
                            &mut message,
                            window,
                            crate::TRAY_EVENT,
                            crate::TRAY_ACTION,
                            PM_REMOVE
                        )
                        .as_bool()
                    );
                }
            }
            SendMessageW(
                window,
                crate::TRAY_EVENT,
                WPARAM(1),
                LPARAM(WM_MOUSEMOVE as isize),
            );
            assert!(
                !PeekMessageW(
                    &mut message,
                    window,
                    crate::TRAY_EVENT,
                    crate::TRAY_ACTION,
                    PM_REMOVE
                )
                .as_bool()
            );
            DestroyWindow(window).unwrap();
            let _ = PeekMessageW(&mut message, None, WM_QUIT, WM_QUIT, PM_REMOVE);
            UnregisterClassW(class, instance).unwrap();
        }
    }

    #[test]
    fn topmost_reassertion_restores_z_order_without_taking_focus() {
        unsafe {
            let foreground = GetForegroundWindow();
            let create = || {
                CreateWindowExW(
                    WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                    w!("STATIC"),
                    w!("Notch z-order test"),
                    WS_POPUP,
                    -100,
                    -100,
                    1,
                    1,
                    None,
                    None,
                    None,
                    None,
                )
                .unwrap()
            };
            let notch = create();
            let competitor = create();
            let _ = ShowWindow(notch, SW_SHOWNOACTIVATE);
            let _ = ShowWindow(competitor, SW_SHOWNOACTIVATE);
            keep_on_top(competitor);
            assert_eq!(GetWindow(notch, GW_HWNDPREV).unwrap(), competitor);
            keep_on_top(notch);
            assert_eq!(GetWindow(competitor, GW_HWNDPREV).unwrap(), notch);
            assert_ne!(
                GetWindowLongPtrW(notch, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0,
                0
            );
            assert_eq!(GetForegroundWindow(), foreground);
            DestroyWindow(competitor).unwrap();
            DestroyWindow(notch).unwrap();
        }
    }

    #[test]
    fn active_notch_stays_compact_until_transcript_text_arrives() {
        for phase in [Phase::Listening, Phase::Working, Phase::Cleaning] {
            let mut display = Display {
                phase,
                label: "Listening".into(),
                detail: String::new(),
                transcript: None,
                levels: [0.0; WAVEFORM_BARS],
            };
            assert_eq!(display.width(), COMPACT_WIDTH);
            assert_eq!(display.height(), COMPACT_HEIGHT);
            display.transcript = Some(Preview::default());
            assert_eq!(display.width(), COMPACT_WIDTH);
            assert_eq!(display.height(), COMPACT_HEIGHT);
            display.transcript = Some(Preview {
                settled: " ".into(),
                pending: "\n".into(),
            });
            assert_eq!(display.width(), COMPACT_WIDTH);
            assert_eq!(display.height(), COMPACT_HEIGHT);
            display.transcript.as_mut().unwrap().pending = "Hello".into();
            assert_eq!(display.width(), TRANSCRIPT_WIDTH);
            assert_eq!(display.height(), TRANSCRIPT_HEIGHT);
            display.transcript = Some(Preview {
                settled: "Hello".into(),
                pending: String::new(),
            });
            assert_eq!(display.width(), TRANSCRIPT_WIDTH);
            assert_eq!(display.height(), TRANSCRIPT_HEIGHT);
        }
    }

    #[test]
    fn loading_dots_peak_in_sequence_and_rest_between_waves() {
        for dot in 0..3 {
            let peak = 0.24 + 0.14 * dot as f32;
            assert!((dot_lift(peak, dot) - 7.0).abs() < 0.001);
            assert!((dot_lift(peak + 0.9, dot) - 7.0).abs() < 0.001);
            assert_eq!(dot_lift(0.84, dot), 0.0);
            for other in 0..3 {
                if dot != other {
                    assert!(dot_lift(peak, other) < dot_lift(peak, dot));
                }
            }
        }
    }

    #[test]
    fn compact_listening_draws_only_a_dense_centered_waveform() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let size = SIZE {
                cx: (COMPACT_WIDTH * scale) as i32,
                cy: (COMPACT_HEIGHT * scale) as i32,
            };
            let mut canvas = Canvas::new(size).unwrap();
            let mut surface = Surface {
                display: Display {
                    phase: Phase::Listening,
                    label: "Listening".into(),
                    detail: String::new(),
                    transcript: None,
                    levels: [0.2, 0.7, 0.4, 0.8, 0.2, 0.7, 0.4, 0.8, 0.2, 0.7, 0.4, 0.8],
                },
                position: POINT::default(),
                size,
                scale,
                phase_since: Instant::now(),
                scroll: Scroll::default(),
                levels: Levels::default(),
                dirty: true,
            };
            draw(&mut canvas, &mut surface);
            canvas.finish().unwrap();
            let columns: Vec<_> = canvas
                .pixels()
                .iter()
                .enumerate()
                .filter(|(_, pixel)| **pixel & 0x00ff_ffff != 0)
                .map(|(index, _)| index as i32 % size.cx)
                .collect();
            let left = *columns.iter().min().unwrap();
            let right = *columns.iter().max().unwrap();
            assert!(((left + right + 1) as f32 * 0.5 - size.cx as f32 * 0.5).abs() <= scale);
            assert!((right - left) as f32 >= 66.0 * scale);
            assert!((right - left) as f32 <= 70.0 * scale);
            for gap in [left, size.cx - right - 1] {
                assert!((36.0..=39.0).contains(&(gap as f32 / scale)));
            }
            let mut bars = 0;
            let mut previous = false;
            for x in 0..size.cx {
                let lit = columns.contains(&x);
                bars += usize::from(lit && !previous);
                previous = lit;
            }
            assert_eq!(bars, 9);
        }
    }

    #[test]
    fn scroll_eases_in_and_tracks_at_different_refresh_rates() {
        let mut a = Scroll::default();
        let mut b = Scroll::default();
        a.retarget(100.0);
        b.retarget(100.0);
        a.advance(1.0 / 60.0);
        assert!((0.0..5.0).contains(&a.offset));
        for _ in 1..10 {
            a.advance(1.0 / 60.0);
        }
        for _ in 0..24 {
            b.advance(1.0 / 144.0);
        }
        assert!((a.offset - b.offset).abs() < 0.001);
        for _ in 0..60 {
            let old = a.offset;
            a.advance(1.0 / 60.0);
            assert!((old..=100.0).contains(&a.offset));
        }
        assert_eq!(a.offset, 100.0);
    }

    #[test]
    fn scrolling_restarts_its_clock_after_a_reading_pause() {
        let old = Instant::now() - std::time::Duration::from_secs(2);
        let mut scroll = Scroll {
            offset: 0.0,
            target: 0.0,
            updated: old,
            ..Scroll::default()
        };
        scroll.retarget(200.0);
        assert!(scroll.updated > old);
        scroll.updated = old;
        scroll.retarget(400.0);
        assert_eq!(
            scroll.updated, old,
            "An ongoing movement must not restart on each text update"
        );
    }

    #[test]
    fn live_tail_stays_visible_during_growth_and_corrections() {
        let mut scroll = Scroll::default();
        let viewport = 500.0;
        for width in [360.0, 394.0, 425.0, 457.0, 502.0, 535.0] {
            let previous = scroll.offset;
            scroll.track_text(width, viewport);
            assert_eq!(scroll.offset, previous);
            assert!(width - scroll.offset < viewport);
            for _ in 0..12 {
                let old = scroll.offset;
                scroll.advance(1.0 / 60.0);
                assert!((old..old + 5.0).contains(&scroll.offset));
            }
        }
        let target = scroll.target;
        scroll.track_text(520.0, viewport);
        assert_eq!(scroll.target, target);
        scroll.track_text(1200.0, viewport);
        assert!(1200.0 - scroll.offset < viewport);
    }

    #[test]
    fn preview_tracks_each_new_word_without_paging() {
        let mut canvas = Canvas::new(SIZE { cx: 560, cy: 36 }).unwrap();
        let mut scroll = Scroll::default();
        let mut preview = Preview {
            settled: "word ".repeat(30),
            pending: String::new(),
        };
        canvas.preview(&preview, [38.0, 440.0], Phase::Listening, 1.0, &mut scroll);
        canvas.settle_words();
        canvas.preview(&preview, [38.0, 440.0], Phase::Listening, 1.0, &mut scroll);
        let position = scroll.target;
        assert!(position > 0.0);
        // Measure a word at the current DirectWrite size instead of assuming a pixel width.
        preview.settled.push_str("word ");
        canvas.preview(&preview, [38.0, 440.0], Phase::Listening, 1.0, &mut scroll);
        let advance = scroll.target - position;
        assert!(advance > 0.0 && advance < (440.0 - 38.0) / 4.0);
        preview.settled.push_str("word ");
        canvas.preview(&preview, [38.0, 440.0], Phase::Listening, 1.0, &mut scroll);
        assert!((scroll.target - position - 2.0 * advance).abs() < 1.0);
        preview.settled.push_str(&"more words ".repeat(30));
        canvas.preview(&preview, [38.0, 440.0], Phase::Listening, 1.0, &mut scroll);
        assert!(scroll.target > position);
        canvas.finish().unwrap();
    }

    #[test]
    fn cleanup_preview_draws_remaining_words_dimmer_than_cleaned_words() {
        let peak = |preview: Preview| {
            let mut canvas = Canvas::new(SIZE { cx: 405, cy: 45 }).unwrap();
            canvas.rounded([0.0, 0.0, 324.0, HEIGHT], HEIGHT * 0.5, 0, 1.25);
            canvas.preview(
                &preview,
                [38.0, 280.0],
                Phase::Cleaning,
                1.25,
                &mut Scroll::default(),
            );
            canvas.finish().unwrap();
            canvas
                .pixels()
                .iter()
                .map(|pixel| pixel & 255)
                .max()
                .unwrap()
        };
        let cleaned = peak(Preview {
            settled: "Cleaned transcript".into(),
            pending: String::new(),
        });
        let raw = peak(Preview {
            settled: String::new(),
            pending: "Remaining original".into(),
        });
        assert!(cleaned > raw && raw > 0);
    }

    #[test]
    fn repeated_text_updates_preserve_the_black_surface_opacity() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let size = SIZE {
                cx: (600.0 * scale) as i32,
                cy: (HEIGHT * scale) as i32,
            };
            let mut canvas = Canvas::new(size).unwrap();
            canvas.rounded([0.0, 0.0, 600.0, HEIGHT], HEIGHT * 0.5, 0, scale);
            canvas.finish().unwrap();
            let coverage: Vec<_> = canvas.pixels().iter().map(|pixel| pixel >> 24).collect();
            let mut surface = Surface {
                display: Display {
                    phase: Phase::Listening,
                    label: "Listening".into(),
                    detail: String::new(),
                    transcript: None,
                    levels: [0.0; WAVEFORM_BARS],
                },
                position: POINT::default(),
                size,
                scale,
                levels: Levels::default(),
                dirty: true,
                phase_since: Instant::now(),
                scroll: Scroll::default(),
            };
            for frame in 0..12 {
                canvas.pixels().fill(0);
                surface.display.levels = [frame as f32 / 12.0; WAVEFORM_BARS];
                surface.display.transcript = (frame > 0).then(|| Preview {
                    settled: "A steady live transcript ".repeat(frame),
                    pending: "while holding the shortcut.".into(),
                });
                draw(&mut canvas, &mut surface);
                canvas.finish().unwrap();
                for (index, (&pixel, &alpha)) in canvas.pixels().iter().zip(&coverage).enumerate() {
                    assert_eq!(
                        pixel >> 24,
                        alpha,
                        "Opacity changed at pixel {index}, frame {frame}, scale {scale}"
                    );
                }
            }
        }
    }

    #[test]
    fn black_pill_keeps_premultiplied_alpha_and_reuses_fonts() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let size = SIZE {
                cx: (600.0 * scale) as i32,
                cy: (HEIGHT * scale) as i32,
            };
            let mut canvas = Canvas::new(size).unwrap();
            let mut surface = Surface {
                display: Display {
                    phase: Phase::Listening,
                    label: "Listening".into(),
                    detail: String::new(),
                    transcript: Some(Preview {
                        settled: "A clear thought.".into(),
                        pending: String::new(),
                    }),
                    levels: [0.2, 0.6, 0.8, 0.4, 0.2, 0.6, 0.8, 0.4, 0.2, 0.6, 0.8, 0.4],
                },
                position: POINT::default(),
                size,
                scale,
                levels: Levels::default(),
                dirty: true,
                phase_since: Instant::now(),
                scroll: Scroll::default(),
            };
            draw(&mut canvas, &mut surface);
            canvas.finish().unwrap();
            let fonts = canvas.fonts.len();
            assert!(fonts > 0);
            canvas.finish().unwrap();
            let pixels = canvas.pixels();
            assert_eq!(pixels[0], 0);
            assert!(pixels.iter().any(|pixel| (1..255).contains(&(pixel >> 24))));
            assert!(pixels.iter().all(|pixel| (pixel & 255) <= (pixel >> 24)));
            canvas.pixels().fill(0);
            draw(&mut canvas, &mut surface);
            canvas.finish().unwrap();
            assert_eq!(canvas.fonts.len(), fonts);
        }
    }

    #[test]
    #[ignore = "Measures synthetic native render cost; run with --nocapture"]
    fn benchmark_renderer() {
        let scale = 1.5;
        let size = SIZE { cx: 900, cy: 66 };
        let mut canvas = Canvas::new(size).unwrap();
        let mut surface = Surface {
            display: Display {
                phase: Phase::Cleaning,
                label: "".into(),
                detail: String::new(),
                transcript: Some(Preview {
                    settled: "A clear sentence with punctuation. ".repeat(3),
                    pending: "More words being processed.".into(),
                }),
                levels: [0.3, 0.8, 0.6, 0.4, 0.3, 0.8, 0.6, 0.4, 0.3, 0.8, 0.6, 0.4],
            },
            position: POINT::default(),
            size,
            scale,
            levels: Levels::default(),
            dirty: true,
            phase_since: Instant::now(),
            scroll: Scroll::default(),
        };
        for _ in 0..20 {
            draw(&mut canvas, &mut surface);
            canvas.finish().unwrap();
        }
        let mut times = Vec::new();
        for _ in 0..300 {
            let started = Instant::now();
            draw(&mut canvas, &mut surface);
            canvas.finish().unwrap();
            times.push(started.elapsed().as_secs_f64() * 1000.0);
        }
        times.sort_by(f64::total_cmp);
        eprintln!(
            "Native render-only cost (debug={}): p50={:.3} ms, p95={:.3} ms, p99={:.3} ms",
            cfg!(debug_assertions),
            times[150],
            times[285],
            times[297]
        );
    }

    #[test]
    #[ignore = "Writes synthetic native renderer previews into .artifacts/notch"]
    fn render_design_samples() {
        let output = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(".artifacts/notch");
        std::fs::create_dir_all(&output).unwrap();
        for dpi_scale in [1.0, 1.25, 1.5, 2.0] {
            let scale = dpi_scale * NOTCH_SCALE;
            let samples = [
                ("ready", Phase::Listening, "", "", None),
                ("quiet", Phase::Listening, "", "", None),
                (
                    "listening",
                    Phase::Listening,
                    "Listening",
                    "",
                    Some(Preview {
                        settled: "Let's move the meeting to Wednesday ".into(),
                        pending: "at three.".into(),
                    }),
                ),
                (
                    "transcribing",
                    Phase::Working,
                    "",
                    "",
                    Some(Preview {
                        settled: "Let's move the meeting to Wednesday at three.".into(),
                        pending: String::new(),
                    }),
                ),
                (
                    "cleaning",
                    Phase::Cleaning,
                    "",
                    "",
                    Some(Preview {
                        settled: "Let's move the meeting to Wednesday ".into(),
                        pending: "at three and send everyone an updated invitation.".into(),
                    }),
                ),
                ("status", Phase::Status, "Cancelled", "", None),
                ("success", Phase::Success, "Copied", "", None),
            ];
            for (name, phase, label, detail, transcript) in samples {
                let display = Display {
                    phase,
                    label: label.into(),
                    detail: detail.into(),
                    transcript,
                    levels: if name == "quiet" {
                        [0.0; WAVEFORM_BARS]
                    } else {
                        [
                            0.18, 0.24, 0.40, 0.63, 0.58, 0.51, 0.36, 0.32, 0.30, 0.29, 0.16, 0.06,
                        ]
                    },
                };
                let size = SIZE {
                    cx: (display.width() * scale).round() as i32,
                    cy: (display.height() * scale).round() as i32,
                };
                let mut canvas = Canvas::new(size).unwrap();
                let mut meter = Levels::default();
                if !phase.pulsing() {
                    meter.values = display.levels;
                }
                let mut surface = Surface {
                    display,
                    position: POINT::default(),
                    size,
                    scale,
                    levels: meter,
                    dirty: true,
                    phase_since: Instant::now() - std::time::Duration::from_millis(500),
                    scroll: Scroll::default(),
                };
                draw(&mut canvas, &mut surface);
                canvas.finish().unwrap();
                if surface.scroll.revealing {
                    canvas.settle_words();
                    draw(&mut canvas, &mut surface);
                    canvas.finish().unwrap();
                }
                let bytes = size.cx as usize * size.cy as usize * 4;
                let mut bitmap = vec![0u8; 54];
                bitmap[..2].copy_from_slice(b"BM");
                bitmap[2..6].copy_from_slice(&((54 + bytes) as u32).to_le_bytes());
                bitmap[10..14].copy_from_slice(&54u32.to_le_bytes());
                bitmap[14..18].copy_from_slice(&40u32.to_le_bytes());
                bitmap[18..22].copy_from_slice(&size.cx.to_le_bytes());
                bitmap[22..26].copy_from_slice(&(-size.cy).to_le_bytes());
                bitmap[26..28].copy_from_slice(&1u16.to_le_bytes());
                bitmap[28..30].copy_from_slice(&32u16.to_le_bytes());
                bitmap[34..38].copy_from_slice(&(bytes as u32).to_le_bytes());
                for &pixel in canvas.pixels().iter() {
                    let background = 20 * (255 - (pixel >> 24)) / 255;
                    let tone = (pixel & 255) + background;
                    bitmap.extend_from_slice(&(0xff00_0000 | (tone * 0x010101)).to_le_bytes());
                }
                std::fs::write(output.join(format!("{name}-{dpi_scale}x.bmp")), bitmap).unwrap();
            }
        }
    }

    #[test]
    fn complete_frames_present_to_a_layered_window() {
        let window = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                w!("STATIC"),
                w!("Notch renderer integration test"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                None,
                None,
            )
            .unwrap()
        };
        let size = SIZE { cx: 900, cy: 66 };
        let mut canvas = Canvas::new(size).unwrap();
        let mut surface = Surface {
            display: Display {
                phase: Phase::Listening,
                label: "Listening".into(),
                detail: String::new(),
                transcript: None,
                levels: [0.2, 0.7, 0.4, 0.8, 0.2, 0.7, 0.4, 0.8, 0.2, 0.7, 0.4, 0.8],
            },
            position: POINT::default(),
            size,
            scale: 1.5,
            phase_since: Instant::now(),
            scroll: Scroll::default(),
            levels: Levels::default(),
            dirty: true,
        };
        for frame in 0..12 {
            surface.display.transcript = Some(Preview {
                settled: "A complete frame of live text ".repeat(frame + 1),
                pending: "continues here.".into(),
            });
            draw(&mut canvas, &mut surface);
            canvas.present(window, POINT::default()).unwrap();
        }
        unsafe {
            let _ = DestroyWindow(window);
        }
    }

    #[test]
    fn scaled_pill_has_transparent_corners_and_full_height() {
        let height = (HEIGHT * 1.25).round() as i32;
        let mut canvas = Canvas::new(SIZE {
            cx: 405,
            cy: height,
        })
        .unwrap();
        canvas.rounded([0.0, 0.0, 324.0, HEIGHT], HEIGHT * 0.5, 0, 1.25);
        canvas.finish().unwrap();
        let pixels = canvas.pixels();
        assert_eq!(pixels[0] >> 24, 0);
        assert_eq!(pixels[404] >> 24, 0);
        assert_eq!(pixels[202] >> 24, 255);
        assert_eq!(pixels[(height as usize - 1) * 405 + 202] >> 24, 255);
        assert!(
            pixels[..405]
                .iter()
                .any(|pixel| (1..255).contains(&(pixel >> 24)))
        );
    }
}
