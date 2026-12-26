# SPDX-License-Identifier: Apache-2.0
"""Archive/installer contracts; fictional bytes do not qualify Linux execution."""
import hashlib
import importlib.util
import io
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile
import unittest
from unittest.mock import patch

SPEC = importlib.util.spec_from_file_location("package_standalone_linux", Path(__file__).parents[1] / "package-standalone-linux.py")
package = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(package)


def seal_receipt(publish, receipt):
    manifest = publish / "manifest.json"
    manifest.write_text(json.dumps(receipt), encoding="utf-8")
    (publish / "SHA256SUMS").write_text(f"{package.native.sha256(publish / receipt['archive'])}  {receipt['archive']}\n"
        f"{package.native.sha256(manifest)}  manifest.json\n", encoding="utf-8", newline="\n")


class LinuxInstallerContracts(unittest.TestCase):
    def setUp(self):
        artifacts = package.ROOT / "artifacts"
        artifacts.mkdir(exist_ok=True)
        self.temporary = tempfile.TemporaryDirectory(dir=artifacts, prefix="linux-installer-contract-")
        self.addCleanup(self.temporary.cleanup)
        self.base = Path(self.temporary.name)

    def environment(self, builder, receipt):
        return (patch.object(package.native, "runtime_builder", return_value=builder),
                patch.object(builder, "source_identity", return_value=receipt["source"]),
                patch.object(package.native, "capture", side_effect=lambda *args: "c" * 40 if args[-1] == "HEAD" else "d" * 40),
                patch.object(package, "workspace_version", return_value=receipt["version"]))

    def test_wrong_platform_signature_source_and_manifest_digests_fail_before_output(self):
        native, receipt = split_fixture(self.base)
        builder = package.native.runtime_builder()
        for field, value in (("target", "aarch64-apple-darwin"), ("signed_distribution", True),
                             ("source", {"sha256": "f" * 64, "files": 1}), ("archive_sha256", "a" * 64)):
            with self.subTest(field=field):
                changed = {**receipt, field: value}
                seal_receipt(native, changed)
                a, b, c, d = self.environment(builder, receipt)
                with a, b, c, d, self.assertRaises(ValueError):
                    package.package_candidate(native, self.base / ("bad-" + field))
                self.assertFalse((self.base / ("bad-" + field)).exists())
        seal_receipt(native, receipt)

    def test_candidate_unknown_file_and_hard_link_are_refused(self):
        native, receipt = split_fixture(self.base)
        extra = native / "extra.vsix"
        extra.write_bytes(b"not part of a standalone native package")
        with patch.object(package, "workspace_version", return_value=receipt["version"]),                 self.assertRaisesRegex(ValueError, "Unexpected native candidate"):
            package.candidate(native)
        extra.unlink()
        alias = self.base / "external-link"
        os.link(native / receipt["archive"], alias)
        try:
            with patch.object(package, "workspace_version", return_value=receipt["version"]),                     self.assertRaises(ValueError):
                package.candidate(native)
        finally:
            alias.unlink()

    def test_archive_verifier_rejects_traversal_links_duplicates_modes_and_changed_bytes(self):
        expected = {"install.sh": hashlib.sha256(b"one").hexdigest()}
        for kind in ("traversal", "link", "duplicate", "mode", "bytes", "missing"):
            archive = self.base / (kind + ".tar.gz")
            with tarfile.open(archive, "w:gz") as output:
                if kind == "missing":
                    continue
                name = "outside/../install.sh" if kind == "traversal" else "package/install.sh"
                member = tarfile.TarInfo(name); member.mode = 0o644 if kind == "mode" else 0o755
                data = b"two" if kind == "bytes" else b"one"; member.size = len(data)
                if kind == "link":
                    member.type = tarfile.SYMTYPE; member.linkname = "/foreign"; member.size = 0
                output.addfile(member, io.BytesIO(data) if member.isfile() else None)
                if kind == "duplicate":
                    output.addfile(member, io.BytesIO(data))
            with self.subTest(kind=kind), self.assertRaises(ValueError):
                package.verify_installer(archive, expected, "package")

    def test_archive_bounds_are_checked_before_member_payload_reads(self):
        archive = self.base / "large.tar.gz"
        with tarfile.open(archive, "w:gz") as output:
            member = tarfile.TarInfo("package/install.sh"); member.mode = 0o755; member.size = 9
            output.addfile(member, io.BytesIO(b"123456789"))
        with patch.object(package, "MAX_INSTALLER_BYTES", 8), self.assertRaisesRegex(ValueError, "oversized"):
            package.verify_installer(archive, {"install.sh": hashlib.sha256(b"123456789").hexdigest()}, "package")

    def test_cargo_build_metadata_is_accepted_only_in_the_notice_directory(self):
        member = "notices/wasip2-1.0.4+wasi-0.2.12/LICENSE-Apache-2.0_WITH_LLVM-exception"
        for name in (member, "payload/" + member, "runtime/" + member,
                     "runtime/notices/toml_parser-1.1.5+spec-1.1.0/LICENSE-MIT"):
            with self.subTest(name=name):
                self.assertEqual(package.safe_name(name), name)
        for name in ("service/tool+other", "runtime/airk+other", "notices/wasip2+unversioned/LICENSE",
                     "notices/wasip2-1.0.4+meta/../bad", "runtime/notices/wasip2-1.0.4+meta/../bad",
                     "runtime/notices/crate-1.0.0+meta/LICENSE+other", "runtime/bin/" + member,
                     "payload/runtime/" + member, "foreign/" + member):
            with self.subTest(name=name), self.assertRaises(ValueError):
                package.safe_name(name)

    def test_output_and_native_paths_remain_bounded_and_relative(self):
        for name in ("../foreign", "/absolute", "runtime/../airk", "runtime//airk", "runtime\\airk", "runtime/space name"):
            with self.subTest(name=name), self.assertRaises(ValueError):
                package.safe_name(name)
        with self.assertRaises(ValueError):
            package.render_template("install.sh.in", {"VERSION": SPLIT_VERSION})


