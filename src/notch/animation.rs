use super::WAVEFORM_BARS;
use anyhow::Result;
use std::{
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use windows::{
    Win32::{Foundation::*, System::Threading::*, UI::WindowsAndMessaging::*},
    core::PCWSTR,
};

pub(super) const FRAME_MESSAGE: u32 = WM_APP + 0x30;

struct State {
    active: bool,
    closed: bool,
    period: Duration,
}
struct Shared {
    state: Mutex<State>,
    wake: Condvar,
    pending: AtomicBool,
}

pub(super) struct FrameClock {
    shared: Arc<Shared>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl FrameClock {
    pub(super) fn new(window: HWND) -> Result<Self> {
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                active: false,
                closed: false,
                period: frame_period(60.0),
            }),
            wake: Condvar::new(),
            pending: AtomicBool::new(false),
        });
        let worker_shared = Arc::clone(&shared);
        let window = window.0 as usize;
        let worker = thread::Builder::new()
            .name("notch-frames".into())
            .spawn(move || pump(window, &worker_shared))?;
        Ok(Self {
            shared,
            worker: Mutex::new(Some(worker)),
        })
    }
    pub(super) fn set_active(&self, active: bool) {
        let mut state = self.shared.state.lock().expect("frame clock");
        if state.active != active {
            state.active = active;
            self.shared.wake.notify_one();
        }
    }
    pub(super) fn set_refresh_rate(&self, hz: f64) {
        self.shared.state.lock().expect("frame clock").period = frame_period(hz);
    }
    pub(super) fn complete(&self) {
        self.shared.pending.store(false, Ordering::Release);
    }
    pub(super) fn stop(&self) {
        {
            let mut state = self.shared.state.lock().expect("frame clock");
            state.closed = true;
            self.shared.wake.notify_one();
        }
        if let Some(worker) = self.worker.lock().expect("frame worker").take() {
            let _ = worker.join();
        }
    }
}
impl Drop for FrameClock {
    fn drop(&mut self) {
        self.stop();
    }
}

fn frame_period(hz: f64) -> Duration {
    Duration::from_secs_f64(
        1.0 / if !hz.is_finite() || hz < 10.0 {
            60.0
        } else {
            hz.min(240.0)
        },
    )
}

