import os
from pathlib import Path
import plistlib
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import sign_macos
from targets import APP_ID, INSTALLER, PORTABLE, TARGETS


class SigningTests(unittest.TestCase):
    def setUp(self):
        root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.source = root / "source"
        self.destination = root / "output"
        self.target = TARGETS["aarch64-apple-darwin"]
        self.inputs = {
            "MACOS_CERTIFICATES_P12": "dGVzdA==",
            "MACOS_CERTIFICATES_PASSWORD": "test",
            "MACOS_APP_IDENTITY": "Developer ID Application: Example",
            "APPLE_NOTARY_KEY_P8": "dGVzdA==",
            "APPLE_NOTARY_KEY_ID": "key",
            "APPLE_NOTARY_ISSUER": "issuer",
        }
        self.enterContext(patch.dict(os.environ, self.inputs, clear=True))
        self.enterContext(patch("sign_macos.target_reports"))
        self.enterContext(patch("sign_macos.unpack"))
        self.enterContext(patch("sign_macos.inspect"))
        self.verify = self.enterContext(patch("sign_macos.verify_set"))
        self.security = self.enterContext(patch("sign_macos.security"))
        self.enterContext(patch("sign_macos.pack_portable", side_effect=self.pack))
        self.enterContext(patch("sign_macos.macos_package.build_dmg", side_effect=self.pack))
        self.run = self.enterContext(patch("sign_macos.subprocess.run", side_effect=self.apple_command))
        self.submit = self.enterContext(patch("sign_macos.subprocess.check_output", side_effect=self.notary))
        self.events = []

    def sign(self):
        sign_macos.sign(self.source, self.destination, self.target, "1.2.3", "a" * 40)

    def pack(self, stage, path, triple=None):
        self.events.append(("pack", path.name))
        path.write_bytes(b"package")

    def apple_command(self, command, *, check):
        self.assertTrue(check)
        if command[0] == "codesign":
            self.assertEqual(command[command.index("--sign") + 1], self.inputs["MACOS_APP_IDENTITY"])
            self.assertIn("--timestamp", command)
            self.assertIn("--keychain", command)
            self.events.append(("sign", command[-1].name))
        else:
            self.assertEqual(command[:3], ["xcrun", "stapler", "staple"])
            self.events.append(("staple", command[-1].name))

    def notary(self, command, *, timeout):
        self.assertEqual(command[:3], ["xcrun", "notarytool", "submit"])
        self.assertIn("--wait", command)
        self.events.append(("submit", command[3].name))
        return b'{"status":"Accepted"}'

    def test_application_identity_signs_app_and_image_before_notarization(self):
        self.sign()
        portable = self.target.filename("1.2.3", PORTABLE)
        image = self.target.filename("1.2.3", INSTALLER)
        self.assertEqual(self.events, [
            ("sign", "Liveshot.app"), ("pack", "notary.zip"), ("submit", "notary.zip"),
            ("staple", "Liveshot.app"), ("pack", portable), ("pack", image),
            ("sign", image), ("submit", image), ("staple", image),
        ])
        app, dmg = [call.args[0] for call in self.run.call_args_list if call.args[0][0] == "codesign"]
        self.assertEqual(app[app.index("--options") + 1], "runtime")
        entitlements = plistlib.loads(app[app.index("--entitlements") + 1].read_bytes())
        self.assertIs(entitlements["com.apple.security.device.audio-input"], True)
        self.assertEqual(dmg[dmg.index("--identifier") + 1], APP_ID + ".dmg")
        self.verify.assert_called_once_with(dmg[-1].parent, self.target, "1.2.3", self.target.kinds, notarized=True)
        self.assertEqual({file.name for file in self.destination.iterdir()}, {portable, image})

    def test_missing_input_stops_before_signing(self):
        for name in self.inputs:
            with self.subTest(name=name), patch.dict(os.environ, {name: ""}):
                with self.assertRaisesRegex(ValueError, name):
                    self.sign()
        self.security.assert_not_called()
        self.assertFalse(self.destination.exists())

    def test_rejected_zip_or_image_stops_before_export(self):
        for accepted in (0, 1):
            with self.subTest(accepted=accepted):
                self.submit.side_effect = [b'{"status":"Accepted"}'] * accepted + [b'{"status":"Invalid"}']
                with self.assertRaisesRegex(ValueError, "Invalid"):
                    self.sign()
                self.assertEqual(self.security.call_args.args[0], "delete-keychain")
                self.verify.assert_not_called()
                self.assertFalse(self.destination.exists())

    def test_codesign_or_stapler_failure_stops_before_export(self):
        for index, step in enumerate(("sign app", "staple app", "sign DMG", "staple DMG")):
            with self.subTest(step=step):
                self.run.side_effect = [None] * index + [subprocess.CalledProcessError(1, step)]
                with self.assertRaises(subprocess.CalledProcessError):
                    self.sign()
                self.assertEqual(self.security.call_args.args[0], "delete-keychain")
                self.verify.assert_not_called()
                self.assertFalse(self.destination.exists())

    def test_failed_ticket_verification_leaves_no_output(self):
        self.verify.side_effect = ValueError("invalid ticket")
        with self.assertRaisesRegex(ValueError, "invalid ticket"):
            self.sign()
        self.assertFalse(self.destination.exists())
