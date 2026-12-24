"""Shared release matrix. Local package names still use the full Rust target."""
import argparse
from dataclasses import dataclass
import json
from pathlib import Path
import tomllib

ROOT = Path(__file__).resolve().parents[1]
APP_ID = "io.github.Vlad1slav1vanov.Liveshot"
PORTABLE = "portable"
INSTALLER = "installer"


def report_name(kind):
    return f"report-{kind}.json"


def version(manifest=ROOT / "Cargo.toml"):
    return tomllib.loads(manifest.read_text(encoding="utf-8"))["package"]["version"]


@dataclass(frozen=True)
class Target:
    triple: str
    runner: str
    container: str = ""
    installer_suffix: str = ""

    @property
    def system(self):
        return self.runner.split("-")[0].replace("ubuntu", "linux")

    @property
    def suffix(self):
        return ".tar.gz" if self.system == "linux" else ".zip"

    @property
    def kinds(self):
        return (PORTABLE, INSTALLER) if self.installer_suffix else (PORTABLE,)

    def filename(self, number, kind=PORTABLE):
        if kind not in self.kinds:
            raise ValueError(f"Unsupported package type {kind!r} for {self.triple}")
        arch = {"aarch64": "arm64", "x86_64": "x64"}[self.triple.split("-")[0]]
        # Windows x64 keeps its published Portable name after retiring setup.
        kind_suffix = f"-{kind}" if self.system == "macos" or (self.system == "windows" and arch == "x64") else ""
        extension = self.installer_suffix if kind == INSTALLER else self.suffix
        return f"liveshot-{number}-{self.system}-{arch}{kind_suffix}{extension}"


TARGETS = {t.triple: t for t in (
    Target("x86_64-pc-windows-msvc", "windows-2025"),
    Target("aarch64-pc-windows-msvc", "windows-11-arm"),
    Target("aarch64-apple-darwin", "macos-26", installer_suffix=".dmg"),
    Target("x86_64-apple-darwin", "macos-26-intel", installer_suffix=".dmg"),
    Target("x86_64-unknown-linux-gnu", "ubuntu-24.04", "debian:12-slim"),
    Target("aarch64-unknown-linux-gnu", "ubuntu-24.04-arm", "debian:12-slim"),
)}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--macos", action="store_true", help="Output only the macOS matrix")
    args = parser.parse_args()
    print(json.dumps({"include": [vars(t) for t in TARGETS.values() if not args.macos or t.system == "macos"]}))
