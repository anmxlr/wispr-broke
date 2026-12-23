use crate::cleanup_text::{Rejected, rewrite};
use anyhow::{Context, Result, ensure};
use std::{
    io::Write,
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

pub fn clean(dir: &Path, model: &Path, text: &str) -> Result<String> {
    let prompt = crate::models::cleanup_prompt_format(model)?;
    rewrite(
        text,
        |_| {},
        |part, _, _| {
            let mut child = Command::new(dir.join("wispr-cleanup"))
                .arg(model)
                .arg(match prompt {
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
                if Instant::now() >= deadline {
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
            let n = output.chars().count();
            let original = part.chars().count();
            ensure!(
                n > 0
                    && n * 5 >= original * 2
                    && n * 5 <= original * 11 + 200
                    && !output.contains("<|"),
                Rejected("Unusable cleanup")
            );
            Ok(output.to_owned())
        },
    )
}
