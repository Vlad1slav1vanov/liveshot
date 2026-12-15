"""Build the portable package and any installer for this host."""
import argparse
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import tempfile

from targets import INSTALLER, ROOT, TARGETS


def build(system):
    if {"Windows": "windows", "Linux": "linux", "Darwin": "macos"}.get(platform.system()) != system:
        raise ValueError(f"Run the {system} build on {system} with its native build tools.")
    info = subprocess.check_output(["rustc", "-vV"], cwd=ROOT, text=True)
    triple = next((line.removeprefix("host: ") for line in info.splitlines()
                   if line.startswith("host: ")), "")
    target = TARGETS.get(triple)
    if target is None or target.system != system:
        raise ValueError(f"Unsupported Rust host {triple!r}. Select a native toolchain from scripts/targets.py.")
    if target.installer_suffix == ".exe" and not shutil.which(os.environ.get("ISCC", "ISCC.exe")):
        raise ValueError("Install Inno Setup 6.7.4 and put ISCC.exe on PATH or set ISCC to its full path.")

    dist = ROOT / "dist"
    dist.mkdir(exist_ok=True)
    output = Path(tempfile.mkdtemp(prefix=f"native-{triple}-", dir=dist))
    command = [sys.executable, str(ROOT / "scripts/package.py"), "--stage", str(output / "packages")]
    if INSTALLER in target.kinds:
        command.append("--with-installer")
    try:
        subprocess.run(command, cwd=ROOT, check=True)
    except (OSError, subprocess.CalledProcessError):
        shutil.rmtree(output)
        raise


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("system", choices=("windows", "linux", "macos"))
    args = parser.parse_args()
    try:
        build(args.system)
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        parser.exit(1, f"Build failed: {error}\n")


if __name__ == "__main__":
    main()
