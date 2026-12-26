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

    def test_macos_wrapper_replaces_dangling_airk_link_and_protects_unmounted_volumes(self):
        script = (ROOT / "installers/macos/Install AIRK.command.in").read_text(encoding="utf-8")
        section = script[script.index("# ---------- airk on PATH"):]
        self.assertIn("airk_is_mountpoint", section)
        self.assertIn("airk_dangling_cli_link", section)
        self.assertIn("airk_replace_cli_link", section)
        self.assertIn("/Volumes/", section)
        self.assertNotIn("it is not claimed by this installation", section)
        if BASH is not None:
            result = subprocess.run([BASH, "-n"], input=script.encode("utf-8"), capture_output=True)
            self.assertEqual(result.returncode, 0, result.stderr.decode("utf-8", "replace"))
        if BASH is not None and os.name != "nt":
            fns = section[section.index("airk_is_mountpoint()"):section.index("airkctl=")]
            with tempfile.TemporaryDirectory() as tmp:
                base = Path(tmp)
                dangling_app = base / "dangling-app"
                dangling_app.symlink_to(base / "deleted/AIRK.app/Contents/MacOS/airk")
                dangling_bin = base / "dangling-bin"
                dangling_bin.symlink_to(base / "deleted/bin/airk")
                dangling_other = base / "dangling-other"
                dangling_other.symlink_to(base / "deleted/bin/other")
                live_dir = base / "live/AIRK.app/Contents/MacOS"
                live_dir.mkdir(parents=True)
                live_bin = live_dir / "airk"
                live_bin.write_text("ok", encoding="utf-8")
                live_link = base / "live-link"
                live_link.symlink_to(live_bin)
                for path, expected_rc in (
                    (dangling_app, 0),
                    (dangling_bin, 0),
                    (dangling_other, 1),
                    (live_link, 1),
                ):
                    res = subprocess.run([BASH, "-c", f'{fns}\nairk_dangling_cli_link "$1"', "bash", str(path)])
                    self.assertEqual(res.returncode, expected_rc, path.name)

                vol_link = base / "vol-link"
                vol_link.symlink_to("/Volumes/ExternalAIRK/AIRK.app/Contents/MacOS/airk")
                # Missing /Volumes/ExternalAIRK on host -> rc 1.
                res = subprocess.run([BASH, "-c", f'{fns}\nairk_dangling_cli_link "$1"', "bash", str(vol_link)])
                self.assertEqual(res.returncode, 1, "vol:missing")
                # Unmounted empty folder -> rc 1 and names /Volumes/ExternalAIRK.
                res = subprocess.run(
                    [BASH, "-c", f'{fns}\nairk_is_mountpoint() {{ return 1; }}\nairk_dangling_cli_link "$1"; rc=$?; printf "%s" "$airk_link_unproven_reason"; exit $rc', "bash", str(vol_link)],
                    capture_output=True, text=True,
                )
                self.assertEqual(res.returncode, 1, "vol:unmounted")
                self.assertIn("/Volumes/ExternalAIRK", res.stdout)
                # Mounted /Volumes/ExternalAIRK -> rc 0.
                res = subprocess.run(
                    [BASH, "-c", f'{fns}\nairk_is_mountpoint() {{ [[ $1 == "/Volumes/ExternalAIRK" ]]; }}\nairk_dangling_cli_link "$1"', "bash", str(vol_link)],
                )
                self.assertEqual(res.returncode, 0, "vol:mounted")

                # Two-link chain (Astra A3): outer link -> inner symlink -> unplugged volume MUST NOT count as gone.
                inner_bin = base / "tools/bin"
                inner_bin.mkdir(parents=True)
                inner_link = inner_bin / "airk"
                inner_link.symlink_to("/Volumes/UnpluggedUSB/tool")
                outer_link = base / "chain-airk"
                outer_link.symlink_to(inner_link)
                res = subprocess.run([BASH, "-c", f'{fns}\nairk_dangling_cli_link "$1"', "bash", str(outer_link)])
                self.assertEqual(res.returncode, 1, "two-link chain must not be treated as gone")
                self.assertEqual(os.readlink(outer_link), str(inner_link))

                # Atomic symlink replacement: private staging preserves .airk-link-$$.tmp sentinel,
                # recheck stops if link changed before publish, and failing ln preserves old symlink.
                bin_dir = base / "atomic-bin"
                bin_dir.mkdir()
                old_link = bin_dir / "airk"
                old_target = str(base / "deleted/AIRK.app/Contents/MacOS/airk")
                old_link.symlink_to(old_target)
                receipt = base / "airkctl-link-owner.txt"
                res = subprocess.run(
                    [BASH, "-c", f'{fns}\nairk_symlink() {{ return 1; }}\nairk_replace_cli_link "$1" "$2" "$3" "$4"', "bash", str(old_link), old_target, str(live_bin), str(receipt)],
                )
                self.assertNotEqual(res.returncode, 0)
                self.assertTrue(old_link.is_symlink(), "failed ln must preserve the old symlink")
                self.assertEqual(os.readlink(old_link), old_target)
                self.assertFalse(receipt.exists())
                # Changed link target right before replace must refuse without overwriting or writing receipt.
                res = subprocess.run(
                    [BASH, "-c", f'{fns}\nairk_replace_cli_link "$1" "$2" "$3" "$4"', "bash", str(old_link), str(base / "other/bin/airk"), str(live_bin), str(receipt)],
                )
                self.assertNotEqual(res.returncode, 0, "changed link target must stop replacement")
                self.assertEqual(os.readlink(old_link), old_target)
                self.assertFalse(receipt.exists())
                # Race after staging (Astra round 3): airk_symlink creates the staged link and swaps
                # the old link for a regular file before returning; the regular file must keep its
                # bytes, no receipt may remain, and this run's staging folder must be removed.
                race_dir = base / "race-bin"
                race_dir.mkdir()
                race_link = race_dir / "airk"
                race_link.symlink_to(old_target)
                race_receipt = base / "race-airkctl-link-owner.txt"
                res = subprocess.run(
                    [
                        BASH,
                        "-c",
                        f'{fns}\n'
                        f'airk_symlink() {{ /bin/ln -s "$1" "$2"; /bin/rm -f "{race_link}"; printf "user-launcher" > "{race_link}"; }}\n'
                        f'airk_replace_cli_link "$1" "$2" "$3" "$4"',
                        "bash",
                        str(race_link),
                        old_target,
                        str(live_bin),
                        str(race_receipt),
                    ],
                )
                self.assertNotEqual(res.returncode, 0, "swap during staging must abort before rename")
                self.assertFalse(race_link.is_symlink(), "swapped regular file must not be overwritten by symlink")
                self.assertEqual(race_link.read_text(encoding="utf-8"), "user-launcher")
                self.assertFalse(race_receipt.exists(), "aborted replace must leave no receipt")
                self.assertEqual(list(race_dir.glob(".airk-link.*")), [], "staging dir must be cleaned up")
                # Existing sibling file at the old predictable name .airk-link-$$.tmp must survive untouched.
                res = subprocess.run(
                    [
                        BASH,
                        "-c",
                        f'{fns}\nsentinel="{bin_dir}/.airk-link-$$.tmp"\nprintf "keep-sentinel" > "$sentinel"\nairk_replace_cli_link "$1" "$2" "$3" "$4"\nrc=$?\ntest -f "$sentinel" && [ "$(cat "$sentinel")" = "keep-sentinel" ] || exit 99\nexit $rc',
                        "bash",
                        str(old_link),
                        old_target,
                        str(live_bin),
                        str(receipt),
                    ],
                )
                self.assertEqual(res.returncode, 0, "private staging must preserve sibling .airk-link-$$.tmp sentinel")
                self.assertEqual(os.readlink(old_link), str(live_bin))
                self.assertTrue(receipt.exists())


if __name__ == "__main__":
    unittest.main()
