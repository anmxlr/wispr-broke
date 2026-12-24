# Release and publication checklist

## Before making the repository public

- [ ] Review the full-history Gitleaks result and dependency audit. Do not publish
      credentials in a remediation commit; rotate real leaked credentials first.
- [ ] Confirm upstream notices, icon rights, bundled worker provenance, and both lockfiles.
- [ ] Read `docs/LICENSING.md`. Check model attribution, base licenses and redistribution
      terms for both pinned files before publishing.
- [ ] Enable GitHub private vulnerability reporting when the public repository
      supports it, and verify the SECURITY.md reporting link.
- [ ] Review contributor docs, screenshots and public metadata. Inspect author and
      committer addresses with `git log --all --format="%ae %ce" | Sort-Object -Unique`.
      Old commits include compiled workers that may embed local Windows paths.
      Removing files from the latest tree leaves older objects accessible. If these
      details must stay private, publish a reviewed snapshot in a new public repository
      while retaining this history privately.
- [ ] Configure branch protections/rulesets with required checks after they have run.
      GitHub account/plan support determines which rules are available.
- [ ] Obtain maintainer approval before changing repository visibility or publishing a release.

The setup does not automatically make the repository public or publish releases.

## Export the source without history

From a clean Git checkout, run
`powershell -ExecutionPolicy Bypass -File scripts/package-source.ps1`.
The ZIP and its SHA-256 file in `dist/` contain the tracked source tree and
notices. The archive excludes Git history, the local worker build and untracked
files. Review the archive before sharing it. Source builds work after extraction.
Creating new packages requires a Git checkout.

## Build a candidate

1. Update the app version together in `Cargo.toml`, `tauri.conf.json`, and
   `ui/package.json`/lockfile. Update CHANGELOG.md and run `verify-artifacts.ps1`.
2. Use the pinned Rust and Node versions on Windows x64. Install CMake and the C++
   Build Tools for the worker. Close this checkout's running app first.
3. Build and verify:

```powershell
powershell -ExecutionPolicy Bypass -File scripts/build.ps1 -RebuildWorker
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
node ui/node_modules/@playwright/test/cli.js install chromium
npm.cmd --prefix ui test
powershell -ExecutionPolicy Bypass -File scripts/check-security.ps1
powershell -ExecutionPolicy Bypass -File scripts/export-licenses.ps1
powershell -ExecutionPolicy Bypass -File scripts/package-release.ps1 -SkipBuild
powershell -ExecutionPolicy Bypass -File scripts/smoke-release.ps1 -ArchivePath dist/wispr-broke-0.1.8-windows-x64.zip
```

The ZIP and its external checksum appear in `dist/`. An internal SHA256SUMS.txt
covers the package files. The package uses an explicit file list and includes the
app, worker, icon, notices, and dependency licenses. It excludes personal
settings, recordings, signing credentials, and the source checkout.

The automated smoke check extracts the ZIP into an isolated profile, verifies all
checksums and required notices, runs the worker handshake, and verifies that embedded React Settings
loads and calls the real Rust bridge. It requires WebView2 and no development server.
This checks initialization; the interaction and dictation checklist below still applies.

The **Build portable release candidate** Actions workflow performs a clean source
build and uploads artifacts for review. It does not tag, create, or publish a GitHub
release. Rebuilding the worker may change its hash across compiler environments;
the generated manifest records the actual packaged file, not a bit-reproducibility claim.

## Windows x64 installers

Build the portable ZIP and its checksum first. Run these commands from the
repository root with the .NET 10 SDK and NSIS 3.11 installed. The artwork
renderer uses the dependencies from `npm --prefix ui ci` and either Playwright
Chromium or the installed Microsoft Edge browser. It loads only local SVGs. Put
`makensis.exe` on PATH or pass its path with `-MakeNSIS`.

```powershell
dotnet tool install wix --version 5.0.2 --tool-path .artifacts/wix --allow-roll-forward
.artifacts/wix/wix.exe extension add WixToolset.UI.wixext/5.0.2
powershell -ExecutionPolicy Bypass -File scripts/package-installers.ps1 -ArchivePath dist/wispr-broke-0.1.8-windows-x64.zip -Wix .artifacts/wix/wix.exe
```

The packaging script verifies Canary 180M Flash and Wispr Broke Cleanup 230M
against their pinned sizes and SHA-256 hashes. The ZIP, EXE and MSI share
the same model files. Install llama-server separately for cleanup.

