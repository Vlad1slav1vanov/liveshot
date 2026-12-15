"""Check the local Markdown links and download tables used by both guides."""
import re
import unittest
from urllib.parse import unquote

from targets import ROOT, TARGETS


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
    actual = re.findall(r"^\|[^|\n]+\| (`[a-z0-9-]+\.(?:zip|tar\.gz)`) \| (`[a-z0-9-]+\.(?:pkg|exe)`|—) \|$",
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
            for gif in ("demo-screenshot.gif", "demo-gif-recording.gif", "demo-video-recording.gif"):
                media = f"docs/capture-ui/{gif}"
                self.assertRegex(text, rf"!\[[^\]\n]+\]\({re.escape(media)}\)")
                self.assertEqual((ROOT / media).read_bytes()[:6], b"GIF89a")
        for path in (ROOT / "docs").glob("*.md"):
            check_links(path, path.read_text(encoding="utf-8"))

    def test_bad_anchor_and_missing_target(self):
        path = ROOT / "README.md"
        with self.assertRaisesRegex(ValueError, "missing anchor"):
            check_links(path, "[demo](#no-such-section)")
        with self.assertRaisesRegex(ValueError, "matrix"):
            check_table(path.read_text(encoding="utf-8").replace("macos-x64-installer.pkg", ""))
