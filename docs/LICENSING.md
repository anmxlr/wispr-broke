# Licensing and provenance

## App source

Original Wispr Broke code is available under [MIT](../LICENSE). Copyright and license
notices for inherited code remain in place. That license does not relicense model
weights, third-party dependencies, Microsoft runtimes, or a separately installed
llama.cpp engine.

The speech worker derives from Handy and Bean Desktop. Its upstream notice and
the transcribe.cpp/ggml dependency notices are retained in `engine/`. See
[THIRD_PARTY_NOTICES.md](../THIRD_PARTY_NOTICES.md).

## Dependency notices in binary releases

Run `scripts/export-licenses.ps1` before packaging. It exports actual license texts,
package versions, repositories, and exact source-archive links into
`.artifacts/dependency-licenses`. Rust dependencies are selected from the Windows
graphs for both lockfiles. Frontend production packages come from `ui/package-lock.json`.
Build dependencies may appear in the inventory even when they are not linked into
the executable.

Some packages omit license files from their published archives. Reviewed upstream
copies and provenance hashes are stored under `third-party/licenses`. The exporter
fails if a dependency has neither its own license text nor a reviewed fallback.
Review these copies when upgrading their packages.

Tauri's dependency graph includes unmodified MPL-2.0 crates such as `cssparser`,
`selectors`, and `option-ext`. Their license texts and exact crates.io source links
are included in the release inventory. Preserve those notices and source access.
If covered source files are modified or vendored later, include their corresponding
modified source as required by their license. See the
[Mozilla distribution guidance](https://www.mozilla.org/en-US/MPL/2.0/FAQ/#q8-i-want-to-distribute-outside-my-organization-executable-programs-or-libraries-that-i-have-compiled-from-someone-elses-unchanged-mpl-licensed-source-code-either-standalone-or-part-of-a-larger-work-what-do-i-have-to-do).

## Model weights

Source control excludes the weights. Windows releases bundle Canary 180M Flash
and Wispr Broke Cleanup 230M. Dictation-only previews include Canary.
See [model credits and terms](../THIRD_PARTY_NOTICES.md#bundled-models).
Other models are separate downloads. Verify redistribution terms independently
of the file checksums.

The recommended 230M Q8_0 cleanup artifact is hosted at
[its pinned external repository](https://huggingface.co/anmxlr/wisprbroke_lfm2.5-230m/tree/04237afb60eb935410dc9c1ab20f60e90fc5c155).
The publisher's model card declares Apache-2.0. The pinned card does not identify
the starting checkpoint or training provenance, or include a license text; the
catalog records the declaration without independently certifying those terms.
The artifact is 246,598,048 bytes with SHA-256
`b0ebc68d0d103bea3b50e8cad0326349e0fa8de66e022dbc9d56e0fa8d5b252d`.

The optional 350M Q8_0 cleanup artifact is hosted at
[its pinned external repository](https://huggingface.co/anmxlr/wisprbroke-lfm2.5-350m/tree/f2d591013d7014cdad1652366c0d163a583b2211).
It is 379,220,256 bytes with SHA-256
`66c78e291620bad878c5f6a3ab609eeb5af18775dd4b9c9e6362202145e67ce3`.
The publisher's card declares Apache-2.0 and identifies `LiquidAI/LFM2.5-350M`
as its base. The catalog records the publisher's declaration without independently
certifying the applicable terms. Weights remain an external download.

The optional 1.2B Q8_0 cleanup artifact is hosted at
[its pinned external repository](https://huggingface.co/anmxlr/wisprbroke_lfm2.5-1.2b/tree/62d7c90f1d6e5387f2013e8fd19472488efbdecb).
It is 1,246,252,256 bytes with SHA-256
`0e121fc886fec21ab35aa5a1cdd40872e9278c41435f1cf9d94eba193d93f186`.
The publisher's card declares Apache-2.0 and identifies
`LiquidAI/LFM2.5-1.2B-Base-GGUF` as its base. That base publishes the
[LFM Open License v1.0](https://huggingface.co/LiquidAI/LFM2.5-1.2B-Base-GGUF/blob/ff14effbc3d8eb8823f53a5c9b0ebf7419b57c68/LICENSE).
These declarations differ. The catalog marks the cleanup model's terms unverified;
the publisher needs to clarify the applicable derivative terms and training
provenance. The app's MIT license does not apply to these weights.

This artifact has the same size and SHA-256 as the earlier
[Bean Dictation 1.2B upload](https://huggingface.co/anmxlr/bean-dictation-LFM-2.5-1.2B/tree/3834914c7d0b62f1e5438bd89295a37f98e99ac5).
Its GGUF metadata identifies Q8_0 quantization; the older catalog's Q4_K_M label
was incorrect. Existing matching local filenames are recognized by the new entry.

The optional 2.6B Q8_0 cleanup artifact is hosted at
[its pinned external repository](https://huggingface.co/anmxlr/wisprbroke-lfm2.5-2.6b/tree/62cbf2fd943dcabf6fdc9e31f5b059cf64a1b7b1).
It is 2,874,774,112 bytes with SHA-256
`1a3eab30c9e3cd9c8e5f3c678bdb78661306dc04803d3075c9a4ca536ff7d217`.
The publisher's card declares Apache-2.0 and identifies `LiquidAI/LFM2.5-2.6B`
as its base. That checkpoint publishes the
[LFM Open License v1.0](https://huggingface.co/LiquidAI/LFM2.5-2.6B/blob/7141b56cd4650af95c7c7b86983443aed050c96a/LICENSE).
The card otherwise retains template placeholders, leaving training provenance and
applicable derivative terms unverified. The catalog records that status rather
than certifying the publisher's license label.

The default Canary artifact's pinned source is recorded in `models/default.json`.
Refer to that publisher and the original model's terms before redistributing weights.
The speech catalog contains models under several different licenses.
