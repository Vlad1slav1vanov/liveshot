from io import BytesIO
import os
from pathlib import Path
import plistlib
import shutil
import subprocess
import sys
import tarfile
import tempfile
import unittest
from unittest.mock import patch
import zipfile

import build_native
import macos_package
import package
import verify_package as verifier
import windows_package

from targets import INSTALLER, PORTABLE, TARGETS


PE_HEADER = b"MZ" + bytes(58) + b"\x40\0\0\0PE\0\0"


class TargetTests(unittest.TestCase):
    def test_release_names(self):
        arm = TARGETS["aarch64-pc-windows-msvc"]
        self.assertEqual(arm.runner, "windows-11-arm")
        for target in TARGETS.values():
            if target.system == "windows":
                self.assertEqual(target.kinds, (PORTABLE,))
                with self.assertRaisesRegex(ValueError, "installer"):
                    target.filename("1.0.0", INSTALLER)
        for version in ("0.1.0", "10.23.456"):
            names = [target.filename(version, kind) for target in TARGETS.values() for kind in target.kinds]
            self.assertCountEqual(names, [
                f"liveshot-{version}-{suffix}" for suffix in (
                    "windows-x64-portable.zip", "windows-arm64.zip",
                    "macos-arm64-portable.zip", "macos-arm64-installer.dmg",
                    "macos-x64-portable.zip", "macos-x64-installer.dmg",
                    "linux-x64.tar.gz", "linux-arm64.tar.gz",
                )
            ])

    def test_native_build_uses_the_package_matrix(self):
        for triple, target in TARGETS.items():
            system = {"windows": "Windows", "linux": "Linux", "macos": "Darwin"}[target.system]
            with (
                self.subTest(target=triple),
                tempfile.TemporaryDirectory() as tmp,
                patch.object(build_native, "ROOT", Path(tmp)),
                patch.object(build_native.platform, "system", return_value=system),
                patch.object(build_native.subprocess, "check_output", return_value=f"host: {triple}\n"),
                patch.object(build_native.shutil, "which", return_value=None) as compiler,
                patch.object(build_native.subprocess, "run") as package_command,
            ):
                build_native.build(target.system)
                compiler.assert_not_called()
                command = package_command.call_args.args[0]
                self.assertEqual(Path(command[1]), Path(tmp) / "scripts/package.py")
                self.assertEqual("--with-installer" in command, INSTALLER in target.kinds)
                stage = Path(command[command.index("--stage") + 1])
                self.assertEqual(stage.name, "packages")
                self.assertTrue(stage.parent.name.startswith(f"native-{triple}-"))


class MacSigningTests(unittest.TestCase):
    app = Path("Liveshot.app")
    image = Path("Liveshot.dmg")
    ad_hoc = subprocess.CompletedProcess("codesign", 0, "Signature=adhoc\n")
    unsigned = subprocess.CompletedProcess("codesign", 1, "Liveshot.dmg: code object is not signed at all\n")
    trusted = subprocess.CompletedProcess("codesign", 0, "Authority=Developer ID Application: Example\n")
    hardened = subprocess.CompletedProcess("codesign", 0, trusted.stdout + "flags=0x10000(runtime)\n")

    @patch("subprocess.run")
    def test_local_app_and_image_are_reported_separately(self, run):
        run.side_effect = [self.ad_hoc, self.ad_hoc, self.unsigned]
        for image, expected in ((None, "not-applicable"), (self.image, "unsigned")):
            report = macos_package.verify_signing(self.app, image, notarized=False)
            self.assertEqual(report, {"signing": "ad-hoc", "app_signing": "ad-hoc",
                                      "container_signing": expected, "notarized": False})
        self.assertEqual([call.args[0][-1] for call in run.call_args_list], [self.app, self.app, self.image])

    def test_unexpected_signatures_and_tool_errors_are_not_unsigned_images(self):
        failed = subprocess.CompletedProcess("codesign", 1, "internal error")
        for results, error in (([self.ad_hoc, self.ad_hoc], ValueError),
                               ([self.unsigned, self.unsigned], ValueError),
                               ([self.ad_hoc, failed], subprocess.CalledProcessError)):
            with patch("subprocess.run", side_effect=results), self.assertRaises(error):
                macos_package.verify_signing(self.app, self.image, notarized=False)

    @patch("subprocess.check_output", return_value=plistlib.dumps({"com.apple.security.device.audio-input": True}))
    def test_apple_ticket_on_zip_app_or_image(self, read):
        for image in (None, self.image):
            results = [self.hardened, None]
            if image:
                results.extend([self.trusted, None])
            with patch("subprocess.run", side_effect=[*results, None]) as run:
                report = macos_package.verify_signing(self.app, image, notarized=True)
                self.assertEqual(report["signing"], "developer-id-notarized")
                self.assertEqual(report["container_signing"], "developer-id-application" if image else "not-applicable")
                self.assertIs(report["notarized"], True)
                run.assert_called_with(["xcrun", "stapler", "validate", image or self.app], check=True)
            with (patch("subprocess.run", side_effect=[*results, subprocess.CalledProcessError(1, "stapler")]),
                  self.assertRaises(subprocess.CalledProcessError)):
                macos_package.verify_signing(self.app, image, notarized=True)

    @patch("subprocess.check_output", return_value=plistlib.dumps({}))
    def test_developer_id_requires_hardened_app_audio_entitlement_and_signed_image(self, read):
        for results, message in (([self.trusted, None, self.trusted, None], "hardened"),
                                 ([self.hardened, None, self.unsigned], "Developer ID Application"),
                                 ([self.hardened, None, self.trusted, None], "audio input")):
            with patch("subprocess.run", side_effect=results), self.assertRaisesRegex(ValueError, message):
                macos_package.verify_signing(self.app, self.image, notarized=True)


class PackageTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.exe = self.root / "dummy"
        self.exe.write_bytes(b"test")
        self.exe.chmod(0o755)
        self.files = package.materials()

    def test_materials(self):
        def fake_mac(command, check):
            app = Path(command[-1] if command[0] == "codesign" else command[-2])
            if command[0] == "codesign":
                for name, src in self.files.items():
                    self.assertEqual((app / "Contents/Resources" / name).read_bytes(), src.read_bytes())
            else:
                shutil.make_archive(command[-1][:-4], "zip", app.parent)

        with patch("package.materials", return_value=self.files), patch("package.subprocess.run", fake_mac):
            for triple, target in TARGETS.items():
                archive = package.pack(self.exe, self.root, triple, "1.2.3")[PORTABLE]
                self.assertEqual(archive.name, f"liveshot-1.2.3-{triple}{target.suffix}")
                if target.system == "linux":
                    with tarfile.open(archive) as tar:
                        for name, src in self.files.items():
                            self.assertEqual(tar.extractfile("share/doc/liveshot/" + name).read(), src.read_bytes())
                else:
                    with zipfile.ZipFile(archive) as z:
                        if target.system == "windows":
                            self.assertEqual(z.read("liveshot.exe"), self.exe.read_bytes())
                            self.check_windows_licenses(z)
                            continue
                        for name, src in self.files.items():
                            self.assertEqual(z.read("Liveshot.app/Contents/Resources/" + name), src.read_bytes())

    def check_windows_licenses(self, archive):
        licenses = {"LICENSE", "LICENSE-LUCIDE.txt", "LICENSE-FEATHER.txt"}
        self.assertCountEqual(archive.namelist(), [*licenses, "liveshot.exe", "LICENSES.txt", "ThirdPartyLicenses.zip"])
        for name in licenses:
            self.assertEqual(archive.read(name), self.files[name].read_bytes())
        guide = archive.read("LICENSES.txt").decode("utf-8")
        for text in ("ThirdPartyLicenses.zip", "offline", "без подключения к сети", "option-ext"):
            self.assertIn(text, guide)
        with zipfile.ZipFile(BytesIO(archive.read("ThirdPartyLicenses.zip"))) as docs:
            self.assertCountEqual(docs.namelist(), self.files.keys() - licenses)
            for name in docs.namelist():
                self.assertEqual(docs.read(name), self.files[name].read_bytes())

    @unittest.skipIf(os.name == "nt", "Creating a symlink can require administrator rights on Windows")
    def test_mac_formats_share_one_signed_app(self):
        commands = []

        def fake_mac(command, check):
            commands.append(command[0])
            if command[0] == "codesign":
                self.assertEqual(command[1:4], ["--force", "--sign", "-"])
                (command[-1] / "signed").write_bytes(b"signature")
            elif command[0] == "ditto" and "-k" in command:
                shutil.make_archive(command[-1][:-4], "zip", Path(command[-2]).parent)
            elif command[0] == "ditto":
                shutil.copytree(*command[1:])
            else:
                self.assertEqual(command[:2], ["hdiutil", "create"])
                self.assertEqual(command[command.index("-format") + 1], "UDZO")
                root = command[command.index("-srcfolder") + 1]
                self.assertEqual({p.name for p in root.iterdir()}, {"Applications", "Liveshot.app", "README.txt"})
                self.assertEqual(os.readlink(root / "Applications"), "/Applications")
                self.assertEqual((root / "README.txt").read_bytes(), macos_package.README.read_bytes())
                self.assertEqual((root / "Liveshot.app/signed").read_bytes(), b"signature")
                command[-1].write_bytes(b"disk image")

        with patch("package.materials", return_value=self.files), patch("package.subprocess.run", fake_mac):
            pair = package.pack(self.exe, self.root, "aarch64-apple-darwin", "1.2.3", with_installer=True)
        self.assertEqual(commands, ["codesign", "ditto", "ditto", "hdiutil"])
        self.assertEqual(pair[INSTALLER].suffix, ".dmg")
        with zipfile.ZipFile(pair[PORTABLE]) as z:
            self.assertTrue(all(name.startswith("Liveshot.app/") for name in z.namelist()))
            self.assertEqual(z.read("Liveshot.app/signed"), b"signature")

    def test_mac_build_fails_if_image_creation_fails(self):
        with (patch("package.materials", return_value=self.files), patch("package.subprocess.run"),
              patch("macos_package.build_dmg", side_effect=subprocess.CalledProcessError(1, "hdiutil")),
              self.assertRaises(subprocess.CalledProcessError)):
            package.pack(self.exe, self.root, "x86_64-apple-darwin", "1.2.3", with_installer=True)

    def test_isolated_staging(self):
        target = TARGETS["x86_64-pc-windows-msvc"]
        number = package.version()
        archive = self.root / f"liveshot-{number}-{target.triple}.zip"
        archive.write_bytes(b"archive")
        dest = self.root / "staging"
        with self.assertRaises(ValueError):
            package.stage_release({PORTABLE: self.root / "liveshot-9.9.9-wrong.zip"}, target, dest)
        copy, = package.stage_release({PORTABLE: archive}, target, dest)
        self.assertEqual(copy.read_bytes(), archive.read_bytes())
        self.assertEqual(list(dest.iterdir()), [dest / target.filename(number)])
        with self.assertRaises(FileExistsError):
            package.stage_release({PORTABLE: archive}, target, dest)

    def test_windows_has_no_installer(self):
        for target in TARGETS.values():
            if target.system != "windows":
                continue
            with self.subTest(target=target.triple):
                for script, args in (("package.py", ["--target", target.triple]),
                                     ("verify_package.py", [target.triple, str(self.root)])):
                    result = subprocess.run([sys.executable, Path(__file__).with_name(script),
                                             *args, "--with-installer"], text=True, capture_output=True)
                    self.assertEqual(result.returncode, 2, result.stderr)
                    self.assertIn("only Portable", result.stderr)
                with self.assertRaisesRegex(ValueError, "only Portable"):
                    package.pack(self.exe, self.root, target.triple, "1.2.3", with_installer=True)
                with self.assertRaisesRegex(ValueError, "only Portable"):
                    verifier.verify(self.exe, target, "1.2.3", INSTALLER)

    def test_windows_signature_prefers_pwsh_and_preserves_verification(self):
        with patch("windows_package.shutil.which", return_value="pwsh.exe"), patch(
            "windows_package.subprocess.check_output", return_value=" NotSigned\n"
        ) as check:
            self.assertEqual(windows_package.signature(self.exe), "unsigned")
            self.assertEqual(check.call_args.args[0][0], "pwsh.exe")
            self.assertEqual(check.call_args.kwargs["timeout"], 120)
            self.assertEqual(check.call_args.kwargs["env"]["LIVESHOT_CHECK_FILE"], str(self.exe.resolve()))

        with patch("windows_package.shutil.which", return_value=None), patch(
            "windows_package.subprocess.check_output", return_value="HashMismatch\n"
        ) as check:
            with self.assertRaisesRegex(ValueError, "HashMismatch"):
                windows_package.signature(self.exe)
            self.assertEqual(check.call_args.args[0][0], "powershell.exe")

    def test_bad_packages(self):
        broken = self.root / "bad.zip"
        broken.write_bytes(b"broken")
        with self.assertRaises(zipfile.BadZipFile):
            verifier.unpack(broken, self.root)
        path = self.root / "bin"
        path.mkdir()
        binary = path / "liveshot"
        target = TARGETS["x86_64-unknown-linux-gnu"]
        header = b"\x7fELF\x02\x01" + bytes(12)
        binary.write_bytes(header + b"\xb7\x00")
        with self.assertRaisesRegex(ValueError, "aarch64"):
            verifier.inspect(self.root, target, "1.0.0")
        binary.write_bytes(header + b"\x3e\x00")
        with self.assertRaisesRegex(ValueError, "LICENSE"):
            verifier.inspect(self.root, target, "1.0.0")

    def test_mac_architecture(self):
        header = b"\xcf\xfa\xed\xfe"
        for cpu, arch in [(7, "x86_64"), (12, "aarch64")]:
            self.assertEqual(verifier.architecture(header + bytes([cpu, 0, 0, 1])), arch + "-apple-darwin")

    def test_windows_architecture(self):
        self.assertEqual(verifier.architecture(PE_HEADER + b"\x64\x86"), "x86_64-pc-windows-msvc")
        self.assertEqual(verifier.architecture(PE_HEADER + b"\x64\xaa"), "aarch64-pc-windows-msvc")

        target = TARGETS["aarch64-pc-windows-msvc"]
        self.exe.write_bytes(PE_HEADER + b"\x64\x86")
        archive = package.pack(self.exe, self.root, target.triple, "1.2.3")[PORTABLE]
        with patch("verify_package.materials", return_value=self.files), patch("subprocess.run") as run:
            with self.assertRaisesRegex(ValueError, "Expected aarch64-pc-windows-msvc, found x86_64-pc-windows-msvc"):
                verifier.verify(archive, target, "1.2.3")
            run.assert_not_called()

    def windows_archive(self, target):
        icons = package.ROOT / "assets/icons"
        machine = b"\x64\xaa" if target.triple.startswith("aarch64") else b"\x64\x86"
        self.exe.write_bytes(PE_HEADER + machine + (icons / "liveshot.ico").read_bytes()
                             + (icons / "tray-recording.ico").read_bytes())
        return package.pack(self.exe, self.root, target.triple, "1.2.3")[PORTABLE]

    def test_windows_arm64_portable_notices(self):
        target = TARGETS["aarch64-pc-windows-msvc"]
        archive = self.windows_archive(target)
        unpacked = self.root / "unpacked"
        unpacked.mkdir()
        verifier.unpack(archive, unpacked, windows=True)
        self.assertEqual(verifier.inspect(unpacked, target, "1.2.3"), unpacked / "liveshot.exe")

        (unpacked / "LICENSES.txt").write_bytes(b"modified")
        with self.assertRaisesRegex(ValueError, "LICENSES.txt"):
            verifier.inspect(unpacked, target, "1.2.3")

    def test_windows_size_report(self):
        for triple in ("x86_64-pc-windows-msvc", "aarch64-pc-windows-msvc"):
            target = TARGETS[triple]
            archive = self.windows_archive(target)
            with zipfile.ZipFile(archive) as z:
                unpacked = sum(len(z.read(name)) for name in z.namelist())
            executable = len(self.exe.read_bytes())
            original = executable + sum(len(source.read_bytes()) for source in self.files.values())
            with (self.subTest(triple=triple), patch("verify_package.materials", return_value=self.files),
                  patch("verify_package.output", return_value="test"), patch("platform.platform", return_value="Windows"),
                  patch("windows_package.signature", return_value="unsigned"), patch("subprocess.run") as run):
                report = verifier.verify(archive, target, "1.2.3")
                self.assertEqual(report["archive_bytes"], len(archive.read_bytes()))
                self.assertEqual(report["executable_bytes"], executable)
                self.assertEqual(report["unpacked_bytes"], unpacked)
                self.assertEqual(report["saved_bytes"], original - unpacked)
                self.assertGreater(report["saved_bytes"], 0)
                self.assertEqual(run.call_args.args[0][1:], ["--help"])

    def test_windows_requires_net_savings(self):
        stage = self.root / "stage"
        stage.mkdir()
        exe = stage / "liveshot.exe"
        exe.write_bytes(b"test")
        (stage / "LICENSES.txt").write_bytes(b"guide")
        inner = stage / "ThirdPartyLicenses.zip"
        source = self.root / "original"
        source.write_bytes(bytes(100))
        for length in (95, 96):
            inner.write_bytes(bytes(length))
            with self.assertRaisesRegex(ValueError, "no space saved"):
                verifier.windows_sizes(self.exe, exe, {"original": source})
        inner.write_bytes(bytes(94))
        self.assertEqual(verifier.windows_sizes(self.exe, exe, {"original": source})["saved_bytes"], 1)

    def test_invalid_windows_materials_rejected_before_launch(self):
        target = TARGETS["x86_64-pc-windows-msvc"]
        archive = self.windows_archive(target)

        def contents(source):
            with zipfile.ZipFile(source) as z:
                return {name: z.read(name) for name in z.namelist()}

        def rewrite(files, name=None, issue=None):
            data = BytesIO()
            with zipfile.ZipFile(data, "w", zipfile.ZIP_DEFLATED) as z:
                for entry, content in files.items():
                    if entry == name:
                        if issue == "missing":
                            continue
                        if issue == "modified":
                            content = b"changed"
                        if issue == "duplicate":
                            z.writestr(entry, content)
                    z.writestr(entry, content)
                if issue == "extra":
                    z.writestr("extra.txt", b"unexpected")
            return data.getvalue() if issue != "damaged" else data.getvalue()[:-32]

        outer = contents(archive)
        inner = contents(BytesIO(outer[package.LICENSE_ARCHIVE]))
        for name, files in (("LICENSE", outer), (package.FILE.name, inner)):
            for issue in ("missing", "modified", "duplicate", "extra", "damaged"):
                with self.subTest(name=name, issue=issue):
                    if issue == "duplicate":
                        with self.assertWarnsRegex(UserWarning, "Duplicate"):
                            data = rewrite(files, name, issue)
                    else:
                        data = rewrite(files, name, issue)
                    if files is inner:
                        data = rewrite({**outer, package.LICENSE_ARCHIVE: data})
                    archive.write_bytes(data)
                    with (patch("verify_package.materials", return_value=self.files),
                          patch("windows_package.signature") as signature, patch("subprocess.run") as run,
                          self.assertRaises((ValueError, zipfile.BadZipFile))):
                        verifier.verify(archive, target, "1.2.3")
                    signature.assert_not_called()
                    run.assert_not_called()

    def test_mac_payload_checks_precede_launch(self):
        target = TARGETS["aarch64-apple-darwin"]
        self.exe.write_bytes(b"\xcf\xfa\xed\xfe\x0c\x00\x00\x01")
        package.prepare_stage(self.exe, self.root, target.triple, "1.2.3")
        contents = self.root / "Liveshot.app/Contents"
        info = contents / "Info.plist"
        expected = plistlib.loads(info.read_bytes())
        with (patch("verify_package.materials", return_value=self.files),
              patch("subprocess.run") as run):
            with self.assertRaisesRegex(ValueError, "Expected x86_64-apple-darwin, found aarch64"):
                verifier.inspect(self.root, TARGETS["x86_64-apple-darwin"], "1.2.3")
            for key in ("CFBundleIdentifier", "CFBundleVersion", "CFBundleShortVersionString",
                        "LSMinimumSystemVersion", "NSMicrophoneUsageDescription", "NSScreenCaptureUsageDescription"):
                with self.subTest(key=key), self.assertRaisesRegex(ValueError, key):
                    info.write_bytes(plistlib.dumps({**expected, key: ""}))
                    verifier.inspect(self.root, target, "1.2.3")
            info.write_bytes(plistlib.dumps(expected))
            run.assert_not_called()
            with patch("os.access", return_value=False), self.assertRaisesRegex(ValueError, "not executable"):
                verifier.inspect(self.root, target, "1.2.3")
            run.side_effect = subprocess.CalledProcessError(1, "codesign")
            with self.assertRaises(subprocess.CalledProcessError):
                verifier.inspect(self.root, target, "1.2.3")
            self.assertEqual(run.call_args.args[0][:4], ["codesign", "--verify", "--deep", "--strict"])
            (contents / "Resources/liveshot.icns").unlink()
            with self.assertRaisesRegex(ValueError, "liveshot.icns"):
                verifier.inspect(self.root, target, "1.2.3")

    def test_mac_pair_verifies_signatures_before_help_and_rejects_mismatch(self):
        target = TARGETS["aarch64-apple-darwin"]
        for kind in target.kinds:
            (self.root / target.filename("1.2.3", kind)).write_bytes(kind.encode())
        other = self.root / "different"
        other.write_bytes(b"different")
        with (patch("verify_package.unpack"), patch("macos_package.copy_from_dmg"),
              patch("verify_package.materials", return_value=self.files),
              patch("verify_package.inspect", side_effect=[self.exe, self.exe, other]),
              patch("platform.platform", return_value="macOS"),
              patch("verify_package.output", return_value="test"),
              patch("macos_package.verify_signing") as signing, patch("subprocess.run") as run):
            signing.side_effect = [ValueError("unexpected signature"), {}, {}]
            with self.assertRaisesRegex(ValueError, "unexpected signature"):
                verifier.verify_set(self.root, target, "1.2.3", target.kinds)
            run.assert_not_called()
            with self.assertRaisesRegex(ValueError, "different executables"):
                verifier.verify_set(self.root, target, "1.2.3", target.kinds)
            self.assertEqual([call.args[0] for call in run.call_args_list],
                             [[self.exe, "--help"], [other, "--help"]])
            self.assertFalse(list(self.root.glob("report-*.json")))

    def test_invalid_image_fails_before_copy(self):
        image = self.root / "bad.dmg"
        info = plistlib.dumps({"Format": "UDZO"})
        for result, error in [([plistlib.dumps({"Format": "UDRW"})], ValueError),
                              ([info, subprocess.CalledProcessError(1, "attach")], subprocess.CalledProcessError)]:
            with (self.subTest(error=error), patch("subprocess.check_output", side_effect=result),
                  patch("subprocess.run") as run, self.assertRaises(error)):
                macos_package.copy_from_dmg(image, self.root)
            run.assert_not_called()

    @unittest.skipIf(os.name == "nt", "Creating a symlink can require administrator rights on Windows")
    def test_image_contents_and_detachment(self):
        image = self.root / "test.dmg"
        for issue in ("", "Applications", "Liveshot.app", "README.txt", "copy", "detach"):
            with self.subTest(issue=issue), tempfile.TemporaryDirectory() as tmp:
                directory = Path(tmp).resolve()
                mount = directory / "volume"
                mount.mkdir()
                if issue == "Liveshot.app":
                    (mount / "Liveshot.app").symlink_to(self.root)
                else:
                    (mount / "Liveshot.app").mkdir()
                (mount / "Applications").symlink_to("/tmp" if issue == "Applications" else "/Applications")
                if issue != "README.txt":
                    shutil.copyfile(macos_package.README, mount / "README.txt")
                responses = [plistlib.dumps({"Format": "UDZO"}),
                             plistlib.dumps({"system-entities": [{}, {"mount-point": str(mount)}]})]
                with (patch("subprocess.check_output", side_effect=responses) as read,
                      patch("subprocess.run") as run):
                    if issue in {"copy", "detach"}:
                        run.side_effect = [subprocess.CalledProcessError(1, issue) if step == issue else None
                                           for step in ("copy", "detach")]
                        with self.assertRaises(subprocess.CalledProcessError):
                            macos_package.copy_from_dmg(image, directory)
                    elif issue:
                        with self.assertRaisesRegex(ValueError, "test.dmg.*" + issue):
                            macos_package.copy_from_dmg(image, directory)
                        self.assertEqual(run.call_count, 1)
                    else:
                        macos_package.copy_from_dmg(image, directory)
                        self.assertEqual(run.call_args_list[0].args[0],
                                         ["ditto", mount / "Liveshot.app", directory / "Liveshot.app"])
                    attach = read.call_args.args[0]
                    self.assertTrue({"-readonly", "-verify", "-nobrowse", "-noautoopen"}.issubset(attach))
                    self.assertEqual(attach[attach.index("-mountpoint") + 1], mount)
                    self.assertEqual(run.call_args.args[0], ["hdiutil", "detach", "-quiet", mount])
