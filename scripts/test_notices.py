from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import notices


class NoticesTests(unittest.TestCase):
    def test_missing_and_updated(self):
        for before in ("", "## crate-1 (MIT)"):
            with self.assertRaisesRegex(ValueError, "crate-2"):
                notices.verify("## crate-2 (MIT)", before)

    @patch("notices.subprocess.check_output", return_value="app v1|MIT\nnew v1|Custom")
    def test_unknown_license(self, _):
        with self.assertRaisesRegex(ValueError, "new-1: review"):
            list(notices.dependencies("test"))

    def test_source_archive(self):
        self.assertEqual(notices.source_archive().name, notices.SOURCE + ".crate")

    def test_source_tampering(self):
        with tempfile.TemporaryDirectory() as temp, patch.object(notices, "CACHE", Path(temp)):
            registry = Path(temp) / "registry"
            registry.mkdir()
            (registry / f"{notices.SOURCE}.crate").write_bytes(b"tampered")
            with self.assertRaisesRegex(ValueError, "checksum"):
                notices.source_archive()
