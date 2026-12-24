# Architecture

Wispr Broke is a Windows x64 app with local inference. The Rust tray process owns
recording, global shortcuts, insertion, the clipboard, and the notch. A separate
process of the same executable hosts the Tauri/WebView2 Settings UI.

```mermaid
flowchart LR
  Keys[Global shortcuts] --> Tray[Rust tray process]
  Mic[WASAPI microphone] --> Tray
  Tray --> Speech[Persistent speech worker]
  Speech --> Tray
  Tray --> Cleanup[Optional loopback llama-server]
  Cleanup --> Tray
  Tray --> Notch[Native notch preview]
  Tray --> Output[Focused app and clipboard]
  Tray --> History[Local JSON and WAV history]
  UI[React Settings in WebView2] --> Commands[Tauri commands on blocking workers]
  Commands --> Settings[Validated settings JSON]
  Settings --> Tray
```

## Source map

| Area | Files |
| --- | --- |
| Tray, session lifecycle, hotkeys, settings host | `src/main.rs`, `src/activation.rs`, `src/shortcut_input.rs` |
| Capture, endpoint selection, recording feedback | `src/audio.rs` |
| Recording mute policy and restoration | `src/audio/muting.rs` |
| Live microphone frequency spectrum | `src/audio/spectrum.rs` |
| Worker framing, cached speech engine, partial results | `src/engine.rs`, `src/live_speech.rs`, `engine/src/` |
| Cleanup process, authenticated loopback requests, streamed output | `src/enhancer.rs`, `src/child.rs` |
| Preview layout and drawing | `src/notch.rs`, `src/notch/renderer.rs`, `src/notch/animation.rs`, `src/preview.rs` |
| Focus tracking, clipboard, insertion | `src/desktop.rs`, `src/desktop/clipboard.rs` |
| Selection capture, stale-result guards, cleanup orchestration | `src/selection.rs` |
| Preferences, migration, startup, local storage | `src/settings.rs`, `src/preferences.rs`, `src/data_dir.rs`, `src/integration.rs`, `src/history.rs` |
| Model catalog, downloads, size/hash verification | `src/models.rs`, `models/` |
| Settings command boundary | `src/settings_app.rs`, `capabilities/settings.json` |
| React UI, components, themes | `ui/src/` |

The native parent starts Settings with `--settings-webview` and keeps processing
its message loop. Shortcuts stay active unless a shortcut field is capturing
a new binding. Autosave validates the draft, writes settings, and posts a reload
message to the parent. The Settings process does not own microphone sessions.

Speech and cleanup services serialize work on background threads and cache loaded
engines. Idle unloading is configurable. A failed cleanup request leaves the
original transcript available. Final text is copied and inserted according to
the output preferences; a failed insertion keeps the clipboard result.

The speech worker uses a framed stdin/stdout protocol and transcribe.cpp. The
optional cleanup engine is a separately installed `llama-server.exe`, bound to
loopback with a fresh API key. Model weights are downloaded or selected separately.

Recording muting controls other applications' audio sessions on the default output
while leaving Wispr Broke's recording cues audible. It preserves the endpoint
master volume and mute setting. New-session callbacks enqueue retained COM
references for the MTA capture thread; callbacks do not block or change volume.
Stopping unregisters the callback and restores the sessions changed by the app.
Sessions that were already muted remain muted.

The optional native regression `cargo test --locked local_recording_mute_preserves_feedback_and_restores_sessions -- --ignored --nocapture`
checks this against silent helper sessions, including one created during muting.
It briefly mutes other apps and plays the cues; it never captures the microphone.

## Settings rendering and build modes

Settings uses React, TypeScript, Radix controls, and CSS. Dropdowns are portalled
outside the scroll container. Model panels remain mounted while their sub-tabs
switch, preserving searches and ongoing downloads.

