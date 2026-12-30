<picture>
  <source media="(prefers-color-scheme: dark)" srcset="ui/src/assets/brand/logo-dark.svg">
  <img src="ui/src/assets/brand/logo-light.svg" alt="Wispr Broke" width="340">
</picture>

## Private dictation and on-device cleanup

Speak into the app you're using. Wispr Broke turns your voice into text on your
computer. On Windows, it can also clean up a rough draft or turn a spoken phrase
into a formatted email signature.

**Your audio and text stay on your device during transcription and cleanup.**
Wispr Broke sends neither to a cloud AI service. It's free and open source,
requires no account, and works offline once the models and runtimes are installed.

[Downloads](#downloads) | [Meetings](#local-meeting-notes) | [Cleanup](#on-device-cleanup) | [Dictionary](#personal-dictionary) | [Snippets](#spoken-snippets-on-windows) | [Shortcuts](#use-it) | [Build](#build-and-run) | [Privacy](docs/PRIVACY.md)

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/settings-light.png">
  <img src="docs/screenshots/settings.png" alt="Windows Settings with shortcuts for dictation, cleanup and selected text">
</picture>

## Downloads

| Platform | Download | What's included |
| --- | --- | --- |
| Windows 10/11 x64 | [Stable release](https://github.com/anmxlr/wispr-broke/releases/latest) | Dictation, live notch, history and optional local cleanup. The EXE, MSI and ZIP include Canary 180M Flash and Wispr Broke 230M. Cleanup requires llama-server. |
| macOS, Apple Silicon | [Mac ZIP](https://github.com/anmxlr/wispr-broke/releases/download/desktop-v0.1.6/wispr-broke-macos-arm64.zip) | Offline dictation and 230M cleanup in a transcript window. The app is ad hoc signed and has no Apple notarization. |
| Linux, Ubuntu 24.04 x64 | [Linux archive](https://github.com/anmxlr/wispr-broke/releases/download/desktop-v0.1.8/wispr-broke-linux-x64.tar.gz) | Offline dictation and 230M cleanup in a transcript window. Use X11 for global shortcuts. |

**Building from source?** New builds ship without weights. If your model library is empty, the app offers Parakeet Unified English 0.6B (Q8_0) for dictation and wisprbroke-Qwen3-0.6B for cleanup. Download either or both, or choose alternatives under **Models**. Once installed, models run offline.

**Snippets** are included in Windows v0.1.1 and later.

The Windows release is unsigned. Compare each file with its SHA-256 sidecar
before installing. For macOS and Linux, see the [desktop setup guide](native/README.md)
for permissions, dependencies and shortcuts. The remaining instructions cover Windows.

## Updating on Windows

Open **Settings > About > Software updates** and choose **Check for updates**.
Choose **Download and install** to verify the update, apply it without a setup
wizard and reopen Settings. Windows may request administrator approval. If a
system restart is required, the app tells you and never forces a reboot.
Portable and source copies stay separate from the installed app.
Older builds without this option need a one-time manual upgrade
from [GitHub Releases](https://github.com/anmxlr/wispr-broke/releases/latest).

## On-device cleanup

Press **Ctrl+Shift+Space** to dictate and clean up in one step. Already typed
a draft? Select it and press **Ctrl+Alt+Space**. Watch the edit in the notch
before the result replaces your selection.

| Spoken draft | Example result |
| --- | --- |
| um hey Alex can we move the meeting to Thursday actually Friday at three thanks | Hey Alex, can we move the meeting to Friday at three? Thanks. |

[anmxlr](https://anmxlr.dev) fine-tuned the Wispr Broke models to return cleaned
text **without a system prompt**. The two smallest options are lighter than
multi-billion-parameter general-purpose LLMs. The **230M** model takes about
**247 MB** to download and the **350M** model about **379 MB**. These are
[GGUF file sizes](models/cleanup-catalog.json). Runtime memory and speed depend
on your hardware and the model you choose.

[Set up local cleanup](#local-cleanup-models) or compare the models in Settings.

![Cleanup settings with the local engine selector and available models](docs/screenshots/cleanup.png)

## Local meeting notes

**Coming soon.** Meeting notes are unavailable in this build.

## Performance profiles

In builds with **Settings > Performance**, choose a profile based on
how often you dictate. Existing installations keep their previous unload timer
under Custom. New installations start on Balanced.

| Profile | Speech | Windows cleanup |
|---|---|---|
| Efficiency | Load on demand, release after 1 minute | Load on demand, release after 30 seconds |
| Balanced | Preload, release after 10 minutes | Load on demand, release after 3 minutes |
| Performance | Preload and keep ready | Preload and keep ready |
| Custom | Preload, use your timer | Use your timer, preload when set to Never |

The Windows app can start cleanup while you speak. Mac and Linux run a CPU
cleanup worker per request and release it afterwards. Windows and Linux may
release timed idle models early under memory pressure. An active inference
request finishes before its model can be released. Preloading uses more
memory and can shorten the wait for a first result.

## Refresh model lists

Windows and Linux v0.1.8 share Settings with the macOS development build.
On Mac and Linux, open **Settings** from the transcript window. The Mac 0.1.6 download predates this feature.

In **Settings > Models**, choose **Transcriber** or **Cleanup** and click
**Refresh list** to get new models without updating the app. Downloads are
optional. Your last verified list stays available offline.

[Publish a model from a Hugging Face link](docs/MODEL_CATALOG.md)

## Find a transcription model by language

In **Settings > Preferences > Preferred languages**, search by English name, native
name or language code. **Browse models** opens **Models > Transcriber** with
models that support all your choices. Switch to any selected language for
partial matches, or clear your choices to see the full catalog.

The catalog includes 73 speech models across 101 languages. Choosing a language
doesn't download or switch models. When you choose one supported language, the
app sends it as a hint to the speech engine. With multiple languages, the model
handles language detection where available.

## Hindi and Hinglish on Windows

Open **Settings > Models > Transcriber > Hindi**. Choose **Install**, keep Settings
open while the model loads, then choose **Select**. Setup uses [uv](https://docs.astral.sh/uv/getting-started/installation/)
to create an isolated local Python environment. The listed sizes exclude Python
and libraries. Installation needs internet access. Dictation runs offline.

- **AksharSTT V4 and Lite V4** are small CPU options for mixed Hindi and English.
- **Maya Transcribe**, **Shunya Labs Zero STT Hinglish** and **Trelis Whisper Hinglish**
  support mixed-script output after recording stops. These models need more
  memory and CPU time. Trelis can take minutes on a CPU.
- **SraVaani 1.0** and **IndicConformer 600M** use community ONNX exports.
  IndicConformer uses the Hindi decoder.

The [Hindi catalog](models/hindi.json) pins each source and file checksum.
Each model has a Hugging Face link in Settings with the publisher's terms.
Model deletion leaves shared runtime libraries available for other models.

## Personal dictionary

Open **Settings > Dictionary > Custom words**. Add names,
acronyms and technical terms you use often, such as `CMInDS` or `WebView2`.
Supported transcription models use these as vocabulary hints. For an exact
replacement, such as turning "my email" into an address, use a snippet.

<img src="docs/screenshots/dictionary.png" width="520" alt="Custom words with sample names and technical terms">

## Learn from corrections

In **Settings > Dictionary**, enable **Learn from corrections** on Windows.
Dictate into an editable field, correct a word in place, and leave the caret
there for at least two seconds. Open Dictionary to approve or ignore the
suggestion. Enable **Automatically apply repeated corrections** separately
to accept close spellings after three consistent observations. Conflicting
alternatives require review. For example, approving `get hub` to `GitHub`
updates the live preview and final text on your next dictation.

Detection is off by default. It requires a verified single-line insertion
(up to 2,048 UTF-8 bytes) and a Windows UI Automation provider that tracks
edits. It skips password fields, selection cleanup and auto-submit. It
checks for one stable edit for up to 30 seconds, stopping on a focus change,
a caret outside the range or a new dictation. Detection is best effort.

On macOS and Linux, enable **Use corrections** and add pairs manually.
The local `corrections.json` file holds up to 500 short phrase pairs,
counts and approval states. Pairs may contain personal information. Turning
the feature off pauses it. **Clear all** removes the saved corrections.
Dictation history is managed separately.

## Voice commands

Open **Settings > Voice Commands** to turn this feature on or off for the
next dictation. Smart mode is on by default. Strict mode converts every
matching phrase. Use the test box to try your own phrases before recording.

| Say | Result |
| --- | --- |
| hello comma world period | hello, world. |
| quote thank you unquote | A quoted phrase |
| new line, new paragraph | One or two line breaks |
| bullet point, next bullet | Start or continue a bulleted list |
| numbered list, next item, end list | Start, advance or finish numbering |
| capitalize alex, all caps nasa | Alex, NASA |
| literal comma, literal new line | The words comma and new line |
| scratch that | Remove the last phrase after punctuation, or the last word if there is no boundary |
| delete last sentence, undo, redo | Edit only the current dictation |

Say **literal mode on** to suspend interpretation until **literal mode off**.
**Clear dictation** empties the current dictation. Say **undo** before stopping
to restore it. Commands never operate on text already in another app.

The notch shows a return arrow for line breaks. Pasted text contains real
line breaks. Spoken instructions are interpreted locally from the recognized
words, so recognition errors can change the result. Edit triggers, add aliases
separated by a vertical bar, or disable individual commands in Settings.
Snippets take priority over matching commands and their contents stay literal.
These commands apply to live dictation, not imported audio or selection cleanup.

## Spoken snippets on Windows

Say "email footer" to insert a complete signature. Snippets preserve line
breaks, blank lines, indentation and repeated spaces. The live notch previews
the expansion as you speak.

![Snippets for an email address, portfolio link and multiline signature](docs/screenshots/snippets.png)

1. Click the tray icon and open **Snippets** in Settings.
2. Click **Add snippet** and fill in **When I say** and **Insert**. Both fields
   are required. Changes save automatically for your next recording.
3. Set **Appearance > Overlay** to **Live** to see replacements in the notch.
4. Focus a text field, press **Ctrl+Space** and say your phrase. Finish
   dictation to insert the expanded text.

| When I say | Insert |
| --- | --- |
| my email | alex@example.com |
| my portfolio | alex.example.com |
| quick reply | Thanks for reaching out. I'll get back to you tomorrow. |

For example, saying "Visit my portfolio for more" shows "Visit alex.example.com
for more" in the notch. Saying just "my email" inserts the exact address,
without a period added by the speech model.

Matching ignores capitalization and prefers the longest phrase. Edit either
field to change a snippet or use the trash icon to remove it. Snippets work
with both dictation shortcuts. If cleanup changes a replacement, the app
keeps the expanded transcript. Cleaning selected text does not trigger snippets.

Snippets are stored in plain text in local settings. Expanded text can also
appear in history. Avoid using snippets for passwords or other secrets.

## Requirements

- Windows 10/11, x64, with an AVX2-capable CPU.
- Microsoft Edge WebView2 Runtime for Settings.
- To build: Visual Studio C++ Build Tools with the Windows SDK, Git, Rust
  **1.99.0**, and Node.js **26.13.1**. Versions are pinned in the repository.
- CMake for the native speech worker. The first build compiles it from source.
- Cleanup additionally needs a compatible GGUF and a separately installed
  [llama.cpp server](https://github.com/ggml-org/llama.cpp).

## Build and run

Extract the source ZIP and open PowerShell in the folder containing `Cargo.toml`.
If you already have a checkout, use its root directory.

```powershell
powershell -ExecutionPolicy Bypass -File scripts/build.ps1
powershell -ExecutionPolicy Bypass -File scripts/install-model.ps1
.\target\release\wispr-broke.exe
```

The build installs locked frontend dependencies, embeds Settings, and verifies
the locally built worker. Model setup downloads a pinned 218 MB Canary 180M Flash GGUF and
verifies its size and SHA-256. Alternatively, select a speech model in Settings.
Cargo reuses unchanged worker builds. Use `-RebuildWorker` to force a fresh copy.
Close this checkout's running app before replacing its executables.

For optional Windows GPU acceleration, install the Vulkan SDK and run
`powershell -ExecutionPolicy Bypass -File scripts/build-worker.ps1 -Vulkan`
after the normal build. Restart the app. The local build tries the Vulkan
worker for GGUF speech models and falls back to the CPU worker if loading
or inference fails. To return to CPU only, close the app and remove
`engine/bin/wispr-broke-stt-worker-vulkan.exe`. The Windows release workflow builds both workers. Use the Vulkan SDK and
`./scripts/package-release.ps1 -Vulkan` to reproduce this locally. Omitting
`-Vulkan` makes a CPU-only package.

Maintainers can build a portable ZIP
with [the release instructions](docs/RELEASING.md); extracted packages follow
[the portable guide](docs/PORTABLE.md).

Cleanup uses separate GGUF weights. You can import a local file when hosted downloads are unavailable. See [publishing and linking models](docs/MODEL-PUBLISHING.md).

## Use it

| Default shortcut | Action |
| --- | --- |
| Ctrl+Space | Dictate and insert |
| Ctrl+Shift+Space | Dictate, clean up locally, and insert |
| Ctrl+Alt+Space | Clean selected text in the focused app |
| Escape | Cancel recording or cleanup |

### Selection cleanup

Select text in another app and press **Ctrl+Alt+Space** to clean it with the model
selected in **Models > Cleanup**. The notch previews cleanup, then the result
replaces the unchanged selection. If nothing is highlighted, all selectable text
in the focused field is selected and cleaned. Successful insertion preserves your
previous clipboard; failed insertion keeps the result for manual pasting. Change this shortcut
under **Settings > Shortcuts > Selection cleanup shortcut**. It uses no microphone
and does not require a transcription model.

If you type, click, change focus, or change the selection while cleanup runs, the
app copies the result instead of replacing text. Read-only selections are also
copied. Password fields and empty fields show a short, single-line message. Selections are limited
to 4,000 UTF-16 code units to fit the local model context. Compatible Windows edit
controls and apps exposing UI Automation text selection are supported; unsupported
apps report an error without modifying their text or clipboard. Escape cancels
without applying a result. Undo follows the target editor's native behavior.
Selection cleanup never auto-submits a message. Clipboard handling is automatic
for dictation and selection cleanup: preserve previous contents after success,
and retain the result if insertion fails or cannot be confirmed.

### Recording and settings

In Auto mode, tap to start and tap again to finish, or hold for at least 300 ms
and release to finish. Recording also finishes after five seconds of quiet input;
empty results close the notch without a message. Click the notch during dictation or cleanup
to open **Settings**. You can also left-click the tray icon in the Windows notification
area (including its hidden-icons menu) to open **Settings**. Right-click it for
the tray menu. You can also run:

```powershell
.\target\release\wispr-broke.exe --settings
```

Search the Settings sidebar with Ctrl+K (Cmd+K on Mac). Press Enter to open the first matching page. Change shortcuts,
audio devices, themes, output behavior, and history retention there. Preferences
save automatically; the footer shows save progress or an error. History actions
and downloads take effect immediately.
Global shortcuts stay active while Settings is open. They pause only while
recording a new shortcut; saved shortcut changes take effect immediately.

### Local cleanup models

In **Models > Cleanup**, add a compatible local GGUF and select it. Choose **Download CPU** for broad compatibility or **Download GPU** for a Vulkan device.
Wispr Broke verifies the download and tests the engine. Under **Cleanup processing**,
**Automatic** prefers an available GPU and retries on CPU if acceleration fails.
Choose **CPU** or **GPU** to pin cleanup to that device. Downloading another
engine keeps your processing preference. This setting does not affect transcription.
Both builds can be installed side by side. Use **Browse** for an existing
`llama-server.exe` or put it on PATH. The selection saves automatically.
The built-in catalog lists 230M, 350M, 1.2B and 2.6B models. Hosted downloads
depend on publisher access. No app account or payment is required.
Weights have [separate licensing terms](docs/LICENSING.md).
If cleanup fails, the original transcript remains available.

Direct insertion leaves the clipboard untouched. Clipboard-based paste restores
the previous contents after verifying insertion. If there is no editable target
or paste fails, the clipboard keeps the result for manual pasting.

## Privacy and storage

Settings, models, logs, and history live under `%LOCALAPPDATA%\WisprBroke`.
History retains five recordings by default, including favorites in that limit;
set the limit to zero to disable and prune history. Recordings and transcripts
are sensitive local files. Logs do not intentionally include dictated text or
audio, but review diagnostics before sharing them. Clipboard history and sync are
controlled by Windows and other software.

There is no app-level telemetry or cloud transcription. Model downloads contact
GitHub and Hugging Face, cleanup uses a local loopback server, and external links open in your
browser. Read [the privacy details](docs/PRIVACY.md) for retention, networking, and
cleanup behavior. Existing Bean Dictation profiles migrate on first launch while
preserving conflicting files; external model paths remain valid.

## Development and contribution

The Windows tray and speech engine use Rust. Settings uses Tauri 2, React,
TypeScript and Radix UI. Screenshots show sample data from the Windows source build.

[Contributing](CONTRIBUTING.md) | [Security](SECURITY.md) | [MIT license](LICENSE)

Wispr Broke is independently developed and unaffiliated with Wispr or Wispr Flow.

See [CONTRIBUTING.md](CONTRIBUTING.md) for setup and checks, the
[architecture](docs/ARCHITECTURE.md) for the process and data flow, and
[troubleshooting](docs/TROUBLESHOOTING.md) for common failures.

```powershell
node scripts/check-source.mjs
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
npm.cmd --prefix ui run format:check
node ui/node_modules/@playwright/test/cli.js install chromium
npm.cmd --prefix ui test
powershell -ExecutionPolicy Bypass -File scripts/check-security.ps1
```

Browser tests use synthetic data and a mock bridge; Rust tests cover storage and
backend commands. The portable smoke check additionally verifies real embedded
Settings and its Rust bridge, plus the speech worker handshake. Real microphone,
clipboard, and full dictation checks remain part of release verification.

For live Settings development, run `npm.cmd --prefix ui run dev` in one terminal
and `cargo run --locked --no-default-features -- --settings` in another. Only this
explicit development mode uses localhost:1420. Normal builds embed `ui/dist` and
need no Node process or development server at runtime.

Please follow the [code of conduct](CODE_OF_CONDUCT.md). Report vulnerabilities
using [SECURITY.md](SECURITY.md), without posting private recordings or credentials.

## License

App source: [MIT](LICENSE). Preserve [upstream notices](THIRD_PARTY_NOTICES.md).
Dependencies, models, and separately installed runtimes retain their own licenses.
See [licensing and provenance](docs/LICENSING.md) for details. Model weights are
excluded from source control. New builds ship without model weights. Windows cleanup requires llama-server.
