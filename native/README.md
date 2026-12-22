# Wispr Broke 0.1.6 for macOS and Linux

Both downloads include Canary 180M Flash for dictation and Wispr Broke 230M
for local cleanup. Both run offline on CPU. No account or separate engine
download is required. This edition uses a compact transcript window. The
Windows notch, Settings, history, snippets and model manager are Windows-only.

## Installation

- **Apple Silicon Mac** ? Unzip and move Wispr Broke to Applications.
  The app is ad hoc signed and not Apple-notarized. Gatekeeper may block
  launch. Grant microphone access for recording and Accessibility access
  only if you want automatic typing.
- **Ubuntu 24.04 x64** ? Extract the whole archive, install libxdo3 and
  run ./wispr-broke from the extracted folder. Use X11 for global
  shortcuts. On Wayland use Record and Copy text.

## In-app updates

Choose **Check for updates** in the desktop window. Finish any recording,
copy the text you want to keep and clear the transcript before choosing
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
available, tap Ctrl+Shift+Space twice or hold it to dictate. Enable automatic
typing only if you will keep the destination focused until processing finishes.

Turn on **Clean up after dictation** or paste a draft into the window and
choose **Clean text**. Review the result, use **Undo cleanup** to restore
the original in the window, or choose **Copy text**. Undo does not change
text already sent to another app. If cleanup fails, the original stays in
the window.

## Build from source

See .github/workflows/native.yml for prerequisites. Run these commands from
the repository root on the target platform.

    cargo build --manifest-path engine/Cargo.toml --release --locked
    cargo build --manifest-path native/Cargo.toml --release --locked
    bash native/build-cleanup.sh
    bash native/package.sh

The build uses pinned llama.cpp revision 06a0bf6714f1b4192af5a0e7e777dbedd699f95b.
Packaging verifies both model hashes and tests both workers.