The default `custom-protocol` Cargo feature embeds `ui/dist`, including in debug
builds. `--no-default-features` explicitly selects Vite development mode. A release
must be tested without Vite running. Browser tests use synthetic data and a mock
bridge; Rust tests exercise the actual command implementation separately.

The notch renders with Direct2D and cached DirectWrite layouts on its native UI
thread. A separate waitable-timer thread posts at most one pending frame, using
the selected monitor's refresh rate (capped at 240 Hz). It does not draw or run
inference. Waveform values interpolate between audio-meter updates, and text uses
fractional positions. Unchanged listening frames and hidden overlays stop the frame
clock until another update arrives. See [notch rendering](NOTCH-RENDERING.md).

See [privacy](PRIVACY.md), [licensing](LICENSING.md), and [releasing](RELEASING.md).

Shortcut activation retains a key latch until its main key is released, so repeated
Windows hotkey notifications and modifier changes cannot toggle a held recording.
A UI-thread keyboard hook queues release events without consuming keyboard input.
Hold and Auto use those event timestamps rather than polling asynchronous key
state. The latch survives cancellation and session completion; Toggle and short
Auto taps rearm on key-up for the next press.

Run the native shortcut regression with
`cargo test --locked native_hold_ignores_repeats_and_rearms_on_key_up -- --ignored`.
It uses F24 and an isolated test window without opening the microphone.

Microphone capture automatically finishes after five seconds of quiet input, both
before the first speech and after sustained activity. The energy detector operates
on 20 ms mono frames, tracks low background noise, and requires 60 ms of activity
to reset the timeout so isolated clicks do not keep recording alive. This runs for
both dictation and cleanup, independently of the transcription VAD preference.
Loud background sounds can count as activity; this is an energy detector rather
than a speech classifier. Manual stop and cancellation still work immediately.
The existing capture completion path restores muted apps and plays the stop cue;
recorded audio is finalized normally. Empty results hide the notch without a badge.

The compact notch displays twelve fixed frequency bands from low to high, rather
than a scrolling history of microphone peaks. Capture analyzes the selected mono
input with a 1024-sample Hann-windowed FFT (64 ms at 16 kHz), removes DC offset,
and updates logarithmically spaced bands covering approximately 80?7600 Hz at
20 updates per second. Bar levels use a fixed decibel scale; no sine-shaped
envelope or spatial interpolation is applied. Buffers are reused and no additional
dependencies are required. Spectrum analysis leaves transcription audio untouched.

Global shortcuts remain registered while Settings is open. Shortcut controls request
a temporary capture pause through the settings bridge; key release, blur, or
navigation resumes shortcuts. The native host also recovers when Settings loses
focus or exits. Saved shortcut changes replace the registered chords immediately.
Output status and clipboard restoration continue with Settings open.

## Meetings

The Settings process owns one meeting task at a time. The tray's clipboard and
dictation shortcuts stay separate. The shared code is in `src/meetings`.

- `capture.rs` writes two synchronized PCM tracks incrementally. Windows uses
  WASAPI loopback and microphone endpoints. The native build uses CPAL with a
  separate monitor input. A shared clock pads long silent gaps. Pause omits
  samples from both tracks. Muting writes zeros to the microphone track.
- `mod.rs` reads short windows from disk and looks for a shared pause near each
  boundary. Slow inference does not require retaining unprocessed audio in RAM.
  The transcript is checkpointed after each window. A failed analysis can be
  retried from saved audio. The number of turns and voice vectors grows with
  meeting length.
- `speakers.py` runs as a per-session worker over pipes. It segments each track,
  reserves the local label for the microphone and uses the selected embedding
  model for remote identities. Short or overlapping speech may remain unassigned.
  A final pass compares voice vectors against accumulated profiles. These
  profiles are discarded when the worker exits.
- The existing local speech worker transcribes each interval. The meeting
  worker releases the diarizer and requests unloading of the speech model
  before calling `summary.rs`. Windows uses a separate llama.cpp server.
  macOS and Linux invoke the bundled cleanup executable in meeting mode.
