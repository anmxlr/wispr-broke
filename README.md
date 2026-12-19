<picture>
  <source media="(prefers-color-scheme: dark)" srcset="ui/src/assets/brand/logo-dark.svg">
  <img src="ui/src/assets/brand/logo-light.svg" alt="Wispr Broke" width="340">
</picture>

Free, open-source dictation for Windows. Dictate into the focused app or
clean up text you already typed. Speech recognition and cleanup run on your
device. Once the models and runtimes are installed, you can work offline.

[Download for Windows](https://github.com/anmxlr/wispr-broke/releases/latest) | [Build and run](#build-and-run) | [Shortcuts](#use-it) | [Privacy](docs/PRIVACY.md) |
[Contribute](CONTRIBUTING.md) | [Security](SECURITY.md) | [MIT license](LICENSE)

[macOS and Linux dictation preview](https://github.com/anmxlr/wispr-broke/releases/tag/v0.1.1-alpha.1) | [Preview features and limitations](native/README.md)

The tray and speech engine are native Rust. Settings uses Tauri 2, React,
TypeScript, and Radix UI. Inference runs on your device; model downloads need an
internet connection. This is an early, independently developed project and is not
affiliated with Wispr or Wispr Flow.

![Wispr Broke Settings using synthetic demonstration data](docs/screenshots/settings.png)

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
the locally built worker. Model setup downloads a pinned 44 MB Whisper Tiny GGUF and
verifies its size and SHA-256. Alternatively, select a speech model in Settings.
Cargo reuses unchanged worker builds. Use `-RebuildWorker` to force a fresh copy.
Close this checkout's running app before replacing its executables.

The Windows EXE and MSI include Whisper Tiny. The portable ZIP needs a separate speech model.
This release is unsigned. Compare each file with its SHA-256 sidecar before installing.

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

Select text in another app and press **Ctrl+Alt+Space** to clean it with the model
selected in **Models > Cleanup**. The notch previews cleanup, then the result
replaces the unchanged selection. If nothing is highlighted, all selectable text
in the focused field is selected and cleaned. Successful insertion preserves your
previous clipboard; failed insertion keeps the result for manual pasting. Change this shortcut
under **Settings > General > Selection cleanup shortcut**. It uses no microphone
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

In Auto mode, tap to start and tap again to finish, or hold for at least 300 ms
and release to finish. Recording also finishes after five seconds of quiet input;
empty results close the notch without a message. Click the notch during dictation or cleanup
to open **Settings**. You can also left-click the tray icon in the Windows notification
area (including its hidden-icons menu) to open **Settings**. Right-click it for
the tray menu. You can also run:

```powershell
.\target\release\wispr-broke.exe --settings
```

Settings has General, Snippets, History, Models, Advanced, and About pages. Change shortcuts,
audio devices, themes, output behavior, and history retention there. Preferences
save automatically; the footer shows save progress or an error. History actions
and downloads take effect immediately.
Global shortcuts stay active while Settings is open. They pause only while
recording a new shortcut; saved shortcut changes take effect immediately.

In **Models > Cleanup**, add a compatible local GGUF and select it. Choose
`llama-server.exe` or put it on PATH. The selection saves automatically.
The built-in catalog lists 230M, 350M, 1.2B and 2.6B models. Hosted downloads
depend on publisher access. No app account or payment is required.
The Wispr Broke cleanup models were fine-tuned by
[anmxlr](https://anmxlr.dev) to return cleaned text without a system prompt.
Weights are external and have separate terms; see [model licensing](docs/LICENSING.md).
If cleanup fails, the original transcript remains available. Download speeds and
inference speed depend on the model and hardware; this repository makes no
universal throughput guarantee.

Direct insertion leaves the clipboard untouched. Clipboard-based paste restores
the previous contents after verifying insertion. If there is no editable target
or paste fails, the clipboard keeps the result for manual pasting.

### Spoken snippets on Windows

Open **Settings > Snippets > Add snippet**. Enter a spoken phrase such as
`my email` under **When I say** and the exact text under **Insert**. Changes
save automatically and apply to the next recording. Set the overlay to **Live**
to see the expansion during dictation.

Matching ignores capitalization and prefers the longest matching phrase.
Saying only the phrase inserts its saved text without speech-model punctuation.
If cleanup rewrites a replacement, the app uses the expanded transcript to
preserve your text. Snippets apply to microphone dictation, including dictation
with cleanup. Selection cleanup leaves existing text outside this feature.

## Privacy and storage

Settings, models, logs, and history live under `%LOCALAPPDATA%\WisprBroke`.
History retains five recordings by default, including favorites in that limit;
set the limit to zero to disable and prune history. Recordings and transcripts
are sensitive local files. Logs do not intentionally include dictated text or
audio, but review diagnostics before sharing them. Clipboard history and sync are
controlled by Windows and other software.

There is no app-level telemetry or cloud transcription. Model downloads contact
Hugging Face, cleanup uses a local loopback server, and external links open in your
browser. Read [the privacy details](docs/PRIVACY.md) for retention, networking, and
cleanup behavior. Existing Bean Dictation profiles migrate on first launch while
preserving conflicting files; external model paths remain valid.

## Development and contribution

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
not included in this repository or its portable packages.
