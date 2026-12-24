# SPDX-License-Identifier: Apache-2.0
import base64
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import shutil
import subprocess
from types import SimpleNamespace
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]


def load(name, path):
    specification = importlib.util.spec_from_file_location(name, ROOT / path)
    result = importlib.util.module_from_spec(specification)
    specification.loader.exec_module(result)
    return result


package = load("standalone_macos", "scripts/package-standalone-macos.py")
ci = load("standalone_macos_ci", "scripts/ci-macos-sign.py")


class StandaloneMacInstaller(unittest.TestCase):
    def test_image_verification_requires_timestamp_team_and_exact_public_certificate(self):
        public = b"fictional public certificate"
        identity = hashlib.sha1(public).hexdigest()
        details = "Authority=Developer ID Application: Example\nTeamIdentifier=5PX7D99PXA\nTimestamp=reviewed\n"

        def tool(arguments, **_):
            for argument in arguments:
                if str(argument).startswith("--extract-certificates="):
                    Path(str(argument).split("=", 1)[1] + "0").write_bytes(public)
            return ""

        with patch.object(package, "run", side_effect=tool), \
                patch.object(package, "CERTIFICATE_SHA256", hashlib.sha256(public).hexdigest()), \
                patch.object(package.subprocess, "run", return_value=SimpleNamespace(stderr=details)):
            result = package.verify_image_signature(Path("inert.dmg"), identity, package.TEAM, Path("keychain"))
            self.assertTrue(result["timestamp_present"])
            self.assertEqual(result["identity"], identity)
        for changed in [details.replace("Timestamp=reviewed\n", ""), details.replace(package.TEAM, "OTHERTEAM0")]:
            with patch.object(package, "run", side_effect=tool), \
                    patch.object(package.subprocess, "run", return_value=SimpleNamespace(stderr=changed)):
                with self.assertRaisesRegex(ValueError, "Developer ID"):
                    package.verify_image_signature(Path("inert.dmg"), identity, package.TEAM, Path("keychain"))
        with patch.object(package, "run", side_effect=tool), \
                patch.object(package.subprocess, "run", return_value=SimpleNamespace(stderr=details)), \
                patch.object(package, "CERTIFICATE_SHA256", "00" * 32):
            with self.assertRaisesRegex(ValueError, "certificate"):
                package.verify_image_signature(Path("inert.dmg"), identity, package.TEAM, Path("keychain"))

    def test_non_mac_packaging_cannot_start_platform_tools(self):
        with patch.object(package.sys, "platform", "win32"), patch.object(package, "run") as tools:
            with self.assertRaisesRegex(ValueError, "Mac runner"):
                package.package_installer(SimpleNamespace(target="aarch64-apple-darwin"))
            tools.assert_not_called()

    def test_pre_split_runtime_is_refused_before_signing_or_staging(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            runtime, signed, output = root / "runtime", root / "signed", root / "output"
            runtime.mkdir()
            signed.mkdir()
            (runtime / "airk-runtime.json").write_text('{"schema":2,"version":"1.8.23"}')
            args = SimpleNamespace(target="aarch64-apple-darwin", identity="a" * 40, team_id=package.TEAM,
                                   keychain=root / "fixture.keychain", notary_profile="fixture",
                                   runtime_dir=runtime, signed_dir=signed, output=output)
            with patch.object(package.sys, "platform", "darwin"), patch.object(package, "run") as tools:
                with self.assertRaisesRegex(ValueError, "current AIRK Service pair"):
                    package.package_installer(args)
                tools.assert_not_called()
            self.assertFalse(output.exists())

    def test_ci_installer_hook_reuses_existing_keychain_and_contains_no_credentials_or_editor_actions(self):
        self.assertEqual(package.CERTIFICATE_SHA256, ci.CERTIFICATE_SHA256)
        self.assertEqual(package.TEAM, ci.TEAM)
        with patch.dict(os.environ, {}, clear=True), patch.object(ci.subprocess, "run") as run:
            ci.package_standalone_installer("aarch64-apple-darwin", "a" * 40, Path("existing.keychain"))
            command = run.call_args.args[0]
            self.assertIn("--signed-dir", command)
            self.assertEqual(command[command.index("--keychain") + 1], "existing.keychain")
            self.assertEqual(command[command.index("--identity") + 1], "a" * 40)
            self.assertIn("artifacts/standalone/aarch64-apple-darwin", command)
            self.assertFalse(any("vsix" in str(value).lower() for value in command))
        for secret in ci.SECRET_NAMES:
            with patch.dict(os.environ, {secret: "must not reach child"}), patch.object(ci.subprocess, "run") as run:
                with self.assertRaisesRegex(ValueError, "secrets"):
                    ci.package_standalone_installer("aarch64-apple-darwin", "a" * 40, Path("keychain"))
                run.assert_not_called()
        with patch.object(ci, "runner_directory") as root:
            with self.assertRaisesRegex(ValueError, "complete native runtime"):
                ci.sign("aarch64-apple-darwin", standalone=True)
            root.assert_not_called()

    def test_installer_failure_still_removes_keychain_before_any_native_execution_probe(self):
        secrets = {"MACOS_CERTIFICATE_P12": base64.b64encode(b"inert fixture").decode(),
                   "MACOS_CERTIFICATE_PASSWORD": "fixture", "APPLE_ID": "fixture@example.invalid",
                   "APPLE_APP_SPECIFIC_PASSWORD": "fixture"}
        for fail in (False, True):
            with self.subTest(fail=fail), tempfile.TemporaryDirectory() as temporary:
                credentials = Path(temporary) / "credentials"

                def security(*arguments):
                    if arguments[0] == "list-keychains" and "-s" not in arguments:
                        return '"/tmp/original.keychain"'
                    if arguments[0] == "create-keychain":
                        Path(arguments[-1]).touch()
                    return ""

                def installer(*arguments):
                    self.assertTrue((credentials / "signing.keychain-db").exists())
                    self.assertFalse(any(name in os.environ for name in ci.SECRET_NAMES))
                    if fail:
                        raise RuntimeError("installer failed")

                def execution(*arguments):
                    self.assertFalse(credentials.exists())

                with patch.dict(os.environ, secrets), patch.object(ci, "runner_directory", return_value=credentials), \
                        patch.object(ci, "security", side_effect=security), \
                        patch.object(ci, "private_run", return_value=""), \
                        patch.object(ci, "imported_identity", return_value="a" * 40), \
                        patch.object(ci.subprocess, "run"), patch.object(ci, "verify_signed_output"), \
                        patch.object(ci, "package_standalone_installer", side_effect=installer) as packaged, \
                        patch.object(ci, "qualify_signed_runtime", side_effect=execution) as probed:
                    if fail:
                        with self.assertRaisesRegex(RuntimeError, "installer failed"):
                            ci.sign("aarch64-apple-darwin", paired=True, standalone=True)
                    else:
                        ci.sign("aarch64-apple-darwin", paired=True, standalone=True)
                    self.assertEqual(packaged.call_count, 1)
                    self.assertEqual(probed.call_count, int(not fail))
                    self.assertFalse(credentials.exists())


native_tests = load("standalone_macos_native_tests", "scripts/tests/test_package_native.py")
native = load("standalone_macos_native_package", "scripts/package-native.py")
SPLIT_VERSION = "1.8.24"
# Windows' WSL launcher is not a provisioned bash interpreter. Use the installed
# Git Bash explicitly; other hosts use their native shell.
GIT_BASH = Path(os.environ.get("ProgramFiles", "C:/Program Files")) / "Git/bin/bash.exe"
BASH = str(GIT_BASH) if os.name == "nt" and GIT_BASH.is_file() else shutil.which("bash")


class SplitServiceMacInstaller(unittest.TestCase):
    def test_split_wrapper_pins_the_payload_and_verifies_it_before_the_setup_role_runs(self):
        pins = ("a" * 64, "b" * 64, "c" * 64)
        for target, architecture in package.TARGETS.items():
            with self.subTest(target=target):
                files = package.split_installer_files(SPLIT_VERSION, target, *pins, 12)
                script = files["Install AIRK.command"].decode()
                readme = files["README.txt"].decode()
                instructions = files["GUIDE.txt"].decode("ascii")
                self.assertNotIn("@@", script + readme)
                self.assertNotIn("@VERSION@", instructions)
                self.assertIn(f"AIRK {SPLIT_VERSION}", instructions)
                self.assertIn("If you already installed the VS Code extension", instructions)
                for name, pin in zip(("inventory_sha256", "roster_sha256", "airk_sha256"), pins):
                    self.assertIn(f"{name}='{pin}'", script)
                self.assertIn("file_count='12'", script)
                self.assertIn(f'"$(/usr/bin/uname -m)" == "{architecture}"', script)
                self.assertIn('"requested_by":"dmg"', script)
                first_native = script.index("run_placement_review ||")
                self.assertIn('--plan --managed-placement-review', script)
                for check in ("/usr/bin/codesign --verify --strict", "/usr/bin/shasum -a 256 -c -s payload.sha256",
                              '"$airk_sha256"', '"$inventory_sha256"', "-links +1"):
                    self.assertLess(script.index(check), first_native, check)
                self.assertLess(script.index("--prepare"), script.index("( place )"))
                for absent in ("sudo", "python", ".vsix", ".zshrc", ".bash_profile", "runtime-source"):
                    self.assertNotIn(absent, script)
                self.assertIn("SMAppService agent", readme)
                self.assertIn("permission, allow AIRK in System Settings under General, then Login Items.", readme)
                self.assertEqual(script.count("airk_finish() ("), 1)
                self.assertIn('airk_finish "$version" "$airkctl" "$linked_cli" "$invoking_path" "$start"', script)
                self.assertIn("A new installation starts AIRK now, and not when you sign in.", readme)
                self.assertIn("airk service uninstall --yes --purge-indexes", readme)
        target = next(iter(package.TARGETS))
        for arguments in ((SPLIT_VERSION, "unknown", *pins, 12), ("1.8.14", target, *pins, 12),
                          (SPLIT_VERSION, target, "a;whoami", pins[1], pins[2], 12),
                          (SPLIT_VERSION, target, *pins, "12"), (SPLIT_VERSION, target, *pins, 0)):
            with self.subTest(arguments=arguments), self.assertRaises(ValueError):
                package.split_installer_files(*arguments)

    @unittest.skipIf(BASH is None, "bash is not available on this host")
    def test_split_wrapper_is_valid_bash(self):
        script = package.split_installer_files(SPLIT_VERSION, next(iter(package.TARGETS)), "a" * 64, "b" * 64,
                                               "c" * 64, 3)["Install AIRK.command"]
        before = hashlib.sha256(script).hexdigest()
        version = subprocess.run([BASH, "--version"], capture_output=True)
        self.assertEqual(version.returncode, 0, version.stderr.decode("utf-8", "replace"))
        self.assertIn(b"GNU bash", version.stdout)
        result = subprocess.run([BASH, "-n"], input=script, capture_output=True)
        self.assertEqual(result.returncode, 0, result.stderr.decode("utf-8", "replace"))
        self.assertEqual(hashlib.sha256(script).hexdigest(), before)

    def test_split_staging_places_the_signed_bundle_notices_and_inventory(self):
        target = "aarch64-apple-darwin"
        source = {"sha256": "1" * 64, "files": 4}
        with tempfile.TemporaryDirectory() as temporary:
            base = Path(temporary)
            runtime = base / "runtime"
            runtime.mkdir()
            _, build = native_tests.split_runtime(runtime, target, source)
            files, _ = native.validate_runtime(runtime, SPLIT_VERSION, target, source)
            contents = base / "contents"
            inventory, wrappers = package.stage_service(runtime.resolve(), contents, files, SPLIT_VERSION, target,
                                                        build["admin_assets"])
            self.assertEqual({path.name for path in contents.iterdir()},
                             {"Install AIRK.command", "README.txt", "GUIDE.txt", "payload.sha256", "payload"})
            self.assertEqual((contents / "Install AIRK.command").read_bytes(), wrappers["Install AIRK.command"])
            bundle = {name for name in files if name.startswith("AIRK.app/")}
            legal = {"notices/" + name for name in ("LICENSE", "NOTICE", "THIRD_PARTY_NOTICES.md")}
            notices = {name for name in files if name.startswith("notices/")}
            receipts = {"airk-install.json", "airk-runtime.json", "airk-build.json"}
            self.assertEqual(set(inventory["files"]), bundle | legal | notices | receipts)
            for name in receipts:
                self.assertEqual((contents / "payload" / name).read_bytes(), (runtime / name).read_bytes())
            self.assertEqual(inventory["executables"], {"airk": "AIRK.app/Contents/MacOS/airksvc",
                                                        "airkctl": "AIRK.app/Contents/MacOS/airk"})
            self.assertEqual(inventory["signing"], {"platform": "macos", "team_id": "5PX7D99PXA"})
            self.assertEqual((inventory["schema"], inventory["target"]), ("airk-service-payload/1", target))
            self.assertEqual(inventory["admin_assets"], {"inventory_sha256": build["admin_assets"]["inventory_sha256"],
                                                         "bundle_sha256": build["admin_assets"]["bundle_sha256"]})
            placed = contents / "payload/payload-inventory.json"
            self.assertEqual(json.loads(placed.read_bytes()), inventory)
            script = wrappers["Install AIRK.command"].decode()
            self.assertIn(f"inventory_sha256='{hashlib.sha256(placed.read_bytes()).hexdigest()}'", script)
            self.assertIn(f"file_count='{len(inventory['files']) + 1}'", script)
            if os.name != "nt":
                for name in ("airk", "airksvc"):
                    executable = contents / "payload/AIRK.app/Contents/MacOS" / name
                    self.assertEqual(executable.stat().st_mode & 0o777, 0o755, name)
            for name in ("airk-embed", "../foreign"):
                with self.subTest(name=name), self.assertRaisesRegex(ValueError, "outside the service layout"):
                    package.service_layout(runtime.resolve(), {name: "0" * 64}, base / "refused")
            service = Path("AIRK.app/Contents/MacOS/airksvc")
            self.assertEqual((runtime / service).read_bytes(), (contents / "payload" / service).read_bytes())
            (runtime / service).write_bytes(b"changed")
            with self.assertRaisesRegex(ValueError, "changed during standalone staging"):
                package.service_layout(runtime.resolve(), files, base / "changed")


if __name__ == "__main__":
    unittest.main()
