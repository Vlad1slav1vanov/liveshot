"""Check the local Markdown links and download tables used by both guides."""
import re
import unittest
from urllib.parse import unquote

from targets import ROOT, TARGETS


WINDOWS_PACKAGES = {
    "Windows x64": TARGETS["x86_64-pc-windows-msvc"].filename("V"),
    "Windows 11 ARM64": TARGETS["aarch64-pc-windows-msvc"].filename("V"),
}


def check_links(path, text):
    for url in re.findall(r"\]\(([^)]+)\)", text):
        if "://" in url:
            continue
        file, _, fragment = unquote(url).partition("#")
        dest = path.parent / file if file else path
        if not dest.is_file():
            raise ValueError(f"{path}: missing {url}")
        if re.fullmatch(r"L\d+(-L\d+)?", fragment):
            last = int(fragment.split("L")[-1])
            if not 1 <= last <= len(dest.read_bytes().splitlines()):
                raise ValueError(f"{path}: missing line {url}")
        elif fragment:
            headings = re.findall(r"^#+ (.+)$", dest.read_text(encoding="utf-8"), re.MULTILINE)
            anchors = {re.sub(r"[^\w -]", "", h.lower()).replace(" ", "-") for h in headings}
            if fragment not in anchors:
                raise ValueError(f"{path}: missing anchor {url}")


def check_table(text):
    expected = [tuple(f"`{t.filename('V', kind).removeprefix('liveshot-V-')}`" for kind in t.kinds)
                for t in TARGETS.values()]
    actual = re.findall(r"^\|[^|\n]+\| (`[a-z0-9-]+\.(?:zip|tar\.gz)`) \| (`[a-z0-9-]+\.[a-z]+`|—) \|$",
                        text, re.MULTILINE)
    actual = [tuple(cell for cell in row if cell != "—") for row in actual]
    if sorted(expected) != sorted(actual):
        raise ValueError(f"Download table differs from release matrix: {actual}")


class DocumentationTests(unittest.TestCase):
    def test_links_and_downloads(self):
        for name, other, guide, dev in (
            ("README.md", "README.ru.md", "docs/usage.md", "docs/development.md"),
            ("README.ru.md", "README.md", "docs/usage.ru.md", "docs/development.ru.md"),
        ):
            path = ROOT / name
            text = path.read_text(encoding="utf-8")
            check_links(path, text)
            check_table(text)
            for url in (other, guide, dev, "docs/capture-ui/editor.png", "LICENSE",
                        "THIRD_PARTY_NOTICES.md", "https://github.com/Vlad1slav1vanov/liveshot/releases"):
                self.assertIn(f"]({url})", text)
            self.assertIn(f"]({(ROOT / dev).name})", (ROOT / guide).read_text(encoding="utf-8"))
            development = (ROOT / dev).read_text(encoding="utf-8")
            for command in ("git clone ", "cargo run --locked -- settings", "cargo build --release --locked",
                            "scripts/build-all.sh", "scripts/build-windows.ps1",
                            "scripts/build-linux.sh", "scripts/build-macos.sh"):
                self.assertIn(command, development.replace("\\", "/"))
            self.assertNotIn("/releases/latest", text)
            self.assertNotIn("/releases/download/", text)
        for path in (ROOT / "docs").glob("*.md"):
            check_links(path, path.read_text(encoding="utf-8"))

    def test_bad_anchor(self):
        path = ROOT / "README.md"
        with self.assertRaisesRegex(ValueError, "missing anchor"):
            check_links(path, "[demo](#no-such-section)")

    def test_windows_portable_links_and_downloads(self):
        for suffix, migration, pin in (
            ("", "switch-to-windows-portable", "pin-liveshot-to-the-taskbar"),
            (".ru", "переход-на-windows-portable", "как-закрепить-liveshot-на-панели-задач"),
        ):
            with self.subTest(language=suffix or "en"):
                readme = ROOT / f"README{suffix}.md"
                text = readme.read_text(encoding="utf-8")
                guide = f"docs/usage{suffix}.md"
                self.assertIn(f"]({guide}#{migration})", text)
                # The old installer opens this section on the default branch.
                check_links(readme, f"[pin]({guide}#{pin})")
                usage = (ROOT / guide).read_text(encoding="utf-8")
                for term in ("liveshot.exe", "LICENSES.txt", "ThirdPartyLicenses.zip",
                             "Создать ярлык на рабочем столе", "Автозапуск", "Обновить"):
                    self.assertIn(term, usage)
                for platform, filename in WINDOWS_PACKAGES.items():
                    archive = filename.removeprefix("liveshot-V-")
                    self.assertIn(archive, usage)
                    self.assertIn(f"| {platform} | `{archive}` | — |", text)
                with self.assertRaisesRegex(ValueError, "matrix"):
                    check_table(text.replace("`windows-x64-portable.zip` | —",
                                             "`windows-x64-portable.zip` | `windows-x64-installer.exe`"))

    def test_windows_build_outputs(self):
        for name in ("development.md", "development.ru.md", "releasing.md"):
            with self.subTest(guide=name):
                text = (ROOT / "docs" / name).read_text(encoding="utf-8")
                outputs = re.findall(r"^\| (Windows [^,|]+)(?:, PowerShell)? \| "
                                     r"`[^`]+scripts/build-windows\.ps1` \| `([^`]+)` \|$",
                                     text.replace("\\", "/"), re.MULTILINE)
                self.assertCountEqual(outputs, WINDOWS_PACKAGES.items())
                self.assertNotIn("ISCC", text)
                self.assertNotIn("Inno Setup", text)

    def test_mac_first_launch_in_both_languages(self):
        instructions = (ROOT / "packaging/macos-README.txt").read_text(encoding="utf-8")
        for guide, button in (("usage.md", "Open Anyway"), ("usage.ru.md", "Все равно открыть")):
            with self.subTest(guide=guide):
                text = (ROOT / "docs" / guide).read_text(encoding="utf-8")
                for term in (button, "Liveshot.app", "SHA256SUMS.txt", "Developer ID", "arm64", "x64"):
                    self.assertIn(term, instructions)
                    self.assertIn(term, text)
                self.assertIn("0.2.0", text)
                for target in TARGETS.values():
                    if target.system == "macos":
                        for kind in target.kinds:
                            self.assertIn(target.filename("V", kind).removeprefix("liveshot-V-"), text)

    def test_missing_or_obsolete_mac_installer(self):
        for name in ("README.md", "README.ru.md"):
            text = (ROOT / name).read_text(encoding="utf-8")
            for replacement in ("", "macos-x64-installer.pkg"):
                with self.subTest(name=name, replacement=replacement):
                    with self.assertRaisesRegex(ValueError, "matrix"):
                        check_table(text.replace("macos-x64-installer.dmg", replacement))
