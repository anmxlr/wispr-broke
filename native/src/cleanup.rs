use crate::cleanup_text::{Pieces, Rejected, rewrite};
use anyhow::{Context, Result, ensure};
use std::sync::{Arc, Mutex, mpsc};
use std::{
    io::Write,
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

pub fn clean(dir: &Path, model: &Path, text: &str) -> Result<String> {
    run(dir, model, text, &Pieces::default(), || false)
}

fn run(
    dir: &Path,
    model: &Path,
    text: &str,
    pieces: &Pieces,
    cancelled: impl Fn() -> bool,
) -> Result<String> {
    let prompt = crate::models::cleanup_prompt_format(model)?;
    rewrite(
        text,
        |_| {},
        |part, retry, _| {
            pieces.resolve(part, retry, || {
                ensure!(!cancelled(), "Superseded preview");
                let mut child = Command::new(dir.join("wispr-cleanup"))
                    .arg(model)
                    .arg(match prompt {
                        crate::models::CleanupPrompt::Chatml if retry => "chatml-retry",
                        crate::models::CleanupPrompt::Chatml => "chatml",
                        crate::models::CleanupPrompt::Legacy => "legacy",
                    })
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null())
                    .spawn()?;
                let input = child
                    .stdin
                    .take()
                    .context("Missing worker input")?
                    .write_all(part.as_bytes());
                let deadline = Instant::now() + Duration::from_secs(90);
                while child.try_wait()?.is_none() {
                    if cancelled() || Instant::now() >= deadline {
                        let _ = child.kill();
                        let _ = child.wait();
                        anyhow::bail!("Cleanup timed out");
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
                input?;
                let result = child.wait_with_output()?;
                ensure!(result.status.success(), Rejected("Incomplete cleanup"));
                let output = std::str::from_utf8(&result.stdout)?.trim();
                let output = crate::cleanup_text::checked_answer(part, output)
                    .context(Rejected("Unusable cleanup"))?;
                Ok(output.to_owned())
            })
        },
    )
}

// One worker per recording. The native helper loads a model per process,
// so wait for a stable hypothesis and cancel stale children before replacing them.
#[derive(Clone)]
pub struct Lookahead {
    tx: mpsc::Sender<Job>,
    latest: Arc<Mutex<String>>,
}
struct Job {
    settled: bool,
    input: String,
    done: Option<mpsc::Sender<Result<String>>>,
}
impl Lookahead {
    pub fn start(dir: std::path::PathBuf, model: std::path::PathBuf) -> Self {
        let (tx, rx) = mpsc::channel::<Job>();
        let latest = Arc::new(Mutex::new(String::new()));
        let current = latest.clone();
        std::thread::spawn(move || {
            let pieces = Pieces::default();
            while let Ok(mut job) = rx.recv() {
                while job.done.is_none() && !job.settled {
                    match rx.recv_timeout(Duration::from_millis(240)) {
                        Ok(newer) => job = newer,
                        Err(mpsc::RecvTimeoutError::Timeout) => break,
                        Err(mpsc::RecvTimeoutError::Disconnected) => return,
                    }
                }
                if job.done.is_none() && (job.input.trim().is_empty() || job.input.len() > 8192) {
                    continue;
                }
                let result = run(&dir, &model, &job.input, &pieces, || {
                    current.lock().map_or(true, |s| *s != job.input)
                });
                if let Some(done) = job.done {
                    let _ = done.send(result);
                    return;
                }
            }
        });
        Self { tx, latest }
    }
    pub fn update(&self, text: &str, settled: bool) {
        if let Ok(mut current) = self.latest.lock()
            && *current != text
        {
            text.clone_into(&mut current);
            let _ = self.tx.send(Job {
                input: text.into(),
                settled,
                done: None,
            });
        }
    }
    pub fn finish(&self, text: &str) -> Result<String> {
        if let Ok(mut current) = self.latest.lock() {
            text.clone_into(&mut current);
        }
        let (done, rx) = mpsc::channel();
        self.tx
            .send(Job {
                input: text.into(),
                settled: true,
                done: Some(done),
            })
            .map_err(|_| anyhow::anyhow!("Cleanup worker stopped"))?;
        rx.recv()?
    }
}
