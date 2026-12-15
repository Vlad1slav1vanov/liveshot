from pathlib import Path
import shutil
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
        self.assertEqual(arm.kinds, (PORTABLE,))
        for version in ("0.1.0", "10.23.456"):
            names = [target.filename(version, kind) for target in TARGETS.values() for kind in target.kinds]
            self.assertCountEqual(names, [
                f"liveshot-{version}-{suffix}" for suffix in (
                    "windows-x64-portable.zip", "windows-x64-installer.exe",
                    "windows-arm64.zip",
                    "macos-arm64-portable.zip", "macos-arm64-installer.pkg",
                    "macos-x64-portable.zip", "macos-x64-installer.pkg",
                    "linux-x64.tar.gz", "linux-arm64.tar.gz",
                )
            ])
        with self.assertRaisesRegex(ValueError, "installer"):
            arm.filename("1.0.0", INSTALLER)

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
                if target.installer_suffix == ".exe":
                    with self.assertRaisesRegex(ValueError, "Install Inno Setup .*ISCC.exe"):
                        build_native.build(target.system)
                    package_command.assert_not_called()
                    self.assertFalse((Path(tmp) / "dist").exists())
                    compiler.return_value = r"C:\Inno Setup 6\ISCC.exe"

                build_native.build(target.system)
                command = package_command.call_args.args[0]
                self.assertEqual(Path(command[1]), Path(tmp) / "scripts/package.py")
                self.assertEqual("--with-installer" in command, INSTALLER in target.kinds)
                stage = Path(command[command.index("--stage") + 1])
                self.assertEqual(stage.name, "packages")
                self.assertTrue(stage.parent.name.startswith(f"native-{triple}-"))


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
                    prefix = "Liveshot.app/Contents/Resources/" if target.system == "macos" else ""
                    with zipfile.ZipFile(archive) as z:
                        if target.system == "windows":
                            self.assertEqual(z.read("liveshot.exe"), self.exe.read_bytes())
                        for name, src in self.files.items():
                            self.assertEqual(z.read(prefix + name), src.read_bytes())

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

    def test_windows_installer_reuses_the_portable_payload(self):
        target = TARGETS["x86_64-pc-windows-msvc"]
        with patch("package.windows_package.build_installer") as build_installer:
            def check_inputs(stage, installer, number):
                self.assertEqual(number, "1.2.3")
                self.assertEqual((stage / "liveshot.exe").read_bytes(), self.exe.read_bytes())
                for name, source in self.files.items():
                    self.assertEqual((stage / name).read_bytes(), source.read_bytes())
                installer.write_bytes(b"mock installer")

            build_installer.side_effect = check_inputs
            archives = package.pack(self.exe, self.root, target.triple, "1.2.3", with_installer=True)
        self.assertEqual(set(archives), {PORTABLE, INSTALLER})
        with zipfile.ZipFile(archives[PORTABLE]) as portable:
            self.assertEqual(portable.read("liveshot.exe"), self.exe.read_bytes())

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
        archive = self.root / target.filename("1.2.3")
        with zipfile.ZipFile(archive, "w") as z:
            z.writestr("liveshot.exe", PE_HEADER + b"\x64\x86")
        with patch("verify_package.platform.system", return_value="Windows"), patch(
            "verify_package.subprocess.run"
        ) as run:
            with self.assertRaisesRegex(ValueError, "Expected aarch64-pc-windows-msvc, found x86_64-pc-windows-msvc"):
                verifier.verify(archive, target, "1.2.3")
            run.assert_not_called()

    def test_windows_arm64_portable_notices(self):
        target = TARGETS["aarch64-pc-windows-msvc"]
        icons = package.ROOT / "assets/icons"
        self.exe.write_bytes(PE_HEADER + b"\x64\xaa" + (icons / "liveshot.ico").read_bytes()
                             + (icons / "tray-recording.ico").read_bytes())
        archive = package.pack(self.exe, self.root, target.triple, "1.2.3")[PORTABLE]
        unpacked = self.root / "unpacked"
        unpacked.mkdir()
        verifier.unpack(archive, unpacked)
        self.assertEqual(verifier.inspect(unpacked, target, "1.2.3"), unpacked / "liveshot.exe")

        (unpacked / package.FILE.name).unlink()
        with self.assertRaisesRegex(ValueError, "THIRD_PARTY_NOTICES"):
            verifier.inspect(unpacked, target, "1.2.3")

    def test_mac_installer_rejects_mismatched_architecture(self):
        directory = self.root / "expanded"
        component = directory / macos_package.COMPONENT_NAME
        component.mkdir(parents=True)
        (component / "PackageInfo").write_text(
            f'<pkg-info identifier="{macos_package.PACKAGE_ID}" version="1.2.3" install-location="/Applications"/>',
            encoding="utf-8",
        )
        (directory / "Distribution").write_text(
            '<installer-gui-script><options hostArchitectures="arm64"/></installer-gui-script>', encoding="utf-8",
        )
        with patch("macos_package.subprocess.run"):
            with self.assertRaisesRegex(ValueError, "expected installer architecture x86_64"):
                macos_package.expand_installer(self.root / "bad.pkg", directory, "x86_64-apple-darwin", "1.2.3")