- Text imports persist a complete meeting with the original transcript and no
  audio tracks or inferred speaker turns. The same summary worker accepts this
  text directly, splitting long inputs on line and UTF-8 boundaries. The saved
  text remains available if inference fails.
- The React view polls status while busy and fetches updated transcripts on
  revisions and phase changes. The floating view renders the latest 100 turns.
  The review view starts with 100 turns and can load earlier or later text
  from the saved transcript.
- `models/meetings.json` is a build-time allowlist separate from the refreshable
  dictation and cleanup catalogs. Each entry requires an ID, kind, name, file,
  size, HTTPS URL and SHA-256 digest. The current summarizer receives a single
  user message with the transcript, names and timestamps. A future compatible
  ChatML model can add a non-null `system` string. Other chat templates need
  an adapter. Changes to this catalog require a rebuild.

## Selection cleanup

A separate configurable shortcut starts selection cleanup without a microphone or
speech model. Existing settings receive a free shortcut chord without changing
custom dictation shortcuts. The UI saves its binding through the normal settings
bridge; all shortcut bindings are validated together for conflicts.

The selection worker waits for the trigger keys to be released, captures the
focused selection, and runs the cached cleanup service. Classic Windows Edit
controls use bounded, timeout-protected text/selection messages; other apps use
UI Automation TextPattern on an MTA worker. It reads selected text without a
Ctrl+C round trip or replacing the clipboard. A collapsed selection expands to
all selectable text in the focused text provider, then captures the actual selected
range again to account for provider-specific document endpoints. Password fields, empty fields,
and selections exceeding 4,000 UTF-16 code units are rejected before inference.

Keyboard presses and mouse buttons/wheels increment an activity generation counter
without recording input contents. Before replacement, the worker checks focus,
selection text and range, editability, activity generation, and cancellation; the
UI thread checks focus and generation again before applying the result. A changed
or read-only selection yields clipboard-only output. Native edit controls use an
undoable EM_REPLACESEL; other editable apps receive a normal paste. Selection cleanup adds no trailing space and never auto-submits. Clipboard output
is retained only when insertion fails or cannot be verified.
Failures and cancellation leave the original selection intact. Selection cleanup
does not create an audio-history entry.

Run the isolated native selection/guard regression with:

```powershell
cargo test --locked native_selection_replaces_only_the_unchanged_editable_selection -- --ignored
```

For the full shortcut/model/clipboard regression, run the updated app with a
configured cleanup GGUF and llama-server, then:

```powershell
$env:WISPR_SELECTION_APP_TEST = "1"
cargo test --locked native_selection_shortcut_runs_the_real_model_and_restores_the_clipboard -- --ignored
```

The latter opens an isolated editor, runs the real model, verifies replacement,
undo, clean-all from a caret, previous/empty clipboard restoration, and read-only
copying. A separate native_selection_blocked_paste_keeps_cleaned_text_on_the_clipboard
regression verifies an editor that rejects paste retains manual-paste output.
Neither native selection test captures microphone audio.

Clipboard handling is automatic. Direct insertion never changes it. A clipboard
paste snapshots the previous formats into owned copies instead of retaining a live
OLE data proxy. An MTA worker verifies the inserted text near the resulting caret,
including newline normalization. A UI timer restores the snapshot only after
confirmation and only if no other app has changed the clipboard sequence. Busy
clipboards are retried; failed or unverified paste retains the cleaned text.
Clipboard formats that cannot be preserved safely fall back to direct insertion
or manual-paste output. Legacy clipboardHandling settings remain readable but
no longer override this automatic policy. Selection errors use short one-line
labels; detailed operational errors remain in local diagnostic logs.

With the updated app running and a cleanup model configured,
`cargo test --locked native_selection_works_while_settings_is_open -- --ignored`
verifies real-model insertion and clipboard restoration with the Settings window left open. Set `WISPR_SELECTION_APP_TEST=1`
first; only the isolated editor's sample text is changed.
