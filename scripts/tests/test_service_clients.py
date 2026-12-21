# SPDX-License-Identifier: Apache-2.0
"""Only explicit native read-rejection receipts permit qualification retry."""
import importlib.util
import contextlib
import copy
import io
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import unittest

from scripts.tests.fixture_environment import private_census_base
from unittest.mock import call, Mock, patch

SPEC = importlib.util.spec_from_file_location("service_clients", Path(__file__).parents[1] / "check-service-clients.py")
CLIENTS = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(CLIENTS)


class ServiceClientTests(unittest.TestCase):
    def test_only_exact_reviewed_schema8_artifact_and_source_are_preflight_eligible(self):
        manifest = "1ec0c84311eab5362e6404205c0ba8aa65b7bf92f7f0b278c76c35d4c80e4651"
        source = "b98e439b8eab96b8825f0786af68a6d6d6a01f349ae7a6ace101d95d3718c20b"
        contract = CLIENTS.reviewed_runtime_contract(manifest, source, "1.5.12")
        self.assertEqual(contract["authority"], "legacy")
        self.assertEqual(contract["migration_path"], "audited_imported_legacy")
        self.assertEqual(contract["compiled_source_revision"], "d3b80ddf1c9af3acf97eb8f2f97960a7c2d6c3b7")
        # These pins admit one authentic native preflight. Stable version labels,
        # source alone and an unmapped local build cannot inherit that admission.
        for changed in (("0" * 64, source, "1.5.12"),
                        (manifest, "0" * 64, "1.5.12"),
                        (manifest, source, "1.5.13"),
                        ("bd417c4fe806d16287d25b87c658b16154ad2af669e335c83792e73d4a0a56b9",
                         "c116f5b92f27e8f311772217face115b09f5b00ee15b4faa54a2af03cd33db55", "1.5.12")):
            with self.subTest(changed=changed), self.assertRaisesRegex(ValueError, "Unreviewed"):
                CLIENTS.reviewed_runtime_contract(*changed)

    def test_unreviewed_or_unsupported_runtime_fails_before_start(self):
        with tempfile.TemporaryDirectory() as temporary:
            owner=Path(temporary).resolve();runtime=owner/"runtime";runtime.mkdir()
            modern={"schema":2,"version":"1.8.14","os":"windows","arch":"x86_64","airk_sha256":"a"*64}
            cases=[{**modern,"schema":3},{**modern,"os":"unknown"},
                   {**modern,"arch":"unknown"},{**modern,"airk_sha256":"not-a-digest"},{**modern,"extra":True}]
            for metadata in cases:
                with self.subTest(metadata=metadata):
                    (runtime/"airk-runtime.json").write_text(json.dumps(metadata))
                    with patch.object(CLIENTS.subprocess,"Popen") as process, self.assertRaises(ValueError):
                        CLIENTS.Fixture(runtime,owner)
                    process.assert_not_called()
                    self.assertFalse((owner/"service.stderr").exists())
            metadata={**modern,"schema":1,"version":"1.8.7","embed_sha256":"b"*64}
            (runtime/"airk-runtime.json").write_text(json.dumps(metadata))
            build={"runtime":metadata,"source":{"sha256":"c"*64}}
            (runtime/"airk-build.json").write_text(json.dumps(build))
            manifest={"files":{name:CLIENTS.hashlib.sha256((runtime/name).read_bytes()).hexdigest()
                for name in ("airk-runtime.json","airk-build.json")}}
            (runtime/"airk-install.json").write_text(json.dumps(manifest))
            with patch.object(CLIENTS.subprocess,"Popen") as process, self.assertRaisesRegex(ValueError,"Unreviewed"):
                CLIENTS.Fixture(runtime,owner)
            process.assert_not_called()

    def test_schema_two_classification_follows_single_image_version_policy(self):
        expected = {
            "topology": "single_image", "transport": "https", "authority": "catalog",
            "setup_owner": "reviewed_catalog_setup", "input_owner": "native_administrative",
            "original_scope": "catalog_session", "migration_provenance": "user_reviewed_project_grant",
            "migration_path": "reviewed_catalog", "startup": "managed_install",
            "evidence": {"kind": "current_schema_2_contract"},
        }
        with tempfile.TemporaryDirectory() as temporary:
            runtime = Path(temporary)
            for version in ("1.8.14", "1.8.15", "1.8.16", "1.8.17", "1.9.0", "2.0.0"):
                for operating_system in ("windows", "macos", "linux"):
                    for architecture in ("x86_64", "aarch64"):
                        metadata = {"schema": 2, "version": version, "os": operating_system,
                                    "arch": architecture, "airk_sha256": "a" * 64}
                        with self.subTest(version=version, os=operating_system, arch=architecture):
                            (runtime / "airk-runtime.json").write_text(json.dumps(metadata))
                            self.assertEqual(CLIENTS.classify_runtime(runtime), expected)

    def test_invalid_schema_two_metadata_is_rejected_before_fixture_effects(self):
        modern = {"schema": 2, "version": "1.8.14", "os": "windows",
                  "arch": "x86_64", "airk_sha256": "a" * 64}
        versions = (None, True, 10816, "", "1.8.13", "1.7.99", "0.9.99", "1.8", "1.8.16.1",
                    "1.8.16-rc.1", "1.8.16+build", "01.8.16", "1.08.16", "1.8.016",
                    " 1.8.16", "1.8.16\n", "１.８.１６", "-1.8.16")
        cases = [None, [], "metadata", 2]
        cases += [{**modern, "version": version} for version in versions]
        cases += [{**modern, "schema": schema} for schema in (None, True, False, "2", 2.0, 0, 3)]
        cases += [{**modern, key: value} for key, value in (
            ("os", None), ("os", "win32"), ("os", "darwin"), ("os", []),
            ("arch", None), ("arch", "arm64"), ("arch", "amd64"), ("arch", []),
            ("airk_sha256", None), ("airk_sha256", "A" * 64), ("airk_sha256", "a" * 63),
            ("airk_sha256", "a" * 65), ("airk_sha256", "g" * 64), ("airk_sha256", []),
            ("embed_sha256", "b" * 64), ("extra", True))]
        cases += [{key: value for key, value in modern.items() if key != missing} for missing in modern]
        for metadata in cases:
            with self.subTest(metadata=metadata), tempfile.TemporaryDirectory() as temporary:
                owner = Path(temporary).resolve()
                runtime = owner / "runtime"
                runtime.mkdir()
                with self.assertRaises(ValueError):
                    (runtime / "airk-runtime.json").write_text(json.dumps(metadata))
                    CLIENTS.classify_runtime(runtime)
                with patch.object(CLIENTS.subprocess, "Popen") as process, self.assertRaises(ValueError):
                    CLIENTS.Fixture(runtime, owner)
                process.assert_not_called()
                self.assertFalse((owner / "service.stderr").exists())

    def test_startup_matrix_uses_managed_owner_independently_of_packaging(self):
        for single_image, authority in ((False,"legacy"),(False,"catalog"),(True,"catalog")):
            with self.subTest(single_image=single_image,authority=authority), tempfile.TemporaryDirectory() as temporary:
                owner=Path(temporary).resolve();runtime=owner/"payload";runtime.mkdir()
                binary=runtime/"airk.exe";binary.write_bytes(b"fictional owned image")
                (runtime/"airk-install.json").write_text("sealed fictional manifest")
                identity=CLIENTS.hashlib.sha256((runtime/"airk-install.json").read_bytes()).hexdigest()
                fixture=CLIENTS.Fixture.__new__(CLIENTS.Fixture)
                fixture.owner,fixture.runtime,fixture.binary=owner,runtime,binary
                fixture.single_image=single_image
                fixture.compatibility={"authority":authority,"startup":"managed_install" if authority=="catalog" else "foreground_service"}
                fixture.install=owner/"install";fixture.control=owner/("state/control" if authority=="catalog" else "control")
                fixture.environment={};fixture.log=io.BytesIO();fixture.managed_started=False;fixture.child=None
                health={"instance":"native-instance","runtime_sha256":identity,"executable_sha256":CLIENTS.hashlib.sha256(binary.read_bytes()).hexdigest()}
                commands=[];user_commands=[]
                def user(*args,**kwargs):
                    user_commands.append(args)
                    return subprocess.CompletedProcess([],0,"{}","")
                def run(*args,**kwargs):
                    commands.append(args)
                    if args[:2]==("runtime","stage"):
                        installed=fixture.install/"runtimes"/identity/binary.name
                        installed.parent.mkdir(parents=True);installed.write_bytes(binary.read_bytes())
                        fixture.control.mkdir(parents=True)
                        value={}
                    elif args[:2]==("runtime","inspect"):
                        value={"control_dir":str(fixture.control),"executable":str(fixture.install/"runtimes"/identity/binary.name)}
                    else:value={}
                    return subprocess.CompletedProcess([],0,json.dumps(value),"")
                # Pre-split operations go through service_run; user commands through run.
                fixture.service_run=run;fixture.run=user;fixture.rpc=Mock(return_value={"observation":health})
                child=Mock()
                with patch.object(CLIENTS.subprocess,"Popen",return_value=child) as process:
                    fixture.start()
                if authority=="catalog":
                    process.assert_not_called()
                    self.assertEqual([command[:2] for command in commands],[("runtime","stage"),("runtime","activate"),*(([("runtime","ensure")]) if not single_image else []),("runtime","inspect")])
                    self.assertEqual(user_commands,[])
                    self.assertTrue(fixture.managed_started)
                    fixture.assert_alive()
                else:
                    process.assert_called_once()
                    self.assertEqual(process.call_args.args[0],[str(binary),"serve","--runtime-dir",str(fixture.control)])
                    self.assertEqual(user_commands,[("service","health","--runtime-dir",fixture.control)])
                    self.assertEqual(commands,[])
                    self.assertFalse(fixture.managed_started)

    def split_pair(self, root, version="1.8.24", *, operating_system="windows"):
        """A fictional schema-4 pair whose images are never executed."""
        runtime = root / "runtime"
        if operating_system == "macos":
            service = "AIRK.app/Contents/MacOS/airksvc"
            cli = "AIRK.app/Contents/MacOS/airk"
        elif operating_system == "linux":
            service, cli = "airksvc", "airk"
        else:
            service, cli = "airksvc.exe", "airk.exe"
        files = {service: b"fictional airksvc service image", cli: b"fictional airk image",
                 "LICENSE": b"Original fixture license", "notices/fixture.txt": b"Original fixture notice"}
        for name, value in files.items():
            path = runtime / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(value)
        digest = lambda path: CLIENTS.hashlib.sha256(path.read_bytes()).hexdigest()
        metadata = {"schema": 4, "version": version, "os": operating_system, "arch": "x86_64",
                    "airk_sha256": digest(runtime / service), "airkctl_sha256": digest(runtime / cli),
                    "i1_protocol": 1, "i2_contract": 1, "admin_inventory_sha256": "e" * 64}
        (runtime / "airk-runtime.json").write_text(json.dumps(metadata), encoding="utf-8")
        (runtime / "airk-build.json").write_text(json.dumps({"runtime": metadata}), encoding="utf-8")
        inventory = {name: digest(runtime / name) for name in [*files, "airk-runtime.json", "airk-build.json"]}
        (runtime / "airk-install.json").write_text(json.dumps({"schema": 2, "version": version, "os": operating_system,
                                                               "arch": "x86_64", "files": inventory}), encoding="utf-8")
        return runtime, metadata

    def test_original_pair_flag_reaches_full_fixture_and_both_cold_modes(self):
        import sys
        class FixtureReached(Exception):
            pass
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp).resolve()
            pair, _ = self.original_c7_pair(root)
            with patch.object(CLIENTS, "qualify_cold", return_value={}) as cold, \
                    patch.object(CLIENTS, "owned_client_fixture", side_effect=lambda: tempfile.TemporaryDirectory(dir=root)), \
                    patch.object(CLIENTS, "Fixture", side_effect=FixtureReached) as fixture:
                with self.assertRaises(FixtureReached):
                    CLIENTS.qualify(pair, 1, preserve_pair_metadata=True)
                cold.assert_called_once_with(pair, preserve_pair_metadata=True)
                self.assertTrue(fixture.call_args.kwargs["preserve_pair_metadata"])
            for flag in (True,False):
                with self.subTest(flag=flag), patch.object(CLIENTS,"Fixture") as fixture, \
                        patch.object(CLIENTS,"cold_first_status",return_value={}), \
                        patch.object(CLIENTS,"owned_client_fixture",side_effect=lambda: tempfile.TemporaryDirectory(dir=root)):
                    CLIENTS.qualify_cold(pair,preserve_pair_metadata=flag)
                    self.assertEqual([c.kwargs["preserve_pair_metadata"] for c in fixture.call_args_list],[flag,flag])
            for cold_only,entry in ((False,"qualify"),(True,"qualify_cold")):
                argv=["check-service-clients.py","--runtime-dir",str(pair),"--preserve-pair-metadata"]
                if cold_only:
                    argv.append("--cold-clients-only")
                with self.subTest(entry=entry), patch.object(sys,"argv",argv), \
                        patch.object(CLIENTS,entry,return_value={}) as target, \
                        contextlib.redirect_stdout(io.StringIO()) as text:
                    CLIENTS.main()
                    self.assertTrue(target.call_args.kwargs["preserve_pair_metadata"])
                    self.assertEqual(json.loads(text.getvalue())["original_pair_manifest_sha256"],
                                     CLIENTS.file_sha256(pair/"airk-install.json"))

    def test_client_smoke_rejects_replaced_original_pair_manifest(self):
        import sys

        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            pair, _ = self.original_c7_pair(root)
            manifest = pair / "airk-install.json"
            report = root / "report.json"

            def replace_manifest(*args, **kwargs):
                manifest.write_bytes(manifest.read_bytes() + b"\n")
                return {}

            argv = ["check-service-clients.py", "--runtime-dir", str(pair),
                    "--preserve-pair-metadata", "--report", str(report)]
            with patch.object(sys, "argv", argv), patch.object(CLIENTS, "qualify", replace_manifest):
                with self.assertRaisesRegex(ValueError, "manifest changed"):
                    CLIENTS.main()
            self.assertFalse(report.exists())

    def test_split_pair_classification_and_images(self):
        with tempfile.TemporaryDirectory() as temporary:
            runtime, metadata = self.split_pair(Path(temporary))
            compatibility = CLIENTS.classify_runtime(runtime)
            self.assertEqual(compatibility["topology"], "split_pair")
            self.assertEqual((compatibility["transport"], compatibility["authority"], compatibility["startup"]),
                             ("https", "catalog", "managed_install"))
            self.assertEqual(compatibility["evidence"], {"kind": "current_schema_4_pair_contract"})
            self.assertEqual(CLIENTS.paired_images(runtime), (runtime / "airksvc.exe", runtime / "airk.exe"))
            descriptor = runtime / "airk-runtime.json"
            descriptor.write_text(json.dumps({**metadata, "schema": 3}), encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "Unsupported fixture executable topology"):
                CLIENTS.classify_runtime(runtime)
            descriptor.write_text(json.dumps(metadata), encoding="utf-8")
            self.assertEqual(CLIENTS.split_cli(runtime / "airksvc.exe"), runtime / "airk.exe")
            self.assertEqual(CLIENTS.split_cli(runtime / "airksvc.exe", runtime / "airk.exe"), runtime / "airk.exe")
            with self.assertRaisesRegex(ValueError, "--binary"):
                CLIENTS.split_cli(runtime / "airk.exe")
            with self.assertRaisesRegex(ValueError, "--airkctl"):
                CLIENTS.split_cli(runtime / "airksvc.exe", runtime / "LICENSE")
            # A pre-split payload has no separate CLI and accepts none.
            single = Path(temporary) / "single"
            single.mkdir()
            (single / "airk").write_bytes(b"fictional single image")
            self.assertIsNone(CLIENTS.split_cli(single / "airk"))
            with self.assertRaisesRegex(ValueError, "pre-split"):
                CLIENTS.split_cli(single / "airk", single / "airk")
            for changed in ({**metadata, "airkctl_sha256": metadata["airk_sha256"]}, {**metadata, "version": "1.8.23"},
                            {key: value for key, value in metadata.items() if key != "airkctl_sha256"},
                            {**metadata, "extra": True}):
                with self.subTest(changed=changed):
                    (runtime / "airk-runtime.json").write_text(json.dumps(changed), encoding="utf-8")
                    with self.assertRaisesRegex(ValueError, "split pair"):
                        CLIENTS.classify_runtime(runtime)

    def test_split_fixture_payload_restages_the_verified_pair_under_a_schema_two_receipt(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            runtime, metadata = self.split_pair(root)
            before = {path.relative_to(runtime).as_posix(): path.read_bytes() for path in runtime.rglob("*") if path.is_file()}
            payload = CLIENTS.split_fixture_payload(runtime, root / "payload")
            self.assertEqual({path.relative_to(runtime).as_posix(): path.read_bytes() for path in runtime.rglob("*") if path.is_file()}, before)
            receipt = json.loads((payload / "airk-runtime.json").read_text(encoding="utf-8"))
            self.assertEqual(receipt, {"schema": 2, "version": "1.8.24", "os": "windows", "arch": "x86_64",
                                       "airk_sha256": metadata["airk_sha256"]})
            manifest = json.loads((payload / "airk-install.json").read_text(encoding="utf-8"))
            self.assertEqual(set(manifest), {"schema", "version", "os", "arch", "files"})
            self.assertEqual(sorted(manifest["files"]), ["LICENSE", "airk-runtime.json", "airk.exe", "airksvc.exe",
                                                         "notices/fixture-provenance.json", "notices/fixture.txt"])
            self.assertFalse((payload / "airk-build.json").exists())
            for name, expected in manifest["files"].items():
                self.assertEqual(CLIENTS.file_sha256(payload / name), expected, name)
            for image in ("airksvc.exe", "airk.exe"):
                self.assertEqual((payload / image).read_bytes(), (runtime / image).read_bytes())
            # A changed pair file is refused before anything is staged.
            (runtime / "LICENSE").write_bytes(b"changed")
            with self.assertRaisesRegex(ValueError, "sealed inventory"):
                CLIENTS.split_fixture_payload(runtime, root / "changed")

    def original_c7_pair(self, root, *, operating_system="windows"):
        runtime, metadata = self.split_pair(root, operating_system=operating_system)
        retained = Path(__file__).parents[2] / "fixtures/split/receipts/build_receipt_4.json"
        receipt = json.loads(retained.read_text(encoding="utf-8"))["base"]
        receipt["runtime"] = metadata
        receipt["admin_assets"]["inventory_sha256"] = metadata["admin_inventory_sha256"]
        (runtime / "airk-build.json").write_text(json.dumps(receipt), encoding="utf-8")
        manifest_path = runtime / "airk-install.json"
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
        manifest["files"]["airk-build.json"] = CLIENTS.file_sha256(runtime / "airk-build.json")
        manifest_path.write_text(json.dumps(manifest), encoding="utf-8")
        return runtime, metadata

    def test_original_pair_fixture_preserves_all_original_receipts_and_default_adapter(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary).resolve()
            runtime, metadata = self.original_c7_pair(root)
            before = {name: (runtime / name).read_bytes() for name in
                      ("airk-install.json", "airk-runtime.json", "airk-build.json")}
            self.assertEqual(CLIENTS.original_split_pair_payload(runtime), runtime)
            self.assertEqual({name: (runtime / name).read_bytes() for name in before}, before)
            owner = root / "default-owner"; owner.mkdir()
            default = CLIENTS.Fixture(runtime, owner)
            try: self.assertFalse(default.preserve_pair_metadata)
            finally: default.log.close()
            legacy = CLIENTS.split_fixture_payload(runtime, root / "historical-payload")
            self.assertEqual(json.loads((legacy / "airk-runtime.json").read_text())["schema"], 2)
            self.assertFalse((legacy / "airk-build.json").exists())
            self.assertEqual(json.loads(before["airk-runtime.json"]), metadata)

    def test_current_split_pair_stages_original_source_by_default(self):
        # The legacy single-image name is the CLI in every current pair, so the
        # schema-2 adapter can never describe one. Each platform stages the original.
        for operating_system in ("windows", "linux", "macos"):
            with self.subTest(operating_system=operating_system), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary).resolve()
                runtime, _ = self.original_c7_pair(root, operating_system=operating_system)
                manifest = runtime / "airk-install.json"
                identity = CLIENTS.file_sha256(manifest)
                owner = root / "owner"
                owner.mkdir()
                fixture = CLIENTS.Fixture(runtime, owner)
                try:
                    self.assertFalse(fixture.preserve_pair_metadata)
                    with patch.object(fixture, "service_run", side_effect=RuntimeError("stage observed")) as native:
                        with self.assertRaisesRegex(RuntimeError, "stage observed"):
                            fixture.start()
                    native.assert_called_once_with("runtime", "stage", "--source", runtime,
                        "--install-dir", fixture.install, "--state-dir", owner / "state",
                        "--approved-sha256", identity, "--verification-basis", "organization-digest")
                    self.assertFalse((owner / "pair-fixture-payload").exists())
                    self.assertEqual(CLIENTS.file_sha256(manifest), identity)
                finally:
                    fixture.log.close()

    def test_original_pair_fixture_opt_in_stages_original_source_without_receipt_projection(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary).resolve()
            runtime, _ = self.original_c7_pair(root)
            original = {name: (runtime / name).read_bytes() for name in
                        ("airk-install.json", "airk-runtime.json", "airk-build.json")}
            identity = CLIENTS.file_sha256(runtime / "airk-install.json")
            owner = root / "owner"; owner.mkdir()
            fixture = CLIENTS.Fixture(runtime, owner, preserve_pair_metadata=True)
            installed = fixture.install / "runtimes" / identity
            calls = []
            def native(*args, **kwargs):
                calls.append(args)
                if args[:2] == ("runtime", "stage"):
                    source = Path(args[args.index("--source") + 1])
                    self.assertEqual(source, runtime)
                    CLIENTS.shutil.copytree(source, installed)
                    fixture.control.mkdir(parents=True)
                    value = {}
                elif args[:2] == ("runtime", "activate"):
                    value = {}
                else:
                    self.assertEqual(args[:2], ("runtime", "inspect"))
                    value = {"control_dir": str(fixture.control), "executable": str(installed / "airksvc.exe")}
                return subprocess.CompletedProcess(args, 0, json.dumps(value), "")
            try:
                with patch.object(fixture, "service_run", side_effect=native), patch.object(fixture, "rpc", return_value={
                    "status":"health","observation":{"runtime_sha256":identity,
                        "executable_sha256":CLIENTS.file_sha256(runtime / "airksvc.exe")}}), \
                     patch.object(CLIENTS.subprocess, "Popen") as spawned:
                    fixture.start()
                spawned.assert_not_called()
                self.assertEqual(len(calls), 3)
                self.assertFalse((owner / "pair-fixture-payload").exists())
                self.assertEqual({name: (installed / name).read_bytes() for name in original}, original)
                self.assertEqual({name: (runtime / name).read_bytes() for name in original}, original)
            finally: fixture.log.close()

    def test_original_pair_fixture_refuses_unverified_mismatched_or_invented_build_authority(self):
        for mutation in ("build_schema", "missing_report", "unknown_field", "foreign_pair", "unsealed_build", "image", "unsafe_path"):
            with self.subTest(mutation=mutation), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary).resolve()
                runtime, _ = self.original_c7_pair(root)
                manifest_path = runtime / "airk-install.json"
                manifest = json.loads(manifest_path.read_text())
                receipt = json.loads((runtime / "airk-build.json").read_text())
                if mutation == "build_schema": receipt["schema"] = 1
                if mutation == "missing_report": receipt.pop("airkctl_static_imports")
                if mutation == "unknown_field": receipt["invented_source_authority"] = True
                if mutation == "foreign_pair": receipt["runtime"]["airk_sha256"] = "f" * 64
                if mutation == "unsealed_build": receipt["source"]["sha256"] = "f" * 64
                (runtime / "airk-build.json").write_text(json.dumps(receipt))
                if mutation != "unsealed_build":
                    manifest["files"]["airk-build.json"] = CLIENTS.file_sha256(runtime / "airk-build.json")
                if mutation == "image": (runtime / "airk.exe").write_bytes(b"tampered image")
                if mutation == "unsafe_path": manifest["files"]["../foreign"] = "f" * 64
                manifest_path.write_text(json.dumps(manifest))
                with self.assertRaises(ValueError): CLIENTS.original_split_pair_payload(runtime)
                owner = root / "owner"; owner.mkdir()
                with self.assertRaises(ValueError): CLIENTS.Fixture(runtime, owner, preserve_pair_metadata="yes")
                self.assertFalse((owner / "service.stderr").exists())

    def test_original_pair_raw_metadata_refuses_duplicates_before_object_validation(self):
        for raw in ('{"source":{"files":0,"files":1834}}',
                    '{"runtime":{"airkctl_sha256":"wrong","airkctl_sha256":"right"}}',
                    '{"runtime":{},"runtime":{}}'):
            with self.assertRaisesRegex(ValueError, "Duplicate"):
                CLIENTS.original_pair_json(raw)
        with tempfile.TemporaryDirectory() as temporary:
            runtime, _ = self.original_c7_pair(Path(temporary).resolve())
            build = runtime / "airk-build.json"
            raw = build.read_text()
            raw = raw.replace('"runtime":', '"runtime":{},"runtime":', 1)
            build.write_text(raw)
            path = runtime / "airk-install.json"
            manifest = json.loads(path.read_text())
            manifest["files"]["airk-build.json"] = CLIENTS.file_sha256(build)
            path.write_text(json.dumps(manifest))
            with self.assertRaisesRegex(ValueError, "Duplicate"):
                CLIENTS.original_split_pair_payload(runtime)

    def test_original_pair_opt_in_bounds_before_any_metadata_parser_or_hasher(self):
        for name, maximum in (("airk-runtime.json", 4096), ("airk-install.json", 512 * 1024),
                              ("airk-build.json", 16384)):
            with self.subTest(name=name), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary).resolve()
                runtime, _ = self.original_c7_pair(root)
                path = runtime / name
                raw = path.read_bytes()
                path.write_bytes(raw + b" " * (maximum + 1 - len(raw)))
                if name != "airk-install.json":
                    manifest_path = runtime / "airk-install.json"
                    manifest = json.loads(manifest_path.read_text())
                    manifest["files"][name] = CLIENTS.file_sha256(path)
                    manifest_path.write_text(json.dumps(manifest))
                with patch.object(CLIENTS, "original_pair_json", side_effect=AssertionError("parsed before bound")), \
                     patch.object(CLIENTS, "file_sha256", side_effect=AssertionError("hashed before bound")):
                    with self.assertRaisesRegex(ValueError, "bound"):
                        CLIENTS.original_split_pair_payload(runtime)
                owner = root / "owner"; owner.mkdir()
                with patch.object(CLIENTS, "classify_runtime", side_effect=AssertionError("classified before bound")):
                    with self.assertRaisesRegex(ValueError, "bound"):
                        CLIENTS.Fixture(runtime, owner, preserve_pair_metadata=True)
                self.assertFalse((owner / "service.stderr").exists())

    def test_split_pair_routes_user_commands_to_airkctl_and_service_operations_to_airk(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary).resolve()
            runtime, _ = self.original_c7_pair(root)
            owner = root / "owner"
            owner.mkdir()
            with self.assertRaisesRegex(ValueError, "--airkctl"):
                CLIENTS.Fixture(runtime, owner, cli=runtime / "airksvc.exe")
            self.assertFalse((owner / "service.stderr").exists())
            fixture = CLIENTS.Fixture(runtime, owner, cli=runtime / "airk.exe")
            try:
                self.assertEqual((fixture.binary, fixture.cli), (runtime / "airksvc.exe", runtime / "airk.exe"))
                self.assertTrue(fixture.single_image and fixture.managed_installation)
                service, cli = str(runtime / "airksvc.exe"), str(runtime / "airk.exe")
                self.assertEqual(fixture.user_command("search", "x"), [cli, "search", "x"])
                self.assertEqual(fixture.service_command("runtime", "inspect"),
                                 [service, "__airk_role", "setup-interim", "runtime", "inspect"])
                self.assertEqual(fixture.service_command("--version", selector=False), [service, "--version"])
                calls, state = [], {}
                def native(command, **kwargs):
                    calls.append(command)
                    arguments = command[1:]
                    if command[0] == service:
                        self.assertEqual(arguments[:2], ["__airk_role", "setup-interim"])
                        operation = arguments[2:4]
                        if operation == ["runtime", "stage"]:
                            source = Path(arguments[arguments.index("--source") + 1])
                            # A current pair stages its original, unprojected payload.
                            self.assertEqual(source, runtime)
                            self.assertFalse((owner / "pair-fixture-payload").exists())
                            state["identity"] = CLIENTS.file_sha256(source / "airk-install.json")
                            installed = fixture.install / "runtimes" / state["identity"]
                            CLIENTS.shutil.copytree(source, installed)
                            fixture.control.mkdir(parents=True)
                            value = {}
                        elif operation == ["runtime", "inspect"]:
                            value = {"control_dir": str(fixture.control),
                                     "executable": str(fixture.install / "runtimes" / state["identity"] / "airksvc.exe")}
                        else:
                            self.assertEqual(operation, ["runtime", "activate"])
                            value = {}
                    else:
                        self.assertEqual(command[0], cli)
                        self.assertEqual(arguments[:4], ["service", "rpc", "--runtime-dir", str(fixture.control)])
                        self.assertEqual(json.loads(kwargs["input"]), "health")
                        value = {"status": "health", "observation": {
                            "instance": "a" * 32, "runtime_sha256": state["identity"],
                            "executable_sha256": CLIENTS.file_sha256(runtime / "airksvc.exe")}}
                    return subprocess.CompletedProcess(command, 0, json.dumps(value), "")
                with patch.object(CLIENTS.subprocess, "run", side_effect=native), \
                     patch.object(CLIENTS.subprocess, "Popen") as process:
                    fixture.start()
                process.assert_not_called()
                self.assertEqual([call[0] for call in calls], [service, service, service, cli])
                self.assertEqual(fixture.binary, fixture.install / "runtimes" / state["identity"] / "airksvc.exe")
                self.assertEqual(fixture.cli, runtime / "airk.exe")
            finally:
                fixture.log.close()

    def test_compatibility_matrix_executes_real_setup_and_scope_building(self):
        for schema, authority in ((1,"legacy"),(1,"catalog"),(2,"catalog")):
            with self.subTest(schema=schema, authority=authority), tempfile.TemporaryDirectory() as temporary:
                owner=Path(temporary).resolve()
                runtime=owner/"runtime";runtime.mkdir()
                source=owner/"source";source.mkdir()
                data=owner/"data";data.mkdir()
                (data/"fiction").mkdir()
                metadata={"schema":schema,"version":"1.8.14" if schema==2 else "1.8.12","os":"windows","arch":"x86_64","airk_sha256":"a"*64}
                if schema==1:metadata["embed_sha256"]="b"*64
                (runtime/"airk-runtime.json").write_text(json.dumps(metadata))
                build={"runtime":metadata,"source":{"sha256":"c"*64}}
                (runtime/"airk-build.json").write_text(json.dumps(build))
                digest=lambda path: CLIENTS.hashlib.sha256(path.read_bytes()).hexdigest()
                manifest={"files":{name:digest(runtime/name) for name in ("airk-runtime.json","airk-build.json")}}
                (runtime/"airk-install.json").write_text(json.dumps(manifest))
                key=(digest(runtime/"airk-install.json"),"c"*64)
                contract={"version":"1.8.12","authority":authority,"input_owner":"legacy_cli" if authority=="legacy" else "native_administrative","migration_path":"unverified" if authority=="legacy" else "reviewed_catalog","historical_contract_review_revision":"reviewed-test-source"}
                with patch.dict(CLIENTS.REVIEWED_RUNTIME_CONTRACTS,{key:contract}):
                    compatibility=CLIENTS.runtime_compatibility(runtime)
                fixture=CLIENTS.Fixture.__new__(CLIENTS.Fixture)
                fixture.compatibility=compatibility;fixture.single_image=schema==2
                fixture.control=owner/"control";fixture.projects={};fixture.scopes={}
                registration={"binding":"d"*64,"root":str(source),"data_root":str(data/"fiction" if authority=="catalog" else data),"collection":"fiction"}
                calls=[]
                def rpc(method):
                    calls.append(method)
                    if method=="request_epoch":return {"namespace":"e"*32,"epoch":1}
                    kind=next(iter(method)); request=method[kind]
                    if kind=="register":return {"project":{"registration":request["project"]}}
                    if kind=="catalog_host_context":return {"descriptor":{"catalog_revision":9,"namespace":"e"*32}}
                    if kind=="catalog_index_setup_draft":return {"draft":{"opaque":"setup"}}
                    if kind=="catalog_index_setup_apply":return {"status":"catalog_index_setup_applied","receipt":{"stage":"ready","catalog_revision":2,"index_id":"idx","source_ids":["src"]}}
                    if kind=="catalog_preview":return {"preview_digest":"f"*64}
                    if kind=="catalog_apply":return {"status":"catalog_applied","receipt":{"catalog_revision":5}}
                    if kind=="catalog_grant_draft":return {"draft":{"request":{"operation":{"grant":{"id":"grant"}}},"preview_digest":"f"*64}}
                    if kind=="catalog_detail":return {"detail":{"item":{"value":{"backing":registration}}}}
                    raise AssertionError(method)
                fixture.rpc=rpc
                fixture.run=Mock(return_value=subprocess.CompletedProcess([],0,json.dumps(registration),""))
                fixture.register("fiction",source,data)
                self.assertEqual(fixture.projects["fiction"],registration)
                arguments=fixture.arguments("fiction")
                self.assertEqual(compatibility["transport"],"https" if schema==2 else "stdio")
                self.assertEqual(compatibility["original_scope"],"catalog_session" if authority=="catalog" else "service_project")
                if authority=="catalog":
                    fixture.run.assert_not_called()
                    self.assertIn("catalog_index_setup_apply",[next(iter(call)) for call in calls if isinstance(call,dict)])
                    self.assertNotIn("register",[next(iter(call)) for call in calls if isinstance(call,dict)])
                    self.assertEqual(arguments[:3],["--service-runtime-dir",str(fixture.control),"--catalog-session"])
                    self.assertEqual(json.loads(arguments[3]),{**fixture.scopes["fiction"],"expected_catalog_revision":9})
                    with self.assertRaisesRegex(AssertionError,"canonical Catalog retirement"):fixture.remove("fiction")
                else:
                    fixture.run.assert_called_once_with("--root",source,"--data-dir",data,"--collection","fiction","service","prepare-registration")
                    self.assertEqual(arguments,fixture.management_arguments("fiction"))
                if schema==1:
                    with self.assertRaisesRegex(ValueError,"Unreviewed managed predecessor"):
                        CLIENTS.runtime_compatibility(runtime)
                    manifest["files"]["airk-build.json"]="0"*64
                    (runtime/"airk-install.json").write_text(json.dumps(manifest))
                    with self.assertRaisesRegex(ValueError,"not sealed"):
                        CLIENTS.runtime_compatibility(runtime)

    def test_split_client_registers_through_native_setup_and_names_its_index(self):
        fixture = CLIENTS.Fixture.__new__(CLIENTS.Fixture)
        fixture.compatibility = {"authority": "catalog", "topology": "split_pair"}
        fixture.control = Path("owned-control")
        fixture.projects, fixture.scopes = {}, {}
        fixture.job_timeout = 10
        source, parent = Path("fixture-source"), Path("fixture-data")
        registration = {"binding": "fixture-binding", "root": str(source),
                        "data_root": str(parent / "fiction"), "collection": "fiction"}
        request = {"caller": "original-caller", "key": {"nonce": "original-nonce"},
                   "registration": registration}
        fixture.rpc = Mock(side_effect=AssertionError("The public command answers for its own request"))
        def reply(code, **members):
            return subprocess.CompletedProcess([], code, json.dumps({
                "schema": "airk.cli/1", "ok": code == 0, "command": "folder add", **members}), "")
        pending = {"code": "change_pending", "retryable": True, "request_id": "rq-1"}
        preview = reply(0, data={"request_id": "rq-1", "draft": {"request": request}})
        done = reply(0, data={"request_id": "rq-1", "receipt": {"request": request, "stage": "ready", "index_id": "idx-exact"}})
        fixture.run = Mock(side_effect=[preview, reply(6, error=pending), done])
        with patch.object(Path, "samefile", autospec=True, side_effect=lambda a, b: a == b):
            fixture.register("fiction", source, parent)
        self.assertEqual(fixture.projects["fiction"], registration)
        self.assertEqual(fixture.scopes["fiction"], {"index_id": "idx-exact"})
        command = ("--service-runtime-dir", "owned-control", "folder", "add", source, "--name", "fiction",
                   "--storage", parent / "fiction", "--watch", "off")
        self.assertEqual([call.args for call in fixture.run.call_args_list],
                         [(*command, "--preview", "--json"), *[(*command, "--apply", "rq-1", "--json")] * 2])
        fixture.owner_control = Mock(return_value={"status": "tool_result", "result": {
            "content": [{"type": "text", "text": '{"hits":[]}'}]}})
        self.assertEqual(fixture.tool("fiction", "airk_search", {"query": "marker"}), {"hits": []})
        self.assertEqual(fixture.owner_control.call_args.args[0]["tools_call"]["selection"],
                         {"open": {"index_ids": ["idx-exact"], "index_set_ids": []}})
        self.assertEqual(fixture.run.call_count, 3)
        # Only the accepted change of this request is finished by repeating it.
        for refusal in (reply(6, error={**pending, "request_id": "rq-2"}), reply(6, error={**pending, "retryable": False}),
                        reply(1, error=pending), reply(6, error={**pending, "code": "service_request_outcome_unknown"}),
                        reply(0, data={"receipt": {"request": request, "stage": "reserved", "index_id": "idx-exact"}}),
                        reply(0, data={"receipt": {"request": {}, "stage": "ready", "index_id": "idx-exact"}})):
            fixture.run = Mock(side_effect=[preview, refusal])
            with self.subTest(refusal=refusal.stdout), self.assertRaises(AssertionError):
                fixture.register("fiction", source, parent)
            self.assertEqual(fixture.run.call_count, 2)

    def test_public_reads_repeat_only_documents_that_say_they_are_retryable(self):
        fixture = CLIENTS.Fixture.__new__(CLIENTS.Fixture)
        fixture.control = Path("owned-control")
        def reply(code, **members):
            return subprocess.CompletedProcess([], code, json.dumps({
                "schema": "airk.cli/1", "ok": code == 0, "command": "search", **members}), "")
        busy = reply(1, error={"code": "publication_busy", "retryable": True, "retry_after_ms": 1})
        fixture.run = Mock(side_effect=[busy, reply(0, data={"results": []})])
        self.assertEqual(fixture.public_read("search", "marker"), {"results": []})
        self.assertEqual(fixture.run.call_args.args, ("--service-runtime-dir", "owned-control", "search", "marker", "--json"))
        fixture.run = Mock(return_value=reply(1, error={"code": "scope_unknown", "retryable": False}))
        with self.assertRaisesRegex(AssertionError, "scope_unknown"):
            fixture.public_read("search", "marker")
        fixture.run.assert_called_once()
        fixture.run = Mock(return_value=busy)
        with self.assertRaisesRegex(AssertionError, "publication_busy"):
            fixture.public("search", "marker")
        fixture.run.assert_called_once()

    def test_public_documents_must_be_one_clean_line_that_agrees_with_the_exit_status(self):
        self.assertEqual([CLIENTS.public_command(words) for words in (
            ("search", "probe"), ("index", "refresh", "--in", "idx"), ("help",), ("folder", "add", Path("source")))],
            ["search", "index refresh", "help", "folder add"])
        done = {"schema": "airk.cli/1", "ok": True, "command": "search", "data": {"results": []}}
        self.assertEqual(CLIENTS.public_data(subprocess.CompletedProcess([], 0, json.dumps(done), ""), "search"),
                         {"results": []})
        for code, value, stderr in ((1, done, ""), (0, {**done, "ok": False}, ""), (0, {**done, "schema": "airk.cli/2"}, ""),
                                    (0, done, "warning"), (0, {**done, "command": "read"}, ""), (0, {**done, "data": {}}, ""),
                                    (0, {**done, "data": ["text"]}, ""), (0, {**done, "error": {"code": "internal"}}, "")):
            with self.subTest(code=code, value=value, stderr=stderr), self.assertRaises(AssertionError):
                CLIENTS.public_data(subprocess.CompletedProcess([], code, json.dumps(value), stderr), "search")

    def test_a_public_refusal_has_its_exact_exit_command_code_and_retry_answer(self):
        refused = {"schema": "airk.cli/1", "ok": False, "command": "search",
                   "error": {"code": "scope_name_unknown", "retryable": False, "message": "Unknown."}}
        def check(code, value, stderr=""):
            return CLIENTS.public_refusal(subprocess.CompletedProcess([], code, json.dumps(value), stderr),
                                          "search", "scope_name_unknown", exit=1)
        self.assertEqual(check(1, refused), refused["error"])
        for code, value, stderr in ((2, refused, ""), (0, refused, ""), (1, {**refused, "command": "read"}, ""),
                                    (1, {**refused, "data": {"results": []}}, ""), (1, {**refused, "data": None}, ""),
                                    (1, {**refused, "error": {**refused["error"], "code": "registry_busy"}}, ""),
                                    (1, {**refused, "error": {**refused["error"], "retryable": True}}, ""),
                                    (1, {**refused, "error": {"code": "scope_name_unknown"}}, ""), (1, refused, "warning"),
                                    (0, {**refused, "ok": True, "data": {"results": []}}, "")):
            with self.subTest(code=code, value=value, stderr=stderr), self.assertRaises(AssertionError):
                check(code, value, stderr)

    def test_schema_one_catalog_authority_never_selects_fresh_raw_registration(self):
        fixture = CLIENTS.Fixture.__new__(CLIENTS.Fixture)
        fixture.single_image = False
        fixture.compatibility = {"authority": "catalog"}
        fixture.projects, fixture.scopes = {}, {}
        fixture.run = Mock(side_effect=AssertionError("catalog authority selected fresh raw registration"))
        fixture.rpc = Mock(side_effect=RuntimeError("reviewed setup reached"))
        with self.assertRaisesRegex(RuntimeError, "reviewed setup reached"):
            fixture.register("fixture", Path("source"), Path("data"))
        fixture.run.assert_not_called()

    def test_management_arguments_use_exact_saved_registration_while_modern_evidence_stays_scoped(self):
        for modern in (False, True):
            with self.subTest(single_image=modern):
                fixture = CLIENTS.Fixture.__new__(CLIENTS.Fixture)
                fixture.single_image = modern
                fixture.compatibility = {"authority": "catalog" if modern else "legacy"}
                fixture.control = Path("owned-control")
                registration = {"binding":"native-project-binding","root":"native-original-source",
                                "data_root":"native-owned-index-data","collection":"native-collection"}
                fixture.projects = {"fixture-alias":registration}
                fixture.scopes = {"fixture-alias":{"context_key":"original-key","namespace":"original-namespace",
                                                 "expected_catalog_revision":4,"grant_id":"original-grant"}}
                fixture.rpc = Mock(return_value={"descriptor":{"namespace":"original-namespace","catalog_revision":5}})
                expected = ["--service-runtime-dir","owned-control","--service-project",registration["binding"],
                            "--root",registration["root"],"--data-dir",registration["data_root"],
                            "--collection",registration["collection"]]
                self.assertEqual(fixture.management_arguments("fixture-alias"), expected)
                fixture.rpc.assert_not_called()
                with self.assertRaises(KeyError):
                    fixture.management_arguments("unregistered-foreign-project")
                evidence = fixture.arguments("fixture-alias")
                if modern:
                    self.assertEqual(evidence[:3], ["--service-runtime-dir","owned-control","--catalog-session"])
                    self.assertEqual(json.loads(evidence[3]), {**fixture.scopes["fixture-alias"],"expected_catalog_revision":5})
                    self.assertNotIn("--service-project", evidence)
                else:
                    self.assertEqual(evidence, expected)
                self.assertEqual(fixture.projects["fixture-alias"], registration)
                self.assertEqual(fixture.scopes["fixture-alias"]["expected_catalog_revision"], 4)

    def test_shared_fixture_callers_leave_reserved_native_state_uncreated(self):
        scripts = ("benchmark-code.py", "check-document-tables.py",
                   "check-publication-faults.py", "check-usage-inputs.py", "check-storage-lifecycle.py")
        for script in scripts:
            with self.subTest(script=script), tempfile.TemporaryDirectory() as temporary:
                spec = importlib.util.spec_from_file_location("layout_" + script.replace("-", "_"), Path(__file__).parents[1] / script)
                module = importlib.util.module_from_spec(spec)
                spec.loader.exec_module(module)
                binary = Path(temporary) / "airk"
                binary.write_bytes(b"fixture only")
                preserve_pair = script in ("check-publication-faults.py", "check-storage-lifecycle.py")
                def at_boundary(runtime, owner, cli=None, *, preserve_pair_metadata=False):
                    self.assertIsNone(cli, "No --airkctl was given")
                    self.assertEqual(preserve_pair_metadata, preserve_pair)
                    self.assertFalse((owner / "state").exists(), "Native state must be created privately by the installer")
                    self.assertTrue((owner / "index-data").is_dir())
                    raise RuntimeError("verified roots before native stage")
                arguments = [script, "--binary", str(binary)]
                if preserve_pair:
                    arguments.append("--preserve-pair-metadata")
                if script.startswith("benchmark-"):
                    arguments += ["--output", str(Path(temporary) / "report.json")]
                with contextlib.ExitStack() as stack:
                    stack.enter_context(patch("sys.argv", arguments))
                    stack.enter_context(patch.object(module.clients, "owned_client_fixture", tempfile.TemporaryDirectory))
                    target = "UsageFixture" if script == "check-usage-inputs.py" else "FaultFixture" if script == "check-publication-faults.py" else "Fixture"
                    owner = module if target != "Fixture" else module.clients
                    constructor = stack.enter_context(patch.object(owner, target, side_effect=at_boundary))
                    if script == "check-usage-inputs.py":
                        stack.enter_context(patch.object(module, "retained_usage_fixture", tempfile.TemporaryDirectory))
                    with self.assertRaisesRegex(RuntimeError, "verified roots"):
                        if script == "check-publication-faults.py":
                            base = Path(temporary) / "publication"
                            base.mkdir()
                            module.run_campaign(binary, base, 1, None, preserve_pair_metadata=True)
                        else:
                            module.main()
                    constructor.assert_called_once()

    def test_publication_fault_signals_only_retained_child_after_native_identity_check(self):
        spec = importlib.util.spec_from_file_location("fault_identity_test", Path(__file__).parents[1] / "check-publication-faults.py")
        faults = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(faults)
        with tempfile.TemporaryDirectory() as temporary:
            owner = Path(temporary).resolve()
            binary = owner / "install" / "runtimes" / "fixture" / "airk"
            binary.parent.mkdir(parents=True)
            binary.write_bytes(b"sealed fixture")
            fixture = faults.FaultFixture.__new__(faults.FaultFixture)
            fixture.owner, fixture.install, fixture.binary = owner, owner / "install", binary
            fixture.single_image = True
            fixture.compatibility = {"authority":"catalog", "startup":"managed_install"}
            fixture.managed_health = {"process_id": 123, "instance": "native-instance"}
            fixture.assert_alive = Mock()
            child = Mock(pid=123, returncode=-9)
            child.poll.return_value = None
            fixture.child = child
            proof = fixture.inject_death()
            fixture.assert_alive.assert_called_once()
            child.kill.assert_called_once()
            child.wait.assert_called_once_with(timeout=30)
            self.assertEqual(proof["owner"], fixture.managed_health)
            self.assertTrue(proof["observed_exit"])
            self.assertTrue((owner / "fault-process-receipts.jsonl").is_file())
            for mismatch in ("native", "pid", "outside"):
                child.reset_mock()
                fixture.assert_alive = Mock(side_effect=AssertionError("changed native instance") if mismatch == "native" else None)
                fixture.managed_health = {"process_id": 124 if mismatch == "pid" else 123}
                fixture.binary = owner if mismatch == "outside" else binary
                with self.subTest(mismatch=mismatch), self.assertRaises(AssertionError):
                    fixture.inject_death()
                child.kill.assert_not_called()

    def test_fault_transition_observes_initial_exit_without_signaling_a_discovered_pid(self):
        spec = importlib.util.spec_from_file_location("fault_drain_test", Path(__file__).parents[1] / "check-publication-faults.py")
        faults = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(faults)
        fixture = Mock(binary=Path(__file__).resolve(), control=Path("owned/control"))
        fixture.assert_alive = Mock()
        fixture.managed_health = {"process_id": 123, "instance": "original"}
        held = Mock()
        held.observation.return_value = {"path": str(fixture.binary), "user": "owner"}
        held.gone.side_effect = [False, True]
        backend = Mock(user="owner")
        backend.open.return_value = held
        fixture.run.side_effect = [subprocess.CompletedProcess([], 0, '{"status":"stopping"}'), subprocess.CompletedProcess([], 1, '')]
        with patch.object(faults.platform, "system", return_value="Windows"), patch.object(faults.processes, "_backend", return_value=backend):
            receipt = faults.drain_initial_owner(fixture)
        self.assertEqual(receipt, {"instance": "original", "process_id": 123, "observed_exit": True, "signals_sent": 0})
        held.close.assert_called_once()
        fixture.assert_alive.assert_called_once()
        fixture.run.assert_any_call("service", "shutdown", "--runtime-dir", fixture.control)
        fixture.run.reset_mock()
        held.gone.side_effect = None
        held.gone.return_value = False
        held.observation.return_value = {"path": str(fixture.binary), "user": "foreign"}
        with patch.object(faults.platform, "system", return_value="Windows"), patch.object(faults.processes, "_backend", return_value=backend), self.assertRaises(AssertionError):
            faults.drain_initial_owner(fixture)
        fixture.run.assert_not_called()

    def test_explicit_tmpfs_fault_fixture_retains_failed_state_and_cleans_success(self):
        spec = importlib.util.spec_from_file_location("fault_retention_test", Path(__file__).parents[1] / "check-publication-faults.py")
        faults = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(faults)
        with tempfile.TemporaryDirectory() as temporary:
            with self.assertRaisesRegex(RuntimeError, "unknown stop"):
                with faults.owned_fault_fixture(Path(temporary)) as failed:
                    (Path(failed) / "receipt").write_text("owned unresolved state")
                    raise RuntimeError("unknown stop")
            self.assertEqual((Path(failed) / "receipt").read_text(), "owned unresolved state")
            with faults.owned_fault_fixture(Path(temporary)) as success:
                self.assertTrue(Path(success).is_relative_to(Path(temporary)))
            self.assertFalse(Path(success).exists())

    def test_source_work_completion_uses_exact_management_project_and_watermarks(self):
        project = "owned-project"
        progress = {"status": "progress", "project": project, "pending_job": None, "queued_jobs": [],
                    "observation": None, "queue_truncated": False, "project_paused": False}
        watch = {"status": "watch", "project": project, "observation": {"enabled": True, "configuration_observed": True,
                 "requested_revision": 3, "completed_revision": 3, "failure": None,
                 "automatic_retries_exhausted": False, "automatic_retry_canceled": False}}
        self.assertTrue(CLIENTS.source_work_settled(progress, watch, project))
        for field, value in (("pending_job", {"project": project}), ("queued_jobs", [{"project": project}]),
                             ("queue_truncated", True), ("queue_truncated", None), ("project_paused", True),
                             ("observation", {"worker": {"project": project}, "job": {"project": project, "state": "running"}})):
            with self.subTest(busy=field):
                self.assertFalse(CLIENTS.source_work_settled({**progress, field: value}, watch, project))
        for field, value in (("completed_revision", 2), ("enabled", False), ("configuration_observed", False)):
            with self.subTest(watch=field):
                self.assertFalse(CLIENTS.source_work_settled(progress, {**watch, "observation": {**watch["observation"], field: value}}, project))
        for field, value in (("project", "foreign"), ("pending_job", {"project": "foreign"}),
                             ("queued_jobs", [{"project": "foreign"}]),
                             ("observation", {"worker": {"project": "foreign"}, "job": {"project": project}})):
            with self.subTest(crossed=field), self.assertRaises(AssertionError):
                CLIENTS.source_work_settled({**progress, field: value}, watch, project)
        with self.assertRaises(AssertionError):
            CLIENTS.source_work_settled(progress, {**watch, "project": "foreign"}, project)
        for field, value in (("completed_revision", 4), ("requested_revision", True), ("failure", "watch_failed"),
                             ("automatic_retries_exhausted", True), ("automatic_retry_canceled", True)):
            with self.subTest(invalid_watch=field), self.assertRaises(AssertionError):
                CLIENTS.source_work_settled(progress, {**watch, "observation": {**watch["observation"], field: value}}, project)

    def test_folder_freshness_is_dated_and_carries_no_scheduler_state(self):
        current = {"index_id": "idx_" + "01" * 16, "describes": "folder", "state": "current", "checked_unix_ms": 7, "last_reconciled_unix_ms": 7}
        job = {"job_id": "05" * 32, "processed": 1, "total": 2}
        for accepted in (current, {**current, "state": "unknown", "reason": "unwatched", "checked_unix_ms": 9},
                         {"describes": "folder", "state": "refreshing", "checked_unix_ms": 9, "job": job},
                         {"describes": "folder", "state": "unknown", "reason": "reconciliation_failed", "checked_unix_ms": 9,
                          "failure": "storage_full"}):
            CLIENTS.assert_folder_freshness({"freshness": accepted})
        for field, value in (("state", "idle"), ("state", "unknown"), ("checked_unix_ms", 8), ("checked_unix_ms", None),
                             ("job", job), ("requested_watermark", 3), ("live_source_verified", False), ("path", "private.md"),
                             ("describes", "public"), ("describes", None)):
            with self.subTest(field=field, value=value), self.assertRaises(AssertionError):
                CLIENTS.assert_folder_freshness({"freshness": {**current, field: value}})

    def test_an_answer_for_a_selection_discloses_no_scheduler_state(self):
        current = {"describes": "selection", "state": "current", "checked_unix_ms": 7, "last_reconciled_unix_ms": 7}
        withheld = {"describes": "selection", "state": "unknown", "reason": "evidence_unavailable", "checked_unix_ms": 9}
        for accepted in (current, withheld):
            CLIENTS.assert_folder_freshness({"freshness": accepted})
        job = {"job_id": "05" * 32, "processed": 1, "total": 2}
        for changed in ({"state": "refreshing", "job": job}, {"state": "changes_detected"}, {"reason": "paused"},
                        {"reason": "reconciliation_failed"}, {"failure": "storage_full"}, {"changes": 3},
                        {"last_reconciled_unix_ms": 7}):
            with self.subTest(changed=changed), self.assertRaises(AssertionError):
                CLIENTS.assert_folder_freshness({"freshness": {**withheld, **changed}})

    def test_fixture_cleanup_failure_preserves_primary_and_retains_separate_evidence(self):
        with tempfile.TemporaryDirectory() as temporary:
            fixture = CLIENTS.Fixture.__new__(CLIENTS.Fixture)
            fixture.owner = Path(temporary)
            fixture.close = Mock(side_effect=RuntimeError("runtime_upgrade_in_progress"))
            primary = AssertionError("original saved-index adoption failure")
            try:
                raise primary
            except AssertionError as observed:
                self.assertFalse(fixture.__exit__(type(observed), observed, observed.__traceback__))
                self.assertIs(observed, primary)
                self.assertEqual(str(observed), "original saved-index adoption failure")
            fixture.close.assert_called_once_with()
            records = list(fixture.owner.glob("managed-cleanup-error-*.json"))
            self.assertEqual(len(records), 1)
            record = json.loads(records[0].read_text(encoding="utf-8"))
            self.assertEqual(record["primary_error"]["message"], str(primary))
            self.assertEqual(record["cleanup_error"]["message"], "runtime_upgrade_in_progress")
            self.assertTrue(record["fixture_preserved"])
            self.assertIn(str(records[0]), primary.__notes__[0])

    def test_fixture_cleanup_failure_without_primary_remains_fatal(self):
        with tempfile.TemporaryDirectory() as temporary:
            fixture = CLIENTS.Fixture.__new__(CLIENTS.Fixture)
            fixture.owner = Path(temporary)
            cleanup = RuntimeError("native owner lease remains held")
            fixture.close = Mock(side_effect=cleanup)
            with self.assertRaises(RuntimeError) as caught:
                fixture.__exit__(None, None, None)
            self.assertIs(caught.exception, cleanup)
            self.assertIsNone(fixture.cleanup_failure["primary_error"])
            fixture.close.assert_called_once_with()

    def test_fixture_cleanup_recording_failure_cannot_replace_primary(self):
        with tempfile.TemporaryDirectory() as temporary:
            fixture = CLIENTS.Fixture.__new__(CLIENTS.Fixture)
            fixture.owner = Path(temporary) / "missing-owner"
            fixture.close = Mock(side_effect=RuntimeError("pending accepted operation"))
            primary = AssertionError("first failure")
            self.assertFalse(fixture.__exit__(type(primary), primary, None))
            self.assertIn("could not be written", primary.__notes__[0])
            self.assertFalse(fixture.owner.exists())

    def test_owned_context_uses_explicit_private_base_without_changing_it(self):
        with tempfile.TemporaryDirectory() as temporary:
            base = Path(temporary).resolve()
            marker = base/"preexisting"; marker.write_text("preserved")
            original_mode = base.stat().st_mode
            with private_census_base(base):
                with CLIENTS.owned_client_fixture() as selected:
                    child = Path(selected)
                    self.assertEqual(child.parent,base)
                    self.assertTrue(child.is_dir())
            self.assertFalse(child.exists())
            self.assertEqual(base.stat().st_mode,original_mode)
            self.assertEqual(marker.read_text(),"preserved")
            with private_census_base("relative/unknown"):
                with self.assertRaisesRegex(RuntimeError,"absolute"):
                    with CLIENTS.owned_client_fixture():
                        self.fail("invalid base created a fixture")

    def test_checked_windows_fixture_audits_before_use_and_cleanup(self):
        base = Path("private-base")
        child = base / "airk-service-clients-fixed"
        events = Mock()
        with patch.object(CLIENTS.uuid, "uuid4", return_value=Mock(hex="fixed")), \
                patch.object(CLIENTS, "check_windows_client_fixture", events.check), \
                patch.object(type(child), "mkdir", events.mkdir), \
                patch.object(CLIENTS.shutil, "rmtree", events.cleanup):
            with CLIENTS.checked_windows_client_fixture(base, "human-sid") as selected:
                events.use(selected)
        self.assertEqual(events.mock_calls, [
            call.check(base, child, "human-sid", created=False),
            call.mkdir(mode=0o777),
            call.check(base, child, "human-sid", created=True, prepare_git=True),
            call.use(str(child)),
            call.check(base, child, "human-sid", created=True, audit_tree=True),
            call.cleanup(child),
        ])

    def test_checked_windows_fixture_refusal_and_failure_leave_scope_untouched(self):
        base = Path("private-base")
        with patch.object(type(base), "mkdir") as mkdir, \
                patch.object(CLIENTS.shutil, "rmtree") as cleanup, \
                patch.object(CLIENTS.sys, "stderr") as stderr, \
                patch.object(CLIENTS, "check_windows_client_fixture",
                             side_effect=[RuntimeError("unsafe parent"), None, RuntimeError("failed audit"), None, None]):
            with self.assertRaisesRegex(RuntimeError, "unsafe parent"):
                with CLIENTS.checked_windows_client_fixture(base, "human-sid"):
                    self.fail("unsafe parent was used")
            mkdir.assert_not_called()
            with self.assertRaisesRegex(RuntimeError, "failed audit"):
                with CLIENTS.checked_windows_client_fixture(base, "human-sid"):
                    self.fail("unaudited directory was used")
            with self.assertRaisesRegex(ValueError, "native failure"):
                with CLIENTS.checked_windows_client_fixture(base, "human-sid"):
                    raise ValueError("native failure")
            self.assertEqual(mkdir.call_count, 2)
            cleanup.assert_not_called()
            self.assertEqual(sum("Preserving failed owned" in str(item) for item in stderr.mock_calls), 2)

    def test_checked_windows_tree_audit_refusal_preserves_diagnostics(self):
        base = Path("private-base")
        with patch.object(type(base), "mkdir"), \
                patch.object(CLIENTS.shutil, "rmtree") as cleanup, \
                patch.object(CLIENTS.sys, "stderr") as stderr, \
                patch.object(CLIENTS, "check_windows_client_fixture",
                             side_effect=[None, None, RuntimeError("foreign output owner")]) as check:
            with self.assertRaisesRegex(RuntimeError, "foreign output owner"):
                with CLIENTS.checked_windows_client_fixture(base, "human-sid") as selected:
                    child = Path(selected)
            check.assert_called_with(base, child, "human-sid", created=True, audit_tree=True)
            cleanup.assert_not_called()
            stderr.write.assert_any_call("Preserving failed owned native client fixture: " + str(child))

    def test_checked_windows_opt_in_cannot_silently_use_default_scratch(self):
        with patch.dict(CLIENTS.os.environ, {
            "AIRK_PRIVATE_CENSUS_BASE": "", "AIRK_PRIVATE_CENSUS_EXPECTED_SID": "human-sid",
        }), patch.object(CLIENTS.tempfile, "TemporaryDirectory") as ordinary:
            with self.assertRaisesRegex(RuntimeError, "requires Windows and an explicit private base"):
                with CLIENTS.owned_client_fixture():
                    self.fail("explicit SID used default scratch")
            ordinary.assert_not_called()

    @unittest.skipUnless(CLIENTS.os.name == "nt", "requires Windows path selection")
    def test_explicit_windows_private_base_selects_checked_creation(self):
        base = Path(CLIENTS.__file__).resolve().parent
        with patch.dict(CLIENTS.os.environ, {
            "AIRK_PRIVATE_CENSUS_BASE": str(base), "AIRK_PRIVATE_CENSUS_EXPECTED_SID": "human-sid",
        }), patch.object(CLIENTS, "checked_windows_client_fixture") as checked, \
                patch.object(CLIENTS.tempfile, "TemporaryDirectory") as ordinary:
            checked.return_value.__enter__.return_value = "checked-scratch"
            with CLIENTS.owned_client_fixture() as selected:
                self.assertEqual(selected, "checked-scratch")
            checked.assert_called_once_with(base, "human-sid")
            ordinary.assert_not_called()

    def test_maintenance_submission_uses_explicit_owner_and_never_the_read_selector(self):
        fixture = CLIENTS.Fixture.__new__(CLIENTS.Fixture)
        fixture.control = Path("owned-control")
        fixture.projects = {"a":{"binding":"exact-binding","root":"owned-source","data_root":"owned-data","collection":"a"}}
        fixture.arguments = lambda _: self.fail("scoped read selector used for maintenance")
        with patch.object(fixture,"run",return_value=subprocess.CompletedProcess([],0,'{"job":{"id":"one-job"}}',"")) as run, patch.object(fixture,"wait",side_effect=lambda result,_expected:result):
            fixture.job("a","index")
        self.assertEqual(run.call_count,1)
        self.assertEqual(run.call_args.args,("--service-runtime-dir","owned-control","--service-project","exact-binding","--root","owned-source","--data-dir","owned-data","--collection","a","index"))

    def test_modern_service_identity_failure_does_not_submit_stop_to_another_instance(self):
        fixture = CLIENTS.Fixture.__new__(CLIENTS.Fixture)
        fixture.single_image, fixture.managed_started, fixture.managed_stop = True, True, None
        fixture.compatibility = {"authority":"catalog", "startup":"managed_install"}
        fixture.managed_health = {"instance":"owned","runtime_sha256":"approved","executable_sha256":"main"}
        fixture.log = Mock()
        with patch.object(fixture,"rpc",return_value={"observation":{"instance":"different","runtime_sha256":"approved","executable_sha256":"main"}}), patch.object(fixture,"run") as run:
            with self.assertRaises(AssertionError):
                fixture.close()
        run.assert_not_called()
        self.assertIsNone(fixture.managed_stop)
        fixture.log.close.assert_called_once()

    def test_catalog_and_retry_inputs_include_query_scope_as_a_native_read(self):
        self.assertIn("airk_query_scope", CLIENTS.TOOLS)
        self.assertIn("airk_query_scope", CLIENTS.RETRYABLE_TOOLS)
        self.assertIn("query_scope", CLIENTS.MCP_TOOLS)
        self.assertEqual((len(CLIENTS.TOOLS), len(CLIENTS.MCP_TOOLS)), (19, 20))

    def test_removed_answer_names_cannot_enter_the_client_probe(self):
        self.assertNotIn("airk_answer", CLIENTS.TOOLS)
        self.assertNotIn("gather_context", CLIENTS.MCP_TOOLS)
        self.assertNotIn("airk_parse", CLIENTS.RETRYABLE_TOOLS)

    def test_legacy_query_scope_never_accepts_catalog_expansion_or_false_completeness(self):
        reply = {"schema": "airk.query-scope/1", "mode": "legacy", "status": "configuration_required",
                 "projects": [], "indexes": [], "sources": [], "grant": None, "scope_revision": None,
                 "truncated": False, "continuation": None}
        CLIENTS.assert_legacy_query_scope(reply)
        for field, value in (("projects", [{"id": "unselected"}]), ("indexes", ["unselected"]),
                             ("sources", ["private"]), ("grant", "invented"), ("scope_revision", 1),
                             ("mode", "reviewed"), ("status", "complete"), ("truncated", True), ("continuation", "cursor")):
            with self.subTest(field=field), self.assertRaises(AssertionError):
                CLIENTS.assert_legacy_query_scope({**reply, field: value})

    def test_frozen_query_scope_preserves_complete_native_authority_without_catalog_discovery(self):
        selection = {"grant_id": "grt_selected", "expected_grant_revision": 1,
                     "index_id": "idx_selected", "project_ids": ["prj_selected"]}
        grant = {"id": "grt_selected", "revision": 1}
        observation = {"schema": 1, "qualifier": "selected_subset", "provenance": "user_reviewed_project_grant",
                       "grant": grant, "fingerprint": "a" * 64,
                       "members": [{"index_id": "idx_selected", "memberships": [{"project_id": "prj_selected", "membership_revision": 1}],
                                    "source_root_ids": ["src_selected"], "source_revision": 2, "policy_epoch": 0, "policy_digest": None}],
                       "future_provenance": {"retained": True}}
        reply = {"schema": "airk.query-scope/1", "mode": "frozen_single_index", "status": "configuration_required",
                 "catalog_discovery": "unavailable_on_this_connection", "projects": [], "indexes": [], "sources": [],
                 "scope_revision": None, "continuation": None, "truncated": False, "grant": grant,
                 "observed_selection": {"project_ids": ["prj_selected"], "index_ids": ["idx_selected"]},
                 "scope_observation": observation, "reason": "Separate reviewed discovery required."}
        CLIENTS.assert_frozen_query_scope(reply, selection, observation)
        for field in ("scope_revision", "continuation"):
            with self.subTest(missing=field), self.assertRaises(AssertionError):
                CLIENTS.assert_frozen_query_scope({key: value for key, value in reply.items() if key != field}, selection, observation)
        for field, value in (("mode", "reviewed_grant"), ("status", "complete"), ("catalog_discovery", "available"),
                             ("projects", ["foreign"]), ("indexes", ["foreign"]), ("sources", ["foreign"]),
                             ("scope_revision", 1), ("continuation", "cursor"), ("truncated", True),
                             ("grant", {"id": "foreign", "revision": 1}),
                             ("observed_selection", {"project_ids": ["prj_selected", "foreign"], "index_ids": ["idx_selected"]})):
            with self.subTest(field=field), self.assertRaises(AssertionError):
                CLIENTS.assert_frozen_query_scope({**reply, field: value}, selection, observation)
        for field, value in (("fingerprint", "b" * 64), ("provenance", "imported_legacy_snapshot"),
                             ("grant", {"id": "grt_selected", "revision": 2}), ("future_provenance", {})):
            with self.subTest(observation_field=field), self.assertRaises(AssertionError):
                CLIENTS.assert_frozen_query_scope({**reply, "scope_observation": {**observation, field: value}}, selection, observation)
        for field, value in (("index_id", "foreign"), ("memberships", []), ("source_root_ids", ["foreign"]),
                             ("source_revision", 3), ("policy_epoch", 1), ("policy_digest", "b" * 64)):
            changed = copy.deepcopy(observation)
            changed["members"][0][field] = value
            with self.subTest(member_field=field), self.assertRaises(AssertionError):
                CLIENTS.assert_frozen_query_scope({**reply, "scope_observation": changed}, selection, observation)
        for field, value in (("provenance", "imported_legacy_snapshot"), ("qualifier", "complete"),
                             ("grant", {"id": "foreign", "revision": 1}), ("members", [])):
            changed = {**observation, field: value}
            with self.subTest(crossed_baseline=field), self.assertRaises(AssertionError):
                CLIENTS.assert_frozen_query_scope({**reply, "scope_observation": changed}, selection, changed)

    def test_removal_requires_exact_history_proof_and_never_replays_a_pruned_request(self):
        project, job = "a" * 64, "b" * 64
        for outcome in ("confirmed", "crossed", "expired"):
            with self.subTest(outcome=outcome), tempfile.TemporaryDirectory() as directory:
                fixture = self.fixture()
                fixture.control = Path(directory)
                fixture.projects = {"fixture": {"binding": project}}
                fixture.job_timeout = 0.1
                pending = fixture.control / "client-requests"
                pending.mkdir()
                request = {"project": project, "caller": "original-caller", "key": {"nonce": "original-key"}}
                (pending / "original.json").write_text(json.dumps({"request": {"configure_project": request}}), encoding="utf-8")
                observed = {"status": "request_receipt", "job": None, "expired": True}
                if outcome != "expired":
                    observed["removed_project"] = project if outcome == "confirmed" else "c" * 64
                clock, queries = [0.0], []

                def rpc(method, *, deadline=None):
                    queries.append((method, deadline))
                    clock[0] += 0.06
                    return observed

                receipt = subprocess.CompletedProcess([], 0, json.dumps({"status": "job", "job": {"id": job, "project": project}}), "")
                with patch.object(fixture, "enqueue"), patch.object(fixture, "wait"), \
                        patch.object(fixture, "prepare_configuration", return_value={"prepared": "original"}), \
                        patch.object(fixture, "run", return_value=receipt) as submit, \
                        patch.object(fixture, "rpc", side_effect=rpc), \
                        patch.object(CLIENTS.time, "monotonic", side_effect=lambda: clock[0]), \
                        patch.object(CLIENTS.time, "sleep"):
                    if outcome == "confirmed":
                        query, proof = fixture.remove("fixture")
                        self.assertEqual(proof, observed)
                        self.assertIsNone(proof["job"])
                    else:
                        with self.assertRaises(AssertionError):
                            fixture.remove("fixture")
                    submit.assert_called_once_with("service", "requests", "--runtime-dir", fixture.control, "retry", "original")
                expected = {"request_receipt": {"caller": request["caller"], "key": request["key"], "project": project}}
                self.assertTrue(queries)
                self.assertTrue(all(method == expected and deadline == 0.1 for method, deadline in queries))

    def metadata_fixture(self):
        fixture = self.fixture()
        fixture.control = Path("fictional-control")
        return fixture

    def test_scoped_connection_refusal_observes_resources_without_replaying_the_read(self):
        fixture = CLIENTS.Fixture.__new__(CLIENTS.Fixture)
        fixture.compatibility = {"topology": "split_pair"}
        fixture.control = Path("owned-control")
        fixture.scopes = {"project": {"index_id": "idx_" + "01" * 16}}
        body = {"error": {"code": "scoped_connection_unavailable", "query_submitted": False,
                          "retryable": True, "fresh_brokerage_required": True, "retry_after_ms": 100}}
        envelope = {"content": [{"type": "text", "text": json.dumps(body)}],
                    "structuredContent": body, "isError": True}
        fixture.owner_control = Mock(return_value={"status": "tool_result", "result": envelope})
        resources = {"status": "resources", "observation": {"resident_limit": 1, "resident_workers": 1}}
        fixture.rpc = Mock(return_value=resources)
        deadline = 44.0
        with patch.object(CLIENTS.time, "monotonic", return_value=42.0):
            with self.assertRaisesRegex(AssertionError, "scoped_connection_unavailable") as failed:
                fixture.query("project", "tools", "call", "airk_search", "--args", "{}", deadline=deadline)
        self.assertEqual(failed.exception.__notes__, [f"Native resource observation: {resources}"])
        fixture.owner_control.assert_called_once()
        fixture.rpc.assert_called_once_with("resources", deadline=deadline)

    def test_metadata_success_retains_the_complete_native_read_and_original_deadline(self):
        fixture, clock = self.metadata_fixture(), [0.0]
        method = {"job": {"id": "accepted-job"}}
        reply = {"status": "job", "job": {"id": "accepted-job", "state": "succeeded"}, "future_native": {"all": ["retained"]}}
        def run(*args, **kwargs):
            clock[0] += 0.1
            return subprocess.CompletedProcess(args, 0, json.dumps(reply), "")
        with patch.object(fixture, "run", side_effect=run) as transport, \
                patch.object(CLIENTS.time, "monotonic", side_effect=lambda: clock[0]), \
                patch.object(CLIENTS.time, "sleep", side_effect=lambda delay: clock.__setitem__(0, clock[0] + delay)):
            self.assertEqual(fixture.rpc(method, deadline=1.0), reply)
        transport.assert_called_once()
        first = transport.call_args
        self.assertEqual(first.kwargs["input"], json.dumps(method))
        self.assertAlmostEqual(first.kwargs["timeout"], 1.0)

    def test_registry_fixture_classifies_every_wire_method(self):
        source = (Path(__file__).resolve().parents[2] /
                  "crates/airk-core/src/service.rs").read_text(encoding="utf-8")
        declaration = source.split("\npub enum ControlMethod {", 1)[1].split("\n}", 1)[0]
        self.assertNotRegex(declaration, r"(?m)^    #\[serde\(rename")
        variants = re.findall(r"(?m)^    ([A-Z][A-Za-z0-9]+)(?:,| \{|\()", declaration)
        expected = {"_".join(re.findall(r"[A-Z][a-z0-9]*", variant)).lower()
                    for variant in variants}
        self.assertIn("admin_native_open", expected)
        self.assertEqual(set(CLIENTS.REGISTRY_SETTLEMENTS), expected)
        generator = Path(__file__).resolve().parents[1] / "dev/generate-registry-settlements.py"
        result = subprocess.run([sys.executable, "-B", str(generator)],
                                capture_output=True, text=True, timeout=10)
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_registry_fixture_reobserves_reads_and_reuses_saved_keys_without_reopening(self):
        unknown = CLIENTS.REGISTRY_REPLY_UNKNOWN
        with patch.object(CLIENTS.time, "monotonic", return_value=0), \
                patch.object(CLIENTS.time, "sleep"):
            for method, answer in (
                    ({"tools_catalog": {"detail": {"list": {"schemas": True}}}},
                     {"status": "tools_catalog", "document": "{}"}),
                    ({"client_request_prepare": {"caller": "caller", "key": "original",
                                                 "request": {"enqueue": {"key": "original"}}}},
                     {"status": "client_request_prepared", "nonce": "saved", "duplicate": True})):
                with self.subTest(method=method):
                    transport = unittest.mock.Mock(side_effect=[unknown, answer])
                    self.assertEqual(CLIENTS.metadata_rpc(transport, method, deadline=1.0), answer)
                    self.assertEqual([call.args for call in transport.call_args_list],
                                     [(json.dumps(method), 1.0)] * 2)
            for method in ({"connect": {"project": "original"}},
                           {"admin_native_open": {"deadline_ns": 10}}):
                with self.subTest(method=method):
                    transport = unittest.mock.Mock(
                        side_effect=[unknown, AssertionError("unexpected registry replay")])
                    with self.assertRaisesRegex(AssertionError, "outcome unknown"):
                        CLIENTS.metadata_rpc(transport, method, deadline=1.0)
                    transport.assert_called_once_with(json.dumps(method), 1.0)

    def test_unknown_fixture_metadata_uses_the_original_scope_or_receipt(self):
        unknown = {"status": "failure", "code": "registry_response_unknown_retry_with_key"}
        read = {"catalog_detail": {"entity": {"kind": "index", "id": "idx_fixture"},
                                    "expected_catalog_revision": 8}}
        detail = {"status": "catalog_detail", "detail": {"revision": 8}}
        request = {"caller": "original-caller", "key": {"nonce": "saved-nonce"},
                   "expected_catalog_revision": 8}
        apply = {"catalog_apply": {"request": request, "preview_digest": "original-preview"}}
        receipt = {"caller": request["caller"], "key": request["key"], "catalog_revision": 9,
                   "authority_fence_required": False}
        recovery = {"catalog_receipt": {"caller": request["caller"], "key": request["key"]}}
        with patch.object(CLIENTS.time, "monotonic", return_value=0.0), \
                patch.object(CLIENTS.time, "sleep"):
            observe = Mock(side_effect=[unknown, detail])
            self.assertEqual(CLIENTS.metadata_rpc(observe, read, deadline=10.0), detail)
            self.assertEqual([(json.loads(call.args[0]), call.args[1]) for call in observe.call_args_list],
                             [(read, 10.0), (read, 10.0)])
            mutate = Mock(side_effect=[unknown, {"status": "catalog_receipt", "receipt": receipt}])
            self.assertEqual(CLIENTS.metadata_rpc(mutate, apply, deadline=10.0),
                             {"status": "catalog_applied", "receipt": receipt})
            self.assertEqual([(json.loads(call.args[0]), call.args[1]) for call in mutate.call_args_list],
                             [(apply, 10.0), (recovery, 10.0)])

    def test_metadata_mutations_unknown_failures_and_transport_errors_never_replay(self):
        fixture = self.metadata_fixture()
        busy = {"status": "failure", "code": "registry_busy"}
        methods = ["request_epoch"] + [{name: {"id": "exact"}} for name in
                   ("enqueue", "configure_project", "register", "reserve_project", "pause", "retry", "cancel",
                    "catalog_preview", "catalog_apply", "catalog_source_change_resolve", "unknown")]
        for method, reply in [(method, busy) for method in methods] + [
                ({"job": {"id": "exact"}}, {"status": "failure", "code": "invalid_registry_request"}),
                ({"job": {"id": "exact"}}, {"status": "failure", "code": None}),
                ({"job": {"id": "exact"}}, {**busy, "unexpected": True})]:
            with self.subTest(method=method, reply=reply), patch.object(fixture, "run", return_value=
                    subprocess.CompletedProcess([], 0, json.dumps(reply), "")) as transport:
                with self.assertRaises(AssertionError):
                    fixture.rpc(method)
                transport.assert_called_once()
        for error in (subprocess.TimeoutExpired("fictional-native", 1), subprocess.CalledProcessError(1, "fictional-native")):
            with patch.object(fixture, "run", side_effect=error) as transport:
                with self.assertRaises(type(error)):
                    fixture.rpc({"job": {"id": "exact"}})
                transport.assert_called_once()

    def test_source_review_native_busy_exhaustion_preserves_selection_key_and_original_deadline(self):
        method = {"catalog_source_mutation_draft": {"selection": {
            "key": "same-review-key", "catalog_revision": 7, "request_epoch": 0,
            "change": {"kind": "add_root", "alias": "specs", "path": "fixture-specs"}}}}
        busy = {"status": "failure", "code": "registry_busy"}
        clock = [0.0]
        with patch.object(CLIENTS.time, "monotonic", side_effect=lambda: clock[0]), \
                patch.object(CLIENTS.time, "sleep", side_effect=lambda delay: clock.__setitem__(0, clock[0] + delay)):
            transport = unittest.mock.Mock(return_value=busy)
            with self.assertRaisesRegex(AssertionError, "registry_busy"):
                CLIENTS.metadata_rpc(transport, method, deadline=1.0)
            transport.assert_called_once()
            self.assertEqual(transport.call_args.args, (json.dumps(method), 1.0))
        for refused in ({"status": "failure", "code": "invalid_registry_request"},
                        {"status": "failure", "code": "registry_busy", "unexpected": True}):
            with self.subTest(refused=refused):
                transport = unittest.mock.Mock(return_value=refused)
                with self.assertRaises(AssertionError):
                    CLIENTS.metadata_rpc(transport, method)
                transport.assert_called_once()

    def test_source_review_observations_never_multiply_native_retries(self):
        for name in ('catalog_source_mutation_draft', 'catalog_host_context', 'catalog_page',
                     'catalog_grant_draft', 'catalog_source_change_observation', 'catalog_receipt',
                     'catalog_index_retirement_evidence'):
            method = {name: {'key': 'original-key', 'index_id': 'original-index'}}
            result = {'status': name, 'complete': {'native': ['all', 'fields']}}
            with self.subTest(name=name), patch.object(CLIENTS.time, 'monotonic', return_value=0), \
                    patch.object(CLIENTS.time, 'sleep'):
                transport = unittest.mock.Mock(return_value=result)
                self.assertIs(CLIENTS.metadata_rpc(transport, method, deadline=1.0), result)
                transport.assert_called_once()
                self.assertEqual(transport.call_args.args, (json.dumps(method), 1.0))
                for refused in ({'status':'failure','code':'registry_busy'},
                                {'status':'failure','code':'invalid_registry_request'},
                                {'status':'failure','code':'registry_busy','unexpected':True}):
                    transport = unittest.mock.Mock(return_value=refused)
                    with self.assertRaises(AssertionError): CLIENTS.metadata_rpc(transport, method, deadline=1.0)
                    transport.assert_called_once()

    def test_index_name_conflict_is_definitive_and_never_reconciles_or_replays(self):
        index_id = "idx_" + "2b" * 16
        response = {"status": "catalog_index_name_conflict", "code": "index_name_conflict",
                    "index_id": index_id}
        for operation in ("catalog_index_setup_draft", "catalog_index_setup_apply",
                          "catalog_preview", "catalog_apply"):
            method = {operation: {"original": "request"}}
            transport = unittest.mock.Mock(return_value=response)
            with self.subTest(operation=operation), patch.object(CLIENTS.time, "sleep") as sleep:
                with self.assertRaisesRegex(AssertionError, f"Native metadata refused: .*{index_id}"):
                    CLIENTS.metadata_rpc(transport, method)
                transport.assert_called_once()
                self.assertEqual(json.loads(transport.call_args.args[0]), method)
                sleep.assert_not_called()

    def test_native_registry_busy_exhaustion_is_one_invocation_with_original_deadline(self):
        fixture, clock = self.metadata_fixture(), [0.0]
        busy = subprocess.CompletedProcess([], 0, json.dumps({"status": "failure", "code": "registry_busy"}), "")
        with patch.object(fixture, "run", return_value=busy) as transport, \
                patch.object(CLIENTS.time, "monotonic", return_value=0), patch.object(CLIENTS.time, "sleep"):
            with self.assertRaisesRegex(AssertionError, "registry_busy"):
                fixture.rpc({"job": {"id": "exact"}}, deadline=1.0)
            transport.assert_called_once()
        def run(*args, **kwargs):
            clock[0] += 0.1
            return busy
        with patch.object(fixture, "run", side_effect=run) as transport, \
                patch.object(CLIENTS.time, "monotonic", side_effect=lambda: clock[0]):
            with self.assertRaises(CLIENTS.ObservationTimeout):
                fixture.rpc({"job": {"id": "exact"}}, deadline=0.1)
            transport.assert_called_once()
        with patch.object(fixture, "run") as transport, patch.object(CLIENTS.time, "monotonic", return_value=1.0):
            with self.assertRaises(CLIENTS.ObservationTimeout):
                fixture.rpc({"job": {"id": "exact"}}, deadline=0.5)
            transport.assert_not_called()

    def test_expected_native_refusal_is_observed_once_without_permitting_other_failures(self):
        method = {"stop_embedding": {"worker": "foreign", "force": True}}
        refused = {"status": "failure", "code": "embedding_worker_changed"}
        with patch.object(CLIENTS.time, "sleep") as sleep:
            transport = unittest.mock.Mock(return_value=refused)
            self.assertEqual(CLIENTS.metadata_rpc(transport, method, expected_failure="embedding_worker_changed"), refused)
            transport.assert_called_once()
            self.assertEqual(json.loads(transport.call_args.args[0]), method)
            transport.reset_mock(return_value=True)
            transport.return_value = {"status": "failure", "code": "registry_response_unknown_retry_with_key"}
            with self.assertRaisesRegex(AssertionError, "registry_response_unknown"):
                CLIENTS.metadata_rpc(transport, method, expected_failure="embedding_worker_changed")
            transport.assert_called_once()
            sleep.assert_not_called()

    def test_job_polling_keeps_one_deadline_and_the_original_accepted_receipt(self):
        fixture, clock, deadlines = self.metadata_fixture(), [0.0], []
        fixture.job_timeout = 0.5
        def rpc(method, *, deadline=None):
            self.assertEqual(method, {"job": {"id": "accepted-job"}})
            deadlines.append(deadline)
            return {"job": {"id": "accepted-job", "state": "running" if len(deadlines) == 1 else "succeeded"}}
        with patch.object(fixture, "rpc", side_effect=rpc), \
                patch.object(CLIENTS.time, "monotonic", side_effect=lambda: clock[0]), \
                patch.object(CLIENTS.time, "sleep", side_effect=lambda delay: clock.__setitem__(0, clock[0] + delay)):
            self.assertEqual(fixture.wait({"job": {"id": "accepted-job"}})["state"], "succeeded")
        self.assertEqual(deadlines, [0.5, 0.5])

    def test_runtime_receipts_stay_outside_the_mac_bundle(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary).resolve()
            nested = root / "AIRK.app/Contents/MacOS"
            nested.mkdir(parents=True)
            (nested / "airk").write_bytes(b"fictional native payload")
            (root / "airk-runtime.json").write_text(json.dumps({"schema":2,"version":"1.8.14","os":"macos","arch":"aarch64","airk_sha256":"a"*64}), encoding="utf-8")
            for selected in (root, nested):
                fixture = CLIENTS.Fixture(selected, root)
                try:
                    self.assertEqual(fixture.runtime, root)
                    self.assertEqual(fixture.binary, nested / "airk")
                finally:
                    fixture.log.close()
            unknown = root / "Other.app/Contents/MacOS"
            unknown.mkdir(parents=True)
            self.assertEqual(CLIENTS.runtime_root(unknown), unknown)

    def envelope(self, value, failed=False):
        return {"isError": failed, "content": [{"type": "text", "text": json.dumps(value)}]}

    def test_unknown_or_submitted_results_never_replay(self):
        for code, reason, submitted in (("direct_query_admission", "busy", True),
                                         ("worker_lost", "busy", False),
                                         ("direct_query_admission", "unknown", False)):
            fixture = CLIENTS.Fixture.__new__(CLIENTS.Fixture)
            fixture.arguments = lambda _: []
            failure = self.envelope({"error": {"code": code, "reason": reason, "query_submitted": submitted}}, True)
            with patch.object(fixture, "run", return_value=subprocess.CompletedProcess([], 1, json.dumps(failure), "failed")) as run:
                with self.assertRaises(AssertionError):
                    fixture.query("fixture", "search", "marker")
                run.assert_called_once()

    def test_only_an_explicit_unsubmitted_receipt_retries(self):
        fixture = CLIENTS.Fixture.__new__(CLIENTS.Fixture)
        fixture.arguments = lambda _: []
        busy = self.envelope({"error": {"code": "direct_query_admission", "reason": "busy", "query_submitted": False, "retryable": True, "fresh_brokerage_required": False, "retry_after_ms": 25}}, True)
        accepted = self.envelope({"request_id": "accepted", "hits": []})
        replies = [subprocess.CompletedProcess([], 1, json.dumps(busy), "busy"),
                   subprocess.CompletedProcess([], 0, json.dumps(accepted), "")]
        with patch.object(fixture, "run", side_effect=replies) as run, patch.object(CLIENTS.time, "sleep") as sleep:
            self.assertEqual(fixture.query("fixture", "search", "marker")["request_id"], "accepted")
            self.assertEqual(run.call_count, 2)
            sleep.assert_called_once_with(0.025)

    def test_publication_retry_preserves_exact_revision_and_cursor(self):
        fixture = CLIENTS.Fixture.__new__(CLIENTS.Fixture)
        fixture.arguments = lambda _: []
        args = ("tools", "call", "airk_outline", "--args", '{"revision":"saved","cursor":"exact"}')
        hint = {"status": "retry", "retryable": True, "action": "repeat_same_request",
                "code": "publication_busy", "retry_after_ms": 25}
        replies = [subprocess.CompletedProcess([], 1, json.dumps(self.envelope(hint, True)), ""),
                   subprocess.CompletedProcess([], 0, json.dumps(self.envelope({"items": []})), "")]
        with patch.object(fixture, "run", side_effect=replies) as run, patch.object(CLIENTS.time, "sleep"):
            self.assertEqual(fixture.query("fixture", *args), {"items": []})
            self.assertEqual(run.call_args_list[0].args, run.call_args_list[1].args)
            self.assertLessEqual(run.call_args_list[1].kwargs["timeout"], run.call_args_list[0].kwargs["timeout"])
        for key, value in (("code", "unknown"), ("retryable", False), ("action", "refresh_revision"),
                           ("retry_after_ms", 0), ("retry_after_ms", True), ("retry_after_ms", 1001)):
            self.assertIsNone(CLIENTS.read_retry_delay(self.envelope({**hint, key: value}, True)))

    def test_setup_rejection_is_unsubmitted_and_honors_native_backoff(self):
        error = {"code": "direct_query_setup", "reason": "busy", "query_submitted": False,
                 "retryable": True, "fresh_brokerage_required": True, "retry_after_ms": 100}
        self.assertEqual(CLIENTS.read_retry_delay(self.envelope({"error": error}, True)), 0.1)
        self.assertIsNone(CLIENTS.read_retry_delay(self.envelope({"error": {**error, "query_submitted": True}}, True)))


    def available(self):
        return {"index_state": "available", "collection": "fixture", "files": 1,
                "publication": {"collection": "fixture", "token": "unchanged-token"}}

    def unavailable(self, code="index_worker_unavailable"):
        return {"index_state": "unavailable", "project": "project", "collection": "fixture",
                "publication": None, "files": None, "chunks": None,
                "index_error": {"code": code, "message": "private-source-message-must-not-be-logged"},
                "runtime": {"service_error": None, "service": {"responsive": True, "accepting": True, "instance": "owner"},
                            "index_worker": {"process": None}},
                "work": {"basis": "instance_bound_service_metadata", "serving_worker_unavailable": True,
                         "failed_observations": [], "worker": {"identity": None, "automatic_start_blocked": False}}}

    def fixture(self):
        fixture = CLIENTS.Fixture.__new__(CLIENTS.Fixture)
        fixture.single_image = False
        fixture.compatibility = {"authority":"legacy", "startup":"foreground_service"}
        fixture.arguments = lambda _: ["--service-project", "project"]
        fixture.projects = {"fixture": {"collection": "fixture", "binding": "project"}}
        fixture.command_timeout = 120
        fixture.binary, fixture.runtime, fixture.environment = Path("fixture-native"), Path.cwd(), {}
        return fixture

    def test_unavailable_observation_requires_scoped_snapshot_and_propagates_remaining_transport_budget(self):
        for code in ("index_status_unavailable", "index_worker_unavailable"):
            with self.subTest(code=code):
                fixture, clock, calls = self.fixture(), [0.0], []
                values = [self.unavailable(code), self.available()]
                def run(command, **kwargs):
                    calls.append((command, kwargs["timeout"]))
                    clock[0] += 0.3
                    return subprocess.CompletedProcess(command, 0, json.dumps(self.envelope(values.pop(0))), "")
                def sleep(seconds):
                    clock[0] += seconds
                diagnostics = io.StringIO()
                with patch.object(CLIENTS.subprocess, "run", side_effect=run), patch.object(CLIENTS.time, "monotonic", side_effect=lambda: clock[0]), \
                        patch.object(CLIENTS.time, "sleep", side_effect=sleep), contextlib.redirect_stderr(diagnostics):
                    result = fixture.published_status("fixture", deadline=1.0)
                self.assertEqual(result["publication"]["token"], "unchanged-token")
                self.assertEqual(calls[0][0], calls[1][0])
                self.assertAlmostEqual(calls[0][1], 1.0)
                self.assertAlmostEqual(calls[1][1], 0.675)
                self.assertNotIn("private-source", diagnostics.getvalue())

    def test_opaque_unavailable_expires_without_claiming_transience_or_leaking_messages(self):
        fixture, clock, calls = self.fixture(), [0.0], []
        def run(command, **kwargs):
            calls.append(kwargs["timeout"])
            clock[0] += kwargs["timeout"]
            return subprocess.CompletedProcess(command, 0, json.dumps(self.envelope(self.unavailable("index_status_unavailable"))), "")
        with patch.object(CLIENTS.subprocess, "run", side_effect=run), patch.object(CLIENTS.time, "monotonic", side_effect=lambda: clock[0]):
            with self.assertRaisesRegex(AssertionError, "deadline") as error:
                fixture.published_status("fixture", deadline=0.5)
        self.assertEqual(calls, [0.5])
        self.assertNotIn("private-source", str(error.exception))

    def test_available_observation_after_deadline_is_rejected(self):
        clock = [0.0]
        def late(_):
            clock[0] = 1.0
            return self.available()
        with patch.object(CLIENTS.time, "monotonic", side_effect=lambda: clock[0]):
            with self.assertRaisesRegex(CLIENTS.ObservationTimeout, "deadline"):
                CLIENTS.observe_publication(late, "fixture", "project", 1.0)

    def test_malformed_foreign_or_explicitly_unhealthy_status_never_becomes_success(self):
        for code in ("index_status_unavailable", "index_worker_unavailable"):
            original = self.unavailable(code)
            changes = [("collection", "foreign") if code == "index_status_unavailable" else ("project", "foreign"),
                       ("runtime", []), ("work", "malformed"), ("files", 0),
                       ("index_error", {"code": "unknown", "message": "private-source"})]
            values = [{**copy.deepcopy(original), key: value} for key, value in changes]
            for path, changed in ((["runtime", "service"], None), (["runtime", "service", "responsive"], False),
                                  (["work", "worker", "automatic_start_blocked"], True),
                                  (["work", "failed_observations"], ["unknown"]), (["work", "worker", "identity"], "bad"),
                                  (["work", "worker", "identity"], {"project": "foreign", "service": "owner"})):
                value = copy.deepcopy(original)
                parent = value
                for key in path[:-1]:
                    parent = parent[key]
                parent[path[-1]] = changed
                values.append(value)
            for value in values:
                with self.subTest(code=code, value_type=type(value)), self.assertRaises(AssertionError) as error:
                    CLIENTS.publication_pending(value, "fixture", "project")
                self.assertNotIn("private-source", str(error.exception))
        for changed in ({"token": ""}, {"collection": "foreign"}):
            value = self.available()
            value["publication"].update(changed)
            with self.assertRaises(AssertionError):
                CLIENTS.publication_pending(value, "fixture", "project")
        self.assertFalse(CLIENTS.status_summary({})["service_observation_available"])

    def test_raw_status_is_not_replaced_with_a_publication_and_nonordinary_exit_never_replays(self):
        fixture = self.fixture()
        unavailable = self.unavailable()
        with patch.object(fixture, "run", return_value=subprocess.CompletedProcess([], 0, json.dumps(self.envelope(unavailable)), "")) as run:
            self.assertEqual(fixture.tool("fixture", "airk_status"), unavailable)
            run.assert_called_once()
        hint = self.envelope({"status": "retry", "code": "publication_busy", "retryable": True,
                              "action": "repeat_same_request", "retry_after_ms": 25}, True)
        for code in (-9, 7):
            with patch.object(fixture, "run", return_value=subprocess.CompletedProcess([], code, json.dumps(hint), "")) as run:
                with self.assertRaises(AssertionError):
                    fixture.query("fixture", "search", "exact")
                run.assert_called_once()
        with patch.object(fixture, "run") as run:
            with self.assertRaises(AssertionError):
                fixture.query("fixture", "index")
            run.assert_not_called()

    def test_admission_contract_rejects_missing_fields_and_single_attempt_measurements_do_not_replay(self):
        error = {"code": "direct_query_admission", "reason": "busy", "query_submitted": False,
                 "retryable": True, "fresh_brokerage_required": False, "retry_after_ms": 25}
        for key in error:
            changed = {name: value for name, value in error.items() if name != key}
            self.assertIsNone(CLIENTS.read_retry_delay(self.envelope({"error": changed}, True)))
        for delay in (True, 0, 1001, "25"):
            self.assertIsNone(CLIENTS.read_retry_delay(self.envelope({"error": {**error, "retry_after_ms": delay}}, True)))
        fixture = self.fixture()
        with patch.object(fixture, "run", return_value=subprocess.CompletedProcess([], 1, json.dumps(self.envelope({"error": error}, True)), "")) as run:
            with self.assertRaises(AssertionError):
                fixture.query("fixture", "search", "exact", retry=False)
            run.assert_called_once()

    def test_accounting_waits_only_before_query_submission(self):
        fixture = self.fixture()
        admission = self.envelope({"error": {"code": "direct_query_admission", "reason": "busy", "query_submitted": False,
            "retryable": True, "fresh_brokerage_required": False, "retry_after_ms": 25}}, True)
        accepted = self.envelope({"hits": [1]})
        replies = [subprocess.CompletedProcess([], 1, json.dumps(admission), ""), subprocess.CompletedProcess([], 0, json.dumps(accepted), "")]
        with patch.object(fixture, "run", side_effect=replies) as run, patch.object(CLIENTS.time, "sleep"):
            self.assertEqual(fixture.query("fixture", "search", "exact", retry=False, admission_only=True), {"hits": [1]})
            self.assertEqual(run.call_count, 2)
        publication = self.envelope({"status": "retry", "code": "publication_busy", "retryable": True,
                                    "action": "repeat_same_request", "retry_after_ms": 25}, True)
        with patch.object(fixture, "run", return_value=subprocess.CompletedProcess([], 1, json.dumps(publication), "")) as run:
            with self.assertRaisesRegex(AssertionError, "publication_busy"):
                fixture.query("fixture", "search", "exact", retry=False, admission_only=True)
            run.assert_called_once()

    def test_measurement_guard_owns_existing_advisory_lock_without_changing_bytes(self):
        with tempfile.TemporaryDirectory() as directory:
            owner = Path(directory).resolve()
            data = owner / "data"
            lock = data / "collections-1.4/.writer-locks/fixture"
            lock.parent.mkdir(parents=True)
            lock.write_bytes(b"")
            fixture = self.fixture()
            fixture.owner = owner
            fixture.projects["fixture"]["data_root"] = str(data)
            with fixture.hold_publication("fixture"):
                with patch.object(CLIENTS.time, "monotonic", side_effect=[0, 6]), self.assertRaises(OSError):
                    with fixture.hold_publication("fixture"):
                        self.fail("Second writer acquired the held native advisory range")
            with fixture.hold_publication("fixture"):
                pass
            self.assertEqual(lock.read_bytes(), b"")
            self.assertFalse((data / "collections-1.4/fixture/writer.lock").exists())


