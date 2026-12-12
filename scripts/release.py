"""Assemble one CI run or create a draft for its existing tag."""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import shutil
import subprocess

from targets import ROOT, TARGETS, version

SUMS = "SHA256SUMS.txt"


def notes(changelog, number):
    sections = re.split(r"^## (.+)$", changelog, flags=re.MULTILINE)
    matches = [body for title, body in zip(sections[1::2], sections[2::2]) if title.strip() == number]
    if len(matches) != 1:
        raise ValueError(f"Expected one changelog section for {number}")
    body = matches[0].strip()
    for language in ("English", "Русский"):
        translation = re.findall(rf"^### {language}$([\s\S]*?)(?=^### |\Z)", body, re.MULTILINE)
        if len(translation) != 1 or not translation[0].strip():
            raise ValueError(f"Missing or duplicate {language} notes")
    return body + "\n"


def info(number):
    return notes((ROOT / "CHANGELOG.md").read_text(encoding="utf-8"), number)


def validate_tag(tag, number, commit):
    if not re.fullmatch(r"v[0-9]+\.[0-9]+\.[0-9]+", tag) or tag != "v" + number:
        raise ValueError(f"{tag}: expected v{number} with three numeric components")
    ref = f"refs/tags/{tag}"
    remote = subprocess.check_output(
        ["git", "ls-remote", "--tags", "origin", ref, ref + "^{}"], encoding="utf-8"
    )
    refs = {name: sha for sha, name in (line.split() for line in remote.splitlines())}
    if refs.get(ref + "^{}", refs.get(ref)) != commit:
        raise ValueError(f"{tag} does not point to {commit}")


def digest(path):
    return sha256(path.read_bytes()).hexdigest()


def exact(directory, expected):
    names = {path.name for path in directory.iterdir()}
    if names != expected:
        raise ValueError(f"{directory}: missing {expected - names}, unexpected {names - expected}")


def checksums(files):
    return "".join(f"{digest(path)}  {path.name}\n" for path in sorted(files, key=lambda p: p.name))


def verify_bundle(bundle, number, commit):
    assets = bundle / "assets"
    names = {target.filename(number) for target in TARGETS.values()}
    exact(assets, names | {SUMS})
    files = [assets / name for name in sorted(names)]
    if (assets / SUMS).read_bytes() != checksums(files).encode():
        raise ValueError("Invalid archive or SHA256SUMS.txt")
    if (bundle / "commit.txt").read_text().strip() != commit:
        raise ValueError("Wrong revision")
    if (bundle / "notes.md").read_text(encoding="utf-8") != info(number):
        raise ValueError("Release notes do not match changelog")
    return [*files, assets / SUMS]


def assemble(packages, bundle, number, commit):
    exact(packages, {"package-" + triple for triple in TARGETS})
    sources = []
    for triple, target in TARGETS.items():
        folder = packages / ("package-" + triple)
        name = target.filename(number)
        exact(folder, {name, "report.json"})
        report = json.loads((folder / "report.json").read_text(encoding="utf-8"))
        archive = folder / name
        expected = {"target": triple, "version": number, "commit": commit,
                    "filename": name, "sha256": digest(archive)}
        for field, value in expected.items():
            if report.get(field) != value:
                raise ValueError(f"{triple}: incorrect {field}")
        sources.append(archive)

    notes_text = info(number)
    bundle.mkdir()
    assets = bundle / "assets"
    assets.mkdir()
    for path in sources:
        shutil.copyfile(path, assets / path.name)
    (assets / SUMS).write_bytes(checksums(sources).encode())
    (bundle / "notes.md").write_text(notes_text, encoding="utf-8")
    (bundle / "commit.txt").write_text(commit + "\n")
    verify_bundle(bundle, number, commit)
    print((assets / SUMS).read_text())


def existing(tag):
    data = subprocess.check_output(
        ["gh", "api", "--paginate", "--slurp", "repos/{owner}/{repo}/releases?per_page=100"]
    )
    return next((r for page in json.loads(data) for r in page if r["tag_name"] == tag), None)


def check_upload(release, files):
    if not release or not release["draft"] or not release["prerelease"]:
        raise ValueError("Expected a pre-release draft")
    expected = {p.name: "sha256:" + digest(p) for p in files}
    actual = {a["name"]: a.get("digest") for a in release["assets"] if a["state"] == "uploaded"}
    wrong = [name for name, value in expected.items() if actual.get(name) != value]
    unexpected = [a["name"] for a in release["assets"] if a["name"] not in expected]
    if wrong or unexpected or len(release["assets"]) != len(expected):
        raise ValueError(f"Check draft. Missing or changed: {wrong}. Unexpected: {unexpected}")


def draft(bundle, tag, number, commit):
    files = verify_bundle(bundle, number, commit)
    if existing(tag) is not None:
        raise ValueError(f"Draft or release already exists for {tag}. Review its assets manually.")
    validate_tag(tag, number, commit)
    subprocess.run(["gh", "release", "create", tag, "--verify-tag", "--draft", "--prerelease",
                    "--title", f"Liveshot {tag}", "--notes-file", bundle / "notes.md"], check=True)
    try:
        subprocess.run(["gh", "release", "upload", tag, *files], check=True)
    finally:
        check_upload(existing(tag), files)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="action", required=True)
    commands.add_parser("check-tag")
    assemble_cmd = commands.add_parser("assemble")
    assemble_cmd.add_argument("packages", type=Path)
    assemble_cmd.add_argument("bundle", type=Path)
    commands.add_parser("draft").add_argument("bundle", type=Path)
    args = parser.parse_args()
    number = version()
    commit = subprocess.check_output(["git", "rev-parse", "HEAD"], encoding="utf-8").strip()
    if os.environ.get("GITHUB_SHA", commit) != commit:
        parser.error("Checkout does not match the workflow revision")
    if args.action == "assemble":
        assemble(args.packages, args.bundle, number, commit)
        return
    if os.environ.get("GITHUB_REF_TYPE") != "tag":
        parser.error("Only run this command for a tag")
    tag = os.environ["GITHUB_REF_NAME"]
    if args.action == "check-tag":
        validate_tag(tag, number, commit)
        info(number)
    else:
        draft(args.bundle, tag, number, commit)


if __name__ == "__main__":
    main()
