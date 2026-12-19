"""Build and inspect a Liveshot disk image on macOS."""
from pathlib import Path
import plistlib
import shutil
import subprocess
import tempfile

from targets import APP_ID, ROOT

APP_NAME = "Liveshot.app"
MINIMUM_OS = "14.0"
ARCHITECTURES = {"aarch64-apple-darwin": "arm64", "x86_64-apple-darwin": "x86_64"}
README = ROOT / "packaging/macos-README.txt"


def build_dmg(stage, destination):
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        # Preserve bundle metadata, including a stapled ticket in Developer ID builds.
        subprocess.run(["ditto", stage / APP_NAME, root / APP_NAME], check=True)
        (root / "Applications").symlink_to("/Applications", target_is_directory=True)
        shutil.copyfile(README, root / "README.txt")
        subprocess.run(["hdiutil", "create", "-volname", "Liveshot", "-fs", "HFS+",
                        "-srcfolder", root, "-format", "UDZO", "-ov", destination], check=True)


def copy_from_dmg(archive, directory):
    info = plistlib.loads(subprocess.check_output(["hdiutil", "imageinfo", "-plist", archive]))
    if info.get("Format") != "UDZO":
        raise ValueError(f"{archive.name}: expected a read-only UDZO disk image")

    # A private mount point avoids collisions with images the user already has open.
    mount = directory.resolve() / "volume"
    result = subprocess.check_output(["hdiutil", "attach", "-readonly", "-verify", "-nobrowse",
                                      "-noautoopen", "-plist", "-mountpoint", mount, archive])
    try:
        entities = plistlib.loads(result)["system-entities"]
        volumes = [Path(e["mount-point"]) for e in entities if "mount-point" in e]
        if volumes != [mount]:
            raise ValueError(f"{archive.name}: unexpected disk image mount points")
        app = mount / APP_NAME
        link = mount / "Applications"
        instructions = mount / "README.txt"
        if app.is_symlink() or not app.is_dir():
            raise ValueError(f"{archive.name}: expected {APP_NAME} directory")
        if not link.is_symlink() or link.readlink() != Path("/Applications"):
            raise ValueError(f"{archive.name}: expected Applications link to /Applications")
        if (instructions.is_symlink() or not instructions.is_file()
                or instructions.read_bytes() != README.read_bytes()):
            raise ValueError(f"{archive.name}: missing or modified README.txt")
        subprocess.run(["ditto", app, directory / APP_NAME], check=True)
    finally:
        subprocess.run(["hdiutil", "detach", "-quiet", mount], check=True)


def signature_details(path):
    result = subprocess.run(["codesign", "--display", "--verbose=4", path],
                            stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    if result.returncode and result.stdout.strip().endswith(": code object is not signed at all"):
        return "unsigned", result.stdout
    result.check_returncode()
    lines = result.stdout.splitlines()
    if "Signature=adhoc" in lines:
        return "ad-hoc", result.stdout
    if any(line.startswith("Authority=Developer ID Application:") for line in lines):
        subprocess.run(["codesign", "--verify", "--strict", "-R=anchor apple generic", path], check=True)
        return "developer-id-application", result.stdout
    raise ValueError(f"{path}: unrecognized signing identity")


def verify_signing(app, image, *, notarized):
    app_signing, details = signature_details(app)
    container = "not-applicable" if image is None else signature_details(image)[0]
    if notarized:
        if app_signing != "developer-id-application" or "(runtime)" not in details:
            raise ValueError(f"{app}: expected a hardened Developer ID Application signature")
        if image is not None and container != "developer-id-application":
            raise ValueError(f"{image}: expected Developer ID Application signature")
        entitlements = subprocess.check_output(["codesign", "--display", "--entitlements", "-", app])
        if plistlib.loads(entitlements).get("com.apple.security.device.audio-input") is not True:
            raise ValueError(f"{app}: missing the audio input entitlement")
        subprocess.run(["xcrun", "stapler", "validate", image or app], check=True)
    else:
        if app_signing != "ad-hoc":
            raise ValueError(f"{app}: expected an ad hoc signature")
        if image is not None and container != "unsigned":
            raise ValueError(f"{image}: expected an unsigned image")
    return {"signing": "developer-id-notarized" if notarized else "ad-hoc",
            "app_signing": app_signing, "container_signing": container, "notarized": notarized}
