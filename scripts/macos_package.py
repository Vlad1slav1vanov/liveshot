"""Build and inspect the macOS Installer product for a staged app bundle."""
from pathlib import Path
import plistlib
import subprocess
import tempfile
from xml.etree import ElementTree

from targets import APP_ID

APP_NAME = "Liveshot.app"
INSTALL_LOCATION = "/Applications"
MINIMUM_OS = "14.0"
PACKAGE_ID = APP_ID + ".installer"
COMPONENT_NAME = "LiveshotComponent.pkg"
ARCHITECTURES = {"aarch64-apple-darwin": "arm64", "x86_64-apple-darwin": "x86_64"}


def build_installer(stage, destination, triple, number, *, identity=None, keychain=None):
    with tempfile.TemporaryDirectory() as tmp:
        build = Path(tmp)
        component_plist = build / "component.plist"
        component_plist.write_bytes(plistlib.dumps([{
            "RootRelativeBundlePath": APP_NAME,
            "BundleIsRelocatable": False,
            "BundleHasStrictIdentifier": True,
            "BundleIsVersionChecked": True,
            "BundleOverwriteAction": "upgrade",
        }]))
        component = build / COMPONENT_NAME
        subprocess.run(["pkgbuild", "--root", stage, "--component-plist", component_plist,
                        "--identifier", PACKAGE_ID, "--install-location", INSTALL_LOCATION,
                        "--version", number, component], check=True)

        requirements = build / "requirements.plist"
        requirements.write_bytes(plistlib.dumps({"os": [MINIMUM_OS], "arch": [ARCHITECTURES[triple]]}))
        distribution = build / "Distribution"
        subprocess.run(["productbuild", "--synthesize", "--product", requirements,
                        "--package", component, distribution], check=True)
        xml = ElementTree.parse(distribution)
        root = xml.getroot()
        root.insert(0, ElementTree.Element("title"))
        root[0].text = "Liveshot"
        package = ElementTree.SubElement(root, "pkg-ref", {"id": PACKAGE_ID})
        close = ElementTree.SubElement(package, "must-close")
        ElementTree.SubElement(close, "app", {"id": APP_ID})
        xml.write(distribution, encoding="UTF-8", xml_declaration=True)

        command = ["productbuild", "--distribution", distribution, "--package-path", build]
        if identity:
            command.extend(["--sign", identity, "--timestamp"])
        if keychain:
            command.extend(["--keychain", keychain])
        subprocess.run([*command, destination], check=True)


def expand_installer(archive, directory, triple, number):
    subprocess.run(["pkgutil", "--expand-full", archive, directory], check=True)
    component = directory / COMPONENT_NAME
    info = ElementTree.parse(component / "PackageInfo").getroot()
    expected = {"identifier": PACKAGE_ID, "version": number, "install-location": INSTALL_LOCATION}
    for field, value in expected.items():
        if info.get(field) != value:
            raise ValueError(f"{archive.name}: expected package {field} {value!r}, found {info.get(field)!r}")
    distribution = ElementTree.parse(directory / "Distribution")
    options = distribution.find("options")
    minimum = distribution.find(".//allowed-os-versions/os-version")
    if options is None or options.get("hostArchitectures") != ARCHITECTURES[triple]:
        raise ValueError(f"{archive.name}: expected installer architecture {ARCHITECTURES[triple]}")
    if minimum is None or minimum.get("min") != MINIMUM_OS:
        raise ValueError(f"{archive.name}: expected minimum macOS {MINIMUM_OS}")
    return component / "Payload"


def verify_notarization(app, installer=None):
    signature = subprocess.check_output(["codesign", "--display", "--verbose=4", app],
                                        stderr=subprocess.STDOUT, text=True)
    if "Authority=Developer ID Application:" not in signature or "(runtime)" not in signature:
        raise ValueError(f"{app}: expected a hardened Developer ID Application signature")
    entitlements = subprocess.check_output(["codesign", "--display", "--entitlements", "-", app])
    if plistlib.loads(entitlements).get("com.apple.security.device.audio-input") is not True:
        raise ValueError(f"{app}: missing the audio input entitlement")
    if installer is None:
        subprocess.run(["xcrun", "stapler", "validate", app], check=True)
    else:
        signature = subprocess.check_output(["pkgutil", "--check-signature", installer], text=True)
        if "Developer ID Installer:" not in signature:
            raise ValueError(f"{installer}: expected a trusted Developer ID Installer signature")
        subprocess.run(["xcrun", "stapler", "validate", installer], check=True)
