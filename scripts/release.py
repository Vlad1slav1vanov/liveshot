"""Assemble one CI run or create a draft for its existing tag."""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import shutil
import subprocess

from targets import INSTALLER, PORTABLE, ROOT, TARGETS, report_name, version

SUMS = "SHA256SUMS.txt"
REPOSITORY = "Vlad1slav1vanov/liveshot"
AD_HOC = "ad-hoc"
NOTARIZED = "developer-id-notarized"
MACOS_DISTRIBUTIONS = (AD_HOC, NOTARIZED)
SIGNING_LABELS = {
    "unsigned": "Unsigned / Без подписи",
    "authenticode": "Authenticode",
    AD_HOC: "App signed ad hoc / Локальная подпись приложения",
    NOTARIZED: "Developer ID + notarization / Developer ID и нотарификация",
}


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


def release_notes(number, records, repository, changelog=ROOT / "CHANGELOG.md"):
    if not re.fullmatch(r"[A-Za-z0-9._-]+/[A-Za-z0-9._-]+", repository):
        raise ValueError(f"Invalid GitHub repository: {repository}")
    base = f"https://github.com/{repository}/releases/download/v{number}"
    docs = f"https://github.com/{repository}/blob/v{number}/docs"
    lines = [
        notes(changelog.read_text(encoding="utf-8"), number).rstrip(),
        "",
        "### Windows downloads / Загрузки для Windows",
        "",
        "In **Settings → System → About → System type**, check your processor. "
        "Choose `windows-arm64.zip` for Windows 11 on ARM64 or `windows-x64-portable.zip` for x64. "
        "The signature status below applies to `liveshot.exe` inside each ZIP. "
        "Verify the ZIP checksum, extract it to a permanent folder and run `liveshot.exe`. "
        f"Previously used the setup wizard? [Switch to Windows Portable]({docs}/usage.md#switch-to-windows-portable).",
        "",
        "Проверьте тип процессора в разделе **Параметры → Система → О системе → Тип системы**. "
        "Выберите `windows-arm64.zip` для Windows 11 на ARM64 или `windows-x64-portable.zip` для x64. "
        "Статус подписи ниже относится к `liveshot.exe` внутри каждого ZIP. "
        "Сверьте сумму ZIP, распакуйте его в постоянную папку и запустите `liveshot.exe`. "
        f"Пользовались мастером установки? [Переход на Windows Portable]({docs}/usage.ru.md#переход-на-windows-portable).",
        "",
        "### macOS downloads / Загрузки для macOS",
        "",
        "Choose arm64 for Apple silicon or x64 for Intel. Verify SHA-256, open the DMG in Finder, "
        "drag Liveshot.app into Applications, eject the image and launch the installed copy.",
        "",
        "Выберите arm64 для чипа Apple или x64 для Intel. Сверьте SHA-256, откройте DMG в Finder, "
        "перетащите Liveshot.app в «Программы», извлеките образ и запустите установленную копию.",
    ]
    if any(record["signing"] == AD_HOC for record in records):
        lines.extend([
            "",
            "The Mac app in both formats has an ad hoc signature without Developer ID or Apple notarization. "
            f"Gatekeeper may block the [first launch]({docs}/usage.md#first-launch-on-macos).",
            "",
            "Приложение в обоих форматах подписано локально без Developer ID и нотарификации Apple. "
            f"Gatekeeper может заблокировать [первый запуск]({docs}/usage.ru.md#первый-запуск-на-macos).",
        ])
    for kind, title in ((PORTABLE, "Portable"), (INSTALLER, "Installer")):
        lines.extend(["", f"### {title}", ""])
        for record in sorted(records, key=lambda item: item["filename"]):
            if record["kind"] == kind:
                name = record["filename"]
                status = SIGNING_LABELS[record["signing"]]
                if name.endswith(".dmg"):
                    status += (" · Unsigned DMG / Образ без подписи" if record["container_signing"] == "unsigned"
                               else " · Signed DMG / Подписанный образ")
                lines.append(f"- [{name}]({base}/{name}) · {status}")
    lines.extend(["", f"Verify the download against [{SUMS}]({base}/{SUMS}). "
                  "Сверьте скачанный файл с контрольными суммами этого выпуска."])
    return "\n".join(lines) + "\n"


