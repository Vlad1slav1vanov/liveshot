from pathlib import Path
import shutil
import tarfile
import tempfile
import unittest
from unittest.mock import patch
import zipfile

import package
import verify_package as verifier

from targets import TARGETS


class TargetTests(unittest.TestCase):
    def test_release_names(self):
        self.assertEqual(len(TARGETS), 5)
        for version in ("0.1.0", "10.23.456"):
            self.assertEqual({t.filename(version) for t in TARGETS.values()}, {
                f"liveshot-{version}-{suffix}" for suffix in (
                    "windows-x64.zip", "macos-arm64.zip", "macos-x64.zip",
                    "linux-x64.tar.gz", "linux-arm64.tar.gz",
                )
            })
        with self.assertRaises(KeyError):
            TARGETS["aarch64-pc-windows-msvc"]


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
                archive = package.pack(self.exe, self.root, triple, "1.2.3")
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
            package.stage_release(self.root / "liveshot-9.9.9-wrong.zip", target, dest)
        copy = package.stage_release(archive, target, dest)
        self.assertEqual(copy.read_bytes(), archive.read_bytes())
        self.assertEqual(list(dest.iterdir()), [dest / target.filename(number)])
        with self.assertRaises(FileExistsError):
            package.stage_release(archive, target, dest)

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