class TokenlessHttpsTests(unittest.TestCase):
    """U110: HTTPS reads are tokenless and name their scope; CLI parity takes the open path."""

    def fixture(self, *, split=True):
        fixture = CLIENTS.Fixture.__new__(CLIENTS.Fixture)
        fixture.control = Path(tempfile.gettempdir()).resolve() / "owned-control"
        fixture.install = Path(tempfile.gettempdir()).resolve() / "owned-install"
        fixture.cli = Path("airk") if split else None
        fixture.single_image = True
        fixture.scopes = {"fixture": {"index_id": "idx_fixture", "grant_id": "grant"}}
        return fixture

    def test_a_protected_find_names_its_folder_and_loopback_only_refuses(self):
        def reply(body, error=False):
            return {"content": [{"type": "text", "text": json.dumps(body)}], "structuredContent": body,
                    "isError": error}
        def find(paths=("fixture_0.py",), schema="airk.agent.find/2", index="idx_fixture"):
            return reply({"schema": schema, "context": {"publications": [
                              {"index_id": index, "revision": "airk-r1:a"}]},
                          "result": {"op": "search", "output": {"results": [{"path": path} for path in paths]}}})
        fixed = {"code": "scoped_read_unavailable", "message": "Open read refused: scoped_read_unavailable."}
        closed = reply({"error": fixed}, error=True)
        def evidence(envelope):
            CLIENTS.assert_evidence("find_code", CLIENTS.tool_value(envelope), "idx_fixture", "fixture_0.py")
        evidence(find())
        CLIENTS.loopback_scope_refusal(closed)
        for answer in (find(paths=()), find(schema="airk.agent.find/1"), find(index="idx_other")):
            with self.subTest(answer=answer), self.assertRaises(AssertionError):
                evidence(answer)
        with self.assertRaises(AssertionError):
            CLIENTS.loopback_scope_refusal(find())
        # Evidence in either representation, a wrong code or a field beside the refusal.
        context = find()["structuredContent"]["context"]
        for leak in ({**closed, "content": find()["content"]},
                     {**closed, "structuredContent": find()["structuredContent"]},
                     reply({"error": {**fixed, "code": "scope_required"}}, error=True),
                     reply({"error": {**fixed, "context": context}}, error=True),
                     {**closed, "content": closed["content"] + find()["content"]}):
            with self.subTest(leak=leak), self.assertRaises(AssertionError):
                CLIENTS.loopback_scope_refusal(leak)

    def test_agent_parity_preserves_substantive_differences_and_refuses_scope_or_revision_drift(self):
        def result(body):
            return {"content": [{"type": "text", "text": json.dumps(body)}], "structuredContent": body}
        def read(index="idx_fixture", revision="airk-r1:a", **changes):
            return {"context": {"publications": [{"index_id": index, "revision": revision}]},
                    "result": {"op": "map", "output": {"relationships": ["fixture_0.py"]}},
                    "request_id": "a", **changes}
        original, elsewhere = read(), read(index="idx_other")
        with tempfile.TemporaryDirectory() as folder:
            owner = Path(folder)
            def check(left, right):
                CLIENTS.assert_agent_pair(owner, "related_code", {"target":"f"}, "idx_fixture", result(left), result(right))
            check(original, {**original, "request_id": "b"})
            for left, right in ((original, read(revision="airk-r1:b")),
                                (original, read(result={"op": "map", "output": {"relationships": []}})),
                                (elsewhere, elsewhere),
                                (read(context={}), read(context={}))):
                with self.assertRaises(AssertionError):
                    check(left, right)
            self.assertEqual(len(list(owner.glob("agent-parity-*.json"))), 4)

    def test_split_mcp_schema_projection_preserves_tool_details(self):
        # Workbench v2 decisions 8 and 64: six advertised agent tools.
        self.assertEqual(CLIENTS.AGENT_TOOLS, {"find_code", "related_code", "airk_help",
                                               "trail_query", "read_work", "read_document"})
        self.assertEqual(CLIENTS.AGENT_ONLY_TOOLS, {"trail_query", "read_work"})
        for name in ("index_status", "parse", "list_scopes"):
            self.assertIn(name, CLIENTS.SPLIT_API_READ_NAMES)
            self.assertNotIn(name, CLIENTS.AGENT_TOOLS)
        self.assertNotIn("gather_context", CLIENTS.SPLIT_API_READ_NAMES)
        # 1.9: read_document is listed, the retired changes tool is not.
        self.assertIn("read_document", CLIENTS.SPLIT_API_READ_NAMES)
        self.assertNotIn("changes", CLIENTS.SPLIT_API_READ_NAMES)
        self.assertEqual(len(CLIENTS.SPLIT_API_READ_NAMES), 23)
        operator, agent = [], []
        for name in ("find_code", "related_code", "help", "read_document"):
            base = {"name": name, "inputSchema": {"type": "object", "properties": {"needle": {"type": "string"}}},
                    "annotations": {"readOnlyHint": True}, "outputSchema": {"type": "object"}}
            view = copy.deepcopy(base)
            view["name"] = "airk_help" if name == "help" else name
            agent.append(view)
            base["inputSchema"]["properties"]["workspace"] = {"type": "string"}
            operator.append(base)
        # The Workbench trail and record tools have no operator API definition.
        for name in ("trail_query", "read_work"):
            agent.append({"name": name, "inputSchema": {"type": "object", "properties": {"needle": {"type": "string"}}},
                          "annotations": {"readOnlyHint": True}})
        CLIENTS.assert_agent_projection(operator, agent)
        exposed = copy.deepcopy(agent)
        exposed[-1]["inputSchema"]["properties"]["workspace"] = {"type": "string"}
        with self.assertRaises(AssertionError):
            CLIENTS.assert_agent_projection(operator, exposed)
        for mutate in ("schema", "extra", "lost"):
            bad = copy.deepcopy(agent)
            if mutate == "schema":
                bad[0]["inputSchema"]["properties"]["needle"]["type"] = "integer"
            elif mutate == "extra":
                bad[0]["inputSchema"]["properties"]["workspace"] = {"type": "string"}
            else:
                bad.pop()
            with self.assertRaises(AssertionError):
                CLIENTS.assert_agent_projection(operator, bad)

    def test_default_off_agent_tool_requires_the_typed_refusal_that_names_its_setting(self):
        self.assertEqual(CLIENTS.DEFAULT_OFF_AGENT_TOOLS, {"related_code": "tools.related.enabled"})
        self.assertLessEqual(set(CLIENTS.DEFAULT_OFF_AGENT_TOOLS), CLIENTS.AGENT_TOOLS)
        body = {"error": {"code": "tool_disabled", "retryable": False,
                          "message": "related_code requires tools.related.enabled to be enabled in agent settings."}}
        def envelope(value, **extra):
            return {"content": [{"type": "text", "text": json.dumps(value)}], "isError": True, **extra}
        check = CLIENTS.assert_tool_disabled
        check(envelope(body), "related_code", "tools.related.enabled")
        check(envelope(body, structuredContent=body), "related_code", "tools.related.enabled")
        refused = copy.deepcopy(body)
        for mutate in ("success", "code", "retryable", "setting", "extra", "structured"):
            changed, extra = copy.deepcopy(refused), {}
            if mutate == "code":
                changed["error"]["code"] = "UNKNOWN_TOOL"
            elif mutate == "retryable":
                changed["error"]["retryable"] = True
            elif mutate == "setting":
                changed["error"]["message"] = "related_code is unavailable."
            elif mutate == "extra":
                changed["results"] = []
            elif mutate == "structured":
                extra = {"structuredContent": {"error": {"code": "other"}}}
            value = envelope(changed, **extra)
            if mutate == "success":
                value["isError"] = False
            with self.subTest(mutate=mutate), self.assertRaises(AssertionError):
                check(value, "related_code", "tools.related.enabled")

    def test_settle_wait_observes_every_project_until_no_accepted_work_remains(self):
        binding = "b" * 64
        states = [{"pending_job": {"kind": "index", "state": "pending", "project": binding}, "sample": None, "watch": (2, 1)},
                  {"pending_job": None, "sample": {"kind": "index", "state": "running", "project": binding}, "watch": (2, 1)},
                  {"pending_job": None, "sample": {"kind": "index", "state": "succeeded", "project": binding}, "watch": (2, 1)},
                  {"pending_job": None, "sample": None, "watch": (2, 2)}]
        asked = []
        def rpc(method):
            (operation, _), = method.items()
            asked.append(operation)
            state = states[min(asked.count("projects") - 1, len(states) - 1)]
            if operation == "projects":
                return {"status": "projects", "page": {"projects": [{"registration": {"binding": binding}, "paused": False}],
                                                       "after": None, "revision": 1}}
            if operation == "progress":
                sample = state["sample"]
                return {"status": "progress", "project": binding, "pending_job": state["pending_job"], "queued_jobs": [],
                        "queue_truncated": False, "project_paused": False,
                        "observation": None if sample is None else {"job": sample, "worker": {"project": binding}}}
            self.assertEqual(operation, "watch")
            requested, completed = state["watch"]
            return {"status": "watch", "project": binding,
                    "observation": {"enabled": True, "requested_revision": requested, "completed_revision": completed}}
        with patch.object(CLIENTS.time, "sleep"):
            report = CLIENTS.wait_native_work_settled(rpc, "the upgrade activation")
        self.assertEqual(asked.count("projects"), 4)
        self.assertEqual(set(asked), {"projects", "progress", "watch"}, "the wait only observes")
        self.assertEqual(report["before"], "the upgrade activation")
        self.assertEqual(report["waited_on"], [
            [{"kind": "index", "state": "pending"}, {"kind": "watch", "state": "requested"}],
            [{"kind": "index", "state": "running"}, {"kind": "watch", "state": "requested"}],
            [{"kind": "watch", "state": "requested"}]])
        # Work that never settles fails with kinds and states only, after the scaled deadline.
        clock = iter(range(0, 10_000, 100))
        stuck = lambda method: rpc({"projects": None}) if "projects" in method else {
            "status": "progress", "project": binding, "pending_job": {"kind": "index", "state": "pending", "project": binding},
            "queued_jobs": [], "queue_truncated": False, "project_paused": False, "observation": None} if "progress" in method else {
            "status": "watch", "project": binding, "observation": {"enabled": False, "requested_revision": 0, "completed_revision": 0}}
        with patch.object(CLIENTS.time, "sleep"), patch.object(CLIENTS.time, "monotonic", side_effect=lambda: next(clock)), \
                patch.dict(CLIENTS.os.environ, {"AIRK_TEST_TIME_SCALE": "2"}):
            with self.assertRaisesRegex(AssertionError, r"did not settle before the rollback: \[\{'kind': 'index', 'state': 'pending'\}\]"):
                CLIENTS.wait_native_work_settled(stuck, "the rollback")

    def test_https_catalogs_list_scopes_instead_of_a_bound_project(self):
        self.assertIn("list_scopes", CLIENTS.HTTPS_MCP_TOOLS)
        self.assertNotIn("projects", CLIENTS.HTTPS_MCP_TOOLS)
        self.assertIn("search_passages", CLIENTS.HTTPS_MCP_TOOLS)
        self.assertEqual(len(CLIENTS.HTTPS_MCP_TOOLS), 20)
        self.assertIn("list_scopes", CLIENTS.HTTPS_API_READ_NAMES)
        self.assertNotIn("projects", CLIENTS.HTTPS_API_READ_NAMES)
        self.assertNotIn("draft_search", CLIENTS.HTTPS_API_READ_NAMES)
        self.assertIn("projects", CLIENTS.MCP_TOOLS)  # the schema-1 stdio catalog is unchanged

    def test_open_call_names_the_fixture_index_or_a_workspace(self):
        fixture = self.fixture()
        reply = {"content": [{"type": "text", "text": "{}"}]}
        fixture.owner_control = Mock(return_value={"status": "tool_result", "result": reply})
        self.assertEqual(fixture.open_call("fixture", "airk_search", {"query": "q"}), (0, reply))
        self.assertEqual(fixture.owner_control.call_args.args, ({"tools_call": {
            "tool": "airk_search", "arguments": {"query": "q"},
            "selection": {"open": {"index_ids": ["idx_fixture"], "index_set_ids": []}},
            "response_mode": "full", "usage_client": "unknown"}},))
        fixture.open_call("fixture", "airk_search", {}, workspace="C:/work")
        self.assertEqual(fixture.owner_control.call_args.args[0]["tools_call"]["selection"],
                         {"open": {"index_ids": [], "index_set_ids": [], "workspace": "C:/work"}})
        fixture.owner_control = Mock(return_value={"status": "tool_result", "result": {**reply, "isError": True}})
        self.assertEqual(fixture.open_call("fixture", "airk_search", {})[0], 1)
        fixture.owner_control = Mock(return_value={"status": "failure", "code": "service_draining"})
        with self.assertRaisesRegex(AssertionError, "service_draining"):
            fixture.open_call("fixture", "airk_search", {})

    def test_open_tool_replays_only_typed_rejections_and_refuses_finite_tools(self):
        fixture = self.fixture()
        busy = {"isError": True, "content": [{"type": "text", "text": json.dumps(
            {"status": "retry", "retryable": True, "action": "repeat_same_request", "code": "publication_busy", "retry_after_ms": 1})}]}
        done = {"content": [{"type": "text", "text": "{\"hits\":[]}"}]}
        fixture.open_call = Mock(side_effect=[(1, busy), (0, done)])
        with patch.object(CLIENTS.time, "sleep"):
            self.assertEqual(fixture.open_tool("fixture", "airk_search", {}), done)
        self.assertEqual(fixture.open_call.call_count, 2)
        fixture.open_call = Mock(return_value=(1, {"isError": True, "content": [{"type": "text", "text": "{\"error\":{\"code\":\"x\"}}"}]}))
        with self.assertRaises(AssertionError):
            fixture.open_tool("fixture", "airk_search", {})
        self.assertEqual(fixture.open_call.call_count, 1)
        with self.assertRaisesRegex(AssertionError, "replayable"):
            fixture.open_tool("fixture", "airk_parse", {})

    def test_endpoint_discovery_needs_matching_cli_and_published_records(self):
        endpoint = {"schema": 1, "url": "http://127.0.0.1:4433/mcp", "state": "ready"}
        for split in (True, False):
            with self.subTest(split=split):
                fixture = self.fixture(split=split)
                fixture.public = Mock(return_value={"endpoint": endpoint, "clients": []})
                fixture.service_run = Mock(return_value=subprocess.CompletedProcess([], 0, json.dumps(endpoint), ""))
                transport = Mock()
                transport.read_endpoint.return_value = endpoint
                with patch.object(CLIENTS, "http_transport", return_value=transport):
                    self.assertEqual(fixture.http_endpoint(), endpoint)
                    transport.read_endpoint.assert_called_once_with(fixture.control)
                    if split:
                        self.assertEqual(fixture.public.call_args.args, ("mcp", "status"))
                        fixture.service_run.assert_not_called()
                    else:
                        self.assertEqual(fixture.service_run.call_args.args, ("runtime", "http-endpoint", "--install-dir", fixture.install))
                    transport.read_endpoint.return_value = {**endpoint, "url": "http://127.0.0.1:4434/mcp"}
                    with self.assertRaisesRegex(AssertionError, "differs"):
                        fixture.http_endpoint()

    def test_manual_endpoint_matches_complete_current_and_historical_entry(self):
        endpoint = {"schema": 1, "url": "http://127.0.0.1:4433/mcp", "state": "ready"}
        url = endpoint["url"]
        headers = {"X-AIRK-Response-Mode": "terse"}
        claude = json.dumps({"mcpServers": {"airk": {"type": "http", "url": url, "headers": headers}}})
        vscode = json.dumps({"servers": {"airk": {"type": "http", "url": url, "headers": headers}}})
        legacy = f'[mcp_servers.airk]\nurl = "{url}"\n'
        mode = '\n[mcp_servers.airk.http_headers]\n"X-AIRK-Response-Mode" = "terse"\n'
        for split in (False, True):
            with self.subTest(split=split):
                fixture = self.fixture(split=split)
                fixture.compatibility = {"topology": "split_pair" if split else "single_image"}
                transport = Mock()
                transport.read_endpoint.return_value = endpoint
                codex = legacy + ("tool_timeout_sec = 125\n" if split else "") + mode
                manual = [
                    {"client": "claude", "scope": "project", "file": ".mcp.json",
                     "format": "json", "text": claude},
                    {"client": "codex", "scope": "project", "file": ".codex/config.toml",
                     "format": "toml", "text": codex},
                    {"client": "vscode", "scope": "project", "file": ".vscode/mcp.json",
                     "format": "json", "text": vscode},
                ]
                def published(value):
                    fixture.public = Mock(return_value={"endpoint": value})
                    fixture.service_run = Mock(return_value=subprocess.CompletedProcess([], 0, json.dumps(value), ""))
                with patch.object(CLIENTS, "http_transport", return_value=transport):
                    published({**endpoint, "manual": manual})
                    self.assertEqual(fixture.http_endpoint(), {**endpoint, "manual": manual})
                    wrong_timeout = legacy + ("tool_timeout_sec = 60\n" if split else "tool_timeout_sec = 125\n") + mode
                    for text in (wrong_timeout, codex + 'Authorization = "unexpected"\n'):
                        tampered = copy.deepcopy(manual)
                        tampered[1]["text"] = text
                        published({**endpoint, "manual": tampered})
                        with self.assertRaisesRegex(AssertionError, "token-free endpoint entry"):
                            fixture.http_endpoint()

    def test_open_http_connects_tokenless_with_the_fixture_index_and_never_enrolls(self):
        fixture = self.fixture()
        endpoint = {"schema": 1, "url": "http://127.0.0.1:4433/mcp"}
        fixture.http_endpoint = Mock(return_value=endpoint)
        fixture.managed_health = {"instance": "owned"}
        fixture.rpc = Mock(return_value={"observation": {"instance": "owned"}})
        fixture.assert_alive = Mock()
        fixture.enroll_http = Mock(side_effect=AssertionError("credential enrollment"))
        fixture.service_run = Mock(side_effect=AssertionError("native enrollment command"))
        transport = Mock()
        with patch.object(CLIENTS, "http_transport", return_value=transport):
            self.assertIs(fixture.open_http("fixture", "codex"), transport.McpClient.return_value)
        transport.validate_native_identity.assert_called_once_with(endpoint, {"instance": "owned"})
        transport.McpClient.assert_called_once_with(endpoint, fixture.control, scope={"index_ids": ["idx_fixture"]})
        fixture.rpc.return_value = {"observation": {"instance": "other"}}
        with patch.object(CLIENTS, "http_transport", return_value=transport), self.assertRaisesRegex(AssertionError, "another service"):
            fixture.open_http("fixture", "codex")

    def test_scope_helpers_read_the_complete_result(self):
        named = {"source": "named", "index_ids": ["idx_fixture"]}
        structured = {"hits": [], "read_scope": named}
        envelope = {"content": [{"type": "text", "text": json.dumps(structured)}], "structuredContent": structured}
        self.assertEqual(CLIENTS.result_scope(envelope), named)
        self.assertEqual(CLIENTS.result_scope({"content": envelope["content"]}), named)
        def refusal(message, *, code="scope_required", **fields):
            body = {"error": {"code": code, "message": message}, **fields}
            return {"content": [{"type": "text", "text": json.dumps(body)}], "structuredContent": body, "isError": True}

        guidance = ("This agent connection has no configured scope. Ask the user to run airk mcp connect <client> --in <folder or group>, "
                    "or to save a workspace default with airk group default --workspace <path> --in <folder or group>. "
                    "From the CLI, pass --in.")
        refused = refusal(guidance)
        self.assertEqual(CLIENTS.scope_refusal(refused)["code"], "scope_required")
        legacy = refusal("Call list_scopes to see the available indexes.")
        self.assertEqual(CLIENTS.scope_refusal(legacy, configured=False)["code"], "scope_required")
        for wrong in (legacy, {**refused, "isError": False}, refusal(guidance, code="other"),
                      refusal(guidance, read_scope=named), refusal(guidance, hits=[]),
                      refusal("Run airk agents connect --client <client> --scope."),
                      {**refused, "structuredContent": {"error": {"code": "scope_required"}}}):
            with self.subTest(wrong=wrong), self.assertRaises(AssertionError):
                CLIENTS.scope_refusal(wrong)


if __name__ == "__main__":
    unittest.main()
