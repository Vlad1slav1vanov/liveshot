from contextlib import redirect_stderr
from io import StringIO
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import release
import sign_macos
from targets import INSTALLER, PORTABLE, TARGETS, report_name, version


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
    def test_release_commands_require_an_explicit_mode(self):
        for action in (["check-tag"], ["draft", "bundle"]):
            for mode in ([], ["--macos-distribution", "automatic"]):
                with self.subTest(action=action, mode=mode), patch.object(sys, "argv", ["release", *action, *mode]):
                    with redirect_stderr(StringIO()) as errors, self.assertRaises(SystemExit) as failure:
                        release.main()
                    self.assertEqual(failure.exception.code, 2)
                    self.assertIn("--macos-distribution", errors.getvalue())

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
        self.signed = self.root / "signed"
        self.bundle = self.root / "bundle"
        self.number = version()
        self.tag = "v" + self.number
        self.commit = "a" * 40
        self.files = []
        for triple, target in TARGETS.items():
            folder = self.packages / ("package-" + triple)
            folder.mkdir(parents=True)
            for kind in target.kinds:
                file = folder / target.filename(self.number, kind)
                file.write_bytes(f"{triple}-{kind}".encode())
                self.files.append(file)
                data = dict(version=self.number, commit=self.commit, filename=file.name, kind=kind,
                            signing="unsigned", target=triple, sha256=release.digest(file), payload_sha256="1" * 64)
                if target.system == "macos":
                    data.update(signing="ad-hoc", app_signing="ad-hoc", notarized=False,
                                container_signing="unsigned" if kind == INSTALLER else "not-applicable")
                elif target.system == "windows":
                    data.update(archive_bytes=file.stat().st_size, executable_bytes=4000,
                                unpacked_bytes=4200, saved_bytes=1500)
                (folder / report_name(kind)).write_text(json.dumps(data))
        self.arm_archive = (self.packages / "package-aarch64-pc-windows-msvc"
                            / f"liveshot-{self.number}-windows-arm64.zip")
        self.x64_archive = (self.packages / "package-x86_64-pc-windows-msvc"
                            / f"liveshot-{self.number}-windows-x64-portable.zip")

    def prepare_signed(self):
        for triple, target in TARGETS.items():
            if target.system != "macos":
                continue
            folder = self.signed / ("signed-" + triple)
            shutil.copytree(self.packages / ("package-" + triple), folder)
            for kind in target.kinds:
                archive = folder / target.filename(self.number, kind)
                archive.write_bytes(archive.read_bytes() + b" signed")
                report = folder / report_name(kind)
                data = json.loads(report.read_bytes())
                data.update(signing="developer-id-notarized", app_signing="developer-id-application",
                            container_signing="developer-id-application" if kind == INSTALLER else "not-applicable",
                            notarized=True, sha256=release.digest(archive), payload_sha256="2" * 64)
                report.write_text(json.dumps(data))

    def assemble(self, *, signed=None):
        mode = release.NOTARIZED if signed is not None else release.AD_HOC
        with patch("builtins.print"):
            release.assemble(self.packages, self.bundle, self.number, self.commit,
                             macos_distribution=mode, signed=signed)
        return release.verify_bundle(self.bundle, self.number, self.commit, macos_distribution=mode)

    def test_exact_hashes_and_damage(self):
        files = self.assemble()
        self.assertEqual(len(files), 9)
        sums = files[-1].read_text().splitlines()
        self.assertEqual(len(sums), 8)
        self.assertEqual(sums, [f"{release.digest(p)}  {p.name}" for p in sorted(self.files, key=lambda p: p.name)])
        records = json.loads((self.bundle / "manifest.json").read_bytes())
        self.assertEqual(len(records), 8)
        for archive in (self.x64_archive, self.arm_archive):
            report = json.loads((archive.parent / report_name(PORTABLE)).read_bytes())
            self.assertIn(report, records)
        arm_asset = self.bundle / "assets" / self.arm_archive.name
        self.assertIn(f"{release.digest(self.arm_archive)}  {arm_asset.name}", sums)
        arm_asset.write_bytes(arm_asset.read_bytes() + b"x")
        with self.assertRaisesRegex(ValueError, "SHA256"):
            release.verify_bundle(self.bundle, self.number, self.commit)

    def test_verify_preview_checks_windows_format_checksums_and_revision(self):
        self.assemble()
        staged = self.root / "download"
        shutil.copytree(self.bundle, staged)
        command = ["release", "verify-preview", str(staged), str(release.ROOT), release.REPOSITORY, self.commit]
        with patch.object(sys, "argv", command):
            release.main()
            for path, content, message in (
                (staged / "assets" / f"liveshot-{self.number}-windows-x64-installer.exe", b"setup", "installer.exe"),
                (staged / "assets" / release.SUMS, b"wrong", release.SUMS),
                (staged / "commit.txt", b"b" * 40, "Wrong revision"),
            ):
                with self.subTest(path=path):
                    path.write_bytes(content)
                    with redirect_stderr(StringIO()) as errors, self.assertRaises(SystemExit) as failure:
                        release.main()
                    self.assertEqual(failure.exception.code, 1)
                    self.assertIn(message, errors.getvalue())
                    if (original := self.bundle / path.relative_to(staged)).exists():
                        shutil.copyfile(original, path)
                    else:
                        path.unlink()
        release.verify_bundle(self.bundle, self.number, self.commit)

    @unittest.skipUnless(sys.platform == "linux", "The full-build launcher runs in WSL")
    def test_preview_launcher_verifies_its_own_workflow_before_saving(self):
        self.assemble()
        checkout = self.root / "checkout"
        scripts = checkout / "scripts"
        scripts.mkdir(parents=True)
        for name in ("build-all.sh", "release.py", "targets.py"):
            shutil.copyfile(release.ROOT / "scripts" / name, scripts / name)
        gh = self.root / "gh"
        gh.write_text("""#!/usr/bin/env python3
import os
from pathlib import Path
import shutil
import sys

args = sys.argv[1:]
mode = os.environ["LIVESHOT_TEST_MODE"]
bundle = Path(os.environ["LIVESHOT_TEST_BUNDLE"])
metadata = Path(os.environ["LIVESHOT_TEST_METADATA"])
revision = "a" * 40
if args[:3] == ["api", "--method", "POST"]:
    if "ref=main" not in args or mode == "forbidden":
        sys.exit(1)
    print(42)
elif args[:3] == ["api", "--method", "GET"]:
    resource = args[3].split("/")[-1]
    if resource == "liveshot":
        print("Vlad1slav1vanov/liveshot")
    elif resource == "commits":
        print(revision)
    else:
        assert f"ref={revision}" in args
        print((metadata / resource).read_text(encoding="utf-8"), end="")
elif args[:3] == ["run", "view", "42"]:
    print("b" * 40 if mode == "moved" else revision)
elif args[:3] == ["run", "watch", "42"]:
    assert "--exit-status" in args
    sys.exit(1 if mode == "failed" else 0)
elif args[:3] == ["run", "download", "42"]:
    assert "release-preview" in args
    destination = Path(args[args.index("--dir") + 1])
    shutil.copytree(bundle, destination)
    if mode == "corrupt":
        (destination / "assets" / "SHA256SUMS.txt").write_text("wrong")
    elif mode == "old-windows":
        archive = next((destination / "assets").glob("*-windows-x64-portable.zip"))
        archive.with_name(archive.name.replace("portable.zip", "installer.exe")).write_bytes(b"setup")
    elif mode in ("missing-image", "old-pkg"):
        image = next((destination / "assets").glob("*-macos-x64-installer.dmg"))
        if mode == "old-pkg":
            image.rename(image.with_suffix(".pkg"))
        else:
            image.unlink()
else:
    sys.exit(f"Unexpected gh call: {args}")
""", encoding="utf-8")
        gh.chmod(0o755)
        env = {**os.environ, "PATH": f"{self.root}{os.pathsep}{os.environ['PATH']}",
               "LIVESHOT_TEST_BUNDLE": str(self.bundle), "LIVESHOT_TEST_METADATA": str(release.ROOT)}
        command = ["bash", str(scripts / "build-all.sh"), release.REPOSITORY.lower(), "main"]
        success = subprocess.run(command, env={**env, "LIVESHOT_TEST_MODE": "success"},
                                 text=True, capture_output=True, check=True)
        self.assertIn("Verified packages:", success.stdout)
        output = checkout / "dist/release-preview/42"
        sums = output / "assets" / release.SUMS
        expected = {p.name for p in self.files} | {release.SUMS}
        self.assertEqual(len(expected), 9)
        self.assertEqual({p.name for p in sums.parent.iterdir()}, expected)
        self.assertEqual((output / "commit.txt").read_text().strip(), self.commit)
        original = sums.read_bytes()
        for mode, message in (("forbidden", "permissions"), ("moved", "Branch moved"),
                              ("failed", "did not succeed"), ("corrupt", "SHA256"),
                              ("old-windows", "windows-x64-installer.exe"),
                              ("old-pkg", "macos-x64-installer.pkg"), ("missing-image", "macos-x64-installer.dmg")):
            with self.subTest(mode=mode):
                result = subprocess.run(command, env={**env, "LIVESHOT_TEST_MODE": mode},
                                        text=True, capture_output=True)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(message, result.stderr)
                self.assertEqual(sums.read_bytes(), original)
                self.assertEqual(list(output.parent.iterdir()), [output])
        release.verify_bundle(output, self.number, self.commit)

    def test_unexpected_content(self):
        for name in ("unexpected.zip", f"liveshot-{self.number}-windows-x64-installer.exe", report_name(INSTALLER)):
            with self.subTest(extra=name):
                extra = self.x64_archive.parent / name
                extra.write_bytes(b"unexpected")
                with self.assertRaisesRegex(ValueError, "unexpected"):
                    self.assemble()
                extra.unlink()
        self.arm_archive.write_bytes(b"corrupt")
        with self.assertRaisesRegex(ValueError, "sha256"):
            self.assemble()
        self.arm_archive.unlink()
        with self.assertRaisesRegex(ValueError, r"missing \{.*windows-arm64\.zip"):
            self.assemble()
        self.assertFalse(self.bundle.exists())

    def test_wrong_report(self):
        report = self.arm_archive.parent / report_name(PORTABLE)
        original = json.loads(report.read_bytes())
        for field in ("version", "target", "commit", "filename", "kind"):
            report.write_text(json.dumps({**original, field: "other"}))
            with self.assertRaisesRegex(ValueError, field):
                self.assemble()

    def test_windows_size_report_is_required_and_checked(self):
        report = self.x64_archive.parent / report_name(PORTABLE)
        original = json.loads(report.read_bytes())
        for field, value in (("archive_bytes", original["archive_bytes"] + 1), ("executable_bytes", True),
                             ("unpacked_bytes", original["executable_bytes"]), ("saved_bytes", 0)):
            with self.subTest(field=field):
                report.write_text(json.dumps({**original, field: value}))
                with self.assertRaisesRegex(ValueError, field):
                    self.assemble()
        del original["saved_bytes"]
        report.write_text(json.dumps(original))
        with self.assertRaisesRegex(ValueError, "saved_bytes"):
            self.assemble()
        self.assertFalse(self.bundle.exists())

    def test_pair_requires_matching_executables(self):
        report = self.packages / "package-x86_64-apple-darwin" / report_name(INSTALLER)
        data = json.loads(report.read_bytes())
        report.write_text(json.dumps({**data, "payload_sha256": "3" * 64}))
        with self.assertRaisesRegex(ValueError, "different executables"):
            self.assemble()

    def test_mode_must_match_source_and_manifest(self):
        for mode, directory in ((release.NOTARIZED, None), (release.AD_HOC, self.signed), ("unknown", None)):
            with self.subTest(mode=mode), self.assertRaisesRegex(ValueError, "signed|Unknown macOS distribution"):
                release.assemble(self.packages, self.bundle, self.number, self.commit,
                                 macos_distribution=mode, signed=directory)
        self.assertFalse(self.bundle.exists())
        self.assemble()
        with self.assertRaisesRegex(ValueError, "developer-id-notarized"):
            release.verify_bundle(self.bundle, self.number, self.commit, macos_distribution=release.NOTARIZED)

    @patch("release.subprocess.check_output")
    def test_draft_rechecks_mac_signing_and_notes_before_network(self, read):
        self.assemble()
        manifest = self.bundle / "manifest.json"
        records = json.loads(manifest.read_bytes())
        image = next(r for r in records if r["filename"].endswith("-macos-x64-installer.dmg"))
        with self.assertRaisesRegex(ValueError, "developer-id-notarized"):
            release.draft(self.bundle, self.tag, self.number, self.commit, macos_distribution=release.NOTARIZED)
        for field, value in (("app_signing", "unsigned"), ("container_signing", "ad-hoc"),
                             ("notarized", 0), ("notarized", True), ("signing", release.NOTARIZED)):
            with self.subTest(field=field, value=value):
                with patch.dict(image, {field: value}):
                    manifest.write_text(json.dumps(records))
                with self.assertRaisesRegex(ValueError, "expected ad-hoc"):
                    release.draft(self.bundle, self.tag, self.number, self.commit, macos_distribution=release.AD_HOC)
        manifest.write_text(json.dumps(records))
        (self.bundle / "notes.md").write_text("Developer ID")
        with self.assertRaisesRegex(ValueError, "Release notes"):
            release.draft(self.bundle, self.tag, self.number, self.commit, macos_distribution=release.AD_HOC)
        read.assert_not_called()

    def test_public_candidate_requires_both_notarized_packages(self):
        self.prepare_signed()
        target = TARGETS["aarch64-apple-darwin"]
        report = self.signed / ("signed-" + target.triple) / report_name(INSTALLER)
        data = json.loads(report.read_bytes())
        for field, value in (("signing", "ad-hoc"), ("app_signing", "ad-hoc"),
                             ("container_signing", "unsigned"), ("notarized", False)):
            report.write_text(json.dumps({**data, field: value}))
            with self.subTest(field=field), self.assertRaisesRegex(ValueError, "developer-id-notarized"):
                self.assemble(signed=self.signed)
        self.assertFalse(self.bundle.exists())

    def assert_package_links(self, *, signed):
        note = (self.bundle / "notes.md").read_text(encoding="utf-8")
        before, installer = note.split("### Installer\n")
        intro, portable = before.split("### Portable\n")
        changelog, downloads = intro.split("### Windows downloads / Загрузки для Windows\n")
        windows, macos = downloads.split("### macOS downloads / Загрузки для macOS\n")
        self.assertEqual(changelog.strip(), release.info(self.number).strip())
        self.assertIn("System type", windows)
        self.assertIn("Тип системы", windows)
        for suffix in ("windows-arm64.zip", "windows-x64-portable.zip"):
            self.assertEqual(windows.count(f"`{suffix}`"), 2)
        for page in ("usage.md#switch-to-windows-portable", "usage.ru.md#переход-на-windows-portable"):
            self.assertIn(f"(https://github.com/{release.REPOSITORY}/blob/{self.tag}/docs/{page})", windows)
        self.assertIn("run `liveshot.exe`", windows)
        self.assertIn("запустите `liveshot.exe`", windows)
        self.assertNotIn("-installer.exe", downloads)
        self.assertNotIn("ThirdPartyLicenses.zip", downloads)
        self.assertEqual(portable.count("- ["), 6)
        self.assertEqual(installer.count("- ["), 2)
        for token in ("Apple silicon", "Intel", "arm64", "x64", "Finder", "DMG", "Applications", "Программы"):
            self.assertIn(token, macos)
        if signed:
            self.assertNotIn("without Developer ID", macos)
            self.assertEqual(installer.count("Signed DMG / Подписанный образ"), 2)
        else:
            for token in ("Gatekeeper", "without Developer ID", "без Developer ID", "нотарификации Apple",
                          "usage.md#first-launch-on-macos", "usage.ru.md#первый-запуск-на-macos"):
                self.assertIn(token, macos)
            self.assertEqual(installer.count("Unsigned DMG / Образ без подписи"), 2)
        self.assertNotIn("DMG", portable)
        self.assertNotIn(".pkg", installer)
        records = json.loads((self.bundle / "manifest.json").read_bytes())
        self.assertEqual(len(records), 8)
        for record in records:
            section = portable if record["kind"] == PORTABLE else installer
            name = record["filename"]
            url = f"https://github.com/{release.REPOSITORY}/releases/download/{self.tag}/{name}"
            self.assertEqual(note.count(url), 1)
            self.assertIn(f"[{name}]({url}) · {release.SIGNING_LABELS[record['signing']]}", section)

    def test_ad_hoc_links_and_first_launch(self):
        report = self.x64_archive.parent / report_name(PORTABLE)
        report.write_text(json.dumps({**json.loads(report.read_bytes()), "signing": "authenticode"}))
        self.assemble()
        self.assert_package_links(signed=False)
        note = (self.bundle / "notes.md").read_text(encoding="utf-8")
        self.assertIn(f"/{self.x64_archive.name}) · Authenticode", note)
        self.assertIn(f"/{self.arm_archive.name}) · Unsigned / Без подписи", note)

    def test_public_candidate_uses_the_signed_files_and_links_each_package_once(self):
        self.prepare_signed()
        files = self.assemble(signed=self.signed)
        self.assert_package_links(signed=True)
        self.assertEqual(len(files), len(self.files) + 1)
        target = TARGETS["x86_64-apple-darwin"]
        for kind in target.kinds:
            name = target.filename(self.number, kind)
            self.assertEqual((self.bundle / "assets" / name).read_bytes(),
                             (self.signed / ("signed-" + target.triple) / name).read_bytes())

    @patch("release.subprocess.run")
    @patch("release.subprocess.check_output")
    def test_existing_draft_or_public_release(self, read, run):
        self.assemble()
        for draft in (True, False):
            read.return_value = json.dumps([[], [{"draft": draft, "tag_name": self.tag}]])
            with self.assertRaisesRegex(ValueError, "already exists"):
                release.draft(self.bundle, self.tag, self.number, self.commit, macos_distribution=release.AD_HOC)
            run.assert_not_called()

    def assert_draft_upload(self, read, run, mode):
        files = self.assemble(signed=self.signed if mode == release.NOTARIZED else None)
        self.assertEqual(len(files), 9)
        assets = [dict(name=p.name, state="uploaded", digest="sha256:" + release.digest(p))
                  for p in files]
        ref = f"{self.commit} refs/tags/{self.tag}\n"
        draft = dict(tag_name=self.tag, draft=True, prerelease=True, assets=assets)
        read.side_effect = ["[[]]", ref, json.dumps([[draft]])]
        release.draft(self.bundle, self.tag, self.number, self.commit, macos_distribution=mode)
        create, upload = [call.args[0] for call in run.call_args_list]
        self.assertEqual(create[:4], ["gh", "release", "create", self.tag])
        self.assertTrue({"--verify-tag", "--draft", "--prerelease"}.issubset(create))
        self.assertEqual(upload, ["gh", "release", "upload", self.tag, *files])
        assets.pop()
        read.side_effect = ["[[]]", ref, json.dumps([[draft]])]
        run.side_effect = [None, subprocess.CalledProcessError(1, "upload")]
        with self.assertRaisesRegex(ValueError, "SHA256SUMS"):
            release.draft(self.bundle, self.tag, self.number, self.commit, macos_distribution=mode)
        self.assertEqual(run.call_count, 4)

    @patch("release.subprocess.run")
    @patch("release.subprocess.check_output")
    def test_create_and_verify_or_report_partial_failure(self, read, run):
        self.assert_draft_upload(read, run, release.AD_HOC)

    @patch("release.subprocess.run")
    @patch("release.subprocess.check_output")
    def test_signed_draft_uses_final_artifacts_only(self, read, run):
        self.prepare_signed()
        self.assert_draft_upload(read, run, release.NOTARIZED)

    @patch("release.subprocess.run")
    @patch("release.subprocess.check_output")
    def test_concurrent_creation_cannot_upload(self, read, run):
        self.assemble()
        read.side_effect = ["[[]]", f"{self.commit} refs/tags/{self.tag}\n"]
        run.side_effect = subprocess.CalledProcessError(1, "create")
        with self.assertRaises(subprocess.CalledProcessError):
            release.draft(self.bundle, self.tag, self.number, self.commit, macos_distribution=release.AD_HOC)
        self.assertEqual(run.call_count, 1)

    @patch("release.subprocess.run")
    @patch("release.subprocess.check_output")
    def test_draft_rechecks_remote_tag_before_create(self, read, run):
        self.assemble()
        read.side_effect = ["[[]]", f"new refs/tags/{self.tag}\n"]
        with self.assertRaisesRegex(ValueError, "does not point"):
            release.draft(self.bundle, self.tag, self.number, self.commit, macos_distribution=release.AD_HOC)
        run.assert_not_called()


class SigningTests(unittest.TestCase):
    def test_missing_release_credentials_are_rejected(self):
        with patch.dict(os.environ, {}, clear=True):
            with self.assertRaisesRegex(ValueError, "MACOS_CERTIFICATES_P12.*APPLE_NOTARY_KEY_P8"):
                sign_macos.signing_inputs()