def validate_record(record, archive, target, kind, number, commit, *, macos_distribution):
    expected = {"target": target.triple, "kind": kind, "version": number, "commit": commit,
                "filename": target.filename(number, kind), "sha256": digest(archive)}
    for field, value in expected.items():
        if record.get(field) != value:
            raise ValueError(f"{archive.name}: incorrect {field}")
    payload_hash = record.get("payload_sha256", "")
    if not isinstance(payload_hash, str) or not re.fullmatch(r"[0-9a-f]{64}", payload_hash):
        raise ValueError(f"{archive.name}: invalid payload_sha256")
    signing = record.get("signing")
    if target.system == "macos":
        if macos_distribution not in MACOS_DISTRIBUTIONS:
            raise ValueError(f"Unknown macOS distribution: {macos_distribution!r}")
        notarized = macos_distribution == NOTARIZED
        app = "developer-id-application" if notarized else AD_HOC
        container = "not-applicable" if kind == PORTABLE else (app if notarized else "unsigned")
        if (signing != macos_distribution or record.get("app_signing") != app
                or record.get("container_signing") != container or record.get("notarized") is not notarized):
            raise ValueError(f"{archive.name}: expected {macos_distribution} "
                             f"(app={app}, container={container}, notarized={notarized})")
        return
    if target.system == "windows":
        for field in ("archive_bytes", "executable_bytes", "unpacked_bytes", "saved_bytes"):
            if type(record.get(field)) is not int or record[field] <= 0:
                raise ValueError(f"{archive.name}: invalid {field}")
        if record["archive_bytes"] != archive.stat().st_size:
            raise ValueError(f"{archive.name}: incorrect archive_bytes")
        if record["unpacked_bytes"] <= record["executable_bytes"]:
            raise ValueError(f"{archive.name}: unpacked_bytes must include the EXE and licenses")
        allowed = {"unsigned", "authenticode"}
    else:
        allowed = {"unsigned"}
    if signing not in allowed:
        raise ValueError(f"{archive.name}: unexpected signing status {signing!r}; required {sorted(allowed)}")


def verify_pair(records, triple):
    if len({record["payload_sha256"] for record in records}) != 1:
        raise ValueError(f"{triple}: Portable and Installer contain different executables")


def target_reports(folder, target, number, commit, *, macos_distribution=AD_HOC):
    exact(folder, {name for kind in target.kinds for name in (target.filename(number, kind), report_name(kind))})
    reports = []
    for kind in target.kinds:
        archive = folder / target.filename(number, kind)
        record = json.loads((folder / report_name(kind)).read_bytes())
        validate_record(record, archive, target, kind, number, commit, macos_distribution=macos_distribution)
        reports.append(record)
    verify_pair(reports, target.triple)
    return reports


def verify_bundle(bundle, number, commit, *, macos_distribution=AD_HOC, repository=REPOSITORY,
                  changelog=ROOT / "CHANGELOG.md"):
    assets = bundle / "assets"
    expected = {target.filename(number, kind): (target, kind)
                for target in TARGETS.values() for kind in target.kinds}
    exact(assets, set(expected) | {SUMS})
    files = [assets / name for name in sorted(expected)]
    if (assets / SUMS).read_bytes() != checksums(files).encode():
        raise ValueError("Invalid archive or SHA256SUMS.txt")
    if (bundle / "commit.txt").read_text().strip() != commit:
        raise ValueError("Wrong revision")
    records = json.loads((bundle / "manifest.json").read_bytes())
    if len(records) != len(expected) or {record["filename"] for record in records} != set(expected):
        raise ValueError("Invalid package manifest")
    for record in records:
        name = record["filename"]
        target, kind = expected[name]
        validate_record(record, assets / name, target, kind, number, commit, macos_distribution=macos_distribution)
    for triple in TARGETS:
        verify_pair([record for record in records if record["target"] == triple], triple)
    if (bundle / "notes.md").read_text(encoding="utf-8") != release_notes(number, records, repository, changelog):
        raise ValueError("Release notes do not match changelog and package manifest")
    return [*files, assets / SUMS]


