# Changelog

## 0.1.10 (2026-12-31)

- Use Voice Commands to dictate punctuation, lists and line breaks, edit the current phrase, or say "literal comma" to keep the word. Smart mode is on by default.
- Add personal replacements in Dictionary. Opt in to Learn from corrections on Windows to review short edits in supported fields. Automatic application is a separate opt-in.
- Start microphone capture and sound setup together on Windows. See earlier waveform and transcript updates.
- Parakeet Unified can finalize speech during quiet pauses. Local cleanup reuses matching sections while you speak and rechecks changed words before insertion.
- Fix Qwen3 cleanup stopping at a thinking block and retry malformed responses.
- Add more Hindi and Hinglish options, Vulkan speech acceleration with CPU fallback, microphone array support and more reliable text insertion on Windows.
- Models download separately. Meeting notes remain a preview.

## 0.1.9 (2026-12-28)

- Smaller installers for all platforms. Model weights download separately on first use.
- Choose Parakeet Unified English 0.6B Q8_0 for speech, wisprbroke-Qwen3-0.6B Q8_0 for cleanup, or both. Look for Recommended in Models.
- New Windows installations enable Start hidden, Launch on startup and Show tray icon by default. Existing preferences are preserved.
- Windows setup has a new look. Windows cleanup still requires llama.cpp under Models > Cleanup.
- The Meetings tab previews an upcoming feature. Recording and summarization are unavailable in this release.

## 0.1.8 (2026-12-24)

- Search the new Settings sidebar with Ctrl+K and open dedicated Shortcuts, Dictionary, Appearance and Performance pages.
- Choose Efficiency, Balanced, Performance or Custom model loading. Existing unload timers are preserved.
- See system memory in Settings, filter long device lists and check memory guidance before downloading models.
- Reduce idle processing and memory use during audio imports. Linux shortcuts now wake the app directly.
- Windows adds a notch preview and smoother waveform updates. The existing macOS download stays at 0.1.6.

## 0.1.7 (2026-12-23)

- Refresh transcription and cleanup model lists in Settings without updating the app.
- Keep installed models and the last verified catalog available offline.
- Windows shows a larger live transcript with words fading in progressively. The compact waveform stays the same size.
- Linux adds shared Settings, language filters, snippets, microphone selection, shortcuts and optional local history. History starts off.
- macOS release packaging now includes a Retina icon and requires Developer ID signing and Apple notarization. The public Mac download remains at 0.1.6.

## 0.1.6 (2026-12-23)

- Download and install Windows updates from Settings, then reopen the app automatically.
- Check for updates on macOS and Linux, verify the package and restart from the app.
- Protect active dictation, support cancellation and check SHA-256 before installing.

## 0.1.5 for macOS and Linux (2026-12-22)

- Bundle Canary 180M Flash, Wispr Broke 230M and both offline CPU engines.
- Clean dictation automatically or clean a draft in the transcript window and undo the result.
- Test the packaged apps with synthetic speech and local cleanup on Apple Silicon and Ubuntu x64.

## 0.1.5 for Windows (2026-12-22)

- Download verified CPU and Vulkan GPU builds of llama.cpp from Models > Cleanup.
- Choose Automatic, CPU or GPU independently of installed downloads.
- Retry on CPU when GPU startup or generation fails in Automatic mode.
- Show a setup prompt in Settings and the notch when the cleanup engine is missing.

## 0.1.4 (2026-12-22)

- Retry rejected cleanup in smaller passages and recover broken worker connections.
- Capture audio sooner and improve live transcription, shortcut handling and cleanup latency.
- Filter transcription models by language and add optional Hindi and Hinglish models.
- Refresh Settings, sharpen Windows icons and shrink the notch with a three-dot loading animation.
- Check for Windows updates from Settings > About and verify the MSI before installation.

## 0.1.3 (2026-12-21)

- Bundle Canary 180M Flash and Wispr Broke Cleanup 230M in Windows downloads.
- Use Canary 180M Flash for the macOS and Linux dictation previews.
- Reduce the notch size and add adjustable transparency.

## 0.1.2 (2026-12-21)

- Register Windows shortcuts before the tray starts and retry conflicts automatically.
- Give the listening waveform more room and keep its nine rounded bars centered.
- Replace the loading dots with a light sweep while transcribing and cleaning.
- Refresh the Apple Silicon and Linux x64 dictation previews from the same source.

## 0.1.1 (2026-12-19)

- Add spoken snippets with live expansion and an autosaving Settings tab on Windows.
- Preserve indentation, repeated spaces and blank lines when inserting multiline snippets.
- Keep standalone replacements literal during cleanup.

## 0.1.0 (2026-12-19)

- Windows x64 EXE and MSI with Whisper Tiny multilingual, plus a portable ZIP.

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
