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

The Windows installer can bundle the unmodified Whisper Tiny Q5_K_M GGUF
from handy-computer. Other packages download weights separately.
[OpenAI's MIT notice](third-party/Whisper-MIT.txt) and the
[GGUF publisher's Apache 2.0 terms](third-party/Whisper-Apache-2.0.txt) accompany the installer. See the [GGUF model
card](https://huggingface.co/handy-computer/whisper-tiny-gguf) and
[OpenAI model card](https://huggingface.co/openai/whisper-tiny) for attribution
and model terms. Enhancement uses a separately installed
[llama.cpp server](https://github.com/ggml-org/llama.cpp) and a user-selected
model.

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
