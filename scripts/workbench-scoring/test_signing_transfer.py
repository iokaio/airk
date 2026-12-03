# SPDX-License-Identifier: Apache-2.0
"""Exercise the exact upload roster and C7 scoring receipt without GPU or signing."""

from contextlib import ExitStack
import json
from pathlib import Path
import struct
import tempfile
import unittest
from unittest.mock import Mock, patch

import signing_transfer
import windows_payload


class SigningTransferTests(unittest.TestCase):
    def test_upload_rejects_vendor_file_inside_approved_runtime_directory(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            runtime = root / "runtime"
            runtime.mkdir()
            (runtime / "airk.exe").write_bytes(b"AIRK fixture")
            names = ("runtime/airk.exe",)
            signing_transfer.exact_files(root, names)
            (runtime / "dxil.dll").write_bytes(b"vendor")
            with self.assertRaisesRegex(ValueError, "outside the AIRK artifact allowlist"):
                signing_transfer.exact_files(root, names)

    def test_upload_rejects_renamed_vendor_dll(self):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / "airk.exe"
            image = bytearray(88)
            image[:2] = b"MZ"
            struct.pack_into("<I", image, 60, 64)
            image[64:70] = b"PE\0\0\x64\x86"
            struct.pack_into("<H", image, 86, 0x0002)
            path.write_bytes(image)
            self.assertEqual(signing_transfer.pe_pin(path)["bytes"], 88)
            struct.pack_into("<H", image, 86, 0x2002)
            path.write_bytes(image)
            with self.assertRaisesRegex(ValueError, "Only the two"):
                signing_transfer.pe_pin(path)

    def test_signed_projection_round_trips_the_local_vendor_inventory(self):
        root = signing_transfer.ROOT
        signer = signing_transfer.script("sign-native")
        package = signer.pair_package()
        fixture = json.loads((root / "fixtures/split/receipts/build_receipt_2.json").read_bytes())["base"]
        names = ("airksvc.exe", "airk.exe")
        with tempfile.TemporaryDirectory() as temp:
            work = Path(temp)
            local = work / "local"
            local.mkdir()
            signed = work / "staged"
            airk = signed / "runtime"
            airk.mkdir(parents=True)
            for name in names:
                (local / name).write_bytes(b"unsigned " + name.encode())
                (airk / name).write_bytes(b"signed " + name.encode())
            vendor = local / "dxil.dll"
            vendor.write_bytes(b"retained vendor input")
            signing_transfer.write_document(local / "airk-build.json", fixture)
            for name in ("airk-runtime.json", "airk-install.json"):
                (local / name).write_bytes(b"original receipt")
            source = package.inventory(local)
            merged = {**source, **{name: signer.digest(airk / name) for name in names}}
            signer.write_signed_pair_metadata(airk, fixture, {"schema": 2, "files": source}, names, merged)
            install = json.loads((airk / "airk-install.json").read_bytes())
            self.assertEqual(install["files"]["dxil.dll"], source["dxil.dll"])
            self.assertFalse((airk / "dxil.dll").exists())
            components = {name: {
                "schema": "airk-native-signing/1", "target": windows_payload.TARGET,
                "commit": "1" * 40, "cargo_lock_sha256": "2" * 64, "azure": signer.AZURE_SIGNING,
                "source_sha256": source[name], "binary_sha256": merged[name],
            } for name in names}
            signing_transfer.write_document(signed / "signing.json", {
                "schema": "airk-service-pair-signing/1", "target": windows_payload.TARGET,
                "commit": "1" * 40, "cargo_lock_sha256": "2" * 64,
                "source_install_sha256": source["airk-install.json"],
                "install_manifest_sha256": signer.digest(airk / "airk-install.json"), "components": components,
            })
            projection = {name: windows_payload.file_pin(airk / name, 2 << 20) for name in package.inventory(airk)}
            pair = Mock(names=names, commit="1" * 40, lock="2" * 64, native=package.runtime_builder())
            signed_build = json.loads((airk / "airk-build.json").read_bytes())
            pair.projection.return_value = (signed_build, install, projection)
            pair.full.side_effect = package.inventory
            sig = signer.digest(signed / "signing.json")
            build = projection["airk-build.json"]["sha256"]
            output = work / "local-signed"
            with patch.object(signing_transfer, "script", return_value=signer), patch.object(signer, "verify"):
                signing_transfer.assemble(pair, local, signed, output, sig, build, Path("signtool.exe"))
                self.assertEqual(signer.digest(output / "runtime/dxil.dll"), source["dxil.dll"])
                self.assertEqual(signer.digest(output / "runtime/airk.exe"), merged["airk.exe"])
                changed_build = {**signed_build, "static_ort": {}}
                pair.projection.return_value = (changed_build, install, projection)
                with self.assertRaisesRegex(ValueError, "beyond the two signed image pins"):
                    signing_transfer.assemble(pair, local, signed, work / "changed", sig, build, Path("signtool.exe"))
                pair.projection.return_value = (signed_build, install, projection)
                vendor.write_bytes(b"changed vendor")
                with self.assertRaisesRegex(ValueError, "untransferred vendor"):
                    signing_transfer.assemble(pair, local, signed, work / "rejected", sig, build, Path("signtool.exe"))

    def test_scoring_build_stages_the_real_c7_receipt(self):
        # build_windows_candidate.ps1 calls windows_candidate.build, which calls
        # this builder with the verified provider witness. Run the real receipt
        # and inventory path with stub native processes and approved inputs.
        builder = signing_transfer.script("build-service-runtime")
        root = signing_transfer.ROOT
        fixture = json.loads((root / "fixtures/split/receipts/build_receipt_2.json").read_bytes())["base"]
        row = {"provider_build_sha256": "1" * 64, "sealed_sha256": "2" * 64}
        static = windows_payload.static_receipt(row, "3" * 64)
        scoring = Mock(baseline_environment={"ORT_LIB_LOCATION": "retained-static"})
        scoring.verify.return_value = static
        fixture["runtime"].update({"os": "windows", "arch": "x86_64"})
        version = fixture["runtime"]["version"]
        with tempfile.TemporaryDirectory() as temp, ExitStack() as helpers:
            stage = Path(temp)
            for name in builder.runtime_executables("windows", version):
                (stage / name).write_bytes(b"AIRK fixture")
            for name, result in (
                ("verify_embedded_models", None), ("verify_static_imports", fixture["static_imports"]),
                ("verify_cli_imports", fixture["airkctl_static_imports"]),
                ("stage_static_notices", None), ("write_pair_metadata", fixture["runtime"]),
                ("verify_model_smoke", fixture["embedded_model_smoke"]), ("seal_install_payload", None),
            ):
                helpers.enter_context(patch.object(builder, name, return_value=result))
            helpers.enter_context(patch.object(builder.subprocess, "check_output",
                                               return_value="rustc test\nhost: x86_64-pc-windows-msvc"))
            admin = Mock()
            admin.block_from_inventory.return_value = fixture["admin_assets"]
            helpers.enter_context(patch.object(builder, "load_script", return_value=admin))
            builder.qualify_staged_runtime(stage, version, "windows", "x86_64", "release",
                                           fixture["source"], static, {}, fixture["admin_assets"],
                                           observe_source=lambda: fixture["source"], scoring=scoring)
            built = json.loads((stage / "airk-build.json").read_bytes())
            self.assertIn("static_link_supplement_sha256", built["static_ort"])
            self.assertIn("static_link_recovery_sha256", built["static_ort"])
            self.assertIsNone(built["static_ort"]["static_link_supplement_sha256"])
            self.assertIsNone(built["static_ort"]["static_link_recovery_sha256"])
            builder.split_receipts().validate_build_receipt(built)


if __name__ == "__main__":
    unittest.main()