struct Timer(HANDLE);
impl Drop for Timer {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

fn pump(window: usize, shared: &Shared) {
    // The timer stays on this thread. No system-wide timer-resolution change.
    let timer = unsafe {
        CreateWaitableTimerExW(
            None,
            PCWSTR::null(),
            CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
            TIMER_ALL_ACCESS.0,
        )
        .or_else(|_| CreateWaitableTimerW(None, false, PCWSTR::null()))
    }
    .ok()
    .map(Timer);
    let mut deadline = Instant::now();
    loop {
        let period = {
            let mut state = shared.state.lock().expect("frame clock");
            while !state.active && !state.closed {
                state = shared.wake.wait(state).expect("frame clock wake");
                deadline = Instant::now() + state.period;
            }
            if state.closed {
                return;
            }
            state.period
        };
        let now = Instant::now();
        if deadline <= now {
            deadline = now + period;
        }
        let remaining = deadline.saturating_duration_since(now);
        let waited = timer.as_ref().is_some_and(|timer| unsafe {
            let due = -((remaining.as_nanos() / 100).max(1) as i64);
            SetWaitableTimer(timer.0, &due, 0, None, None, false).is_ok()
                && WaitForSingleObject(timer.0, 1000) == WAIT_OBJECT_0
        });
        if !waited {
            thread::sleep(remaining);
        }
        let state = shared.state.lock().expect("frame clock");
        if state.closed {
            return;
        }
        if state.active
            && !shared.pending.swap(true, Ordering::AcqRel)
            && unsafe { PostMessageW(HWND(window as *mut _), FRAME_MESSAGE, WPARAM(0), LPARAM(0)) }
                .is_err()
        {
            shared.pending.store(false, Ordering::Release);
        }
        drop(state);
        // Skip missed frames; do not queue a burst after a slow UI update.
        deadline += period;
    }
}

pub(super) struct Levels {
    pub(super) values: [f32; WAVEFORM_BARS],
    updated: Instant,
}
impl Default for Levels {
    fn default() -> Self {
        Self {
            values: [0.0; WAVEFORM_BARS],
            updated: Instant::now(),
        }
    }
}
impl Levels {
    pub(super) fn resume(&mut self) {
        self.updated = Instant::now();
    }
    pub(super) fn moving(&self, target: [f32; WAVEFORM_BARS]) -> bool {
        self.values
            .iter()
            .zip(target)
            .any(|(current, target)| (current - target).abs() > 0.001)
    }
    pub(super) fn follow(&mut self, target: [f32; WAVEFORM_BARS]) -> [f32; WAVEFORM_BARS] {
        let elapsed = self.updated.elapsed().as_secs_f32().min(0.1);
        self.updated = Instant::now();
        for (current, target) in self.values.iter_mut().zip(target) {
            let target = target.clamp(0.0, 1.0);
            *current = damp(*current, target, elapsed);
            if (*current - target).abs() < 0.001 {
                *current = target;
            }
        }
        self.values
    }
}
fn damp(current: f32, target: f32, elapsed: f32) -> f32 {
    let response = if target > current { 48.0 } else { 22.0 };
    current + (target - current) * (1.0 - (-response * elapsed).exp())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn meter_motion_has_the_same_speed_at_different_frame_rates() {
        for target in [0.0, 1.0] {
            let mut at_60 = 1.0 - target;
            let mut at_144 = at_60;
            for _ in 0..30 {
                at_60 = damp(at_60, target, 1.0 / 60.0);
            }
            for _ in 0..72 {
                at_144 = damp(at_144, target, 1.0 / 144.0);
            }
            assert!((at_60 - at_144).abs() < 0.00001);
            assert!((0.0..=1.0).contains(&at_60));
        }
    }
    #[test]
    fn invalid_monitor_rates_fall_back_and_extreme_rates_are_bounded() {
        assert_eq!(frame_period(0.0), frame_period(60.0));
        assert_eq!(frame_period(1.0), frame_period(60.0));
        assert_eq!(frame_period(1000.0), frame_period(240.0));
        assert!(frame_period(144.0) < frame_period(60.0));
        assert!(frame_period(24.0) > frame_period(60.0));
        assert_eq!(frame_period(f64::NAN), frame_period(60.0));
    }
    #[test]
    fn stalled_ui_receives_only_one_pending_frame() {
        unsafe {
            let window = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                windows::core::w!("STATIC"),
                windows::core::w!("Notch frame test"),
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
            .unwrap();
            let clock = FrameClock::new(window).unwrap();
            clock.set_refresh_rate(144.0);
            clock.set_active(true);
            let deadline = Instant::now() + Duration::from_secs(2);
            while !clock.shared.pending.load(Ordering::Acquire) && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(5));
            }
            thread::sleep(Duration::from_millis(60));
            clock.set_active(false);
            let mut message = MSG::default();
            let mut count = 0;
            while PeekMessageW(
                &mut message,
                window,
                FRAME_MESSAGE,
                FRAME_MESSAGE,
                PM_REMOVE,
            )
            .as_bool()
            {
                count += 1;
            }
            clock.complete();
            clock.stop();
            let _ = DestroyWindow(window);
            assert_eq!(
                count, 1,
                "Repeated frames must not accumulate while the UI is busy"
            );
        }
    }
}

#[cfg(test)]
mod timing_benchmark {
    use super::*;
    #[test]
    #[ignore = "Measures real Windows frame-message delivery; run with --nocapture"]
    fn benchmark_frame_delivery() {
        unsafe {
            let window = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                windows::core::w!("STATIC"),
                windows::core::w!("Notch timing benchmark"),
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
            .unwrap();
            for hz in [60.0, 144.0] {
                let clock = FrameClock::new(window).unwrap();
                clock.set_refresh_rate(hz);
                clock.set_active(true);
                let mut message = MSG::default();
                let mut previous = None;
                let mut intervals = Vec::new();
                for _ in 0..120 {
                    assert!(GetMessageW(&mut message, window, FRAME_MESSAGE, FRAME_MESSAGE).0 > 0);
                    let now = Instant::now();
                    if let Some(previous) = previous {
                        intervals.push(now.duration_since(previous).as_secs_f64() * 1000.0);
                    }
                    previous = Some(now);
                    clock.complete();
                }
                clock.set_active(false);
                clock.stop();
                intervals.sort_by(f64::total_cmp);
                eprintln!(
                    "Frame delivery at {hz} Hz: p50={:.3} ms, p95={:.3} ms, p99={:.3} ms",
                    intervals[59], intervals[113], intervals[117]
                );
            }
            let _ = DestroyWindow(window);
        }
    }
}
