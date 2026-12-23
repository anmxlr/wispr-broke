//! Serialize inference and cache changes. Only an idle worker can evict its model.
use std::{
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
type Task<T> = Box<dyn FnOnce(&mut Option<T>) + Send>;
enum Message<T> {
    Run(Task<T>),
    Configure { ttl: Duration, reset: bool },
}

pub struct Worker<T>(mpsc::Sender<Message<T>>);

impl<T> Clone for Worker<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T: 'static> Worker<T> {
    pub fn start(name: &str) -> std::io::Result<Self> {
        let (tx, rx) = mpsc::channel();
        thread::Builder::new().name(name.into()).spawn(move || {
            let mut cache = None;
            // Secondary services used for Settings file imports are short-lived.
            let mut ttl = Duration::from_secs(15);
            let mut last_use = Instant::now();
            loop {
                let message = if cache.is_none() || ttl.is_zero() {
                    rx.recv().ok()
                } else {
                    let remaining = ttl.saturating_sub(last_use.elapsed());
                    match rx.recv_timeout(remaining.min(Duration::from_secs(15))) {
                        Ok(message) => Some(message),
                        Err(mpsc::RecvTimeoutError::Disconnected) => None,
                        Err(mpsc::RecvTimeoutError::Timeout) => {
                            if last_use.elapsed() >= ttl || low_memory() {
                                cache = None;
                            }
                            continue;
                        }
                    }
                };
                match message {
                    Some(Message::Run(task)) => {
                        task(&mut cache);
                        last_use = Instant::now();
                    }
                    Some(Message::Configure { ttl: next, reset }) => {
                        ttl = next;
                        if reset {
                            cache = None;
                        }
                    }
                    None => break,
                }
            }
        })?;
        Ok(Self(tx))
    }

    pub fn configure(&self, seconds: u64, reset: bool) {
        let _ = self.0.send(Message::Configure {
            ttl: Duration::from_secs(seconds),
            reset,
        });
    }

    pub fn send(&self, task: Task<T>) -> Result<(), &'static str> {
        self.0
            .send(Message::Run(task))
            .map_err(|_| "Model worker stopped")
    }
}

#[cfg(windows)]
fn low_memory() -> bool {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut status = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    unsafe { GlobalMemoryStatusEx(&mut status).is_ok() && status.dwMemoryLoad >= 92 }
}

#[cfg(target_os = "linux")]
fn low_memory() -> bool {
    let Ok(info) = std::fs::read_to_string("/proc/meminfo") else {
        return false;
    };
    let kb = |key: &str| {
        info.lines()
            .find_map(|line| line.strip_prefix(key))?
            .split_whitespace()
            .next()?
            .parse::<u64>()
            .ok()
    };
    matches!((kb("MemAvailable:"),kb("MemTotal:")), (Some(a), Some(t)) if a < t / 12)
}

#[cfg(not(any(windows, target_os = "linux")))]
fn low_memory() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn changing_policy_keeps_recent_models_and_switching_releases_them() {
        let worker = Worker::start("cache-test").unwrap();
        let (tx, rx) = mpsc::channel();
        worker.send(Box::new(|cache| *cache = Some(7))).unwrap();
        worker.configure(0, false);
        let first = tx.clone();
        worker
            .send(Box::new(move |cache| first.send(*cache).unwrap()))
            .unwrap();
        worker.configure(60, true);
        worker
            .send(Box::new(move |cache| tx.send(*cache).unwrap()))
            .unwrap();
        assert_eq!(rx.recv().unwrap(), Some(7));
        assert_eq!(rx.recv().unwrap(), None);
    }

    #[test]
    fn config_changes_do_not_interrupt_active_inference() {
        let worker = Worker::start("active-test").unwrap();
        let (entered, started) = mpsc::channel();
        let (resume, gate) = mpsc::channel();
        let (tx, rx) = mpsc::channel();
        worker
            .send(Box::new(move |cache| {
                *cache = Some(42);
                entered.send(()).unwrap();
                gate.recv().unwrap();
                tx.send(*cache).unwrap();
            }))
            .unwrap();
        started.recv().unwrap();
        worker.configure(1, true);
        resume.send(()).unwrap();
        assert_eq!(rx.recv().unwrap(), Some(42));
    }

    #[test]
    fn idle_model_is_dropped_without_another_request() {
        struct Model(mpsc::Sender<()>);
        impl Drop for Model {
            fn drop(&mut self) {
                let _ = self.0.send(());
            }
        }
        let worker = Worker::start("expiry-test").unwrap();
        let (tx, rx) = mpsc::channel();
        worker.configure(1, false);
        worker
            .send(Box::new(move |cache| *cache = Some(Model(tx))))
            .unwrap();
        assert!(rx.recv_timeout(Duration::from_millis(100)).is_err());
        rx.recv_timeout(Duration::from_secs(4)).unwrap();
    }
}
