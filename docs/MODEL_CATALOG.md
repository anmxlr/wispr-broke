# Publishing model lists

## Add a model on GitHub

1. Open **Actions > Manage model catalog > Run workflow** on the main branch of anmxlr/wispr-broke.
2. Choose **cleanup** or **speech**. Paste the public Hugging Face link to a single GGUF file. Both blob and resolve links work. A repository link or short `owner/repo` ID works when there is exactly one GGUF.
3. Set a display name and short description. For speech, enter the supported language codes, such as `en,hi`. For cleanup, choose the trained prompt format, usually `chatml` for Wispr Broke weights.
4. Run the workflow. It updates the corresponding JSON file on main. GitHub may cache the previous file for a few minutes.
5. In a desktop build with catalog refresh support, open **Settings > Models > Transcriber** or **Cleanup** and choose **Refresh list**. Search for the model, choose **Download**, then **Select**. Check your language filter if the new entry is hidden.

Only publish files you have tested with the existing transcription or cleanup engine. Adding weights cannot add a new inference backend. Specialized Hindi runtimes and the fixed models in the compact Mac and Linux app use separate packaging.

## Remove or change an entry

Find the model ID in [cleanup](../models/cleanup-catalog.json) or [speech](../models/dictation-catalog.json). Run the workflow with the ID in **remove** and the link empty. This removes the download option without deleting installed files. Keep the two bundled defaults. For updated weights, add the new file first and remove the previous ID after confirming the replacement. Each link pins an immutable revision, so changing a file on Hugging Face alone does not replace a published model.

Name, description, license and recommendation changes can also be committed directly to the JSON files. Keep stable IDs and filenames for unchanged weights. Do not reuse a filename for different weights.

## Local alternative

Use Python 3.10 or later from the repository root. These sample commands illustrate the expected link format. Replace the example URLs with your own.

```sh
python scripts/model-catalog.py cleanup https://huggingface.co/owner/repo/blob/main/model_Q8_0.gguf --name "My cleanup model" --dry-run
python scripts/model-catalog.py speech https://huggingface.co/owner/repo/blob/main/speech.gguf --name "My transcriber" --languages en,hi
python scripts/model-catalog.py cleanup --remove model-id
```

Omit `--dry-run` to write the file. Use `--quant` or `--license` to override the inferred labels. Review the diff, commit the changed catalog and push it to main. This also works via a pull request if branch protection prevents the workflow from writing directly.

## Verification and offline use

The publisher reads public file metadata from Hugging Face and records the repository revision, exact file size and SHA-256. It rejects gated files and duplicate weights. Refresh contacts GitHub only when requested and sends no audio or transcripts. Each list is validated separately and stored in the `catalogs` folder inside the app data directory shown in Settings > About. A failed refresh keeps the previous list. Without a usable cache, the app uses its embedded catalog. Weights are fetched from Hugging Face only on download and must match the expected size and checksum.
