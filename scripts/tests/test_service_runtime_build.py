# SPDX-License-Identifier: Apache-2.0
"""Runtime staging preserves source identity and runnable Mac development bundles."""
import hashlib
import importlib.util
import os
import plistlib
import runpy
import secrets
import shutil
import subprocess
from pathlib import Path
import sys
import tempfile
import unittest
from unittest import mock


def _mac_fixture_signing_options(identity, team, keychain=None):
    """Use the existing explicit keychain only when supplied by the test caller."""
    timestamp = "--timestamp" if team else "--timestamp=none"
    options = ["--force", "--sign", identity, "--options", "runtime", timestamp]
    if keychain:
        options += ["--keychain", str(keychain)]
    return options


class ServiceRuntimeBuildTests(unittest.TestCase):
    def test_default_and_explicit_private_staging_lifetimes(self):
        build = runpy.run_path(str(Path(__file__).resolve().parents[1]/"build-service-runtime.py"))
        root = Path(tempfile.gettempdir()).resolve()/("airk-staging-test-" + secrets.token_hex(16))
        root.mkdir(mode=0o777 if os.name == "nt" else 0o700)
        self.addCleanup(shutil.rmtree, root)
        destination = root/"runtime"
        with build["runtime_staging"](destination) as default:
            self.assertEqual(default.parent, root)
            self.assertTrue(default.is_dir())
        self.assertFalse(default.exists())
        private = root/"private"
        private.mkdir()
        with self.assertRaisesRegex(RuntimeError, "fixture refused"):
            with build["runtime_staging"](destination, private) as failed:
                self.assertEqual(failed.parent, private)
                raise RuntimeError("fixture refused")
        self.assertFalse(failed.exists())
        with build["runtime_output"](destination, private) as accepted:
            self.assertNotEqual(accepted, failed)
            (accepted/"example").write_text("complete", encoding="ascii")
            build["publish_install_manifest"](accepted, "complete inventory")
        self.assertEqual((destination/"example").read_text(encoding="ascii"), "complete")
        with self.assertRaisesRegex(ValueError, "immediately under"):
            with build["runtime_staging"](destination, root):
                self.fail("an unrelated parent was accepted")


    def test_model_smoke_requires_the_embedded_pinned_engine_and_complete_identity(self):
        script = Path(__file__).resolve().parents[1] / "build-service-runtime.py"
        specification = importlib.util.spec_from_file_location("model_probe_builder", script)
        builder = importlib.util.module_from_spec(specification)
        specification.loader.exec_module(builder)
        root = Path(__file__).resolve().parents[2]
        report = builder.json.loads((root / "fixtures/split/receipts/build_receipt_3.json").read_bytes())["base"]["embedded_model_smoke"]
        report["scorer"]["catalog_sha256"] = hashlib.sha256((root / "scripts/workbench-scoring/gte-catalog.json").read_bytes()).hexdigest()
        for field, value in ((None, None), ("schema", True), ("source", "directory"), ("engine", "other"),
                             ("dimensions", 383), ("repeat_equal", 1), ("profile", "unknown"), ("pipeline_digest", "incomplete")):
            candidate = {**report, **({field: value} if field else {})}
            with self.subTest(field=field), mock.patch.object(builder.subprocess, "check_output", return_value=builder.json.dumps(candidate)) as probe:
                if field:
                    with self.assertRaisesRegex(RuntimeError, "smoke contract differs"):
                        builder.verify_model_smoke(Path("owned"), "linux", "1.9.0")
                else:
                    self.assertEqual(builder.verify_model_smoke(Path("owned"), "linux", "1.9.0"), report)
                self.assertEqual(probe.call_args.args[0], [str(Path("owned/airksvc")), "--verify-model-smoke"])

    def test_windows_import_inspector_selects_the_pinned_dumpbin_from_side_by_side_tools(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary).resolve()
            program_files = root / "Program Files"
            program_files_x86 = root / "Program Files (x86)"
            vs = program_files / "Microsoft Visual Studio/18/Enterprise"
            vswhere = program_files_x86 / "Microsoft Visual Studio/Installer/vswhere.exe"
            tools = vs / "VC/Tools/MSVC"
            pinned = tools / "14.44.35207/bin/Hostx64/x64"
            newer = tools / "14.52.37029/bin/Hostx64/x64"
            for file in (vswhere, vs / "VC/Auxiliary/Build/vcvars64.bat", pinned / "cl.exe",
                         pinned / "dumpbin.exe", newer / "dumpbin.exe"):
                file.parent.mkdir(parents=True, exist_ok=True)
                file.touch()
            (vs / "VC/Auxiliary/Build/Microsoft.VCToolsVersion.default.txt").write_text("14.44.35207")
            builder = runpy.run_path(str(Path(__file__).resolve().parents[1] / "build-service-runtime.py"))
            with mock.patch.dict(os.environ, {"ProgramFiles": str(program_files),
                                              "ProgramFiles(x86)": str(program_files_x86)}), \
                 mock.patch.object(shutil, "which", return_value=None), \
                 mock.patch.object(subprocess, "check_output", return_value=str(vs) + "\n"):
                self.assertEqual(builder["windows_import_tool"](), str(pinned / "dumpbin.exe"))
                (pinned / "dumpbin.exe").unlink()
                with self.assertRaisesRegex(RuntimeError, "default Windows toolchain is missing dumpbin.exe"):
                    builder["windows_import_tool"]()

    def test_native_import_inspection_preserves_output_and_requires_tool_success(self):
        builder = load_builder("native_import_test")
        for os_name, tool in (("linux", "readelf"), ("macos", "/usr/bin/otool"), ("windows", "dumpbin")):
            with self.subTest(os_name=os_name), mock.patch.object(builder, "windows_import_tool", return_value="dumpbin"), mock.patch.object(builder.subprocess, "run") as probe:
                probe.return_value.stdout = "target import evidence"
                result = builder.verify_static_imports(Path("airksvc"), os_name)
                self.assertEqual(result["command"][0], tool)
                self.assertEqual(result["stdout"], "target import evidence")
                if os_name == "windows":
                    self.assertEqual(probe.call_args.kwargs["cwd"], builder.ROOT)
                    self.assertEqual(probe.call_args.kwargs["env"]["VSCMD_SKIP_SENDTELEMETRY"], "1")
                    self.assertTrue(Path(result["command"][-1]).is_absolute())
                probe.return_value.stdout = ""
                with self.assertRaisesRegex(RuntimeError, "empty"):
                    builder.verify_static_imports(Path("airksvc"), os_name)
                probe.side_effect = subprocess.CalledProcessError(7, tool)
                with self.assertRaises(subprocess.CalledProcessError):
                    builder.verify_static_imports(Path("airksvc"), os_name)

    def test_windows_staged_probe_keeps_its_image_path_and_runs_from_the_repository(self):
        builder = load_builder("windows_probe_cwd")
        image = Path("relative-stage") / "airksvc.exe"
        with mock.patch.object(builder.subprocess, "check_output") as run:
            builder.staged_output([str(image), "--verify-model-smoke"], "windows", timeout=120)
        self.assertEqual(run.call_args.args[0], [str(image.absolute()), "--verify-model-smoke"])
        self.assertEqual(run.call_args.kwargs["cwd"], builder.ROOT)
        self.assertEqual(run.call_args.kwargs["timeout"], 120)

    def test_modern_mac_bundle_contains_only_the_main_and_never_copies_it(self):
        script = Path(__file__).resolve().parents[1] / "build-service-runtime.py"
        specification = importlib.util.spec_from_file_location("single_image_builder", script)
        builder = importlib.util.module_from_spec(specification)
        specification.loader.exec_module(builder)
        for version in ("1.8.14", "1.8.23"):
            with self.subTest(version=version), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                (root / "airk").write_bytes(b"single compiled main")
                builder.arrange_macos_bundle(root, version)
                main = "AIRK.app/Contents/MacOS/airk"
                self.assertEqual(builder.runtime_executables("macos", version), (main,))
                self.assertEqual(builder.signing_names("macos", version), (main,))
                self.assertEqual(builder.launcher_name("macos", version), main)
                self.assertEqual(list((root / "AIRK.app/Contents/MacOS").iterdir()), [root / main])
                with mock.patch.object(builder.subprocess, "run") as signing:
                    builder.sign_development_macos_bundle(root)
                    self.assertEqual(signing.call_count, 2)
                    self.assertEqual(signing.call_args_list[0].args[0][-1], str(root / "AIRK.app"))
                    self.assertIn("--strict", signing.call_args_list[1].args[0])

    def test_modern_runtime_metadata_is_strict_and_model_probe_uses_main(self):
        script = Path(__file__).resolve().parents[1] / "build-service-runtime.py"
        specification = importlib.util.spec_from_file_location("single_metadata_builder", script)
        builder = importlib.util.module_from_spec(specification)
        specification.loader.exec_module(builder)
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root / "airk").write_bytes(b"single image")
            with mock.patch.object(builder.subprocess, "check_output", return_value="airk 1.8.14\n"):
                metadata = builder.write_pair_metadata(root, "1.8.14", "linux", "x86_64")
            self.assertEqual(metadata["schema"], 2)
            self.assertNotIn("embed_sha256", metadata)
            files = {"airk": builder.digest(root / "airk")}
            self.assertTrue(builder.runtime_metadata_matches(metadata, "1.8.14", "linux", "x86_64", files))
            self.assertFalse(builder.runtime_metadata_matches({**metadata, "embed_sha256": "0" * 64}, "1.8.14", "linux", "x86_64", files))
            with mock.patch.object(builder.subprocess, "check_output", return_value="{}") as probe, mock.patch.object(builder, "load_script"):
                builder.verify_embedded_models(root, "linux", "1.8.14")
                self.assertEqual(probe.call_args.args[0], [str(root / "airk"), "--verify-bundled-models"])

    def test_historical_mac_bundle_has_a_separate_launcher_and_legacy_layout_stays_exact(self):
        script = Path(__file__).resolve().parents[1] / "build-service-runtime.py"
        specification = importlib.util.spec_from_file_location("standalone_image_builder", script)
        builder = importlib.util.module_from_spec(specification)
        specification.loader.exec_module(builder)
        for version, expected in [("1.8.7", 2), ("1.8.8", 3), ("1.8.13", 3)]:
            with self.subTest(version=version), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                (root / "airk").write_bytes(b"compiled main before the app seal")
                (root / "airk-embed").write_bytes(b"compiled helper")
                builder.arrange_macos_bundle(root, version)
                names = builder.signing_names("macos", version)
                self.assertEqual(len(names), expected)
                launcher = root / builder.launcher_name("macos", version)
                self.assertEqual(launcher.read_bytes(), b"compiled main before the app seal")
                if version != "1.8.7":
                    self.assertEqual(launcher.name, "airk-launcher-image")
                    self.assertNotEqual(launcher, root / builder.runtime_names("macos")[0])
                    with mock.patch.object(builder.subprocess, "run") as signing:
                        builder.sign_development_macos_bundle(root)
                        self.assertEqual(signing.call_count, 3)
                        self.assertEqual(signing.call_args_list[0].args[0][-1], str(launcher))
                        self.assertEqual(signing.call_args_list[1].args[0][-1], str(root / "AIRK.app"))
                else:
                    self.assertFalse((root / "AIRK.app/Contents/MacOS/airk-launcher-image").exists())

    def test_mac_fixture_signing_keychain_is_explicit_and_optional(self):
        self.assertEqual(_mac_fixture_signing_options("-", None),
                         ["--force", "--sign", "-", "--options", "runtime", "--timestamp=none"])
        identity = "Developer ID Application: Fixture (ABCDEFGHIJ)"
        expected = ["--force", "--sign", identity, "--options", "runtime", "--timestamp"]
        self.assertEqual(_mac_fixture_signing_options(identity, "ABCDEFGHIJ"), expected)
        keychain = "/Users/example/Library/Keychains/airk signing.keychain-db"
        self.assertEqual(_mac_fixture_signing_options(identity, "ABCDEFGHIJ", keychain),
                         expected + ["--keychain", keychain])

    @unittest.skipUnless(sys.platform == "darwin" and shutil.which("clang"), "macOS standalone launcher/sealed-copy fixture")
    def test_standalone_launcher_remains_valid_after_sealing_and_copying(self):
        self._check_standalone_copy("-", None)

    @unittest.skipUnless(sys.platform == "darwin" and shutil.which("clang")
                         and os.environ.get("AIRK_TEST_MAC_SIGNING_IDENTITY")
                         and os.environ.get("AIRK_TEST_MAC_TEAM_ID"),
                         "explicit macOS Developer ID identity/team required; no notarization upload")
    def test_developer_id_standalone_launcher_survives_sealed_copy(self):
        identity = os.environ["AIRK_TEST_MAC_SIGNING_IDENTITY"]
        team = os.environ["AIRK_TEST_MAC_TEAM_ID"]
        self.assertTrue(identity.startswith("Developer ID Application:"))
        self.assertRegex(team, r"\A[A-Z0-9]{10}\Z")
        self._check_standalone_copy(identity, team, os.environ.get("AIRK_TEST_MAC_KEYCHAIN"))

    def _check_standalone_copy(self, identity, team, keychain=None):
        def checked(arguments, timeout=30):
            result = subprocess.run(arguments, capture_output=True, text=True, timeout=timeout)
            self.assertEqual(result.returncode, 0,
                             f"{arguments!r}\nstdout: {result.stdout[-4096:]}\nstderr: {result.stderr[-4096:]}")
            return result
        script = Path(__file__).resolve().parents[1] / "build-service-runtime.py"
        specification = importlib.util.spec_from_file_location("copied_launcher_builder", script)
        builder = importlib.util.module_from_spec(specification)
        specification.loader.exec_module(builder)
        with tempfile.TemporaryDirectory(prefix="airk standalone image ") as temporary:
            root = Path(temporary).resolve(strict=True)
            source = root / "fixture.c"
            source.write_text('#include <stdio.h>\nint main(void) { puts("airk 1.8.8"); return 0; }\n', encoding="utf-8")
            bundled = root / builder.runtime_names("macos")[0]
            bundled.parent.mkdir(parents=True)
            (bundled.parent.parent / "Info.plist").write_bytes(builder.macos_bundle_files("1.8.8")["AIRK.app/Contents/Info.plist"])
            checked(["clang", str(source), "-o", str(bundled)])
            image = root / builder.launcher_name("macos", "1.8.8")
            shutil.copyfile(bundled, image)
            options = _mac_fixture_signing_options(identity, team, keychain)
            checked(["/usr/bin/codesign", *options, str(image)], timeout=60)
            checked(["/usr/bin/codesign", *options, str(root / "AIRK.app")], timeout=60)
            checked(["/usr/bin/codesign", "--verify", "--strict", str(root / "AIRK.app")])
            # The app main remains bundle-bound; never weaken its strict check.
            copied_main = root / "invalid-main-copy"
            shutil.copyfile(bundled, copied_main)
            rejected = subprocess.run(["/usr/bin/codesign", "--verify", "--strict", str(copied_main)], capture_output=True, text=True, timeout=30)
            self.assertNotEqual(rejected.returncode, 0, "fixture failed to reproduce the sealed-main copy boundary")
            copied = root / "airk-launcher"
            shutil.copyfile(image, copied)
            copied.chmod(0o700)
            self.assertEqual(copied.read_bytes(), image.read_bytes())
            checked(["/usr/bin/codesign", "--verify", "--strict", str(copied)])
            result = checked([str(copied), "--version"], timeout=10)
            self.assertEqual(result.stdout.strip(), "airk 1.8.8")
            if team:
                specification = importlib.util.spec_from_file_location("signed_copy_fixture", script.parent / "sign-native.py")
                signer = importlib.util.module_from_spec(specification)
                specification.loader.exec_module(signer)
                component = {"platform": "Darwin", "binary_sha256": signer.digest(image), "team_id": team}
                observed = signer.verify_copied_launcher(root, "1.8.8", component)
                self.assertTrue(observed["strict_signature"])
                self.assertTrue(observed["standalone_version_probe"])


    def test_mac_bundle_keeps_exactly_two_executables_and_static_channel_scope(self):
        script = Path(__file__).resolve().parents[1] / "build-service-runtime.py"
        specification = importlib.util.spec_from_file_location("service_runtime_builder", script)
        builder = importlib.util.module_from_spec(specification)
        specification.loader.exec_module(builder)
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root / "airk").write_bytes(b"lightweight main fixture")
            (root / "airk-embed").write_bytes(b"inference helper fixture")
            builder.arrange_macos_bundle(root, "1.4.0")
            main, helper = builder.runtime_names("macos")
            self.assertEqual((root / main).read_bytes(), b"lightweight main fixture")
            self.assertEqual((root / helper).read_bytes(), b"inference helper fixture")
            self.assertFalse((root / "airk").exists())
            self.assertFalse((root / "airk-embed").exists())
            info = plistlib.loads((root / "AIRK.app/Contents/Info.plist").read_bytes())
            self.assertEqual(info["CFBundleExecutable"], "airk")
            for channel in ("stable", "preview"):
                name = f"io.iokaio.airk.service.{channel}"
                agent = plistlib.loads((root / f"AIRK.app/Contents/Library/LaunchAgents/{name}.plist").read_bytes())
                self.assertEqual(agent["Label"], name)
                self.assertEqual(agent["BundleProgram"], "Contents/MacOS/airk")
                self.assertEqual(agent["ProgramArguments"], ["airk", "runtime", "login-foreground", "--channel", channel])
                self.assertNotIn("Program", agent)
            with mock.patch.object(builder.subprocess, "run") as codesign:
                builder.sign_development_macos_bundle(root)
                self.assertEqual(codesign.call_count, 2)
                self.assertEqual(codesign.call_args_list[0].args[0][-1], str(root / "AIRK.app"))
                self.assertIn("--timestamp=none", codesign.call_args_list[0].args[0])
                for call in codesign.call_args_list[:1]:
                    command = call.args[0]
                    self.assertEqual(command[command.index("--sign") + 1], "-")
                    self.assertEqual(command[command.index("--options") + 1], "0")
    def test_current_mac_signed_login_plist_matches_independent_i4_fixture(self):
        script = Path(__file__).resolve().parents[1] / "build-service-runtime.py"
        specification = importlib.util.spec_from_file_location("current_mac_login_builder", script)
        builder = importlib.util.module_from_spec(specification)
        specification.loader.exec_module(builder)
        expected = (script.parents[1] / "fixtures/split/i4/macos_current_login.plist").read_bytes()
        resources = builder.macos_bundle_files("1.9.0")
        self.assertEqual(resources["AIRK.app/Contents/Library/LaunchAgents/io.iokaio.airk.service.stable.plist"], expected)
        for channel in ("stable", "preview"):
            observed = plistlib.loads(resources[f"AIRK.app/Contents/Library/LaunchAgents/io.iokaio.airk.service.{channel}.plist"])
            self.assertEqual(observed["ProgramArguments"], ["airksvc", "__airk_role", "service-login-current"])
            self.assertEqual(observed["Label"], "io.iokaio.airk.service." + channel)

    def test_mac_sealed_login_entry_changes_only_for_direct_service_versions(self):
        script = Path(__file__).resolve().parents[1] / "build-service-runtime.py"
        specification = importlib.util.spec_from_file_location("service_runtime_builder", script)
        builder = importlib.util.module_from_spec(specification)
        specification.loader.exec_module(builder)
        for version, arguments in (("1.8.13", ["airk", "runtime", "login-foreground"]), ("1.8.14", ["airk", "runtime", "login-serve"]), ("1.8.99", ["airk", "runtime", "login-serve"]), ("1.9.0", ["airksvc", "__airk_role", "service-login-current"]), ("1.9.1", ["airksvc", "__airk_role", "service-login-current"])):
            resources = builder.macos_bundle_files(version)
            for channel in ("stable", "preview"):
                name = f"AIRK.app/Contents/Library/LaunchAgents/io.iokaio.airk.service.{channel}.plist"
                definition = plistlib.loads(resources[name])
                self.assertEqual(definition, {
                    "Label": f"io.iokaio.airk.service.{channel}",
                    "BundleProgram": "Contents/MacOS/" + arguments[0],
                    "ProgramArguments": arguments if version in ("1.9.0", "1.9.1") else arguments + ["--channel", channel],
                    "RunAtLoad": True, "KeepAlive": {"SuccessfulExit": False},
                    "ThrottleInterval": 30, "ProcessType": "Background",
                })

    def test_changed_source_discards_owned_staging_and_preserves_inputs(self):
        script = Path(__file__).resolve().parents[1] / "build-service-runtime.py"
        specification = importlib.util.spec_from_file_location("service_runtime_builder", script)
        builder = importlib.util.module_from_spec(specification)
        specification.loader.exec_module(builder)
        with tempfile.TemporaryDirectory(prefix="airk-build-original-fixture-") as temporary:
            root = Path(temporary)
            (root / "Cargo.toml").write_text('[workspace.package]\nversion="9.8.7"\n', encoding="utf-8")
            suffix = ".exe" if sys.platform == "win32" else ""
            main = root / f"airksvc{suffix}"
            helper = root / f"airk-embed{suffix}"
            main.write_bytes(b"Original main build fixture.")
            helper.write_bytes(b"Original inference build fixture.")
            cli = root / f"airk{suffix}"
            cli.write_bytes(b"Original CLI build fixture.")
            inventory = root / "admin-assets.json"
            inventory.write_text("{}", encoding="utf-8")
            destination = root / "runtime"

            def artifact(name, _profile, _features, package="airk-cli"):
                if package == "airkctl":
                    self.assertEqual(name, "airk")
                    return cli
                self.assertEqual((package, name), ("airk-cli", "airksvc"))
                return main

            def identity(arguments, **_kwargs):
                self.assertEqual(arguments[1], "--version")
                return f"{Path(arguments[0]).stem} 9.8.7\n"

            with (mock.patch.object(builder, "ROOT", root),
                  mock.patch.object(builder, "load_script"),
                  mock.patch.object(builder, "verify_embedded_models"),
                  mock.patch.object(builder, "check_lightweight_dependencies"),
                  mock.patch.object(builder, "cargo_binary", side_effect=artifact),
                  mock.patch.object(builder.platform, "system", return_value="Windows" if suffix else "Linux"),
                  mock.patch.object(builder.platform, "machine", return_value="x86_64"),
                  mock.patch.object(builder, "source_identity", side_effect=[
                      {"sha256": "a" * 64, "files": 1}, {"sha256": "b" * 64, "files": 1}]),
                  mock.patch.object(builder.subprocess, "check_output", side_effect=identity),
                  mock.patch.object(sys, "argv", [str(script), "--destination", str(destination),
                                                  "--admin-inventory", str(inventory)])):
                with self.assertRaisesRegex(RuntimeError, "source changed"):
                    builder.main()
            self.assertEqual(destination.exists(), os.name == "nt")
            self.assertFalse((destination / "airk-install.json").exists())
            self.assertFalse(any(path.name.startswith(".airk-runtime-stage-") for path in root.iterdir()))
            self.assertEqual(cli.read_bytes(), b"Original CLI build fixture.")
            self.assertEqual(main.read_bytes(), b"Original main build fixture.")
            self.assertEqual(helper.read_bytes(), b"Original inference build fixture.")

    def test_pair_versions_are_refused_without_building_a_helper(self):
        script = Path(__file__).resolve().parents[1] / "build-service-runtime.py"
        specification = importlib.util.spec_from_file_location("pair_refusal_builder", script)
        builder = importlib.util.module_from_spec(specification)
        specification.loader.exec_module(builder)
        with tempfile.TemporaryDirectory(prefix="airk-pair-refusal-") as temporary:
            root = Path(temporary)
            (root / "Cargo.toml").write_text('[workspace.package]\nversion="1.8.13"\n', encoding="utf-8")
            destination = root / "runtime"
            with (mock.patch.object(builder, "ROOT", root),
                  mock.patch.object(builder, "cargo_binary", side_effect=AssertionError("no Cargo build")),
                  mock.patch.object(builder, "source_identity", side_effect=AssertionError("no source capture")),
                  mock.patch.dict(builder.os.environ, {"MACOSX_DEPLOYMENT_TARGET": "13.3"}),
                  mock.patch.object(sys, "argv", [str(script), "--destination", str(destination)])):
                with self.assertRaisesRegex(SystemExit, "historical runtime pair"):
                    builder.main()
            self.assertFalse(destination.exists())


