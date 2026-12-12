"""Build a portable Liveshot package. Requires Python 3.11+ and Cargo."""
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

from notices import FILE, source_archive
from targets import ROOT, TARGETS, version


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


def stage_release(archive, target, destination):
    number = version()
    if archive.name != f"liveshot-{number}-{target.triple}{target.suffix}":
        raise ValueError(f"{archive.name}: expected version {number}, target {target.triple}")
    destination.mkdir(parents=True, exist_ok=False)
    return shutil.copyfile(archive, destination / target.filename(number))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", help="Rust target triple (defaults to host)")
    parser.add_argument("--stage", type=Path, help="Copy a release package to a new directory")
    args = parser.parse_args()
    os.chdir(ROOT)
    metadata = json.loads(output("cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"))
    package = next(p for p in metadata["packages"] if p["name"] == "liveshot")
    host = next(line.split(": ", 1)[1] for line in output("rustc", "-vV").splitlines() if line.startswith("host: "))
    target = args.target or host
    if args.stage and target not in TARGETS:
        parser.error(f"Not a release target: {target}")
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
    archive = pack(binary, ROOT / "dist", target, package["version"])
    print(stage_release(archive, TARGETS[target], args.stage) if args.stage else archive)


def pack(binary, dist, target, version):
    icons = ROOT / "assets/icons"
    notices = materials()
    apple = "apple-darwin" in target
    windows = "windows" in target
    dist.mkdir(exist_ok=True)
    stem = f"liveshot-{version}-{target}"
    with tempfile.TemporaryDirectory() as tmp:
        stage = Path(tmp)
        if apple:
            app = stage / "Liveshot.app"
            contents = app / "Contents"
            (contents / "MacOS").mkdir(parents=True)
            (contents / "Resources").mkdir()
            shutil.copy2(binary, contents / "MacOS" / "liveshot")
            shutil.copy2(icons / "liveshot.icns", contents / "Resources")
            for name, source in notices.items():
                shutil.copy2(source, contents / "Resources" / name)
            with (contents / "Info.plist").open("wb") as stream:
                plistlib.dump(dict(CFBundleName="Liveshot", CFBundleDisplayName="Liveshot",
                                   CFBundleExecutable="liveshot", CFBundlePackageType="APPL",
                                   CFBundleIdentifier="io.github.Vlad1slav1vanov.Liveshot",
                                   CFBundleIconFile="liveshot.icns",
                                   CFBundleVersion=version,
                                   NSMicrophoneUsageDescription="Liveshot использует микрофон, когда он выбран для записи экрана.",
                                   NSScreenCaptureUsageDescription="Liveshot записывает выбранный экран или область по вашей команде.",
                                   CFBundleShortVersionString=version,
                                   LSMinimumSystemVersion="14.0", LSUIElement=True), stream)
            subprocess.run(["codesign", "--force", "--sign", "-", str(app)], check=True)
            archive = dist / (stem + ".zip")
            subprocess.run(["ditto", "-c", "-k", "--keepParent", str(app), str(archive)], check=True)
        elif windows:
            archive = dist / (stem + ".zip")
            with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as out:
                out.write(binary, "liveshot.exe")
                for name, source in notices.items():
                    out.write(source, name)
        else:
            archive = dist / (stem + ".tar.gz")
            entry = ROOT / "packaging/io.github.Vlad1slav1vanov.Liveshot.desktop"
            with tarfile.open(archive, "w:gz") as out:
                out.add(binary, "bin/liveshot")
                for name, source in notices.items():
                    out.add(source, f"share/doc/liveshot/{name}")
                out.add(entry, "share/applications/" + entry.name)
                out.add(icons / "liveshot.png",
                        f"share/icons/hicolor/256x256/apps/{entry.stem}.png")
    return archive


if __name__ == "__main__":
    main()
