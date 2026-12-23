"""Edit the public GGUF catalog using Hugging Face metadata, without fetching weights."""
import argparse
import json
import re
import sys
from pathlib import Path
from urllib.parse import unquote, urlsplit
from urllib.request import Request, urlopen

ROOT = Path(__file__).resolve().parents[1] / "models"
FILES = {"cleanup": "cleanup-catalog.json", "speech": "dictation-catalog.json"}
PROTECTED = {"canary-180m-flash", "lfm2.5-230m-cleanup"}


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def parse_link(link):
    link = link.strip()
    if re.fullmatch(r"[A-Za-z0-9_-]+/[A-Za-z0-9_.-]+/?", link):
        link = "https://huggingface.co/" + link
    url = urlsplit(link)
    require(url.scheme == "https" and url.netloc == "huggingface.co",
            "Use a public Hugging Face URL or owner/repository.")
    parts = unquote(url.path).strip("/").split("/")
    require(len(parts) >= 2 and all(re.fullmatch(r"[A-Za-z0-9_-][A-Za-z0-9._-]{0,179}", s)
                                    and not s.endswith(".") for s in parts), "Invalid repository or file path.")
    repo = "/".join(parts[:2])
    if len(parts) == 2:
        return repo, "main", None
    require(len(parts) >= 5 and parts[2] in ("blob", "resolve") and parts[-1].endswith(".gguf"),
            "Use the repository URL or a direct GGUF file link.")
    return repo, parts[3], "/".join(parts[4:])


def metadata(repo, ref):
    url = f"https://huggingface.co/api/models/{repo}/revision/{ref}?blobs=true"
    with urlopen(Request(url, headers={"User-Agent": "Wispr-Broke-Catalog"}), timeout=30) as response:
        return json.loads(response.read(8 * 1024 * 1024))


def build(args, fetch=metadata):
    repo, ref, requested = parse_link(args.link)
    info = fetch(repo, ref)
    require(not info.get("private") and not info.get("gated"), "Only public, ungated models are supported.")
    sha = info["sha"]
    require(re.fullmatch("[0-9a-f]{40}", sha), "Missing immutable repository revision.")
    choices = [f for f in info["siblings"] if f["rfilename"].endswith(".gguf")
               and (requested is None or f["rfilename"] == requested)]
    require(len(choices) == 1, "Choose one specific GGUF file from the repository.")
    item = choices[0]
    remote = item["rfilename"]
    url = f"https://huggingface.co/{repo}/resolve/{sha}/{remote}"
    require(parse_link(url)[2] == remote, "Unsupported filename.")
    lfs = item.get("lfs", {})
    digest = lfs.get("sha256", "")
    size = item["size"]
    require(re.fullmatch("[0-9a-f]{64}", digest) and 0 < size <= 128 * 1024**3
            and size == lfs.get("size"), "Missing SHA-256 or invalid file size.")
    match = re.search(r"(?:^|[-_.])((?:IQ|Q)\d[A-Za-z0-9_]*|BF16|F16|F32)\.gguf$", remote.split("/")[-1], re.I)
    quant = args.quant or (match[1].upper() if match else "GGUF")
    languages = [s.strip() for s in args.languages.split(",") if s.strip()]
    require(args.kind != "speech" or languages, "Provide --languages en,hi for speech models.")
    require(all(re.fullmatch("[a-zA-Z-]{1,24}", s) for s in languages), "Use comma-separated language codes.")
    slug = re.sub(r"[^a-z0-9-]", "-", repo.split("/")[1].lower())[:64]
    identity = f"{slug}-{digest[:16]}"
    license_name = args.license or (info.get("cardData") or {}).get("license")
    name = args.name or repo.split("/")[1].replace("_", " ")
    require(name.strip() and len(name) <= 200 and len(args.description) <= 2048, "Invalid name or description.")
    model = dict(id=identity, repository=repo, revision=sha, name=name,
                 description=args.description, defaultQuant=quant,
                 license=license_name if isinstance(license_name, str) else "See model card",
                 files=[dict(quant=quant, filename=f"wb-{identity}.gguf",
                             size=size, sha256=digest, url=url)])
    if args.kind == "speech":
        model["languages"] = languages
    else:
        model["promptFormat"] = args.prompt_format
    return model


def edit(args, root=ROOT, fetch=metadata):
    path = root / FILES[args.kind]
    catalog = json.loads(path.read_bytes())
    models = catalog["models"]
    if args.remove:
        require(args.remove not in PROTECTED, "The bundled models must stay in the catalogs.")
        remaining = [m for m in models if m["id"] != args.remove]
        require(len(remaining) < len(models) and remaining, "Unknown ID or last model.")
        catalog["models"] = remaining
        change = "Remove " + args.remove
    else:
        model = build(args, fetch)
        digest = model["files"][0]["sha256"]
        require(not any(f["sha256"] == digest for m in models for f in m["files"]),
                "These weights are already listed.")
        models.append(model)
        change = f"Add {model['name']} ({model['id']})"
    require(len(catalog["models"]) <= 1024, "Catalog is full.")
    style = {"indent": 2} if args.kind == "cleanup" else {"separators": (",", ":")}
    content = (json.dumps(catalog, ensure_ascii=False, **style) + "\n").encode()
    require(len(content) <= 2 * 1024 * 1024, "Catalog is too large.")
    if not args.dry_run:
        temp = path.with_suffix(".json.tmp")
        temp.write_bytes(content)
        temp.replace(path)
    return change


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("kind", choices=FILES)
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument("link", nargs="?")
    group.add_argument("--remove", metavar="ID")
    parser.add_argument("--name", default="")
    parser.add_argument("--description", default="")
    parser.add_argument("--languages", default="")
    parser.add_argument("--license")
    parser.add_argument("--quant")
    parser.add_argument("--prompt-format", choices=["chatml", "legacy"], default="chatml")
    parser.add_argument("--dry-run", action="store_true")
    args = parser.parse_args()
    try:
        print(edit(args))
    except (KeyError, ValueError, OSError, TypeError) as error:
        sys.exit(f"Catalog unchanged. {error}")


if __name__ == "__main__":
    main()
