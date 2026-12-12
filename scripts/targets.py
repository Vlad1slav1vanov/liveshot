"""Shared release matrix. Local package names still use the full Rust target."""
from dataclasses import dataclass
import json
from pathlib import Path
import tomllib

ROOT = Path(__file__).resolve().parents[1]


def version():
    return tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["package"]["version"]


@dataclass(frozen=True)
class Target:
    triple: str
    runner: str
    container: str = ""

    @property
    def system(self):
        return self.runner.split("-")[0].replace("ubuntu", "linux")

    @property
    def suffix(self):
        return ".tar.gz" if self.system == "linux" else ".zip"

    def filename(self, number):
        arch = {"aarch64": "arm64", "x86_64": "x64"}[self.triple.split("-")[0]]
        return f"liveshot-{number}-{self.system}-{arch}{self.suffix}"


TARGETS = {t.triple: t for t in (
    Target("x86_64-pc-windows-msvc", "windows-2025"),
    Target("aarch64-apple-darwin", "macos-26"),
    Target("x86_64-apple-darwin", "macos-26-intel"),
    Target("x86_64-unknown-linux-gnu", "ubuntu-24.04", "debian:12-slim"),
    Target("aarch64-unknown-linux-gnu", "ubuntu-24.04-arm", "debian:12-slim"),
)}


if __name__ == "__main__":
    print(json.dumps({"include": [vars(t) for t in TARGETS.values()]}))
