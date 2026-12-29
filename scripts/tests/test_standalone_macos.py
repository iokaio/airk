# SPDX-License-Identifier: Apache-2.0
import base64
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import shutil
import stat
import subprocess
from types import SimpleNamespace
import tempfile
import unittest
from unittest.mock import Mock, patch

ROOT = Path(__file__).resolve().parents[2]


def load(name, path):
    specification = importlib.util.spec_from_file_location(name, ROOT / path)
    result = importlib.util.module_from_spec(specification)
    specification.loader.exec_module(result)
    return result


package = load("standalone_macos", "scripts/package-standalone-macos.py")
ci = load("standalone_macos_ci", "scripts/ci-macos-sign.py")
app_check = load("standalone_macos_app_check", "scripts/check-macos-installer-app.py")
unsigned = load("standalone_macos_unsigned", "scripts/package-unsigned-macos.py")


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
                        patch.object(ci, "qualify_signed_runtime", side_effect=execution) as probed, \
                        patch.object(ci, "qualify_signed_installer", side_effect=execution) as installer_probed:
                    if fail:
                        with self.assertRaisesRegex(RuntimeError, "installer failed"):
                            ci.sign("aarch64-apple-darwin", paired=True, standalone=True)
                    else:
                        ci.sign("aarch64-apple-darwin", paired=True, standalone=True)
                    self.assertEqual(packaged.call_count, 1)
                    self.assertEqual(probed.call_count, int(not fail))
                    self.assertEqual(installer_probed.call_count, int(not fail))
                    self.assertFalse(credentials.exists())