SPLIT_VERSION = "1.8.24"
NATIVE_TESTS_SPEC = importlib.util.spec_from_file_location("package_native_tests_for_linux",
                                                           Path(__file__).with_name("test_package_native.py"))
native_tests = importlib.util.module_from_spec(NATIVE_TESTS_SPEC)
NATIVE_TESTS_SPEC.loader.exec_module(native_tests)
SOURCE = {"sha256": "1" * 64, "files": 4}
# The section 9.5 Linux program layout: the two images by reviewed path, the root legal files under
# notices/, the runtime's notices/ tree and the unmodified C7 receipts at the program root.
C7_NAMES = {"airk-install.json", "airk-runtime.json", "airk-build.json"}
SPLIT_FIXED = {"bin/airk", "service/airksvc", "notices/LICENSE", "notices/NOTICE", "notices/THIRD_PARTY_NOTICES.md"} | C7_NAMES


def split_layout(payload):
    return SPLIT_FIXED | {name for name in payload if name.startswith("notices/")}
SH = shutil.which("sh")


def gnu_sha256sum():
    for name in ("sha256sum", "gsha256sum"):
        tool = shutil.which(name)
        if tool:
            version = subprocess.run([tool, "--version"], capture_output=True, timeout=5)
            if version.returncode == 0 and version.stdout.startswith(b"sha256sum (GNU coreutils)"):
                return tool
    return None
# Field order of airk_core::install_record::SetupOperation (canonical bytes are declaration order).
OPERATION_FIELDS = ["schema", "operation_id", "kind", "created_unix_ms", "expires_unix_ms", "requested_by",
                    "acknowledgements", "locations", "payload_inventory_sha256", "options"]


def split_fixture(base):
    runtime, publish = base / "split-runtime", base / "split-native/publish"
    runtime.mkdir(); publish.mkdir(parents=True)
    native_tests.split_runtime(runtime, package.TARGET, SOURCE)
    files, executables = package.native.validate_runtime(runtime, SPLIT_VERSION, package.TARGET, SOURCE)
    archive = publish / f"airk-{SPLIT_VERSION}-{package.TARGET}.zip"
    package.native.write_archive(runtime, archive, files, executables)
    common = {"version": SPLIT_VERSION, "target": package.TARGET, "commit": "c" * 40, "tree": "d" * 40,
              "dirty_checkout": False, "source": SOURCE,
              "cargo_lock_sha256": package.native.sha256(package.ROOT / "Cargo.lock"),
              "toolchain_file_sha256": package.native.sha256(package.ROOT / "rust-toolchain.toml"),
              "rustc": "rustc fixture\nhost: " + package.TARGET, "cargo": "cargo fixture",
              "archive": archive.name, "archive_sha256": package.native.sha256(archive),
              "install_manifest_sha256": files["airk-install.json"], "payload": files,
              "signed_distribution": False,
              "signing": None}
    receipt = package.native.split_candidate(common, files, executables, runtime)
    seal_receipt(publish, receipt)
    return publish, receipt


FAKE_AIRK = rb"""#!/bin/sh
# Fictional setup role: records each call and answers from the environment.
operation=$4
folder=$(dirname "$operation")
mode=${5:-complete}
location() { sed -n "s/.*\"$1\":\"\([^\"]*\)\".*/\1/p" "$operation"; }
result() { printf '{"schema":"airk-installer-result/1",%s}\n' "$1" > "$folder/installer-result.json"; }
refuse() { # the native refusal, or another installer's finished work
    printf '%s\n' "$1" > "$folder/error.txt"
    printf 'Error: %s\n' "$1" >&2
    case $1 in
        setup_already_current:*) result '"state":"reviewed","action":"reuse"' ;;
        *) result '"state":"failed"' ;;
    esac
    exit 1
}
if [ "$mode" = --recovery-field ]; then
    case $6 in
        wrapper-lease-held) printf '%s' "${AIRK_FAKE_LEASED:-false}" ;;
        kind) printf install ;;
        requested-by) printf install-sh ;;
        inventory-sha256) printf '%s' "$(location payload_inventory_sha256)" ;;
        program|data|state|cache|logs) printf '%s' "$(location "$6")" ;;
        start|placement-required|completion-required) printf true ;;
        operation-id) location operation_id ;;
        *) exit 3 ;;
    esac
    exit 0
fi
printf '%s\n' "$mode" >> "$AIRK_FAKE_LOG"
cp "$operation" "$AIRK_FAKE_LOG.${mode#--}.json"
case $mode in
    --plan)
        # The native plan names a folder without a slash at its end.
        scalar() { printf '%s\n' "${2%/}" > "$folder/plan-$1.txt"; }
        scalar operation-id "$(location operation_id)"
        scalar action install; scalar kind install; scalar transition fresh
        scalar prior-record-sha256 none
        scalar needs-predecessor-acknowledgement "$AIRK_FAKE_REMOVED"
        scalar has-location-problems "$AIRK_FAKE_PROBLEM"; scalar has-blockers false
        for role in data state cache logs; do
            eval "$role=$(location "$role")"
        done
        shift 5
        while [ $# -gt 0 ]; do
            case $1 in --review-data-base|--review-state-base|--review-cache-base|--review-logs-base)
                role=${1#--review-}; eval "${role%-base}=\$2"; shift ;; esac
            shift
        done
        scalar location-program "$(location program)"
        for role in data state cache logs; do
            eval "scalar location-$role \"\$$role\"; scalar base-$role \"\$$role\""
        done
        printf 'fictional plan\r\n' > "$folder/plan.txt"
        result '"state":"reviewed","action":"install"' ;;
    --wrapper-lease-script)
        [ -z "${AIRK_FAKE_LEASE_REFUSAL:-}" ] || refuse "$AIRK_FAKE_LEASE_REFUSAL"
        script=$6; shift 6
        for value do
            shift
            case $value in
                --auto-cli-alias) ;;
                --cli-alias-search-path) skip=true ;;
                --wrapper-silent) set -- "$@" --silent ;;
                *) if [ "${skip:-false}" = true ]; then skip=false; else set -- "$@" "$value"; fi ;;
            esac
        done
        AIRK_FAKE_LEASED=true exec /bin/bash "$script" --resume "$operation" --initial-lease-handoff --wait-until 9000 \
            --review-operation-sha256 "$(sha256sum "$operation" | cut -d' ' -f1)" "$@" ;;
    --prepare)
        rm -f "$folder/installer-result.json"
        [ -z "${AIRK_FAKE_PREPARE_REFUSAL:-}" ] || refuse "$AIRK_FAKE_PREPARE_REFUSAL" ;;
    complete)
        [ -z "${AIRK_FAKE_OCCUPY:-}" ] || printf 'the caller file' > "$AIRK_FAKE_OCCUPY" ;;
    --report-complete)
        if [ -L "$HOME/.local/bin/airk" ] || [ -e "$HOME/.local/bin/airk" ]; then linked=true; else linked=false; fi
        result "\"state\":\"complete\",\"linked\":$linked" ;;
    --retire-finished-setup)
        # The fake proves wrapper ordering only. Deletion uses the native tests.
        [ -s "$folder/installer-result.json" ] || exit 90 ;;
    --report-failure) result "\"state\":\"failed\",\"message\":\"$(cat "$folder/failure.txt")\"" ;;
esac
printf '{"schema":"airk-setup-result/1","status":"fixture"}\n'
"""


