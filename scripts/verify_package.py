"""Check a freshly built, trusted package on its native runner."""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import platform
import plistlib
import re
import stat
import struct
import subprocess
import tarfile
import tempfile
import zipfile

import macos_package
from package import LICENSE_ARCHIVE, LICENSE_GUIDE, WINDOWS_LICENSES, materials, output
from targets import APP_ID, INSTALLER, PORTABLE, ROOT, TARGETS, report_name, version
import windows_package


def architecture(data):
    if data.startswith(b"MZ"):
        offset, = struct.unpack_from("<I", data, 60)
        magic, cpu = struct.unpack_from("<4sH", data, offset)
        if magic == b"PE\0\0":
            return {0x8664: "x86_64-pc-windows-msvc", 0xAA64: "aarch64-pc-windows-msvc"}.get(cpu)
    if data.startswith(b"\xcf\xfa\xed\xfe"):
        cpu, = struct.unpack_from("<I", data, 4)
        return {0x01000007: "x86_64-apple-darwin", 0x0100000C: "aarch64-apple-darwin"}.get(cpu)
    if data.startswith(b"\x7fELF\x02\x01"):
        cpu, = struct.unpack_from("<H", data, 18)
        return {62: "x86_64-unknown-linux-gnu", 183: "aarch64-unknown-linux-gnu"}.get(cpu)
    return None


def check_zip(z, expected=None):
    names = z.namelist()
    if len(names) != len(set(names)):
        raise ValueError(f"Duplicate ZIP entry in {z.filename}")
    if expected is not None:
        actual = set(names)
        if actual != expected:
            raise ValueError(f"{z.filename}: missing {expected - actual}, unexpected {actual - expected}")
        for item in z.infolist():
            mode = item.external_attr >> 16
            if item.orig_filename != item.filename or (stat.S_IFMT(mode) and not stat.S_ISREG(mode)):
                raise ValueError(f"Invalid ZIP entry: {item.orig_filename}")
    broken = z.testzip()
    if broken:
        raise ValueError(f"Corrupt ZIP entry: {broken}")


def unpack(archive, directory, *, windows=False):
    if archive.suffix == ".zip":
        with zipfile.ZipFile(archive) as z:
            expected = {"liveshot.exe", *WINDOWS_LICENSES, LICENSE_GUIDE.name, LICENSE_ARCHIVE} if windows else None
            check_zip(z, expected)
            if not windows and platform.system() == "Darwin":
                subprocess.run(["ditto", "-x", "-k", archive, directory], check=True)
            else:
                z.extractall(directory)
    else:
        with tarfile.open(archive, "r:gz") as tar:
            names = tar.getnames()
            if len(names) != len(set(names)) or not all(i.isfile() for i in tar):
                raise ValueError("Unexpected or duplicate tar members")
            for entry in tar:
                dest = directory / entry.name
                if not dest.resolve().is_relative_to(directory.resolve()):
                    raise ValueError(f"Outside package: {entry.name}")
                dest.parent.mkdir(parents=True, exist_ok=True)
                dest.write_bytes(tar.extractfile(entry).read())
                dest.chmod(entry.mode & 0o777)


def identical(file, source):
    if not file.is_file() or file.read_bytes() != source.read_bytes():
        raise ValueError(f"Missing or modified {file.name}")


def inspect(directory, target, number, *, notices=None):
    system = target.system
    resources = ROOT / "assets/icons"
    if system == "macos":
        app = directory / macos_package.APP_NAME
        if app.is_symlink() or not app.is_dir() or any(p.is_symlink() for p in app.rglob("*")):
            raise ValueError(f"Expected a self-contained {app.name} without symlinks")
        contents = app / "Contents"
        docs = contents / "Resources"
        exe = contents / "MacOS/liveshot"
    elif system == "windows":
        docs = directory
        exe = directory / "liveshot.exe"
    else:
        docs = directory / "share/doc/liveshot"
        exe = directory / "bin/liveshot"
    data = exe.read_bytes()
    actual = architecture(data)
    if actual != target.triple:
        raise ValueError(f"Expected {target.triple}, found {actual or 'unknown executable'}")
    if notices is None:
        notices = materials()
    if system == "windows":
        identical(docs / LICENSE_GUIDE.name, LICENSE_GUIDE)
        for name in WINDOWS_LICENSES:
            identical(docs / name, notices[name])
        with zipfile.ZipFile(docs / LICENSE_ARCHIVE) as z:
            expected = notices.keys() - WINDOWS_LICENSES
            check_zip(z, expected)
            for name in expected:
                if z.read(name) != notices[name].read_bytes():
                    raise ValueError(f"Modified {name} in {LICENSE_ARCHIVE}")
        for name in ("liveshot.ico", "tray-recording.ico"):
            ico = (resources / name).read_bytes()
            size, start = struct.unpack_from("<II", ico, 14)
            if ico[start:start+size] not in data:
                raise ValueError(f"Missing embedded {name}")
        return exe
    for name, source in notices.items():
        identical(docs / name, source)
    if system == "macos":
        identical(docs / "liveshot.icns", resources / "liveshot.icns")
        info = plistlib.loads((contents / "Info.plist").read_bytes())
        expected = {"CFBundleIdentifier": APP_ID, "CFBundleExecutable": "liveshot",
                    "CFBundleVersion": number, "CFBundleShortVersionString": number,
                    "LSMinimumSystemVersion": macos_package.MINIMUM_OS, "CFBundleIconFile": "liveshot.icns"}
        for field, value in expected.items():
            if info.get(field) != value:
                raise ValueError(f"Unexpected {field}")
        for field in ("NSMicrophoneUsageDescription", "NSScreenCaptureUsageDescription"):
            if not info.get(field):
                raise ValueError(f"Missing {field}")
        subprocess.run(["codesign", "--verify", "--deep", "--strict", app], check=True)
    else:
        desktop = APP_ID + ".desktop"
        identical(directory / "share/applications" / desktop, ROOT / "packaging" / desktop)
        identical(directory / f"share/icons/hicolor/256x256/apps/{APP_ID}.png", resources / "liveshot.png")
    if not os.access(exe, os.X_OK):
        raise ValueError(f"{exe} is not executable")
    return exe


