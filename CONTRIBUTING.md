# Contributing

Wispr Broke currently supports Windows x64 with an AVX2-capable CPU. The app code
is MIT licensed; model weights and third-party dependencies retain their own terms.

## Getting started

1. Install Git, the Rust version in `rust-toolchain.toml`, the Node version in
   `.node-version`, CMake, Visual Studio C++ Build Tools, and the WebView2 Runtime.
2. Clone this repository and run `powershell -ExecutionPolicy Bypass -File scripts/build.ps1 -Profile Debug`.
3. To use dictation, install the default model with `scripts/install-model.ps1`.
   Cleanup additionally needs a compatible GGUF and a separately installed
   `llama-server.exe`. Tests do not require downloading model weights.
4. See [architecture](docs/ARCHITECTURE.md) and [troubleshooting](docs/TROUBLESHOOTING.md).

For frontend hot reload, run `npm.cmd --prefix ui run dev`, then
`cargo run --locked --no-default-features -- --settings` in another terminal.
Normal debug and release builds use embedded assets and do not require a server.

## Changes and checks

- Open an issue before a large redesign, new platform backend, or model-engine change.
- Keep commits focused and explain the user-visible behavior in the PR.
- Preserve existing settings, recordings, upstream attribution, and model checksums.
- Keep model inference, downloads, and file operations off the Settings UI thread.
- Add a regression test for a behavioral bug. Visual-only changes should include
  screenshots of the relevant states and a description of manual checks.
- Do not submit recordings, transcripts, private model paths, credentials, or model weights.

Before submitting:

```powershell
node scripts/check-source.mjs
npm.cmd --prefix ui ci
npm.cmd --prefix ui run build
npm.cmd --prefix ui run format:check
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
node ui/node_modules/@playwright/test/cli.js install chromium
npm.cmd --prefix ui test
powershell -ExecutionPolicy Bypass -File scripts/verify-artifacts.ps1
```

`cargo test --locked local_ -- --ignored --nocapture` is optional and uses your
configured local models. It can migrate an older app profile. Run it only in a
development profile you intend to use, or isolate `LOCALAPPDATA` for the command.
Browser tests use synthetic data and a development-only mock bridge. They do not
replace a release WebView2 smoke test.

For native notch visual changes, run
`cargo test --locked notch::tests::render_design_samples -- --ignored`. It writes
synthetic BMP previews at 100%, 125%, 150%, and 200% scale into `.artifacts/notch`,
without recording audio or opening an overlay. Regular tests cover reading
position, cleanup contrast, high-DPI alpha, fractional glyph positions, layout reuse,
and frame backpressure. See [notch rendering](docs/NOTCH-RENDERING.md) for optional
render-cost and frame-delivery benchmarks.

Run `scripts/check-security.ps1` for advisory, license, npm, and secret checks.
It downloads checksum-pinned scanner binaries into `.artifacts` and reads both
Cargo lockfiles. Do not silence an advisory without a documented, reviewed reason.

To update the speech worker, close the app and run `scripts/build-worker.ps1`.
The script generates the executable and checksum manifest in `engine/bin/`.
Keep both out of Git. Commit worker source, lockfile and notice changes together.
Use `-BuildOnly` to compile without replacing your local worker.

By contributing, you agree that your original contributions are available under
the repository's MIT license. Retain notices for code you did not write.

Follow the [community standards](CODE_OF_CONDUCT.md). Report security problems
through the [security policy](SECURITY.md), rather than a public bug report.
