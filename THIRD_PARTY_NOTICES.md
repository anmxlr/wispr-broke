# Third-party notices

Wispr Broke (formerly Bean Dictation) reuses these files from Bean Desktop at commit
`7668b36db6d5e69ca0746a1e836b6cfe5d5d733c`:

- `native/bean-stt-worker/` is copied to `engine/`. The worker loop and
  framing protocol are adapted from Handy, Copyright (c) 2025 CJ Pais.
  See [the Handy license](engine/LICENSE-HANDY).
- The Windows CPU worker builds from the source and lockfile in `engine/`.
  Portable packages include the worker and its generated SHA-256 and size
  manifest, `wispr-broke-build.json`. The worker uses transcribe.cpp and ggml.
  [Engine dependency licenses](engine/licenses) accompany the binary.
- [The default-model manifest](models/default.json) selects one artifact from
  Bean's `local-stt/catalog.json`, which was derived from Handy's model list.
  The full [dictation catalog](models/dictation-catalog.json) comes from the same
  source. The [cleanup catalog](models/cleanup-catalog.json) pins external 230M, 350M,
  1.2B, and 2.6B cleanup artifacts. The recommended 230M model's publisher declares Apache-2.0;
  its base checkpoint and training provenance are not specified in the pinned card.
  The 1.2B and 2.6B publishers declare Apache-2.0, while their declared bases use
  the LFM Open License; their applicable terms remain unverified. These weights are
  separate from the app's MIT license; see [model licensing](docs/LICENSING.md).
- The local enhancer uses the GGUF prompt format and localhost engine
  approach from Bean's `dictation-enhancer/engine.cjs`.

The default recording start/stop cues are ported from Bean Desktop's
`dictation-notch-ui.js` (`playCue`, Soft theme) at commit
`f4823f8c506bc5854edf7bb57743df2adadf0062`. They are synthesized locally; no
external sound recordings are bundled.

## Optional meeting models and runtime

The [meeting catalog](models/meetings.json) points to external downloads.
Speaker processing uses [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx),
[pyannote segmentation](https://github.com/k2-fsa/sherpa-onnx/releases/tag/speaker-segmentation-models),
and a choice of [WeSpeaker or 3D-Speaker embedding models](https://github.com/k2-fsa/sherpa-onnx/releases/tag/speaker-recongition-models).
The worker uses [Python](https://www.python.org/), [NumPy](https://numpy.org/)
and [uv](https://github.com/astral-sh/uv) for setup. Meeting notes use the
[LiquidAI LFM2 2.6B Transcript GGUF](https://huggingface.co/LiquidAI/LFM2-2.6B-Transcript-GGUF).
Review each upstream project's terms before redistributing any weights or runtime.

## Optional TinyASR models

The speech worker links [TinyASR](https://github.com/dkaraush/tinyasr)
(Apache License 2.0), pinned by commit in `engine/Cargo.toml`. The optional
TinyASR Hindi and English entries in [the Hindi catalog](models/hindi.json)
download Telegram's quantized packs from
[TelegramMessenger/TinyASR](https://huggingface.co/TelegramMessenger/TinyASR)
(Apache License 2.0, trained primarily on YODAS v3, CC BY 3.0) plus
[Silero VAD](https://github.com/snakers4/silero-vad) (MIT). No TinyASR weights
are bundled; they download only when a user installs one of those entries.

## Bundled models

- [NVIDIA Canary 180M Flash](https://huggingface.co/nvidia/canary-180m-flash)
  is distributed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).
  The [Q8_0 GGUF conversion by handy-computer](https://huggingface.co/handy-computer/canary-180m-flash-gguf)
  is packaged without further changes.
- Desktop packages also include [Wispr Broke Cleanup 230M](https://huggingface.co/anmxlr/wisprbroke_lfm2.5-230m),
  fine-tuned for cleanup by anmxlr and quantized to Q8_0. The publisher declares
  [Apache 2.0](third-party/Whisper-Apache-2.0.txt). The listed
  [Liquid AI base model](https://huggingface.co/LiquidAI/LFM2.5-230M)
  has its own [LFM Open License](third-party/LFM-Open-License.txt).
  The app packages the published GGUF under a descriptive filename.
  On macOS and Linux the bundled cleanup worker links llama.cpp (MIT, see llama.cpp-LICENSE.txt in the package). Windows cleanup uses a separately installed [llama.cpp server](https://github.com/ggml-org/llama.cpp).

Settings uses Tauri, React, Radix UI, and Lucide icons, along with their
dependencies. Binary packages include `dependency-licenses/`, containing actual
license texts, copyright notices, package versions, and exact source-archive
links for the Windows Rust graphs and production frontend packages. Unmodified
MPL-covered dependencies are listed in `dependency-licenses/MPL-SOURCES.txt`.
Generate these notices with `scripts/export-licenses.ps1`; reviewed fallback
notices and their provenance live in [third-party/](third-party/README.md).

See [licensing and provenance](docs/LICENSING.md) for the distinction between app
source, dependencies, model weights, and the separately installed cleanup engine.
Microsoft WebView2 and Visual C++ runtimes are separate prerequisites and retain
their own terms.

The Settings interface bundles the unmodified Gabarito variable font, copyright
2023 The Gabarito Project Authors. Its SIL Open Font License 1.1 is included in
[third-party/Gabarito-OFL.txt](third-party/Gabarito-OFL.txt) and portable packages.
