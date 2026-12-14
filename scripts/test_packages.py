from pathlib import Path
import shutil
import tarfile
import tempfile
import unittest
from unittest.mock import patch
import zipfile

import macos_package
import package
import verify_package as verifier

from targets import INSTALLER, PORTABLE, TARGETS, Target


class TargetTests(unittest.TestCase):
    def test_release_names(self):
        arm = Target("aarch64-pc-windows-msvc", "windows-11-arm")
        base = [target for target in TARGETS.values() if target.triple != arm.triple]
        for version in ("0.1.0", "10.23.456"):
            names = [target.filename(version, kind) for target in base for kind in target.kinds]
            self.assertEqual(len(names), 8)
            self.assertEqual(set(names), {
                f"liveshot-{version}-{suffix}" for suffix in (
                    "windows-x64-portable.zip", "windows-x64-installer.exe",
                    "macos-arm64-portable.zip", "macos-arm64-installer.pkg",
                    "macos-x64-portable.zip", "macos-x64-installer.pkg",
                    "linux-x64.tar.gz", "linux-arm64.tar.gz",
                )
            })
            self.assertEqual(arm.kinds, (PORTABLE,))
            with_arm = set(names) | {arm.filename(version, kind) for kind in arm.kinds}
            self.assertEqual(with_arm - set(names), {f"liveshot-{version}-windows-arm64.zip"})
            self.assertEqual(len(with_arm), 9)
        with self.assertRaisesRegex(ValueError, "installer"):
            arm.filename("1.0.0", INSTALLER)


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
