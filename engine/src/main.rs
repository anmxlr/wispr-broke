//! Wispr Broke offline speech engine worker.
//!
//! A sidecar that hosts transcribe.cpp for the native Rust dictation service.
//! The parent keeps it loaded for reuse and can unload it after an idle timeout.
//!
//! The worker loop and wire protocol are adapted from an MIT-licensed open
//! source project (Copyright (c) 2025 CJ Pais); see LICENSE-HANDY and
//! THIRD_PARTY_NOTICES.md.

mod protocol;
mod tinyasr;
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
    let args: Vec<std::ffi::OsString> = std::env::args_os().collect();
    for flag in [tinyasr::FLAG, tinyasr::CHECK_FLAG] {
        if let Some(at) = args.iter().position(|a| a == flag) {
            let (Some(pack), Some(vad), Some(language)) = (
                args.get(at + 1),
                args.get(at + 2),
                args.get(at + 3).and_then(|a| a.to_str()),
            ) else {
                eprintln!("usage: {flag} <pack.tzf.gz> <silero_vad.onnx.gz> <language>");
                std::process::exit(2);
            };
            let pack = std::path::Path::new(pack);
            let vad = std::path::Path::new(vad);
            std::process::exit(if flag == tinyasr::CHECK_FLAG {
                tinyasr::check(pack, vad, language)
            } else {
                tinyasr::run(pack, vad, language)
            });
        }
    }
    std::process::exit(worker::run());
}
