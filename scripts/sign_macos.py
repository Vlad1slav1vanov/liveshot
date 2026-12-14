"""Sign and notarize the previously verified macOS payload from the tagged run."""
import argparse
from base64 import b64decode
from contextlib import contextmanager
import json
import os
from pathlib import Path
import secrets
import shutil
import subprocess
import tempfile

import macos_package
from package import output, pack_portable
from release import target_reports, validate_tag
from targets import INSTALLER, PORTABLE, ROOT, TARGETS, version
from verify_package import inspect, unpack, verify_set

SIGNING_INPUTS = (
    "MACOS_CERTIFICATES_P12", "MACOS_CERTIFICATES_PASSWORD", "MACOS_APP_IDENTITY", "MACOS_INSTALLER_IDENTITY",
    "APPLE_NOTARY_KEY_P8", "APPLE_NOTARY_KEY_ID", "APPLE_NOTARY_ISSUER",
)


def signing_inputs():
    missing = [name for name in SIGNING_INPUTS if not os.environ.get(name)]
    if missing:
        raise ValueError(f"Missing macOS signing or notarization inputs: {', '.join(missing)}")
    return {name: os.environ[name] for name in SIGNING_INPUTS}


def security(command, *args):
    result = subprocess.run(["security", command, *args], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    if result.returncode:
        raise RuntimeError(f"security {command} failed ({result.returncode})")


@contextmanager
def temporary_keychain(directory, inputs):
    certificate = directory / "developer-id.p12"
    certificate.write_bytes(b64decode(inputs["MACOS_CERTIFICATES_P12"], validate=True))
    keychain = directory / "release.keychain-db"
    password = secrets.token_hex(24)
    security("create-keychain", "-p", password, keychain)
    try:
        security("set-keychain-settings", "-lut", "7200", keychain)
        security("unlock-keychain", "-p", password, keychain)
        security("import", certificate, "-k", keychain, "-f", "pkcs12",
                 "-P", inputs["MACOS_CERTIFICATES_PASSWORD"], "-T", "/usr/bin/codesign", "-T", "/usr/bin/productbuild")
        security("set-key-partition-list", "-S", "apple-tool:,apple:", "-s", "-k", password, keychain)
        yield keychain
    finally:
        security("delete-keychain", keychain)


def notarize(artifact, credentials):
    result = subprocess.check_output(["xcrun", "notarytool", "submit", artifact, *credentials,
                                      "--wait", "--timeout", "25m", "--output-format", "json"], timeout=1600)
    submission = json.loads(result)
    if submission.get("status") != "Accepted":
        if submission.get("id"):
            subprocess.run(["xcrun", "notarytool", "log", submission["id"], *credentials], check=False, timeout=60)
        raise ValueError(f"Apple notarization returned {submission.get('status')!r} for {artifact.name}")


def sign(source, destination, target, number, commit):
    inputs = signing_inputs()
    if destination.exists():
        raise FileExistsError(destination)
    target_reports(source, target, number, commit)
    with tempfile.TemporaryDirectory() as tmp:
        workspace = Path(tmp)
        stage = workspace / "payload"
        stage.mkdir()
        portable_name = target.filename(number, PORTABLE)
        unpack(source / portable_name, stage)
        inspect(stage, target, number)
        app = stage / macos_package.APP_NAME

        key = workspace / "notary.p8"
        key.write_bytes(b64decode(inputs["APPLE_NOTARY_KEY_P8"], validate=True))
        credentials = ["--key", key, "--key-id", inputs["APPLE_NOTARY_KEY_ID"],
                       "--issuer", inputs["APPLE_NOTARY_ISSUER"]]
        signed = workspace / "signed"
        signed.mkdir()
        with temporary_keychain(workspace, inputs) as keychain:
            subprocess.run(["codesign", "--force", "--options", "runtime", "--timestamp", "--keychain", keychain,
                            "--sign", inputs["MACOS_APP_IDENTITY"], "--entitlements",
                            ROOT / "packaging/macos-release.entitlements", app], check=True)
            submission = workspace / "notary.zip"
            pack_portable(stage, submission, target.triple)
            notarize(submission, credentials)
            subprocess.run(["xcrun", "stapler", "staple", app], check=True)
            pack_portable(stage, signed / portable_name, target.triple)

            installer = signed / target.filename(number, INSTALLER)
            macos_package.build_installer(stage, installer, target.triple, number,
                                          identity=inputs["MACOS_INSTALLER_IDENTITY"], keychain=keychain)

        notarize(installer, credentials)
        subprocess.run(["xcrun", "stapler", "staple", installer], check=True)
        verify_set(signed, target, number, target.kinds, notarized=True)
        shutil.copytree(signed, destination)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("triple", choices=macos_package.ARCHITECTURES)
    parser.add_argument("source", type=Path)
    parser.add_argument("destination", type=Path)
    args = parser.parse_args()
    commit = output("git", "-C", str(ROOT), "rev-parse", "HEAD")
    if os.environ.get("GITHUB_REF_TYPE") != "tag" or os.environ.get("GITHUB_SHA") != commit:
        parser.error("The checkout must match the release workflow's tag revision")
    number = version()
    validate_tag(os.environ["GITHUB_REF_NAME"], number, commit)
    sign(args.source, args.destination, TARGETS[args.triple], number, commit)


if __name__ == "__main__":
    main()
