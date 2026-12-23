"""Local tests for the maintainer's catalog editor. No credentials or network needed."""
import argparse
import importlib.util
import json
import tempfile
import unittest
from pathlib import Path

spec = importlib.util.spec_from_file_location("editor", Path(__file__).with_name("model-catalog.py"))
editor = importlib.util.module_from_spec(spec)
spec.loader.exec_module(editor)


class CatalogTest(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.args = argparse.Namespace(link="https://huggingface.co/example/model/blob/main/sub/model_Q8_0.gguf?download=true",
                                       name="Example", kind="cleanup", quant="", languages="", description="",
                                       license="", prompt_format="chatml", remove="", dry_run=False)
        self.info = dict(sha="b"*40, siblings=[dict(rfilename="sub/model_Q8_0.gguf", size=100,
                                                     lfs=dict(size=100, sha256="a"*64))])

    def edit(self):
        return editor.edit(self.args, self.root, lambda *_: self.info)

    def test_add_duplicate_and_remove(self):
        path = self.root / editor.FILES["cleanup"]
        path.write_bytes((editor.ROOT / path.name).read_bytes())
        initial = json.loads(path.read_bytes())
        self.edit()
        new = json.loads(path.read_bytes())["models"][-1]
        self.assertEqual(new["promptFormat"], "chatml")
        self.assertEqual(new["files"][0]["url"], "https://huggingface.co/example/model/resolve/"+"b"*40+"/sub/model_Q8_0.gguf")
        self.assertEqual(new["defaultQuant"], "Q8_0")
        with self.assertRaises(ValueError):
            self.edit()
        self.args.remove = new["id"]
        self.edit()
        self.assertEqual(json.loads(path.read_bytes()), initial)

    def test_speech_requires_languages_and_public_metadata(self):
        self.args.kind = "speech"
        self.args.link = "https://huggingface.co/example/model"
        def build():
            return editor.build(self.args, lambda *_: self.info)
        with self.assertRaises(ValueError):
            build()
        self.args.languages = "en, hi"
        self.assertEqual(build()["languages"], ["en", "hi"])
        self.info["gated"] = True
        with self.assertRaises(ValueError):
            build()
        self.info["gated"] = False
        del self.info["siblings"][0]["lfs"]
        with self.assertRaises(ValueError):
            build()

    def test_short_repository_uses_public_hugging_face_only(self):
        self.args.link = " anmxlr/wisprbroke-qwen3-0.6B "
        model = editor.build(self.args, lambda *_: self.info)
        self.assertEqual(model["repository"], "anmxlr/wisprbroke-qwen3-0.6B")
        self.assertTrue(model["files"][0]["url"].startswith(
            "https://huggingface.co/anmxlr/wisprbroke-qwen3-0.6B/resolve/"))
        for invalid in ["../model", "example.org/model", "a/b/c", "a/..", "//a/b"]:
            with self.assertRaises(ValueError):
                editor.parse_link(invalid)

    def test_reject_external_or_ambiguous_links(self):
        for link in ["http://huggingface.co/a/b", "https://other.example/a/b",
                     "https://huggingface.co/a/b/resolve/main/../bad.gguf",
                     "https://huggingface.co/a/b/blob/main/bad.exe"]:
            with self.assertRaises(ValueError):
                editor.parse_link(link)
        self.info["siblings"] *= 2
        with self.assertRaises(ValueError):
            editor.build(self.args, lambda *_: self.info)


if __name__ == "__main__":
    unittest.main()
