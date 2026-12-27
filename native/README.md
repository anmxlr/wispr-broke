# Wispr Broke for macOS and Linux

The app ships without model weights. On first launch, download Parakeet Unified
English 0.6B (Q8_0) for speech and optionally wisprbroke-Qwen3-0.6B for cleanup,
or choose alternatives in Models. Both run offline on CPU after setup.
This edition uses a compact transcript window. Choose **Settings** in that window to manage models, shortcuts, languages,
microphone input, custom words, snippets and recording history. Changes save
automatically and apply between recordings. History starts disabled. Set a
positive history limit in Advanced to retain audio and transcripts locally.

## Model library

Open **Settings > Models**, pick **Transcriber** or **Cleanup**, and choose
**Refresh list**. Download a compatible model, then select it. Preferred
languages filter the speech catalog. Refresh and download need internet
access. Previously installed models work offline. The Windows notch,
selection cleanup, separate Hindi runtimes and llama-server controls are
Windows-specific. Mac and Linux use the bundled CPU cleanup worker.

## Installation

- **Mac (Apple Silicon or Intel)** - Open the DMG and drag Wispr Broke into
  Applications. For ZIP downloads, extract the app and move it to Applications.
  Launch from Applications. Grant microphone access for dictation and
  Accessibility access only if you want automatic typing.
  Local builds and test archives use ad hoc signing and may trigger Gatekeeper.
  Only the installer staging workflow signs and notarizes release downloads.
- **Ubuntu 24.04 x64** - Extract the whole archive, install libxdo3,
  libwebkit2gtk-4.1-0, curl and xdg-utils, then
  run ./wispr-broke from the extracted folder. Use X11 for global
  shortcuts. On Wayland use Record and Copy text.

## In-app updates

Choose **Check for updates** in the desktop window. Finish any recording,
close Settings, copy the text you want to keep and clear the transcript before choosing
**Download and install**. The app checks GitHub for a matching stable
desktop package and verifies its SHA-256 digest before installing it.
Choose **Restart to finish update** to load the new version.

Updates use curl. On Mac, move the app out of the mounted disk image into a
writable Applications folder first. Linux AppImages and extracted archives
need a writable parent folder. Mac and extracted Linux builds keep the previous
folder beside the updated app as a backup. DEB and RPM installations use
pkexec and may prompt for system authorization.

## Dictation and cleanup

Click Record, speak, then Stop. Recordings stop after five minutes. If
available, use Ctrl+Space to dictate or Ctrl+Shift+Space to dictate with
cleanup. In Auto mode, tap to start and tap again to stop, or hold and
release. Change shortcuts in General if the system uses those keys. Enable automatic
typing only if you will keep the destination focused until processing finishes.

Turn on **Clean up after dictation** or paste a draft into the window and
choose **Clean text**. Review the result, use **Undo cleanup** to restore
the original in the window, or choose **Copy text**. Undo does not change
text already sent to another app. If cleanup fails, the original stays in
the window.

## Build from source

See .github/workflows/native.yml for prerequisites. Run these commands from
the repository root on the target platform.

    (cd ui && npm ci && npm run build)
    cargo build --manifest-path engine/Cargo.toml --release --locked
    cargo build --manifest-path native/Cargo.toml --release --locked
    native/target/release/wispr-broke --check-settings
    bash native/build-cleanup.sh
    bash native/package.sh

The build uses pinned llama.cpp revision 06a0bf6714f1b4192af5a0e7e777dbedd699f95b.
Packaging verifies both model hashes and tests both workers.