def assemble(packages, bundle, number, commit, *, macos_distribution=AD_HOC, signed=None, repository=REPOSITORY):
    if (macos_distribution == NOTARIZED) != (signed is not None):
        raise ValueError(f"Only {NOTARIZED} requires the --signed directory")
    exact(packages, {"package-" + triple for triple in TARGETS})
    if signed is not None:
        exact(signed, {"signed-" + triple for triple, target in TARGETS.items() if target.system == "macos"})
    sources = []
    records = []
    for triple, target in TARGETS.items():
        folder = (signed / ("signed-" + triple) if signed is not None and target.system == "macos"
                  else packages / ("package-" + triple))
        for record in target_reports(folder, target, number, commit, macos_distribution=macos_distribution):
            records.append(record)
            sources.append(folder / record["filename"])

    notes_text = release_notes(number, records, repository)
    bundle.mkdir()
    assets = bundle / "assets"
    assets.mkdir()
    for path in sources:
        shutil.copyfile(path, assets / path.name)
    (assets / SUMS).write_bytes(checksums(sources).encode())
    (bundle / "manifest.json").write_text(json.dumps(records, indent=2) + "\n", encoding="utf-8")
    (bundle / "notes.md").write_text(notes_text, encoding="utf-8")
    (bundle / "commit.txt").write_text(commit + "\n")
    verify_bundle(bundle, number, commit, macos_distribution=macos_distribution, repository=repository)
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


def draft(bundle, tag, number, commit, *, macos_distribution, repository=REPOSITORY):
    files = verify_bundle(bundle, number, commit, macos_distribution=macos_distribution, repository=repository)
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
    tag_cmd = commands.add_parser("check-tag")
    assemble_cmd = commands.add_parser("assemble")
    assemble_cmd.add_argument("packages", type=Path)
    assemble_cmd.add_argument("bundle", type=Path)
    assemble_cmd.add_argument("--signed", type=Path, help="Use the final notarized macOS artifacts")
    preview_cmd = commands.add_parser("verify-preview", help="Verify a downloaded Check Liveshot bundle")
    preview_cmd.add_argument("bundle", type=Path)
    preview_cmd.add_argument("metadata", type=Path, help="Directory with Cargo.toml and CHANGELOG.md from the run")
    preview_cmd.add_argument("repository")
    preview_cmd.add_argument("revision")
    draft_cmd = commands.add_parser("draft")
    draft_cmd.add_argument("bundle", type=Path)
    for command in (tag_cmd, draft_cmd):
        command.add_argument("--macos-distribution", choices=MACOS_DISTRIBUTIONS, required=True)
    assemble_cmd.add_argument("--macos-distribution", choices=MACOS_DISTRIBUTIONS, default=AD_HOC,
                              help="Expected macOS signing mode (defaults to ad-hoc for preview builds)")
    args = parser.parse_args()
    if args.action == "verify-preview":
        try:
            verify_bundle(args.bundle, version(args.metadata / "Cargo.toml"), args.revision,
                          repository=args.repository, changelog=args.metadata / "CHANGELOG.md")
        except (OSError, ValueError, KeyError) as error:
            parser.exit(1, f"Preview verification failed: {error}\n")
        return
    number = version()
    commit = subprocess.check_output(["git", "rev-parse", "HEAD"], encoding="utf-8").strip()
    if os.environ.get("GITHUB_SHA", commit) != commit:
        parser.error("Checkout does not match the workflow revision")
    if args.action == "assemble":
        assemble(args.packages, args.bundle, number, commit, macos_distribution=args.macos_distribution,
                 signed=args.signed,
                 repository=os.environ.get("GITHUB_REPOSITORY", REPOSITORY))
        return
    if os.environ.get("GITHUB_REF_TYPE") != "tag":
        parser.error("Only run this command for a tag")
    tag = os.environ["GITHUB_REF_NAME"]
    if args.action == "check-tag":
        validate_tag(tag, number, commit)
        info(number)
    else:
        draft(args.bundle, tag, number, commit, macos_distribution=args.macos_distribution,
              repository=os.environ.get("GITHUB_REPOSITORY", REPOSITORY))


if __name__ == "__main__":
    main()
