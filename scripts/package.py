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


def output(*args):
    return subprocess.check_output(args, text=True).strip()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", help="Rust target triple (defaults to host)")
    args = parser.parse_args()
    root = Path(__file__).resolve().parents[1]
    icons = root / "assets/icons"
    notices = {
        "LICENSE-LUCIDE.txt": root / "assets/lucide/LICENSE",
        "LICENSE-FEATHER.txt": root / "assets/lucide/LICENSE-Feather",
    }
    os.chdir(root)
    metadata = json.loads(output("cargo", "metadata", "--no-deps", "--format-version", "1"))
    package = next(p for p in metadata["packages"] if p["name"] == "liveshot")
    host = next(line.split(": ", 1)[1] for line in output("rustc", "-vV").splitlines() if line.startswith("host: "))
    target = args.target or host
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
    dist = root / "dist"
    dist.mkdir(exist_ok=True)
    stem = f"liveshot-{package['version']}-{target}"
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
                                   CFBundleVersion=package["version"],
                                   NSMicrophoneUsageDescription="Liveshot использует микрофон, когда он выбран для записи экрана.",
                                   NSScreenCaptureUsageDescription="Liveshot записывает выбранный экран или область по вашей команде.",
                                   CFBundleShortVersionString=package["version"],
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
            entry = root / "packaging/io.github.Vlad1slav1vanov.Liveshot.desktop"
            with tarfile.open(archive, "w:gz") as out:
                out.add(binary, "bin/liveshot")
                for name, source in notices.items():
                    out.add(source, f"share/doc/liveshot/{name}")
                out.add(entry, "share/applications/" + entry.name)
                out.add(icons / "liveshot.png",
                        f"share/icons/hicolor/256x256/apps/{entry.stem}.png")
    print(archive)


if __name__ == "__main__":
    main()
