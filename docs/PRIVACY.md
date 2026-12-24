# Privacy and local data

The app performs speech recognition and cleanup on the device. It has no app-level
analytics, cloud transcription account, or telemetry integration. The Settings
window uses the installed Microsoft WebView2 Runtime, which is separately managed
by Windows/Microsoft.

## Data stored locally

`%LOCALAPPDATA%\WisprBroke` contains settings, model downloads, recording history,
WAV recordings, and diagnostic logs. Selected models may live elsewhere. A prior
Bean Dictation profile is migrated without replacing existing destination files;
the original settings are backed up before migrated paths are rewritten.

Spoken phrases and replacements are stored in plain text in `settings.json`.
Expanded text can also appear in saved transcripts. Avoid storing passwords,
access tokens or other secrets in snippets.

History is enabled by default with a five-entry limit, including favorites. Set
**Advanced → History limit** to **0** and finish editing the field to disable retention and prune saved
history. Reducing the limit removes older entries and their audio. Deletion is
ordinary filesystem deletion, not guaranteed secure erasure of storage backups.

The app does not intentionally log transcript or audio content. Errors may include
local file paths and engine messages. Inspect and redact diagnostic logs before
sharing them. Do not upload `settings.json`, `history.json`, recordings, model files,
or migration backups with a public issue.

Direct insertion leaves the clipboard alone. Clipboard paste temporarily
copies the result and restores the previous contents after verified insertion,
unless another application has updated the clipboard. A failed or unverified
insertion leaves the result available for manual paste. Windows clipboard
history, synchronization and other apps may retain copies even after restoration.

Selection cleanup reads the focused selection locally. If nothing is highlighted,
it attempts to select the entire field. Review the field before using the shortcut,
especially in an editor containing sensitive information.

## Meetings

Recording is opt-in. The selected output can contain unrelated sounds, and the
microphone can record while muted in a conferencing app. Use the meeting controls
to mute, pause, or stop. Hiding the transcript or minimizing the window keeps the
recorder running.

Meeting data has a separate retention policy from dictation history. The app
stores raw 16 kHz mono 16-bit audio tracks and plain-text JSON in
`meetings/<id>` under the app data directory until you remove them. Budget about
230 MB per recorded hour for two tracks, or 115 MB per hour for imported audio.
Setting dictation history to zero does not delete meetings. App-level encryption
is not provided. Device backups, clipboard history and exported copies may retain
sensitive information. The title, applied speaker names, transcript and generated
notes are stored with the meeting. Default display name, device and model choices
are saved in the Settings webview's local storage.

**Import transcript** saves the supplied text with the meeting when you choose
**Save transcript** or **Generate notes**. Text imports create no audio or voice
embeddings. Deleting the meeting removes the saved copy and notes. Any source
file stays in its original location.

Voice embeddings are scoped to the current analysis worker. Pasted labelled
captions are compared in the Settings view and cleared after matching. The app
does not retain the pasted source or send it to a service. It does not take
screenshots or connect to a meeting account.

Model setup downloads weights from GitHub and Hugging Face. The first speaker
installation uses uv to provision Python and packages from distribution hosts
and PyPI. Analysis uses local processes after setup. On Windows, the summarizer
uses a private llama.cpp server on the loopback interface. Avoid sharing the
`meetings` or `meeting-models` directories in bug reports.

## Network use

- On Windows, checking for updates contacts GitHub Releases only when requested.
  Downloading an update contacts GitHub and its asset hosting service. The app
  checks the Windows installer's size and SHA-256 against GitHub's release
  metadata. One installer is cached in the app data folder under `updates`.
  Update requests contain no recordings, transcripts, or settings.
- Choosing Download CPU or Download GPU fetches a pinned llama.cpp archive from GitHub. The app verifies its size and SHA-256 before extraction into the local runtimes folder. No speech or text is sent.
- Model downloads contact Hugging Face over HTTPS and verify catalog hashes.
- Installing a Hindi model uses uv to obtain Python and packages from Python
  distribution hosts and package registries. Model files live in `models/hindi`
  and isolated environments in `runtimes` under the app data folder.
  Local workers receive audio over a pipe. Hugging Face runs in offline mode
  during inference and Needle telemetry is disabled.
- Dependency installation and building from source contact package registries.
- Cleanup requests use a local loopback server with a generated API key.
- Source-code, donation, and other explicitly opened links use the system browser.

No speech needs to be uploaded for inference. Model weights, the cleanup engine,
and third-party runtimes have independent distribution and privacy terms.

Use synthetic text/audio in bug reports and screenshots. See [SECURITY.md](../SECURITY.md)
for private reports and [troubleshooting](TROUBLESHOOTING.md) for safe diagnostics.