def load_builder(name):
    script = Path(__file__).resolve().parents[1] / "build-service-runtime.py"
    specification = importlib.util.spec_from_file_location(name, script)
    builder = importlib.util.module_from_spec(specification)
    specification.loader.exec_module(builder)
    return builder


class SplitPairBuildTests(unittest.TestCase):
    """Split versions (>= 1.8.24) build and inventory airksvc and airk; earlier versions are unchanged."""

    def test_source_identity_seals_the_compiled_signer_policy(self):
        builder = load_builder("signer_source_builder")
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            policy = root / "scripts/signing-identity.json"
            policy.parent.mkdir()
            policy.write_bytes(b'{"publisher":"reviewed fixture"}')
            def listing(command, **_kwargs):
                return b"scripts/signing-identity.json\0" if "scripts/signing-identity.json" in command else b""
            with mock.patch.object(builder, "ROOT", root), mock.patch.object(builder.subprocess, "check_output", side_effect=listing):
                before = builder.source_identity()
                policy.write_bytes(b'{"publisher":"different signer policy"}')
                self.assertNotEqual(builder.source_identity(), before)
                self.assertEqual(before["files"], 1)

    def test_source_identity_seals_the_model_converter(self):
        builder = load_builder('aggregate_verifier_source')
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            verifier = root/'scripts/indexing-plan/convert_checkpoints.py'
            verifier.parent.mkdir(parents=True)
            verifier.write_bytes(b'original checkpoint converter')
            def listing(command, **_kwargs):
                return b'scripts/indexing-plan/convert_checkpoints.py\0' if 'scripts/indexing-plan/convert_checkpoints.py' in command else b''
            with mock.patch.object(builder,'ROOT',root), \
                 mock.patch.object(builder.subprocess,'check_output',side_effect=listing):
                before = builder.source_identity()
                verifier.write_bytes(b'changed verifier policy')
                self.assertNotEqual(builder.source_identity(),before)
                self.assertEqual(before['files'],1)

    def test_new_external_literal_and_manifest_embeds_enter_the_source_seal(self):
        builder = load_builder("external_embed_builder")
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = root / "crates/core/src/lib.rs"
            source.parent.mkdir(parents=True)
            source.write_text('const HELP: &str = include_str!("../../../help/topic.txt");\n'
                              'const MODEL: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../models/weights.bin"));\n')
            for name in ("help/topic.txt", "models/weights.bin"):
                path = root / name
                path.parent.mkdir()
                path.write_bytes(b"original independent embed")
            with (mock.patch.object(builder, "ROOT", root),
                  mock.patch.object(builder.subprocess, "check_output", return_value=b"crates/core/src/lib.rs\0")):
                before = builder.source_identity()
                self.assertEqual(before["files"], 3)
                for name in ("help/topic.txt", "models/weights.bin"):
                    path = root / name
                    path.write_bytes(b"different compiled bytes")
                    self.assertNotEqual(builder.source_identity(), before, name)
                    path.write_bytes(b"original independent embed")
                (root / "help/topic.txt").unlink()
                with self.assertRaisesRegex(RuntimeError, "Compiled source input is missing"):
                    builder.source_identity()


    def test_split_roster_selects_images_by_name(self):
        builder = load_builder("split_roster_builder")
        expected = {"windows": ("airksvc.exe", "airk.exe"), "linux": ("airksvc", "airk"),
                    "macos": ("AIRK.app/Contents/MacOS/airksvc", "AIRK.app/Contents/MacOS/airk")}
        for os_name, images in expected.items():
            with self.subTest(os_name=os_name):
                self.assertEqual(builder.runtime_executables(os_name, "1.8.24"), images)
                self.assertEqual(builder.service_executable(os_name, "1.8.24"), images[0])
                self.assertEqual(builder.signing_names(os_name, "1.8.24"), images)
                self.assertEqual(builder.runtime_executables(os_name, "1.8.23"), images[1:])
        self.assertEqual(builder.version_command(Path("s"), "airksvc.exe", "1.8.24"),
                         [str(Path("s/airksvc.exe")), "__airk_role", "setup-interim", "--version"])
        self.assertEqual(builder.version_command(Path("s"), "airk.exe", "1.8.24"), [str(Path("s/airk.exe")), "--version"])
        self.assertEqual(builder.version_command(Path("s"), "airk.exe", "1.8.23"), [str(Path("s/airk.exe")), "--version"])

    def test_interface_versions_come_from_the_rust_owners(self):
        # Reviewed values: airk_core::service::PROTOCOL_VERSION and airkctl::contract::I2_CONTRACT.
        self.assertEqual(load_builder("interface_builder").interface_versions(), (1, 1))

    def test_split_pair_metadata_is_schema_3_and_checks_both_identities(self):
        builder = load_builder("split_metadata_builder")
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root / "airksvc").write_bytes(b"service image")
            (root / "airk").write_bytes(b"cli image")
            calls = []

            def identity(command, **_kwargs):
                calls.append(command[1:])
                return ("airksvc" if command[1] == "__airk_role" else "airk") + " 1.8.24\n"
            with mock.patch.object(builder.subprocess, "check_output", side_effect=identity):
                metadata = builder.write_pair_metadata(root, "1.8.24", "linux", "x86_64", "3" * 64)
            self.assertEqual(calls, [["__airk_role", "setup-interim", "--version"], ["--version"]])
            self.assertEqual(metadata, {"schema": 4, "version": "1.8.24", "os": "linux", "arch": "x86_64",
                                        "airk_sha256": hashlib.sha256(b"service image").hexdigest(),
                                        "airkctl_sha256": hashlib.sha256(b"cli image").hexdigest(),
                                        "i1_protocol": 1, "i2_contract": 1, "admin_inventory_sha256": "3" * 64})
            files = {"airksvc": metadata["airk_sha256"], "airk": metadata["airkctl_sha256"]}
            self.assertTrue(builder.runtime_metadata_matches(metadata, "1.8.24", "linux", "x86_64", files))
            self.assertFalse(builder.runtime_metadata_matches(metadata, "1.8.24", "linux", "x86_64", {"airksvc": files["airksvc"]}))
            self.assertFalse(builder.runtime_metadata_matches({**metadata, "schema": 2}, "1.8.24", "linux", "x86_64", files))
            self.assertFalse(builder.runtime_metadata_matches({**metadata, "embed_sha256": "0" * 64}, "1.8.24", "linux", "x86_64", files))
            with mock.patch.object(builder.subprocess, "check_output", return_value="airk 1.8.24\n"):
                with self.assertRaisesRegex(RuntimeError, "Unexpected executable identity"):
                    builder.write_pair_metadata(root, "1.8.24", "linux", "x86_64", "3" * 64)

    def test_cli_image_has_no_inference_dependency_import_or_code(self):
        builder = load_builder("split_cli_builder")
        # `cargo tree --prefix depth`: a depth number before each package.
        with mock.patch.object(builder.subprocess, "check_output", return_value="0airkctl v1.8.24\n1airk-core v1.8.24\n2serde v1.0.0\n") as tree:
            builder.check_lightweight_dependencies()
            self.assertEqual(tree.call_args.args[0][:5], ["cargo", "tree", "--locked", "-p", "airkctl"])
        for dependency in ("candle-core v0.11.1", "candle-nn v0.11.1", "tokenizers v0.21.0", "safetensors v0.6.0"):
            with self.subTest(dependency=dependency), mock.patch.object(
                    builder.subprocess, "check_output", return_value=f"0airkctl v1.8.24\n1{dependency}\n"):
                with self.assertRaisesRegex(RuntimeError, "inference dependencies"):
                    builder.check_lightweight_dependencies()
        with mock.patch.object(builder.subprocess, "check_output", return_value="0airk-cli v1.8.24\n"):
            with self.assertRaisesRegex(RuntimeError, "did not report the airkctl package"):
                builder.check_lightweight_dependencies()
        # The paired build resolves both roots together; only airkctl's closure counts.
        unified = "0airk-cli v1.8.24\n1candle-core v0.11.1\n\n0airkctl v1.8.24\n1airk-core v1.8.24\n"
        with mock.patch.object(builder.subprocess, "check_output", return_value=unified) as tree:
            builder.check_lightweight_dependencies(unified=True)
            self.assertIn("airk-cli/local-inference", tree.call_args.args[0])
        leaked = "0airk-cli v1.8.24\n1candle-core v0.11.1\n\n0airkctl v1.8.24\n1candle-core v0.11.1\n"
        with mock.patch.object(builder.subprocess, "check_output", return_value=leaked):
            with self.assertRaisesRegex(RuntimeError, "inference dependencies"):
                builder.check_lightweight_dependencies(unified=True)
        with tempfile.TemporaryDirectory() as temporary:
            image = Path(temporary) / "airk"
            image.write_bytes(b"\0" * (1 << 20) + b"plain cli code")
            with mock.patch.object(builder.subprocess, "run", return_value=mock.Mock(stdout="NEEDED libc.so.6")):
                report = builder.verify_cli_imports(image, "linux")
            self.assertEqual(report, {"schema": 1, "command": ["readelf", "-d", str(image)], "stdout": "NEEDED libc.so.6",
                                      "inference_symbols": False})
            # A marker straddling the 1 MiB read boundary is still found.
            image.write_bytes(b"\0" * ((1 << 20) - 4) + b"candle-core-")
            with mock.patch.object(builder.subprocess, "run", return_value=mock.Mock(stdout="NEEDED libc.so.6")):
                with self.assertRaisesRegex(RuntimeError, "inference code markers: \\['candle-core-'\\]"):
                    builder.verify_cli_imports(image, "linux")
            image.write_bytes(b"")
            with self.assertRaisesRegex(RuntimeError, "inspection bound"):
                builder.scan_inference_markers(image)

    def test_split_mac_bundle_nests_and_signs_airkctl_before_the_bundle(self):
        builder = load_builder("split_mac_builder")
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root / "airksvc").write_bytes(b"service")
            (root / "airk").write_bytes(b"cli")
            builder.arrange_macos_bundle(root, "1.8.24")
            self.assertEqual(sorted(p.name for p in (root / "AIRK.app/Contents/MacOS").iterdir()), ["airk", "airksvc"])
            self.assertFalse((root / "airk").exists())
            with mock.patch.object(builder.subprocess, "run") as signing:
                builder.sign_development_macos_bundle(root)
            targets = [call.args[0][-1] for call in signing.call_args_list]
            self.assertEqual(targets, [str(root / "AIRK.app/Contents/MacOS/airk"), str(root / "AIRK.app"), str(root / "AIRK.app")])
            self.assertIn("--verify", signing.call_args_list[2].args[0])

    def test_generated_budget_bytes_invalidate_runtime_source_identity_without_admitting_neighbors(self):
        builder = load_builder("budget_source_builder")
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            subprocess.run(["git", "init", "--quiet", str(root)], check=True, capture_output=True)
            budget = root / "packages/vscode/src/generated/readBudget.ts"
            budget.parent.mkdir(parents=True)
            original_bytes = b"export const READ_OPERATION_DEADLINE_MS = 120000;\n"
            budget.write_bytes(original_bytes)
            neighbor = budget.with_name("unreviewedBudget.ts")
            neighbor.write_bytes(b"private unrelated source")
            # Exercise the real Git pathspec selection, including untracked public
            # generation outputs. A mocked listing could hide a missing source row.
            with mock.patch.object(builder, "ROOT", root):
                before = builder.source_identity()
                self.assertEqual(before["files"], 1)
                neighbor.write_bytes(b"changed unrelated source")
                self.assertEqual(builder.source_identity(), before)
                budget.write_bytes(b"export const READ_OPERATION_DEADLINE_MS = 120001;\n")
                self.assertNotEqual(builder.source_identity()["sha256"], before["sha256"])
                budget.write_bytes(original_bytes)
                self.assertEqual(builder.source_identity(), before)

    def test_source_identity_covers_frontend_production_inputs(self):
        builder = load_builder("split_source_builder")
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            names = ["crates/airk-cli/src/lib.rs", "packages/admin/src/app.tsx", "packages/admin/package-lock.json",
                     "packages/contracts-gen/i3.ts", "fixtures/split/i3/admin_operations.json",
                     "packages/vscode/src/uiPilotContract.ts", "packages/vscode/src/generated/i2.ts"]
            for name in names:
                (root / name).parent.mkdir(parents=True, exist_ok=True)
                (root / name).write_text("original " + name, encoding="utf-8")
            listing = mock.Mock(return_value=b"\0".join(name.encode() for name in names))
            with mock.patch.object(builder, "ROOT", root), mock.patch.object(builder.subprocess, "check_output", listing):
                original = builder.source_identity()
                pathspec = listing.call_args.args[0]
                for required in ("packages/admin", "packages/ui", "packages/contracts-gen", "crates",
                                 "fixtures/split/i3/admin_operations.json", "scripts/build-admin-assets.py",
                                 "scripts/split_receipts.py", "packages/vscode/src/uiPilotContract.ts",
                                 "packages/vscode/src/generated/i2.ts"):
                    self.assertIn(required, pathspec)
                for frontend in names[1:]:
                    (root / frontend).write_text("changed frontend input", encoding="utf-8")
                    self.assertNotEqual(builder.source_identity(), original, frontend)
                    (root / frontend).write_text("original " + frontend, encoding="utf-8")
                self.assertEqual(builder.source_identity(), original)

    def test_split_build_needs_the_checked_admin_inventory_before_compiling(self):
        builder = load_builder("split_admin_gate_builder")
        script = Path(__file__).resolve().parents[1] / "build-service-runtime.py"
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root / "Cargo.toml").write_text('[workspace.package]\nversion="1.8.24"\n', encoding="utf-8")
            destination = root / "runtime"
            with (mock.patch.object(builder, "ROOT", root),
                  mock.patch.object(builder, "cargo_binary", side_effect=AssertionError("no Cargo build")),
                  mock.patch.dict(builder.os.environ, {"MACOSX_DEPLOYMENT_TARGET": "13.3"}),
                  mock.patch.object(sys, "argv", [str(script), "--destination", str(destination),
                                                  "--admin-inventory", str(root / "missing.json")])):
                with self.assertRaisesRegex(SystemExit, "build-admin-assets.py"):
                    builder.main()
            self.assertFalse(destination.exists())