class InstallerAppMountChecks(unittest.TestCase):
    def test_candidate_keychain_timeout_is_checked_without_accessing_a_keychain(self):
        bash = shutil.which("bash")
        windows_bash = Path("C:/Program Files/Git/bin/bash.exe")
        if os.name == "nt" and windows_bash.is_file():
            bash = str(windows_bash)
        if not bash:
            self.skipTest("Bash is needed to exercise the POSIX shell timeout check")
        script = (ROOT / "scripts/sign-macos-installer-candidate.sh").read_text(encoding="utf-8")
        guard = script[script.index("check_keychain_timeout()"):script.index('\n\n[ "$#"')]
        guard = guard.replace("/usr/bin/security", "fixture_security")
        fixture = (
            'set -eu\nkeychain=fixture.keychain-db\n'
            'fail() { printf "%s\\n" "$*" >&2; exit 1; }\n'
            'fixture_security() { test "$1" = show-keychain-info && test "$2" = "$keychain" || exit 9; '
            'printf "%s\\n" "$report" >&2; return "$status"; }\n'
            'report=$1; status=$2\n' + guard + '\ncheck_keychain_timeout\nprintf "allowed\\n"\n'
        )
        prefix = 'Keychain "fixture.keychain-db" '
        for report, status, allowed in (
            (prefix + "lock-on-sleep use-lock-interval timeout=3599s", 0, False),
            (prefix + "use-lock-interval timeout=3600s", 0, True),
            (prefix + "lock-on-sleep no-timeout", 0, True),
            (prefix + "timeout=maybe", 0, False),
            (prefix + "timeout=9999s", 1, False),
            ('Keychain "other.keychain-db" timeout=9999s', 0, False),
        ):
            with self.subTest(report=report, status=status):
                result = subprocess.run([bash, "-s", "--", report, str(status)], input=fixture,
                                        capture_output=True, text=True, timeout=10)
                self.assertEqual(result.returncode, 0 if allowed else 1, result.stderr)
                self.assertIn(report, result.stdout + result.stderr)
                self.assertEqual("allowed" in result.stdout, allowed)
        self.assertLess(script.index("check_keychain_timeout\n"), script.index("scripts/sign-native.py"))

    def test_signs_hardened_app_and_staples_only_an_accepted_app_archive(self):
        app = Path("fixture/Install AIRK.app")
        scratch = Path("fixture")
        args = SimpleNamespace(identity="a" * 40, team_id=package.TEAM,
                               keychain=Path("fixture.keychain"), notary_profile="fixture")
        for status in ("Accepted", "Invalid"):
            with self.subTest(status=status):
                def tool(arguments, **_):
                    if "notarytool" in arguments:
                        return json.dumps({"id": "app-submission", "status": status})
                    return ""

                with patch.object(package, "run", side_effect=tool) as run, \
                        patch.object(package, "verify_image_signature", return_value={"hardened_runtime": True}) as signature:
                    if status == "Accepted":
                        claim = package.sign_installer_app(app, scratch, args)
                        self.assertEqual(claim["notarization"], {"id": "app-submission", "status": "Accepted",
                                                                 "stapled": True, "scope": app.name})
                    else:
                        with self.assertRaisesRegex(RuntimeError, "did not return Accepted"):
                            package.sign_installer_app(app, scratch, args)
                signature.assert_called_once_with(app, args.identity, package.TEAM, args.keychain, hardened=True)
                commands = [call.args[0] for call in run.call_args_list]
                self.assertEqual(commands[0], ["/usr/bin/codesign", "--sign", args.identity, "--options", "runtime",
                                               "--timestamp", "--keychain", args.keychain, app])
                self.assertEqual(commands[1][-2:], [app, scratch / "installer-app-for-notary.zip"])
                self.assertEqual(commands[2][1:4], ["notarytool", "submit", scratch / "installer-app-for-notary.zip"])
                if status == "Accepted":
                    self.assertEqual(commands[3], ["/usr/bin/xcrun", "stapler", "staple", app])
                else:
                    self.assertEqual(len(commands), 3)

    def test_signed_mounted_app_rejects_unsigned_tampered_and_unstapled_candidates(self):
        for missing, refusal, expected in (
                ("Contents/_CodeSignature/CodeResources", None, "signed or stapled resource"),
                ("Contents/CodeResources", None, "signed or stapled resource"),
                (None, "codesign", "signature refused on fixture"),
                (None, "stapler", "ticket refused on fixture"),
                (None, "spctl", "Gatekeeper refused on fixture")):
            with self.subTest(missing=missing, refusal=refusal), tempfile.TemporaryDirectory() as directory:
                mount = Path(directory)
                app = mount / "Install AIRK.app"
                for name in ("Contents/_CodeSignature/CodeResources", "Contents/CodeResources"):
                    if name != missing:
                        member = app / name
                        member.parent.mkdir(parents=True, exist_ok=True)
                        member.write_bytes(b"inert file")

                def verify(path, identity, team, keychain, **options):
                    if path == app and refusal == "codesign":
                        raise RuntimeError("signature refused on fixture")

                def tool(arguments, **_):
                    if refusal in ("stapler", "spctl") and any(refusal in str(arg) for arg in arguments) and arguments[-1] == app:
                        raise RuntimeError(expected)
                    return ""

                with patch.object(package, "verify_image_signature", side_effect=verify), \
                        patch.object(package, "run", side_effect=tool), \
                        self.assertRaisesRegex((RuntimeError, ValueError), expected):
                    package.verify_signed_mounted_app(mount, "a" * 40, package.TEAM)

    def test_snapshot_build_marker_matches_the_swift_diagnostic(self):
        snapshots = ROOT / "installers/macos/InstallerSnapshots.swift"
        self.assertIn(b'code: "' + package.SNAPSHOT_MARKER + b'"', snapshots.read_bytes())

    def test_app_build_refuses_a_changed_file_mode_architecture_or_snapshot(self):
        for change, diagnostic in (
            ("resource", "differs from reviewed source"), ("mode", "execute permission"),
            ("architecture", "architecture differs"), ("snapshot", "snapshot entry point"),
            (None, None),
        ):
            with self.subTest(change=change), tempfile.TemporaryDirectory() as directory:
                contents = Path(directory)
                (contents / "Install AIRK.command").write_bytes(b"wrapper")
                app = contents / "Install AIRK.app"
                for name, data in package.installer_app_resources("1.10.4", package.digest(contents / "Install AIRK.command")).items():
                    resource = app / name
                    resource.parent.mkdir(parents=True, exist_ok=True)
                    resource.write_bytes(data)
                if change == "resource":
                    (app / "Contents/Resources/AIRK.png").write_bytes(b"not the reviewed icon")
                executable = app / "Contents/MacOS/Install AIRK"
                executable.parent.mkdir()
                executable.write_bytes(package.SNAPSHOT_MARKER if change == "snapshot" else b"production")
                original_stat = Path.stat

                def modes(path, **options):
                    info = original_stat(path, **options)
                    if path == executable:
                        return SimpleNamespace(st_mode=stat.S_IFREG | (0o644 if change == "mode" else 0o755))
                    return info

                with patch.object(package, "run", return_value="x86_64" if change == "architecture" else "arm64"), \
                        patch.object(Path, "stat", modes):
                    if diagnostic:
                        with self.assertRaisesRegex(ValueError, diagnostic):
                            package.verify_installer_app_build(contents, "1.10.4", "aarch64-apple-darwin")
                    else:
                        package.verify_installer_app_build(contents, "1.10.4", "aarch64-apple-darwin")

    def test_hardened_image_requires_runtime_in_the_codesign_display(self):
        display = "Authority=Developer ID Application: Example\nTeamIdentifier=5PX7D99PXA\nTimestamp=reviewed\nCodeDirectory flags=0x0(none)\n"
        with patch.object(package, "run"), \
                patch.object(package.subprocess, "run", return_value=SimpleNamespace(stderr=display)), \
                self.assertRaisesRegex(ValueError, "lacks the hardened runtime"):
            package.verify_image_signature(Path("app"), "a" * 40, package.TEAM, None, hardened=True)

    def test_gatekeeper_requires_notarized_developer_id_even_with_exit_zero(self):
        app = Path("Install AIRK.app")
        for assessment in ("assessments disabled", "accepted\nsource=Unnotarized Developer ID"):
            with self.subTest(assessment=assessment), patch.object(package, "run", return_value=assessment), \
                    self.assertRaisesRegex(ValueError, "Notarized Developer ID"):
                package.assess_installable_app(app)
        with patch.object(package, "run", return_value="accepted\nsource=Notarized Developer ID") as run:
            package.assess_installable_app(app)
        run.assert_called_with(["/usr/sbin/spctl", "--assess", "-vv", "--type", "execute", app], include_stderr=True)

    def test_mounted_verification_requires_signature_and_ticket_for_the_service(self):
        identity = "a" * 40
        for failure in ("signature", "ticket", None):
            with self.subTest(failure=failure), tempfile.TemporaryDirectory() as directory:
                mount = Path(directory)
                app = mount / "Install AIRK.app"
                for name in ("Contents/_CodeSignature/CodeResources", "Contents/CodeResources"):
                    member = app / name
                    member.parent.mkdir(parents=True, exist_ok=True)
                    member.touch()
                service = mount / "payload/AIRK.app"

                def verify(path, *_args, **_options):
                    if path == service and failure == "signature":
                        raise ValueError("service signature refused")

                def tool(args, **_options):
                    if args[-1] == service and "validate" in args and failure == "ticket":
                        raise ValueError("service ticket refused")
                    return "source=Notarized Developer ID"

                with patch.object(package, "verify_image_signature", side_effect=verify) as signature, \
                        patch.object(package, "run", side_effect=tool):
                    if failure:
                        with self.assertRaisesRegex(ValueError, f"service {failure} refused"):
                            package.verify_signed_mounted_app(mount, identity, package.TEAM)
                    else:
                        package.verify_signed_mounted_app(mount, identity, package.TEAM)
                self.assertEqual(signature.call_args_list[0],
                                 unittest.mock.call(app, identity, package.TEAM, None, hardened=True))

    def test_mounted_payload_calls_required_checks_in_order_and_detaches_on_failure(self):
        for refusal in ("build", "signature", "probe", None):
            with self.subTest(refusal=refusal), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                mount, image = root / "mount", root / "test.dmg"
                app = mount / "Install AIRK.app/Contents/MacOS/Install AIRK"
                events = []

                def tool(args):
                    events.append(args[1])
                    if args[1] == "attach":
                        (mount / "Install AIRK.command").touch()

                def check(name):
                    def verify(*_args):
                        events.append(name)
                        if refusal == name:
                            raise ValueError(f"{name} refused")
                    return Mock(side_effect=verify)

                native = SimpleNamespace(inventory=lambda _: {})
                build, signature, probe = (check(name) for name in ("build", "signature", "probe"))
                original_stat = Path.stat

                def modes(path, **options):
                    if path == mount / "Install AIRK.command":
                        return SimpleNamespace(st_mode=stat.S_IFREG | 0o755)
                    return original_stat(path, **options)

                def mounted():
                    package.verify_mounted_payload(image, mount, {}, native, version="1.10.4",
                        target="aarch64-apple-darwin", identity="a" * 40, probe=probe)

                with patch.object(package, "run", side_effect=tool), patch.object(Path, "stat", modes), \
                        patch.object(package, "verify_installer_app_build", build), \
                        patch.object(package, "verify_signed_mounted_app", signature):
                    if refusal:
                        with self.assertRaisesRegex(ValueError, f"{refusal} refused"):
                            mounted()
                    else:
                        mounted()
                        probe.assert_called_once_with(app)
                expected = ["attach", "build", "signature", "probe"]
                if refusal:
                    expected = expected[:expected.index(refusal) + 1]
                self.assertEqual(events, expected + ["detach"])

    def test_packager_checks_runtime_source_mounted_identity_and_receipt(self):
        version, target, identity = "1.10.4", "aarch64-apple-darwin", "a" * 40
        for change in ("runtime source", "receipt", "Gatekeeper"):
            with self.subTest(change=change), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                runtime, signed = root / "runtime", root / "signed"
                runtime.mkdir()
                signed.mkdir()
                source = {"sha256": "a" * 64, "files": 1}
                roster = {"Install AIRK.command": "c" * 64}
                builder = SimpleNamespace(source_identity=lambda: source,
                    split_receipts=lambda: SimpleNamespace(PAIR_METADATA=4, split_version=lambda _: True))
                native = SimpleNamespace(runtime_builder=lambda: builder,
                    bounded_json=lambda path, *_: {
                        "airk-runtime.json": {"schema": 4, "version": version},
                        "airk-install.json": {"version": version},
                        "airk-build.json": {"source": {} if change == "runtime source" else source, "admin_assets": {}},
                    }[path.name],
                    validate_runtime=Mock(return_value=(roster, None)), inventory=lambda _: roster)
                signer = SimpleNamespace(read_verified_pair=Mock(return_value=(runtime, {})))
                args = SimpleNamespace(target=target, identity=identity, team_id=package.TEAM, runtime_dir=runtime,
                    signed_dir=signed, keychain=Path("fixture.keychain"), notary_profile="unused",
                    output=root / "artifacts/installer")
                app = args.output / "contents/Install AIRK.app"
                with patch.object(package.sys, "platform", "darwin"), patch.object(package, "ROOT", root), \
                        patch.object(package, "module", side_effect=[native, signer]), \
                        patch.object(package, "digest", return_value="d" * 64), \
                        patch.object(package, "run", return_value="c" * 40), \
                        patch.object(package, "stage_service"), patch.object(package, "create_disk_image"), \
                        patch.object(package, "stage_installer_app", return_value=app), \
                        patch.object(package, "sign_installer_app", return_value={}), \
                        patch.object(package, "notarize", return_value={}), \
                        patch.object(package, "verify_image_signature", return_value={}), \
                        patch.object(package, "assess_gatekeeper", side_effect=ValueError("image Gatekeeper refused")
                                     if change == "Gatekeeper" else None) as gatekeeper, \
                        patch.object(package, "verify_mounted_payload") as mounted:
                    expected = {"runtime source": "runtime source", "receipt": "app roster",
                                "Gatekeeper": "image Gatekeeper refused"}[change]
                    with self.assertRaisesRegex(ValueError, expected):
                        package.package_installer(args)
                if change == "runtime source":
                    mounted.assert_not_called()
                    self.assertFalse(args.output.exists())
                    gatekeeper.assert_not_called()
                else:
                    gatekeeper.assert_called_once_with(
                        args.output / "publish" / f"airk-{version}-{target}-installer.dmg",
                        "open", "--context", "context:primary-signature")
                    if change == "Gatekeeper":
                        mounted.assert_not_called()
                    else:
                        self.assertEqual(mounted.call_args.kwargs["identity"], identity)

    def test_unsigned_image_build_refusal_stops_before_image_creation(self):
        version, target = "1.10.4", "aarch64-apple-darwin"
        receipt = {"version": version, "target": target, "payload": {}, "admin_assets": {}}
        with tempfile.TemporaryDirectory() as directory:
            out = Path(directory)
            (out / "contents").mkdir()
            mac = SimpleNamespace(stage_service=Mock(),
                stage_installer_app=Mock(side_effect=ValueError("wrong installer app")),
                create_disk_image=Mock(), run=Mock(), verify_mounted_payload=Mock())
            with patch.object(unsigned, "load", return_value=mac), patch.object(unsigned, "require_owned"):
                with self.assertRaisesRegex(ValueError, "wrong installer app"):
                    unsigned.dmg_candidate(out / "runtime", receipt, out, SimpleNamespace(inventory=lambda _: {}), out)
            mac.create_disk_image.assert_not_called()

    def test_candidate_checks_image_digest_receipt_and_mounted_start_probe(self):
        version, target = "1.10.4", "aarch64-apple-darwin"
        for change in ("digest", "receipt", "probe"):
            with self.subTest(change=change), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                name = f"airk-{version}-{target}-installer.dmg"
                image = root / name
                image.write_bytes(b"image")
                receipt = {"version": version, "target": target, "schema": "airk-standalone-installer/1",
                           "signing": {"identity": "a" * 40}, "artifact": name, "payload": {},
                           "artifact_sha256": "" if change == "digest" else package.digest(image)}
                mac = SimpleNamespace(digest=package.digest, verify_installer_app_receipt=Mock(),
                    module=lambda *_: SimpleNamespace(bounded_json=lambda *_: receipt))
                if change == "receipt":
                    mac.verify_installer_app_receipt.side_effect = ValueError("bad app receipt")

                def mounted(*_args, **options):
                    if probe := options.get("probe"):
                        probe(root / "executable")

                mac.verify_mounted_payload = Mock(side_effect=mounted)
                with patch.object(app_check, "installer_packager", return_value=mac), \
                        patch.object(app_check.platform, "machine", return_value="arm64"), \
                        patch.object(app_check.subprocess, "run", return_value=SimpleNamespace(returncode=0)), \
                        self.assertRaisesRegex(ValueError, {"digest": "receipt differ", "receipt": "bad app receipt",
                                                             "probe": "did not refuse"}[change]):
                    app_check.check_candidate(root, root, target)
                if change != "probe":
                    mac.verify_mounted_payload.assert_not_called()

    def test_mounted_verification_detaches_after_outer_roster_mismatch(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            run = unittest.mock.Mock()
            seen = SimpleNamespace(inventory=lambda _: {"unexpected-file": "0" * 64})
            with patch.object(package, "run", run), self.assertRaisesRegex(ValueError, "mounted disk image roster"):
                package.verify_mounted_payload(root / "fixture.dmg", root / "mount", {}, seen,
                                               version="1.10.4", target="x86_64-apple-darwin")
            self.assertEqual([call.args[0][1] for call in run.call_args_list], ["attach", "detach"])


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
                first_native = script.index("if ! run_placement_review; then")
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

    def test_image_readme_and_guide_distinguish_the_app_from_older_mac_images(self):
        target = "aarch64-apple-darwin"
        for version in ("1.10.3", "1.10.4"):
            files = package.split_installer_files(version, target, "a" * 64, "b" * 64, "c" * 64, 12)
            for filename in ("README.txt", "GUIDE.txt"):
                text = files[filename].decode()
                with self.subTest(version=version, filename=filename, instruction="version gate"):
                    flattened = " ".join(text.split())
                    self.assertIn("1.10.4 or later, double-click", flattened)
                    self.assertIn("1.10.3 and earlier, use Terminal", flattened)
                with self.subTest(version=version, filename=filename, instruction="Terminal"):
                    self.assertIn('/bin/bash "<image>/Install AIRK.command"', text)
                    self.assertNotIn('./"Install AIRK.command"', text)
                with self.subTest(version=version, filename=filename, instruction="unverified app"):
                    self.assertIn("cannot verify", text)
                    self.assertIn("stop and report", " ".join(text.split()))
                    self.assertNotIn("Open Anyway", text)
                with self.subTest(version=version, filename=filename, instruction="separate removal approval"):
                    self.assertIn("--acknowledge-reset", text)
                    if filename == "GUIDE.txt":
                        self.assertIn("Read the list of older installations that Setup will remove.", flattened)
                        self.assertIn('type "yes" and press Return', flattened)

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