def shell_path(path):
    """The POSIX name of a path; Git Bash names a Windows drive /c."""
    text = Path(path).as_posix()
    return f"/{text[0].lower()}{text[2:]}" if text[1:2] == ":" else text


def portable_package(case, base):
    """The Linux package, runnable by a POSIX shell on every development host."""
    stage, _ = service_package(base)
    script = stage / "install.sh"
    # Only the platform gate is replaced; every other line is the package's own.
    text = script.read_text(encoding="utf-8")
    gate = """[ "$(uname -s)" = Linux ] || fail 'this package is for Linux x86-64.'\n"""
    case.assertEqual(text.count(gate), 1)
    script.write_text(text.replace(gate, ""), encoding="utf-8", newline="")
    return stage


def service_package(base, airk=FAKE_AIRK):
    """A split package built from the packager's own layout, inventory, roster and template code."""
    stage = base / "package"
    layout = stage / "payload"
    for name, data in (("service/airksvc", airk), ("bin/airk", b"#!/bin/sh\nexit 81\n"),
                       ("notices/LICENSE", b"fictional license\n")):
        (layout / name).parent.mkdir(parents=True, exist_ok=True)
        (layout / name).write_bytes(data)
        (layout / name).chmod(0o755 if name != "notices/LICENSE" else 0o644)
    inventory = package.payload_inventory(layout, SPLIT_VERSION, {"inventory_sha256": "3" * 64, "bundle_sha256": "4" * 64})
    count = package.write_inventory(layout, inventory, stage)
    values = {"VERSION": SPLIT_VERSION, "ARCHIVE_NAME": "fixture.tar.gz", "DIRECTORY_NAME": "fixture",
              "PAYLOAD_FILE_COUNT": count, "PAYLOAD_SUMS_SHA256": package.native.sha256(stage / "payload.sha256"),
              "INVENTORY_SHA256": package.native.sha256(layout / "payload-inventory.json"),
              "AIRK_SHA256": inventory["files"]["service/airksvc"]["sha256"]}
    for name, data in package.wrapper_files(values).items():
        (stage / name).write_bytes(data)
    return stage, values


class ServiceLayoutNames(unittest.TestCase):
    """layout_names is the one §9.5 mapping for the three packagers and release assembly."""
    COMMON = {"LICENSE": "1" * 64, "NOTICE": "2" * 64, "THIRD_PARTY_NOTICES.md": "3" * 64,
              "notices/inventory.json": "4" * 64, "airk-install.json": "5" * 64, "airk-runtime.json": "6" * 64,
              "airk-build.json": "7" * 64}
    NOTICES = {"notices/LICENSE": "LICENSE", "notices/NOTICE": "NOTICE",
               "notices/THIRD_PARTY_NOTICES.md": "THIRD_PARTY_NOTICES.md", "notices/inventory.json": "notices/inventory.json"}

    def test_each_platform_places_both_images_notices_and_original_c7_receipts(self):
        cases = {"linux": ({"airksvc": "8" * 64, "airk": "9" * 64}, {"service/airksvc": "airksvc", "bin/airk": "airk"}),
                 "windows": ({"airksvc.exe": "8" * 64, "airk.exe": "9" * 64},
                             {"service/airksvc.exe": "airksvc.exe", "bin/airk.exe": "airk.exe"}),
                 "macos": ({"AIRK.app/Contents/MacOS/airksvc": "8" * 64, "AIRK.app/Contents/MacOS/airk": "9" * 64,
                            "AIRK.app/Contents/Info.plist": "a" * 64},
                           {"AIRK.app/Contents/MacOS/airksvc": "AIRK.app/Contents/MacOS/airksvc",
                            "AIRK.app/Contents/MacOS/airk": "AIRK.app/Contents/MacOS/airk",
                            "AIRK.app/Contents/Info.plist": "AIRK.app/Contents/Info.plist"})}
        for os_name, (images, placed) in cases.items():
            with self.subTest(os_name=os_name):
                self.assertEqual(package.layout_names({**self.COMMON, **images}, os_name), {**self.NOTICES, **{name: name for name in C7_NAMES}, **placed})
        with self.assertRaisesRegex(ValueError, "outside the service layout"):
            package.layout_names({"AIRK.app/Contents/MacOS/airksvc": "8" * 64}, "windows")

    def test_templates_refuse_unresolved_values_including_digit_names(self):
        values = {"VERSION": SPLIT_VERSION, "PAYLOAD_FILE_COUNT": 3, "PAYLOAD_SUMS_SHA256": "1" * 64,
                  "AIRK_SHA256": "2" * 64}
        with self.assertRaisesRegex(ValueError, "Unresolved"):
            package.render_template("install.sh.in", values)
        self.assertIn("'" + "3" * 64 + "'", package.render_template("install.sh.in", {**values, "INVENTORY_SHA256": "3" * 64}))