class PairedCargoTests(unittest.TestCase):
    def builder(self):
        specification = importlib.util.spec_from_file_location(
            "runtime_builder", Path(__file__).resolve().parents[1] / "build-service-runtime.py")
        module = importlib.util.module_from_spec(specification)
        specification.loader.exec_module(module)
        return module

    def test_paired_cargo_uses_same_cpu_features_for_build_and_dependency_check(self):
        builder = self.builder()
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary).resolve()
            for name in ["airk.exe", "airksvc.exe"]:
                (root / name).write_bytes(b"synthetic command-selection image; never executed")
            events = "\n".join(builder.json.dumps({"reason": "compiler-artifact",
                      "target": {"name": name}, "executable": str(root / (name + ".exe"))})
                      for name in ["airk", "airksvc"])
            features = "airk-cli/local-inference"
            with mock.patch.object(builder.subprocess, "run", return_value=mock.Mock(stdout=events)) as cargo, \
                 mock.patch.object(builder.subprocess, "check_output", return_value="0airkctl v1\n1airk-core v1\n") as tree:
                builder.cargo_pair("debug")
                builder.check_lightweight_dependencies(unified=True)
                build_args = cargo.call_args.args[0]
                tree_args = tree.call_args.args[0]
                self.assertEqual(build_args[build_args.index("--features") + 1], features)
                self.assertEqual(tree_args[tree_args.index("--features") + 1], features)
                self.assertIn("--locked", build_args)
                self.assertIn("--timings", build_args)
                self.assertEqual(cargo.call_count, 1)
                self.assertEqual(cargo.call_args.kwargs["cwd"], builder.ROOT)
                if os.name == "nt":
                    self.assertEqual(cargo.call_args.kwargs["env"], {**os.environ, "VSCMD_SKIP_SENDTELEMETRY": "1"})
                else:
                    self.assertIsNone(cargo.call_args.kwargs.get("env"))
                self.assertIsNone(tree.call_args.kwargs.get("env"))


if __name__ == "__main__":
    unittest.main()
