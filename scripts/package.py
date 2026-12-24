"""Build Liveshot packages. Requires Python 3.11+ and Cargo."""
import argparse
import json
import os
from pathlib import Path
import platform
import plistlib
import shutil
import subprocess
import tarfile
import tempfile
import zipfile

import macos_package
from notices import FILE, source_archive
from targets import INSTALLER, PORTABLE, ROOT, TARGETS, version

WINDOWS_LICENSES = ("LICENSE", "LICENSE-LUCIDE.txt", "LICENSE-FEATHER.txt")
LICENSE_GUIDE = ROOT / "packaging/LICENSES.txt"
LICENSE_ARCHIVE = "ThirdPartyLicenses.zip"


def output(*args):
    return subprocess.check_output(args, text=True).strip()


def materials():
    source = source_archive()
    rust = Path(output("rustc", "--print", "sysroot")) / "share/doc/rust/COPYRIGHT-library.html"
    if not rust.is_file():
        raise FileNotFoundError("Install the standard library notices with rustup component add rust-docs")
    return {
        "LICENSE": ROOT / "LICENSE",
        FILE.name: FILE,
        source.name: source,
        rust.name: rust,
        "LICENSE-LUCIDE.txt": ROOT / "assets/lucide/LICENSE",
        "LICENSE-FEATHER.txt": ROOT / "assets/lucide/LICENSE-Feather",
    }


def local_filename(number, target, kind):
    stem = f"liveshot-{number}-{target}"
    if kind == INSTALLER:
        return stem + "-installer" + TARGETS[target].installer_suffix
    return stem + (".zip" if "windows" in target or "apple-darwin" in target else ".tar.gz")


def stage_release(archives, target, destination):
    number = version()
    for kind, archive in archives.items():
        if kind not in target.kinds or archive.name != local_filename(number, target.triple, kind):
            raise ValueError(f"{archive.name}: expected version {number}, target {target.triple}, type {kind}")
    destination.mkdir(parents=True, exist_ok=False)
    try:
        return [shutil.copyfile(archive, destination / target.filename(number, kind))
                for kind, archive in archives.items()]
    except OSError:
        shutil.rmtree(destination)
        raise


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", help="Rust target triple (defaults to host)")
    parser.add_argument("--stage", type=Path, help="Copy a release package to a new directory")
    parser.add_argument("--with-installer", action="store_true", help="Also build the native installer")
    args = parser.parse_args()
    os.chdir(ROOT)
    metadata = json.loads(output("cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"))
    package = next(p for p in metadata["packages"] if p["name"] == "liveshot")
    host = next(line.split(": ", 1)[1] for line in output("rustc", "-vV").splitlines() if line.startswith("host: "))
    target = args.target or host
    if args.stage and target not in TARGETS:
        parser.error(f"Not a release target: {target}")
    if args.with_installer:
        if target not in TARGETS or INSTALLER not in TARGETS[target].kinds:
            parser.error(f"{target} supports only Portable packages")
        if target != host:
            parser.error("The installer requires a native build")
    windows = "windows" in target
    apple = "apple-darwin" in target
    if apple and platform.system() != "Darwin":
        parser.error("Creating and signing the macOS app bundle requires a Mac")
    env = os.environ.copy()
    if apple:
        env.setdefault("MACOSX_DEPLOYMENT_TARGET", "14.0")
    command = ["cargo", "build", "--locked", "--release"]
    path = Path(metadata["target_directory"])
    if args.target:
        command.extend(["--target", target])
        path /= target
    subprocess.run(command, env=env, check=True)
    binary = path / "release" / ("liveshot.exe" if windows else "liveshot")
    if args.stage:
        with tempfile.TemporaryDirectory() as tmp:
            archives = pack(binary, Path(tmp), target, package["version"], with_installer=args.with_installer)
            print(*stage_release(archives, TARGETS[target], args.stage), sep="\n")
    else:
        archives = pack(binary, ROOT / "dist", target, package["version"], with_installer=args.with_installer)
        print(*archives.values(), sep="\n")


