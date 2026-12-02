# SPDX-License-Identifier: Apache-2.0
"""Independent controls for the Windows compiler closure and publication evidence."""

import hashlib
from io import BytesIO
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from scripts import inno_setup as inno


class InnoSetupAdmission(unittest.TestCase):
    def test_real_roster_and_receipt_bind_the_reviewed_release(self):
        policy, sha256 = inno.roster()
        self.assertEqual(len(policy["files"]), 118)
        self.assertEqual(len(policy["signed_files"]), 17)
        self.assertEqual(sha256, "990eea72a4d84742928c02e59072c4a98f997cea80df14c64a3ea7644cda2ba6")
        receipt = {
            "schema": "airk-inno-compiler/1",
            "version": "6.7.1",
            "sha256": "eb6f4410c8db367a5f74127e8025ad2ccacc0afabbe783959d237df3050f97fb",
            "asset_sha256": "4d11e8050b6185e0d49bd9e8cc661a7a59f44959a621d31d11033124c4e8a7b0",
            "asset_signature_sha256": "09ea9b9931a562cae199fecd76583cab22d0a50506912d211a5cfb2fe4ebf2c5",
            "roster_sha256": "990eea72a4d84742928c02e59072c4a98f997cea80df14c64a3ea7644cda2ba6",
            "authenticode_thumbprint": "E0AB19C8D38CBF9C44709925122A7A02F8C70CB7",
            "file_version": "0.0.0.0",
            "product_version": "0.0.0.0",
        }
        inno.verify_receipt(receipt, "1.8.213")
        for field in ("sha256", "asset_sha256", "asset_signature_sha256", "roster_sha256", "authenticode_thumbprint"):
            with self.subTest(field=field), self.assertRaisesRegex(ValueError, "reviewed Inno"):
                inno.verify_receipt({**receipt, field: "0" * len(receipt[field])}, "1.8.213")
        old = {"version": "6.7.1.0", "sha256": "a" * 64}
        inno.verify_receipt(old, "1.8.212")
        with self.assertRaisesRegex(ValueError, "reviewed Inno"):
            inno.verify_receipt(old, "1.8.213")

    def test_valid_authenticode_from_wrong_signer_refuses(self):
        def observation(subject, thumbprint, status):
            return subprocess.CompletedProcess(
                [], 0, '{"status":"%s","subject":"%s","thumbprint":"%s",'
                '"file_version":"0.0.0.0","product_version":"0.0.0.0"}'
                % (status, subject, thumbprint), "",
            )

        publisher = "CN=Pyrsys B.V., O=Pyrsys B.V., S=Noord-Holland, C=NL"
        thumbprint = "E0AB19C8D38CBF9C44709925122A7A02F8C70CB7"
        compiler = Path("ISCC.exe")
        with patch.object(inno.os, "name", "nt"), patch.object(inno.subprocess, "run") as command:
            command.return_value = observation(publisher, thumbprint, "Valid")
            self.assertEqual(inno.authenticode(compiler)["product_version"], "0.0.0.0")
            for result in (
                observation(publisher, "1" * 40, "Valid"),
                observation("CN=Another Publisher", thumbprint, "Valid"),
                observation(publisher, thumbprint, "NotTrusted"),
            ):
                command.return_value = result
                with self.assertRaisesRegex(ValueError, "Authenticode signer differs"):
                    inno.authenticode(compiler)

    def test_detached_verification_refuses_bytes_after_the_maximum_key_length(self):
        key = "fixture.ispublickey"
        prefix = b"k" * 249
        pin = hashlib.sha256(prefix).hexdigest()
        signer = subprocess.CompletedProcess([], 0, "", "")
        with patch.dict(inno.KEYS, {key: pin}), patch.object(inno.subprocess, "run", return_value=signer) as verify:
            with patch.object(Path, "open", return_value=BytesIO(prefix)):
                inno.verify_detached("ISSigTool.exe", key, ["input"])
            verify.assert_called_once()
            verify.reset_mock()
            for suffix in (b"x", b"x" * 32):
                with self.subTest(size=len(prefix) + len(suffix)):
                    with patch.object(Path, "open", return_value=BytesIO(prefix + suffix)):
                        with self.assertRaisesRegex(ValueError, "Reviewed Inno Setup public key differs"):
                            inno.verify_detached("ISSigTool.exe", key, ["input"])
            verify.assert_not_called()

    def test_changed_compiler_and_mixed_authentic_components_refuse(self):
        original = {"ISCC.exe": b"compiler from A", "Setup.e32": b"engine from A"}
        other_release = {"ISCC.exe": b"compiler from B", "Setup.e32": b"engine from B"}


        def claims(files):
            return {
                name: {"bytes": len(raw), "sha256": hashlib.sha256(raw).hexdigest()}
                for name, raw in files.items()
            }

        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for name, raw in original.items():
                (root / name).write_bytes(raw)
            inno.verify_tree(root, claims(original))
            (root / "ISCC.exe").write_bytes(b"compiler from X")
            with self.assertRaisesRegex(ValueError, "digest differs: ISCC.exe"):
                inno.verify_tree(root, claims(original))
            for name, raw in other_release.items():
                (root / name).write_bytes(raw)
            inno.verify_tree(root, claims(other_release))
            # Both files still match their separate release claims.
            (root / "ISCC.exe").write_bytes(original["ISCC.exe"])
            with self.assertRaisesRegex(ValueError, "digest differs: Setup.e32"):
                inno.verify_tree(root, claims(original))
            (root / "Setup.e32").write_bytes(original["Setup.e32"])
            (root / "rogue.dll").write_bytes(b"foreign loadable component")
            with self.assertRaisesRegex(ValueError, "Unexpected file"):
                inno.verify_tree(root, claims(original))


if __name__ == "__main__":
    unittest.main()
