# Changelog

## Unreleased — 0.1.0

- Windows tray dictation with separate transcription and cleanup shortcuts.
- Selection cleanup with Ctrl+Alt+Space, including whole-field cleanup from a caret.
- Verified paste restores the clipboard. Unconfirmed insertion keeps the result for manual paste.
- Automatic Settings saves and global shortcuts while Settings is open.
- Source-built speech worker with a generated checksum manifest.
- Live notch previews and automatic stop after five seconds of silence.
- Borderless black notch, white phase labels, clearer spacing, and cached drawing resources.
- Prevent transparent patches and flicker during repeated live transcript redraws.
- DirectWrite text, Direct2D antialiasing, refresh-aware frame pacing, and interpolated waveforms.
- Local speech worker and persistent optional cleanup engine.
- Tauri/React Settings with monochrome dark and light themes.
- Recording history with playback, retry, favorites, and retention limits.
- Separate searchable Transcriber and Cleanup model tabs.
- Checksum-verified model downloads and legacy profile migration.
- Source build, portable packaging, dependency notices, and automated checks.

This is a pre-1.0 project. A packaged release is not considered published until a
maintainer completes the release checklist and publishes its artifacts.