class LinuxServiceInstaller(unittest.TestCase):
    def setUp(self):
        artifacts = package.ROOT / "artifacts"
        artifacts.mkdir(exist_ok=True)
        self.temporary = tempfile.TemporaryDirectory(dir=artifacts, prefix="linux-service-installer-")
        self.addCleanup(self.temporary.cleanup)
        self.base = Path(self.temporary.name)

    def environment(self, builder, receipt):
        return (patch.object(package.native, "runtime_builder", return_value=builder),
                patch.object(builder, "source_identity", return_value=receipt["source"]),
                patch.object(package.native, "capture", side_effect=lambda *args: "c" * 40 if args[-1] == "HEAD" else "d" * 40),
                patch.object(package, "workspace_version", return_value=SPLIT_VERSION))

    def test_split_package_places_the_service_layout_inventory_and_pinned_installer(self):
        native, original = split_fixture(self.base)
        builder = package.native.runtime_builder()
        a, b, c, d = self.environment(builder, original)
        with a, b, c, d:
            receipt = package.package_candidate(native, self.base / "first")
            other = package.package_candidate(native, self.base / "second")
        self.assertEqual(receipt["artifact_sha256"], other["artifact_sha256"], "identical inputs produce stable bytes")
        self.assertEqual(receipt["artifact"], f"airk-{SPLIT_VERSION}-{package.TARGET}-installer.tar.gz")
        self.assertEqual((receipt["installer_kind"], receipt["code_signing"]), ("linux_tar", "unsigned"))
        self.assertEqual(receipt["signing"], {"platform": "Linux", "trust": "unsigned"})
        self.assertIs(receipt["editor_extension_included"], False)
        self.assertEqual(receipt["runtime_source"], original["source"])
        self.assertEqual(receipt["runtime_install_sha256"], original["payload"]["airk-install.json"])
        self.assertEqual(set(receipt["installer_sources"]), {"scripts/package-standalone-linux.py",
                         "installers/linux/install.sh.in", "installers/linux/README.txt.in",
                         "installers/unix-finish.sh.in", "scripts/install_guide.py",
                         "installers/guide/installation.md", "installers/guide/upgrades.md"})
        directory = receipt["artifact"].removesuffix(".tar.gz")
        artifact = self.base / "first/publish" / receipt["artifact"]
        package.verify_installer(artifact, receipt["payload"], directory)
        with tarfile.open(artifact, "r:gz") as archive:
            members = {member.name.removeprefix(directory + "/"): member for member in archive.getmembers()}
            inventory_bytes = archive.extractfile(members["payload/payload-inventory.json"]).read()
            shell = archive.extractfile(members["install.sh"]).read().decode()
            readme = archive.extractfile(members["README.txt"]).read().decode()
            instructions = archive.extractfile(members["GUIDE.txt"]).read().decode("ascii")
            roster = archive.extractfile(members["payload.sha256"]).read().decode()
        inventory = json.loads(inventory_bytes)
        layout = split_layout(original["payload"])
        self.assertIn("notices/inventory.json", layout)
        self.assertEqual(set(inventory["files"]), layout)
        self.assertEqual({name for name in members if name.startswith("payload/")},
                         {"payload/" + name for name in (*layout, "payload-inventory.json")})
        self.assertEqual({name for name in members if not name.startswith("payload/")},
                         {"install.sh", "README.txt", "GUIDE.txt", "payload.sha256"})
        self.assertEqual(inventory["schema"], "airk-service-payload/1")
        self.assertEqual(inventory["executables"], {"airk": "service/airksvc", "airkctl": "bin/airk"})
        self.assertEqual(inventory["signing"], {"platform": "linux", "signed": False, "integrity": "record-sha256"})
        self.assertEqual(inventory["admin_assets"], original["admin_assets"])
        self.assertEqual((inventory["version"], inventory["target"], inventory["channel"]),
                         (SPLIT_VERSION, package.TARGET, "stable"))
        self.assertEqual(inventory["files"]["service/airksvc"]["sha256"], original["airk_sha256"])
        self.assertEqual(inventory["files"]["bin/airk"]["sha256"], original["airkctl_sha256"])
        for name in ("install.sh", "payload/service/airksvc", "payload/bin/airk"):
            self.assertEqual(members[name].mode, 0o755, name)
        self.assertEqual(members["payload/notices/LICENSE"].mode, 0o644)
        inventory_sha256 = hashlib.sha256(inventory_bytes).hexdigest()
        self.assertEqual(receipt["payload_inventory_sha256"], inventory_sha256)
        self.assertIn(f"inventory_sha256='{inventory_sha256}'", shell)
        self.assertIn(f"roster_sha256='{hashlib.sha256(roster.encode()).hexdigest()}'", shell)
        self.assertIn(f"airk_sha256='{original['airk_sha256']}'", shell)
        self.assertIn(f"file_count='{len(layout) + 1}'", shell)
        self.assertIn(f"  payload/payload-inventory.json\n", roster)
        self.assertIn('__airk_role setup --operation "$operation"', shell)
        self.assertIn('"requested_by":"install-sh"', shell)
        self.assertEqual(shell.count("airk_finish() ("), 1)
        self.assertIn('airk_finish "$version" "$airkctl" "$linked_cli" "$invoking_path" "$start"', shell)
        # Every package check runs before the first native execution.
        first_native = shell.index("run_placement_review ||")
        self.assertIn('--plan --managed-placement-review', shell)
        for check in ("sha256sum --check --strict --status payload.sha256", '"$airk_sha256" payload/service/airksvc',
                      '"$inventory_sha256" payload/payload-inventory.json', "-links +1"):
            self.assertLess(shell.index(check), first_native, check)
        self.assertLess(shell.index("--prepare"), shell.index("place ||"))
        for absent in ("sudo", "curl ", ".bashrc", ".profile", "@VERSION@", "runtime-source"):
            self.assertNotIn(absent, shell)
        self.assertIn("airk service uninstall --yes --purge-indexes", readme)
        self.assertIn("unsigned", readme)
        self.assertIn("gh attestation verify " + receipt["artifact"], readme)
        self.assertIn("--signer-workflow iokaio/airk/.github/workflows/github-release.yml", readme)
        self.assertIn("No Python, jq", readme)
        self.assertIn(f"AIRK {SPLIT_VERSION}", instructions)
        self.assertIn("If you already installed the VS Code extension", instructions)
        self.assertIn("If an upgrade stops", instructions)

    def test_split_layout_refuses_files_outside_the_service_layout(self):
        runtime = self.base / "runtime"
        runtime.mkdir()
        (runtime / "airk-embed").write_bytes(b"not part of the split layout")
        files = {"airk-embed": package.native.sha256(runtime / "airk-embed")}
        with self.assertRaisesRegex(ValueError, "outside the service layout"):
            package.service_layout(runtime, files, self.base / "layout")

    def test_split_candidate_must_be_the_split_schema(self):
        native, receipt = split_fixture(self.base)
        seal_receipt(native, {**receipt, "schema": "airk-native-candidate/2"})
        builder = package.native.runtime_builder()
        a, b, c, d = self.environment(builder, receipt)
        with a, b, c, d, self.assertRaises(ValueError):
            package.package_candidate(native, self.base / "refused")
        self.assertFalse((self.base / "refused").exists())

    @unittest.skipIf(SH is None, "a POSIX sh is not available on this host")
    def test_install_script_is_valid_posix_sh(self):
        stage, _ = service_package(self.base)
        result = subprocess.run([SH, "-n", str(stage / "install.sh")], capture_output=True, text=True)
        self.assertEqual(result.returncode, 0, result.stderr)

    def run_installer(self, stage, *arguments, **environment):
        # One log per package: a stale log from an earlier run must never be read as this run's calls.
        log = stage.parent / "airk.log"
        log.unlink(missing_ok=True)
        home = self.base / "home"
        (home / ".local/bin").mkdir(parents=True, exist_ok=True)
        checksum = gnu_sha256sum()
        if checksum is None:
            self.skipTest('Linux installer execution requires GNU sha256sum with --strict and --status')
        tool_path = Path(checksum).parent
        if Path(checksum).name == 'gsha256sum':
            tool_path = self.base / 'linux-tools'
            tool_path.mkdir(exist_ok=True)
            alias = tool_path / 'sha256sum'
            if not alias.is_symlink():
                alias.symlink_to(checksum)
        env = {**os.environ, "PATH": os.pathsep.join((str(tool_path), str(Path(SH).parent), os.environ.get("PATH", ""))),
               "HOME": str(home), "AIRK_FAKE_LOG": str(log), "AIRK_FAKE_REMOVED": "false",
               "AIRK_FAKE_PROBLEM": "false", **environment}
        result = subprocess.run([SH, shell_path(stage / "install.sh"), *arguments], capture_output=True, text=True,
                                env=env, stdin=subprocess.DEVNULL, timeout=60)
        calls = log.read_text().split() if log.exists() else []
        return result, calls

    @unittest.skipIf(SH is None, "a POSIX sh is not available on this host")
    def test_install_script_refuses_changed_linked_and_extra_payload_before_native_execution(self):
        cases = ("unchanged", "bytes", "inventory", "extra", "hard_link", "roster")
        for case in cases:
            # On Linux the unchanged package installs (the happy-path test covers it); elsewhere it is refused.
            if case == "unchanged" and sys.platform.startswith("linux"):
                continue
            with self.subTest(case=case):
                base = self.base / case
                base.mkdir()
                stage, _ = service_package(base)
                if case == "bytes":
                    (stage / "payload/bin/airk").write_bytes(b"changed airk\n")
                elif case == "inventory":
                    (stage / "payload/payload-inventory.json").write_text("{}\n")
                elif case == "extra":
                    (stage / "payload/notices/EXTRA").write_bytes(b"not in the roster\n")
                elif case == "hard_link":
                    os.link(stage / "payload/notices/LICENSE", base / "alias")
                elif case == "roster":
                    with (stage / "payload.sha256").open("a") as roster:
                        roster.write("0" * 64 + "  payload/notices/LICENSE\n")
                result, calls = self.run_installer(stage, "--yes", "--program-dir", str(base / "program"))
                self.assertNotEqual(result.returncode, 0)
                self.assertEqual(calls, [], "no native program runs before the package verifies")
                self.assertFalse((base / "program").exists())
                if case == "unchanged":
                    self.assertIn("this package is for Linux x86-64", result.stderr)
                else:
                    self.assertNotIn("this package is for Linux", result.stderr)
                    self.assertIn("AIRK installer:", result.stderr)

    @unittest.skipIf(SH is None or os.name == "nt", "symbolic links need a POSIX host")
    def test_install_script_refuses_a_symbolic_link_in_the_payload(self):
        stage, _ = service_package(self.base)
        os.symlink("/etc/passwd", stage / "payload/notices/link")
        result, calls = self.run_installer(stage, "--yes")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("linked or special file", result.stderr)
        self.assertEqual(calls, [])

    @unittest.skipUnless(SH and sys.platform.startswith("linux"), "runs the package on Linux only")
    def test_unattended_install_needs_the_reset_acknowledgement_when_setup_finds_predecessors(self):
        stage, _ = service_package(self.base)
        program = self.base / "program"
        result, calls = self.run_installer(stage, "--yes", "--program-dir", str(program), AIRK_FAKE_REMOVED="true")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("--acknowledge-reset", result.stderr)
        self.assertEqual(calls, ["--plan"])
        self.assertFalse(program.exists())

    @unittest.skipUnless(SH and sys.platform.startswith("linux"), "runs the package on Linux only")
    def test_location_problems_stop_before_any_change(self):
        stage, _ = service_package(self.base)
        result, calls = self.run_installer(stage, "--yes", AIRK_FAKE_PROBLEM="true")
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(calls, ["--plan"])

    @unittest.skipUnless(SH and sys.platform.startswith("linux"), "runs the package on Linux only")
    def test_install_hands_one_canonical_operation_to_setup_places_the_layout_and_owns_the_link(self):
        stage, values = service_package(self.base)
        program = self.base / "program"
        locations = {"program": str(program), "data": str(self.base / "data/indexes"),
                     "state": str(self.base / "state/service"), "cache": str(self.base / "cache/service"),
                     "logs": str(self.base / "logs/service")}
        options = [f"--{role}-dir={path}/" for role, path in locations.items()]
        result, calls = self.run_installer(stage, "--yes", "--acknowledge-reset", *options, AIRK_FAKE_REMOVED="true")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(calls, ["--plan", "--wrapper-lease-script", "--prepare", "complete",
                                 "--report-complete", "--retire-finished-setup", "--retire-finished-setup"])
        log = self.base / "airk.log"
        prepared = (Path(str(log) + ".prepare.json")).read_bytes()
        self.assertEqual(prepared, Path(str(log) + ".complete.json").read_bytes(), "placement resumes one operation")
        operation = json.loads(prepared)
        self.assertEqual(list(operation), OPERATION_FIELDS)
        self.assertEqual(prepared, json.dumps(operation, separators=(",", ":")).encode() + b"\n", "canonical bytes")
        self.assertEqual(operation["locations"], locations)
        self.assertEqual(operation["requested_by"], "install-sh")
        self.assertEqual(operation["acknowledgements"], {"predecessor_removal": True, "index_reset": True})
        self.assertEqual(operation["options"], {"login_startup": False, "start": True,
                                                "delete_indexes": "keep"})
        self.assertEqual(operation["payload_inventory_sha256"], values["INVENTORY_SHA256"])
        self.assertEqual(operation["expires_unix_ms"] - operation["created_unix_ms"], 600000)
        self.assertFalse(json.loads(Path(str(log) + ".plan.json").read_bytes())["options"]["start"])
        for name, mode in (("service/airksvc", 0o755), ("bin/airk", 0o755), ("notices/LICENSE", 0o644),
                           ("payload-inventory.json", 0o644)):
            self.assertEqual((program / name).read_bytes(), (stage / "payload" / name).read_bytes(), name)
            self.assertEqual((program / name).stat().st_mode & 0o777, mode, name)
        link = self.base / "home/.local/bin/airk"
        self.assertEqual(os.readlink(link), str(program / "bin/airk"))
        self.assertEqual((program / "airkctl-link-owner.txt").read_text(),
                         f"airk-airkctl-link/1\n{link}\n{program / 'bin/airk'}\n")

    # The mock records native calls and leaves their files for inspection.
    def outcome(self, *arguments, target=True, **environment):
        base = self.base / f"case-{len(list(self.base.glob('case-*')))}"
        base.mkdir()
        stage = portable_package(self, base)
        folder = base / "result folder"
        folder.mkdir()
        home = self.base / "home"
        for left in home.glob(".airk-setup-recovery.*"):
            shutil.rmtree(left)
        requested = ("--result", shell_path(folder / "setup.json")) if target else ()
        locations = [f"--{role}-dir={shell_path(base / role)}" for role in
                     ("program", "data", "state", "cache", "logs")]
        if "--occupy" in arguments:
            arguments = [value for value in arguments if value != "--occupy"]
            environment["AIRK_FAKE_OCCUPY"] = shell_path(folder / "setup.json")
        if "--block-program" in arguments:
            arguments = [value for value in arguments if value != "--block-program"]
            (base / "program").write_text("a file is in the way", encoding="utf-8")
        result, calls = self.run_installer(stage, "--yes", *arguments, *requested, *locations, **environment)
        published = folder / "setup.json"
        self.assertLessEqual({path.name for path in folder.iterdir()}, {"setup.json"}, "no partial result")
        return (result, calls, published.read_text(encoding="utf-8") if published.exists() else None,
                len(list(home.glob(".airk-setup-recovery.*"))))

    @unittest.skipIf(SH is None or gnu_sha256sum() is None, "needs a POSIX sh and GNU sha256sum")
    def test_each_run_publishes_one_result_and_calls_cleanup_only_after_completion(self):
        lease = ["--plan", "--wrapper-lease-script"]
        reused = "setup_already_current: another installer already set up AIRK Service. Nothing was changed."
        busy = "installation_in_progress: another outer installer owns placement/finalization"
        complete = [*lease, "--prepare", "complete", "--report-complete", "--retire-finished-setup"]
        cases = [
            ("complete", [], {}, 0, [*complete, "--retire-finished-setup"], '"state":"complete"', 2, ""),
            ("review", ["--review"], {}, 0, ["--plan"], '"state":"reviewed","action":"install"', 0, ""),
            ("another action was approved", ["--approve", "repair"], {}, 1, ["--plan"],
             '"state":"reviewed","action":"install"', 0, "setup_action_changed: you approved repair"),
            ("another installer won before the lease", [], {"AIRK_FAKE_LEASE_REFUSAL": reused}, 0, lease,
             '"action":"reuse"', 0, ""),
            ("another installer won before placement", [], {"AIRK_FAKE_PREPARE_REFUSAL": reused}, 0,
             [*lease, "--prepare"], '"action":"reuse"', 0, ""),
            ("another installer is still working", [], {"AIRK_FAKE_LEASE_REFUSAL": busy}, 1, lease,
             '"state":"failed"', 0, busy),
            ("a file could not be placed", ["--block-program"], {}, 1, [*lease, "--prepare", "--report-failure"],
             '"state":"failed","message":"files could not be placed in', 2, "AIRK setup recovery:"),
            ("the result name was taken during setup", ["--occupy"], {}, 13,
             complete, "the caller file", 2,
             "AIRK setup itself finished, but its result could not be written to"),
        ]
        for label, arguments, environment, code, calls, published, kept, message in cases:
            with self.subTest(case=label):
                result, observed, text, folders = self.outcome(*arguments, **environment)
                self.assertEqual((result.returncode, observed), (code, calls), result.stderr)
                self.assertIn(published, text)
                self.assertEqual(folders, kept)
                self.assertIn(message, result.stderr)
        self.assertIn("another installer already set up AIRK Service",
                      self.outcome(AIRK_FAKE_LEASE_REFUSAL=reused, target=False)[0].stdout)

    @unittest.skipIf(SH is None or gnu_sha256sum() is None, "needs a POSIX sh and GNU sha256sum")
    def test_a_result_needs_a_new_name_in_an_existing_folder(self):
        stage = portable_package(self, self.base)
        folder = self.base / "results"
        folder.mkdir()
        occupied = folder / "occupied.json"
        occupied.write_text("keep me", encoding="utf-8")
        targets = [(occupied, "already in use"), (folder / "missing/setup.json", "existing folder of yours")]
        if sys.platform.startswith("linux"):
            (folder / "dangling.json").symlink_to(folder / "nowhere")
            (self.base / "linked").symlink_to(folder)
            (folder / "open").mkdir()
            (folder / "open").chmod(0o777)
            targets += [(folder / "dangling.json", "already in use"),
                        (self.base / "linked/setup.json", "existing folder of yours"),
                        (folder / "open/setup.json", "existing folder of yours")]
        for target, message in targets:
            with self.subTest(target=target.name):
                result, calls = self.run_installer(stage, "--yes", "--result", shell_path(target))
                self.assertEqual((result.returncode, calls), (1, []))
                self.assertIn(message, result.stderr)
        self.assertEqual(occupied.read_text(encoding="utf-8"), "keep me")

    def test_install_sh_replaces_dangling_airk_link_and_preserves_foreign(self):
        script = (package.ROOT / "installers/linux/install.sh.in").read_text(encoding="utf-8")
        section = script[script.index("# ---------- airk on PATH"):]
        self.assertIn("airk_is_mountpoint", section)
        self.assertIn("airk_dangling_cli_link", section)
        self.assertIn("airk_replace_cli_link", section)
        self.assertIn("/run/media/", section)
        self.assertIn("*/bin/airk", section)
        self.assertNotIn("it is not claimed by this installation", section)
        if SH is not None and sys.platform != "win32":
            fns = section[section.index("airk_is_mountpoint()"):section.index("airkctl=")]
            # 1. Real airk_is_mountpoint: missing dir and same-fs empty dir return 1; real mountpoint returns 0.
            empty_dir = self.base / "empty-unmounted-dir"
            empty_dir.mkdir()
            for candidate, expected_rc in (
                (self.base / "missing-mount", 1),
                (empty_dir, 1),
                (Path("/proc"), 0),
            ):
                if candidate == Path("/proc") and not candidate.is_dir():
                    continue
                res = subprocess.run([SH, "-c", f'{fns}\nairk_is_mountpoint "$1"', "sh", str(candidate)])
                self.assertEqual(res.returncode, expected_rc, f"mountpoint:{candidate}")

            # 2. Dangling AIRK link, foreign target, live link, and newline target.
            dangling_airk = self.base / "dangling-airk"
            dangling_airk.symlink_to(self.base / "deleted-airk/bin/airk")
            dangling_other = self.base / "dangling-other"
            dangling_other.symlink_to(self.base / "deleted-other/bin/other")
            dangling_nl = self.base / "dangling-nl"
            dangling_nl.symlink_to(str(self.base / "bad\nairk/bin/airk"))
            live_dir = self.base / "live-airk/bin"
            live_dir.mkdir(parents=True)
            live_bin = live_dir / "airk"
            live_bin.write_text("ok", encoding="utf-8")
            live_link = self.base / "live-link"
            live_link.symlink_to(live_bin)
            for path, expected_rc in (
                (dangling_airk, 0),
                (dangling_other, 1),
                (dangling_nl, 1),
                (live_link, 1),
            ):
                res = subprocess.run([SH, "-c", f'{fns}\nairk_dangling_cli_link "$1"', "sh", str(path)])
                self.assertEqual(res.returncode, expected_rc, path.name)

            # 3. Removable volume prefixes (/mnt, /media, /run/media): missing, unmounted empty folder, and mounted.
            for label, target, mount in (
                ("mnt", "/mnt/airk-test-vol/old/bin/airk", "/mnt/airk-test-vol"),
                ("media", "/media/alice/airk-test-vol/old/bin/airk", "/media/alice/airk-test-vol"),
                ("run-media", "/run/media/alice/airk-test-vol/old/bin/airk", "/run/media/alice/airk-test-vol"),
            ):
                link = self.base / f"link-{label}"
                link.symlink_to(target)
                # Missing mount on host -> refused (rc 1) and names mount in reason.
                res = subprocess.run(
                    [SH, "-c", f'{fns}\nairk_dangling_cli_link "$1"; rc=$?; printf "%s" "$airk_link_unproven_reason"; exit $rc', "sh", str(link)],
                    capture_output=True, text=True,
                )
                self.assertEqual(res.returncode, 1, f"{label}:missing")
                self.assertIn(mount, res.stdout, f"{label}:reason")
                # Unmounted empty folder (override simulates dev == parent dev -> rc 1).
                res = subprocess.run(
                    [SH, "-c", f'{fns}\nairk_is_mountpoint() {{ return 1; }}\nairk_dangling_cli_link "$1"', "sh", str(link)],
                )
                self.assertEqual(res.returncode, 1, f"{label}:unmounted")
                # Mounted volume (override returns 0 only for the exact mount path).
                res = subprocess.run(
                    [SH, "-c", f'{fns}\nairk_is_mountpoint() {{ [ "$1" = "{mount}" ]; }}\nairk_dangling_cli_link "$1"', "sh", str(link)],
                )
                self.assertEqual(res.returncode, 0, f"{label}:mounted")

            # 4. Two-link chain (Astra A3): outer link -> inner symlink -> unplugged volume MUST NOT count as gone.
            inner_bin = self.base / "tools/bin"
            inner_bin.mkdir(parents=True)
            inner_link = inner_bin / "airk"
            inner_link.symlink_to("/mnt/airk-unplugged/tool")
            outer_link = self.base / "chain-airk"
            outer_link.symlink_to(inner_link)
            res = subprocess.run([SH, "-c", f'{fns}\nairk_dangling_cli_link "$1"', "sh", str(outer_link)])
            self.assertEqual(res.returncode, 1, "two-link chain must not be treated as gone")
            self.assertEqual(os.readlink(outer_link), str(inner_link))

            # 5. Atomic replacement: private staging preserves any pre-existing .airk-link-$$.tmp sentinel,
            #    recheck stops if link changed before publish, and failing ln preserves the old symlink.
            bin_dir = self.base / "atomic-bin"
            bin_dir.mkdir()
            old_link = bin_dir / "airk"
            old_target = str(self.base / "deleted-airk/bin/airk")
            old_link.symlink_to(old_target)
            receipt = self.base / "airkctl-link-owner.txt"
            res = subprocess.run(
                [SH, "-c", f'{fns}\nln() {{ return 1; }}\nairk_replace_cli_link "$1" "$2" "$3" "$4"', "sh", str(old_link), old_target, str(live_bin), str(receipt)],
            )
            self.assertNotEqual(res.returncode, 0)
            self.assertTrue(old_link.is_symlink(), "failed ln must preserve the old symlink")
            self.assertEqual(os.readlink(old_link), old_target)
            self.assertFalse(receipt.exists(), "failed ln must remove the receipt")
            # Changed link target right before replace must refuse without overwriting or writing receipt.
            res = subprocess.run(
                [SH, "-c", f'{fns}\nairk_replace_cli_link "$1" "$2" "$3" "$4"', "sh", str(old_link), str(self.base / "other-old/bin/airk"), str(live_bin), str(receipt)],
            )
            self.assertNotEqual(res.returncode, 0, "changed link target must stop replacement")
            self.assertEqual(os.readlink(old_link), old_target)
            self.assertFalse(receipt.exists())
            # Race after staging (Astra round 3): ln creates the staged link and swaps the old
            # link for a regular file before returning; the regular file must keep its bytes,
            # no receipt may remain, and this run's staging folder must be removed.
            race_dir = self.base / "race-bin"
            race_dir.mkdir()
            race_link = race_dir / "airk"
            race_link.symlink_to(old_target)
            race_receipt = self.base / "race-airkctl-link-owner.txt"
            res = subprocess.run(
                [
                    SH,
                    "-c",
                    f'{fns}\n'
                    f'ln() {{ command ln "$@"; rm -f -- "{race_link}"; printf "user-launcher" > "{race_link}"; }}\n'
                    f'airk_replace_cli_link "$1" "$2" "$3" "$4"',
                    "sh",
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
                    SH,
                    "-c",
                    f'{fns}\nsentinel="{bin_dir}/.airk-link-$$.tmp"\nprintf "keep-sentinel" > "$sentinel"\nairk_replace_cli_link "$1" "$2" "$3" "$4"\nrc=$?\ntest -f "$sentinel" && [ "$(cat "$sentinel")" = "keep-sentinel" ] || exit 99\nexit $rc',
                    "sh",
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
