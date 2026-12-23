# Troubleshooting

## Settings shows a localhost connection error

Normal builds embed the UI. Run `npm.cmd --prefix ui run build`, then
`cargo build --release --locked`. Do not pass `--no-default-features` for a normal
build. That option is exclusively for the Vite development server on port 1420.
Never package a dev-server build as a release.

## Windows cannot replace the executable or worker

Close Settings and quit Wispr Broke from the tray. Close any development instances
and test workers from this checkout before building or refreshing `engine/bin`.
Check Task Manager for this project's processes. Avoid killing unrelated apps.

## No tray icon or Settings window

The icon may be under the Windows notification-area overflow menu. Use
`wispr-broke.exe --settings` to open Settings. The app can be configured to start
hidden or hide its tray icon. Verify that WebView2 is installed.

## Shortcut does not start dictation

Finish or cancel shortcut capture in Shortcuts. Otherwise shortcuts remain active
while Settings is open. If another app owns the combination, choose a different
one. A bare modifier is invalid.

## Nothing is inserted

Focus an editable field before recording. Try the clipboard paste method in
Advanced. The final result remains on the clipboard if insertion fails. Windows
may block input across privilege levels; avoid using elevated target applications
for a normal smoke test.

## Model or engine is missing

For the default speech model, run `scripts/install-model.ps1`. Check a download
without network access with `-VerifyOnly`. Choose installed models in Models;
selections save automatically. Cleanup requires both a compatible GGUF and `llama-server.exe`.

The portable ZIP does not contain weights or llama-server. A partial download or
hash mismatch should be retried from the catalog, rather than bypassing validation.
AVX2 is required by the bundled CPU worker.

## Rebuilt worker is not being used

`scripts/build-worker.ps1` now refreshes `engine/bin` and its checksum manifest by
default. `-BuildOnly` leaves that copy unchanged. A portable build uses the worker
beside the app executable; a repository run falls back to `engine/bin`.

## WAV import errors

Both the source WAV and its decoded audio are limited to 512 MB. Split larger
recordings into shorter files. Truncated chunks and non-finite float samples are
rejected before transcription; finite float samples outside full scale are clipped
before resampling. PCM and float32 WAV remain supported.

## Sharing diagnostics

Include the app version/commit, Windows version, CPU, model name/quantization, and
engine version, plus steps using an invented sentence. Review logs under
`%LOCALAPPDATA%\WisprBroke\logs` before sharing. Remove usernames, local paths,
transcripts, clipboard content, and credentials. Never attach the app data folder.

Browser tests cover mocked commands; a native-only problem may need a manual
WebView2 reproduction. See [the security policy](../SECURITY.md) for private reports.