The script tests the portable package, builds a machine-wide MSI, compares
the administrative extraction against the tested files and checks that the
EXE embeds the same MSI. Both files and their SHA-256 sidecars go in `dist/`.
Choose one format. The EXE launches Windows Installer, and both formats use
the same upgrade code and Start menu shortcut. Keep the upgrade code stable
and increment the version for every public release.

Both Windows downloads use the same native interface. First-time setup shows
the included models, install location and payload size. **View license** opens
the full license before proceeding. **Open Wispr Broke** is an explicit action
on the success screen. Silent installs never start the app. The in-app updater
handles relaunching after its own silent install.

Check `scripts/test-installer.ps1 -Path <msi>` after changing WiX dialogs.
The packaging script runs it on the built MSI to catch conflicts with built-in
dialog sequences, missing license content and unintended automatic launches.

Before publishing, use a clean Windows x64 VM to test the EXE and MSI separately.

- Read and close the license, then cancel before installation. Verify that
  nothing was installed. Repeat with keyboard navigation and 150% scaling.
- Install and open Settings. Check the Start menu shortcut. Launch the same
  MSI again and verify Repair and Remove both offer a confirmation.
- Install a newer version and verify that only one app entry remains. Check that
  removal keeps the existing user profile. Check the binaries for local paths.
- Test quiet installation with `/S` on the EXE and `/qn /norestart` on the MSI.
  Verify the exit code and that the installer does not launch the application.

### Optional Windows code signing

By default, local builds and the existing GitHub workflow produce unsigned files.
To sign a release on Windows, use a trusted code signing identity in
`Cert:\CurrentUser\My` with its private key available through the issuing
provider. Install the Windows SDK and put SignTool on PATH or pass its full
path using `-SignTool`. Use the same certificate for both packaging stages.
Do not store private keys, tokens, PFX files or passwords in the repository.

```powershell
$version = (Get-Content -Raw tauri.conf.json | ConvertFrom-Json).version
$signing = @{
    SigningThumbprint = '<40 hex digits identifying the signing certificate>'
    TimestampUrl = 'https://timestamp.digicert.com'
}
./scripts/package-release.ps1 @signing
./scripts/package-installers.ps1 @signing -ArchivePath "dist/wispr-broke-$version-windows-x64.zip" -Wix .artifacts/wix/wix.exe
```

The script signs staged copies of the app and speech worker, updates the worker
manifest and generates checksums. The installer step verifies the signed payload,
signs the MSI before embedding it, then signs the EXE before generating the final
hashes. A missing certificate, invalid signature or absent timestamp fails a
requested signed build. The certificate thumbprint is only a selector.
[SignTool](https://learn.microsoft.com/en-us/dotnet/framework/tools/signtool-exe)
uses SHA-256 for the signature and RFC 3161 timestamp.

A trusted signature identifies the publisher. [SmartScreen](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/smartscreen-reputation)
also considers file reputation, so a new signed release may still show a warning.
Do not instruct users to disable Windows protection.

## Native smoke test from an extracted ZIP

- [ ] Verify the ZIP checksum, extract it outside the source checkout, and run with
      no Vite/Node server. Test with an isolated `LOCALAPPDATA` or a disposable Windows user.
- [ ] Open all five Settings pages, both model tabs, dropdowns, switches, and scrolling.
- [ ] Install/select a speech model and dictate a short invented sentence.
- [ ] Test both shortcut modes, cancel, clipboard retention, direct/clipboard insertion,
      and the no-editable-target fallback.
- [ ] With a compatible cleanup model/server, verify cleanup and original-text fallback.
- [ ] Exercise history playback, seek, favorite, copy, retry, delete, and retention zero.
- [ ] Verify startup/tray behavior, theme selection, idle unloading, and reopening Settings.
- [ ] Check missing-model/server and unavailable-shortcut errors with no sensitive data.
- [ ] Verify inherited profile migration using synthetic data and preserved settings.

Automated browser tests and a process that merely opens a window do not establish
that this native smoke test has passed. Record actual results in release notes.

## Publish only after review

Use the reviewed commit/tag, attach the ZIP and SHA-256 file, include the changelog,
Windows/AVX2/WebView2 requirements, model setup instructions, known limitations,
and whether binaries are signed. Do not claim code signing or complete native
verification unless performed. Upload corresponding source/lockfiles and retain
the dependency source links and license notices.

Verify that About > Donate opens the Wispr Broke Razorpay page in the system browser.