def prepare_stage(binary, stage, target, number):
    icons = ROOT / "assets/icons"
    notices = materials()
    if "apple-darwin" in target:
        contents = stage / macos_package.APP_NAME / "Contents"
        executable = contents / "MacOS/liveshot"
        resources = contents / "Resources"
        resources.mkdir(parents=True)
        shutil.copy2(icons / "liveshot.icns", resources)
        with (contents / "Info.plist").open("wb") as stream:
            plistlib.dump(dict(CFBundleName="Liveshot", CFBundleDisplayName="Liveshot",
                               CFBundleExecutable="liveshot", CFBundlePackageType="APPL",
                               CFBundleIdentifier=macos_package.APP_ID,
                               CFBundleIconFile="liveshot.icns",
                               CFBundleVersion=number,
                               NSMicrophoneUsageDescription="Liveshot использует микрофон, когда он выбран для записи экрана.",
                               NSScreenCaptureUsageDescription="Liveshot записывает выбранный экран или область по вашей команде.",
                               CFBundleShortVersionString=number,
                               LSMinimumSystemVersion=macos_package.MINIMUM_OS, LSUIElement=True), stream)
    elif "windows" in target:
        executable = stage / "liveshot.exe"
        resources = stage
        with zipfile.ZipFile(stage / LICENSE_ARCHIVE, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as docs:
            for name, source in notices.items():
                if name not in WINDOWS_LICENSES:
                    docs.write(source, name)
        notices = {name: notices[name] for name in WINDOWS_LICENSES}
        notices[LICENSE_GUIDE.name] = LICENSE_GUIDE
    else:
        executable = stage / "bin/liveshot"
        resources = stage / "share/doc/liveshot"
        entry = ROOT / "packaging/io.github.Vlad1slav1vanov.Liveshot.desktop"
        launcher = stage / "share/applications" / entry.name
        launcher.parent.mkdir(parents=True)
        shutil.copy2(entry, launcher)
        icon = stage / f"share/icons/hicolor/256x256/apps/{entry.stem}.png"
        icon.parent.mkdir(parents=True)
        shutil.copy2(icons / "liveshot.png", icon)
    executable.parent.mkdir(parents=True, exist_ok=True)
    resources.mkdir(parents=True, exist_ok=True)
    shutil.copy2(binary, executable)
    for name, source in notices.items():
        shutil.copy2(source, resources / name)


def pack_portable(stage, archive, target):
    if "apple-darwin" in target:
        app = stage / macos_package.APP_NAME
        subprocess.run(["ditto", "-c", "-k", "--keepParent", str(app), str(archive)], check=True)
    elif "windows" in target:
        with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as out:
            for entry in sorted(stage.iterdir()):
                out.write(entry, entry.name)
    else:
        with tarfile.open(archive, "w:gz") as out:
            for entry in sorted(stage.rglob("*")):
                if entry.is_file():
                    out.add(entry, entry.relative_to(stage).as_posix())


def pack(binary, dist, target, version, *, with_installer=False):
    if with_installer and target not in macos_package.ARCHITECTURES:
        raise ValueError(f"{target} supports only Portable packages")
    dist.mkdir(exist_ok=True)
    archives = {PORTABLE: dist / local_filename(version, target, PORTABLE)}
    with tempfile.TemporaryDirectory() as tmp:
        stage = Path(tmp)
        prepare_stage(binary, stage, target, version)
        if "apple-darwin" in target:
            subprocess.run(["codesign", "--force", "--sign", "-", stage / macos_package.APP_NAME], check=True)
        pack_portable(stage, archives[PORTABLE], target)
        if with_installer:
            installer = dist / local_filename(version, target, INSTALLER)
            macos_package.build_dmg(stage, installer)
            archives[INSTALLER] = installer
    return archives


if __name__ == "__main__":
    main()
