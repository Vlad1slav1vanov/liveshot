import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import release
from targets import TARGETS, version


class NotesTests(unittest.TestCase):
    def test_select_translation(self):
        body = release.info(version())
        self.assertIn("### English", body)
        self.assertIn("### Русский", body)
        changelog = "## 1.0.0\n" + body + "## 0.9.9\nold\n"
        self.assertEqual(release.notes(changelog, "1.0.0"), body)
        for invalid in [changelog.replace("### English", ""), "## 1.0.0\n### Русский\n",
                        changelog + changelog, "## 2.0.0\n" + body]:
            with self.assertRaises(ValueError):
                release.notes(invalid, "1.0.0")


class TagTests(unittest.TestCase):
    @patch("release.subprocess.check_output")
    def test_exact_ref(self, git):
        git.return_value = "other refs/heads/main\nsha refs/tags/v1.0.0\n"
        release.validate_tag("v1.0.0", "1.0.0", "sha")
        git.return_value = "obj refs/tags/v1.0.0\nsha refs/tags/v1.0.0^{}\n"
        release.validate_tag("v1.0.0", "1.0.0", "sha")
        for tag in ("v1.0.0-beta", "v2.0.1", "1.0.0"):
            with self.assertRaises(ValueError):
                release.validate_tag(tag, "1.0.0", "sha")
        for remote in ("", "new refs/tags/v1.0.0\n"):
            git.return_value = remote
            with self.assertRaises(ValueError):
                release.validate_tag("v1.0.0", "1.0.0", "sha")


class BundleTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.packages = self.root / "packages"
        self.bundle = self.root / "bundle"
        self.number = version()
        self.tag = "v" + self.number
        self.commit = "a" * 40
        self.files = []
        for triple, target in TARGETS.items():
            folder = self.packages / ("package-" + triple)
            folder.mkdir(parents=True)
            file = folder / target.filename(self.number)
            file.write_bytes(triple.encode())
            self.files.append(file)
            data = dict(version=self.number, commit=self.commit, filename=file.name,
                        target=triple, sha256=release.digest(file))
            (folder / "report.json").write_text(json.dumps(data))

    def assemble(self):
        with patch("builtins.print"):
            release.assemble(self.packages, self.bundle, self.number, self.commit)
        return release.verify_bundle(self.bundle, self.number, self.commit)

    def test_exact_hashes_and_damage(self):
        files = self.assemble()
        self.assertEqual(len(files), 6)
        self.assertEqual(files[-1].read_text().splitlines(),
                         [f"{release.digest(p)}  {p.name}" for p in sorted(self.files, key=lambda p: p.name)])
        files[0].write_bytes(files[0].read_bytes() + b"x")
        with self.assertRaisesRegex(ValueError, "SHA256"):
            release.verify_bundle(self.bundle, self.number, self.commit)

    def test_unexpected_content(self):
        extra = self.files[0].parent / self.files[1].name
        extra.write_bytes(self.files[1].read_bytes())
        with self.assertRaisesRegex(ValueError, "unexpected"):
            self.assemble()
        extra.unlink()
        self.files[0].write_bytes(b"corrupt")
        with self.assertRaisesRegex(ValueError, "sha256"):
            self.assemble()
        self.files[0].unlink()
        with self.assertRaisesRegex(ValueError, "missing"):
            self.assemble()
        self.assertFalse(self.bundle.exists())

    def test_wrong_report(self):
        report = self.files[0].parent / "report.json"
        original = json.loads(report.read_bytes())
        for field in ("version", "target", "commit", "filename"):
            report.write_text(json.dumps({**original, field: "other"}))
            with self.assertRaisesRegex(ValueError, field):
                self.assemble()

    @patch("release.subprocess.run")
    @patch("release.subprocess.check_output")
    def test_existing_draft_or_public_release(self, read, run):
        self.assemble()
        for draft in (True, False):
            read.return_value = json.dumps([[], [{"draft": draft, "tag_name": self.tag}]])
            with self.assertRaisesRegex(ValueError, "already exists"):
                release.draft(self.bundle, self.tag, self.number, self.commit)
            run.assert_not_called()

    @patch("release.subprocess.run")
    @patch("release.subprocess.check_output")
    def test_create_and_verify_or_report_partial_failure(self, read, run):
        files = self.assemble()
        assets = [dict(name=p.name, state="uploaded", digest="sha256:" + release.digest(p))
                  for p in files]
        ref = f"{self.commit} refs/tags/{self.tag}\n"
        draft = dict(tag_name=self.tag, draft=True, prerelease=True, assets=assets)
        read.side_effect = ["[[]]", ref, json.dumps([[draft]])]
        release.draft(self.bundle, self.tag, self.number, self.commit)
        create, upload = [call.args[0] for call in run.call_args_list]
        self.assertEqual(create[:4], ["gh", "release", "create", self.tag])
        self.assertTrue({"--verify-tag", "--draft", "--prerelease"}.issubset(create))
        self.assertEqual(upload, ["gh", "release", "upload", self.tag, *files])
        assets.pop()
        read.side_effect = ["[[]]", ref, json.dumps([[draft]])]
        run.side_effect = [None, subprocess.CalledProcessError(1, "upload")]
        with self.assertRaisesRegex(ValueError, "SHA256SUMS"):
            release.draft(self.bundle, self.tag, self.number, self.commit)
        self.assertEqual(run.call_count, 4)

    @patch("release.subprocess.run")
    @patch("release.subprocess.check_output")
    def test_concurrent_creation_cannot_upload(self, read, run):
        self.assemble()
        read.side_effect = ["[[]]", f"{self.commit} refs/tags/{self.tag}\n"]
        run.side_effect = subprocess.CalledProcessError(1, "create")
        with self.assertRaises(subprocess.CalledProcessError):
            release.draft(self.bundle, self.tag, self.number, self.commit)
        self.assertEqual(run.call_count, 1)