def windows_sizes(archive, exe, notices):
    executable_bytes = exe.stat().st_size
    unpacked_bytes = sum(path.stat().st_size for path in exe.parent.iterdir())
    original_bytes = executable_bytes + sum(path.stat().st_size for path in notices.values())
    if unpacked_bytes >= original_bytes:
        raise ValueError(f"{archive.name}: no space saved by packaging license materials")
    return {"archive_bytes": archive.stat().st_size, "executable_bytes": executable_bytes,
            "unpacked_bytes": unpacked_bytes, "saved_bytes": original_bytes - unpacked_bytes}


def signing_report(archive, directory, exe, target, kind, notarized):
    if target.system == "windows":
        return {"signing": windows_package.signature(exe)}
    if target.system == "macos":
        image = archive if kind == INSTALLER else None
        return macos_package.verify_signing(directory / macos_package.APP_NAME, image, notarized=notarized)
    return {"signing": "unsigned"}


def verify(archive, target, number, kind=PORTABLE, *, notarized=False):
    if kind not in target.kinds:
        raise ValueError(f"{target.triple} supports only Portable packages")
    with tempfile.TemporaryDirectory() as tmp:
        directory = Path(tmp)
        if kind == PORTABLE:
            unpack(archive, directory, windows=target.system == "windows")
        else:
            macos_package.copy_from_dmg(archive, directory)
        notices = materials()
        exe = inspect(directory, target, number, notices=notices)
        sizes = windows_sizes(archive, exe, notices) if target.system == "windows" else {}
        signatures = signing_report(archive, directory, exe, target, kind, notarized)
        subprocess.run([exe, "--help"], cwd=exe.parent, check=True, timeout=15)
        report = {"filename": archive.name, "version": number, "target": target.triple,
                  "kind": kind, **signatures, **sizes,
                  "sha256": sha256(archive.read_bytes()).hexdigest(),
                  "payload_sha256": sha256(exe.read_bytes()).hexdigest(),
                  "os": platform.platform(), "python": platform.python_version(),
                  "rustc": output("rustc", "-V"), "cargo": output("cargo", "-V"),
                  "commit": output("git", "-C", str(ROOT), "rev-parse", "HEAD")}
        if target.system == "linux":
            versions = re.findall(r"GLIBC_(\d+\.\d+(?:\.\d+)?)", output("readelf", "-V", exe))
            report["glibc"] = max(versions, key=lambda v: tuple(map(int, v.split("."))))
            report["needed"] = re.findall(r"\(NEEDED\).*?\[(.*?)\]", output("readelf", "-d", exe))
        return report


def verify_set(directory, target, number, kinds, *, notarized=False):
    reports = [verify(directory / target.filename(number, kind), target, number, kind, notarized=notarized)
               for kind in kinds]
    if len({report["payload_sha256"] for report in reports}) != 1:
        raise ValueError(f"{target.triple}: Portable and Installer contain different executables")
    for report in reports:
        result = json.dumps(report, indent=2)
        print(result)
        (directory / report_name(report["kind"])).write_text(result + "\n", encoding="utf-8")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("triple", choices=TARGETS)
    parser.add_argument("directory", type=Path)
    parser.add_argument("--with-installer", action="store_true", help="Verify both native formats")
    parser.add_argument("--require-notarized", action="store_true", help="Verify Developer ID signatures and tickets")
    args = parser.parse_args()
    target = TARGETS[args.triple]
    if args.with_installer and INSTALLER not in target.kinds:
        parser.error(f"{target.triple} supports only Portable packages")
    if args.require_notarized and (target.system != "macos" or not args.with_installer):
        parser.error("Developer ID verification requires both macOS formats")
    kinds = target.kinds if args.with_installer else (PORTABLE,)
    verify_set(args.directory, target, version(), kinds, notarized=args.require_notarized)
