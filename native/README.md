# Wispr Broke desktop preview

This experimental build shares the speech worker, Canary 180M Flash model, streaming
preview logic and tap/hold behavior with Windows. It supports offline dictation
in a small transcript window. The Windows notch, settings, cleanup, history,
tray and model manager are not included in this preview.

## Installation

- macOS on Apple Silicon: unzip and open Wispr Broke. The preview is ad hoc
  signed, without Apple notarization. Gatekeeper may block it. Grant microphone
  permission for recording. Typing into other apps requires Accessibility access.
- Ubuntu 24.04 x64: extract the entire archive, install libxdo3 and run
  ./wispr-broke from the extracted directory. Use an X11 session for global
  shortcuts. On Wayland use Record and Copy text.

## Dictation

Click Record, speak, then Stop. Use Copy text to paste your transcript elsewhere.
If available, tap Ctrl+Shift+Space twice to start and stop or hold to dictate.
Recording is limited to five minutes. Keep the window visible to see recording
status. Optional automatic typing sends text to whichever app has focus when
recognition finishes. Leave this off if you switch windows during dictation.

## Build from source

See .github/workflows/native.yml for system packages and pinned Rust dependencies.
From the repository root on macOS or Linux run:

    cargo build --manifest-path engine/Cargo.toml --release --locked
    cargo build --manifest-path native/Cargo.toml --release --locked
    bash native/package.sh

Packaging downloads Canary 180M Flash from the pinned default manifest, checks its
digest and runs the packaged app with --smoke-test before creating the archive.
