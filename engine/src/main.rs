//! Wispr Broke offline speech engine worker.
//!
//! A sidecar that hosts transcribe.cpp for the native Rust dictation service.
//! The parent keeps it loaded for reuse and can unload it after an idle timeout.
//!
//! The worker loop and wire protocol are adapted from an MIT-licensed open
//! source project (Copyright (c) 2025 CJ Pais); see LICENSE-HANDY and
//! THIRD_PARTY_NOTICES.md.

mod protocol;
mod worker;

/// Worker argument: register only the CPU backends.
pub const CPU_ONLY_FLAG: &str = "--cpu-only";
/// Log level for worker stderr lines (error|warn|info|debug|trace).
pub const LOG_LEVEL_ENV: &str = "WISPR_BROKE_STT_WORKER_LOG";

mod memory {
    // Allocator tuning only matters on glibc; Wispr Broke ships for Windows.
    pub fn init_allocator() {}
    pub fn trim_freed_memory() {}
}

fn main() {
    if std::env::args_os().any(|a| a == "--print-defaults") {
        // Lets clients inspect the exact JSON shape of the options.
        let run = transcribe_cpp::RunOptions::default();
        let stream = transcribe_cpp::StreamOptions::default();
        println!(
            "{}",
            serde_json::json!({ "run": run, "stream": stream })
        );
        return;
    }
    std::process::exit(worker::run());
}
