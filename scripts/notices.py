"""Refresh with python3 scripts/notices.py --write after reviewing Cargo.lock changes."""
import argparse
from collections import defaultdict
from hashlib import sha256
import os
from pathlib import Path
import subprocess
import tarfile
import tomllib

from targets import ROOT, TARGETS

FILE = ROOT / "THIRD_PARTY_NOTICES.md"
CACHE = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")) / "registry/cache"
LOCAL_WINDOWS = ("x86_64-pc-windows-gnu", "x86_64-pc-windows-gnullvm")
REVIEWED = {
    "MIT", "Apache-2.0", "MIT/Apache-2.0", "Apache-2.0/MIT", "ISC", "Unlicense",
    "BSD-2-Clause", "BSD-3-Clause", "Zlib", "Unicode-3.0", "Unlicense OR MIT",
    "MIT OR Apache-2.0", "Apache-2.0 OR MIT", "Apache-2.0 AND MIT",
    "0BSD OR MIT OR Apache-2.0", "BSD-2-Clause OR Apache-2.0 OR MIT",
    "Zlib OR Apache-2.0 OR MIT", "MIT OR Apache-2.0 OR Zlib", "MIT OR Zlib OR Apache-2.0",
    "(MIT OR Apache-2.0) AND Unicode-3.0",
    "Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT",
}
SOURCE = "option-ext-0.2.0"


def dependencies(triple):
    tree = subprocess.check_output([
        "cargo", "tree", "--locked", "--target", triple, "--edges", "normal,no-proc-macro",
        "--prefix", "none", "--format", "{p}|{l}",
    ], cwd=ROOT, encoding="utf-8")
    for line in tree.splitlines()[1:]:
        package, license_id = line.removesuffix(" (*)").split("|")
        name, version = package.split()
        key = f"{name}-{version.removeprefix('v')}"
        if (key, license_id) not in {(SOURCE, "MPL-2.0"), ("self_cell-1.3.0", "Apache-2.0 OR GPL-2.0-only")}:
            if license_id not in REVIEWED:
                raise ValueError(f"{key}: review license {license_id!r}")
        yield key, license_id


def checksums():
    packages = tomllib.loads((ROOT / "Cargo.lock").read_text(encoding="utf-8"))["package"]
    return {f"{p['name']}-{p['version']}": p["checksum"] for p in packages if "checksum" in p}


def crate(key, checksum):
    for path in CACHE.glob(f"*/{key}.crate"):
        if sha256(path.read_bytes()).hexdigest() == checksum:
            return path
    raise ValueError(f"{key}: missing crate or checksum mismatch against Cargo.lock")


def source_archive():
    path = crate(SOURCE, checksums()[SOURCE])
    with tarfile.open(path) as archive:
        for item in ("LICENSE.txt", "src/lib.rs", "src/impl.rs"):
            if not archive.getmember(f"{SOURCE}/{item}").size:
                raise ValueError(f"{SOURCE}: missing {item}")
    return path


def texts(path):
    with tarfile.open(path) as archive:
        for member in archive:
            name = Path(member.name).name.lower()
            if not member.isfile() or not name.startswith(
                ("license", "licence", "copyright", "authors", "notice", "copying", "unlicense")
            ):
                continue
            if name == "license-gplv2":  # self_cell is distributed under Apache-2.0.
                continue
            data = archive.extractfile(member).read().decode("utf-8-sig")
            yield "\n".join(line.rstrip() for line in data.splitlines()).strip()


def render(packages):
    sums = checksums()
    groups = defaultdict(list)
    for key, license_id in sorted(packages.items()):
        files = set(texts(crate(key, sums[key])))
        # These crates refer to the workspace license outside the published crate.
        if not files and key.startswith(("objc2-", "objc-sys-", "block2-", "dispatch2-", "dispatch-")):
            files.add((ROOT / "packaging/objc-MIT.txt").read_text(encoding="utf-8").strip())
        if not files or "" in files:
            raise ValueError(f"{key}: missing license text")
        for data in sorted(files):
            groups[data].append(f"{key} ({license_id})")
    parts = [f"""# Third-party notices

Liveshot's MIT license covers its own code. The notices below cover the union
of dependencies for the five release targets and the local Windows GNU variants.
Some components are specific to one platform. Identical notices appear once.
For self_cell we use Apache-2.0. For the Objective-C bindings and dispatch we use
MIT (Steven Sheldon, Mads Marquart and contributors). See the [objc2 license](https://github.com/madsmtm/objc2/blob/d7d2fa23ceaa5e6096c923b081040e5d81b3b9df/LICENSE.md).

The unmodified MPL-2.0 source and license for option-ext are in
`{SOURCE}.crate` (a gzip-compressed tar archive beside this file in the package).
The Rust standard library notices are in `COPYRIGHT-library.html`.
The native bridges in this repository are part of Liveshot. Platform frameworks,
desktop portals and GStreamer are supplied by the operating system.

To refresh, review changed packages and licensing terms, run
`python3 scripts/notices.py --write`, inspect the diff and run
`python3 scripts/notices.py`. Check bundled resources and native code separately."""]
    for name in ("LICENSE", "LICENSE-Feather"):
        data = (ROOT / "assets/lucide" / name).read_text(encoding="utf-8").strip()
        parts.append(f"## Lucide 0.468.0 — {name}\n\n````text\n{data}\n````")
    for data, labels in groups.items():
        parts.append("## " + ", ".join(labels) + "\n\n````text\n" + data + "\n````")
    return "\n\n".join(parts) + "\n"


def verify(expected, actual):
    if actual != expected:
        missing = [line for line in expected.splitlines() if line.startswith("## ") and line not in actual]
        raise ValueError("Review THIRD_PARTY_NOTICES.md and regenerate. " + " ".join(missing)[:500])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--write", action="store_true")
    args = parser.parse_args()
    packages = {}
    for triple in (*TARGETS, *LOCAL_WINDOWS):
        packages.update(dependencies(triple))
    generated = render(packages)
    if args.write:
        FILE.write_text(generated, encoding="utf-8", newline="\n")
    else:
        verify(generated, FILE.read_text(encoding="utf-8"))
    print(f"Checked {len(packages)} crates")
