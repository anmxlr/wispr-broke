# Publishing models separately

Model weights live in Hugging Face model repositories. The app repository contains
only catalog metadata, source links, and verified download information. No GGUFs
are bundled with the app.

## When the weights are ready

1. Create a Hugging Face model repository and upload the GGUF quantizations.
   See [Hugging Face's upload guide](https://huggingface.co/docs/hub/models-uploading).
2. Include a README model card with the starting checkpoint (or training from
   random initialization), training approach, expected input/output, supported
   languages, limitations, evaluation, and actual licensing terms. Document that
   cleanup expects raw transcript input without a system prompt, if applicable.
   See [model cards](https://huggingface.co/docs/hub/model-cards).
3. For the app's built-in downloads, make the files publicly downloadable without
   a login or gating. The app does not store Hugging Face tokens. A private or
   gated model can still be downloaded separately and selected with Add local model.
4. Send the repository URL and the GGUF filenames to connect them to the app.
   Keep access tokens out of issues, catalogs, and download URLs.

## Connect an upload to the selector

Add or update entries in `models/cleanup-catalog.json`. Each model records:

- A stable ID, display name, description, license label with its verification status,
  and default quantization.
- `repository`: the Hugging Face `owner/model-name`.
- `revision`: the exact 40-character commit containing the published files.
- `promptFormat`: `chatml` for a verified model trained with ChatML user and
  assistant role delimiters. Omitting this field preserves the older enhancer's
  `<|user|>` / `<|assistant|>` format. Neither format adds a system prompt.
  On engine startup the app matches the selected file's size and SHA-256 to
  catalog entries with an explicit format, so renamed local files work too.
  Unknown weights retain the legacy format.
- One entry per GGUF under `files`, with quantization, filename, exact byte size,
  and SHA-256. An explicit URL, if present, must match the intended pinned artifact.

Without an explicit file URL, downloads use
`https://huggingface.co/{repository}/resolve/{revision}/{filename}`.
The selector's **View on Hugging Face** button opens the same pinned repository
revision so users can read its model card and terms. Downloads verify size and
SHA-256 before installation. Downloading and selecting models are separate actions.

Get local file metadata in PowerShell:

```powershell
Get-Item .\cleanup-Q4_K_M.gguf | Select-Object Name, Length
Get-FileHash .\cleanup-Q4_K_M.gguf -Algorithm SHA256
```

Catalogs are embedded in the executable. After updating one, run the Rust tests,
rebuild the app, and ship an app update; the app does not silently load a mutable
remote catalog. Keep earlier artifacts available for older app versions.

The first published model, **Wispr Broke Cleanup (LFM 2.5 230M)**, is recommended
in Q8_0. Its download pins revision `04237afb60eb935410dc9c1ab20f60e90fc5c155`
and verifies the 246,598,048-byte artifact. The original Hugging Face filename is
`model_Q8_0.gguf`; the app installs it as `wispr-broke-lfm2.5-230m-q8_0.gguf`
to avoid collisions with other models.

The optional **Wispr Broke Cleanup (LFM 2.5 350M)** Q8_0 download pins revision
`f2d591013d7014cdad1652366c0d163a583b2211` and verifies the 379,220,256-byte
`model_Q8_0.gguf` artifact. It installs as `wispr-broke-lfm2.5-350m-q8_0.gguf`
to avoid filename collisions. Hugging Face's GGUF metadata reports a ChatML template;
cleanup uses transcript input with no system prompt. The catalog records the
publisher's Apache-2.0 declaration.

The optional **Wispr Broke Cleanup (LFM 2.5 1.2B)** Q8_0 download pins revision
`62d7c90f1d6e5387f2013e8fd19472488efbdecb` and verifies the 1,246,252,256-byte
`lfm2.5-1.2b.gguf` artifact. It installs as `wispr-broke-lfm2.5-1.2b-q8_0.gguf`.
Its embedded template uses ChatML; local inference was checked with transcript
input and no system prompt. Its publisher and declared base have differing license
labels, so the catalog marks its terms unverified.

The optional **Wispr Broke Cleanup (LFM 2.5 2.6B)** Q8_0 download pins revision
`62cbf2fd943dcabf6fdc9e31f5b059cf64a1b7b1` and verifies the 2,874,774,112-byte
`model_Q8_0.gguf` artifact. It installs as `wispr-broke-lfm2.5-2.6b-q8_0.gguf`
to distinguish it from the 230M upload with the same upstream filename. Its embedded
template uses ChatML with no system prompt. The catalog marks its terms unverified
because its publisher and declared base have differing license labels.

Additional cleanup models are added individually. Existing local files, model
selections, and transcription options are preserved. Licensing status is documented in
[LICENSING.md](LICENSING.md). Hosting weights separately does not change their terms.

Cleanup discovery lists catalog artifacts and an explicitly selected local GGUF.
Other GGUF files found in legacy or shared folders are not advertised as cleanup
options. Their files remain on disk. Transcription discovery is unchanged.
