# SPDX-License-Identifier: Apache-2.0
import importlib.util
import json
import os
import sys
from types import SimpleNamespace
from pathlib import Path
import tempfile
import unittest
import zipfile
from unittest.mock import Mock, patch

spec = importlib.util.spec_from_file_location("package_native", Path(__file__).parents[1] / "package-native.py")
package = importlib.util.module_from_spec(spec)
spec.loader.exec_module(package)


class ArchiveContracts(unittest.TestCase):
    def test_native_packages_refuse_the_live_registry_file_roster(self):
        for name in ("service-1.4.sqlite3", "service-1.4.sqlite3-wal", "service-1.4.sqlite3-shm"):
            with self.subTest(name=name), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                (root / "state").mkdir()
                (root / "state" / name).write_bytes(b"private fixture state")
                # A native inventory must exclude private live state even if
                # a staging path would otherwise enumerate regular files.
                with self.assertRaisesRegex(ValueError, "Live registry files are not payload"):
                    package.inventory(root)

    def test_single_image_inventory_rejects_helpers_libraries_and_legacy_metadata(self):
        builder = package.runtime_builder()
        for os_name, target, main in (("linux", "x86_64-unknown-linux-gnu", "airk"),
                                      ("windows", "x86_64-pc-windows-msvc", "airk.exe"),
                                      ("macos", "aarch64-apple-darwin", "AIRK.app/Contents/MacOS/airk")):
            with self.subTest(target=target), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                source = {"sha256": "1" * 64, "files": 1}
                legal = ("LICENSE", "NOTICE", "THIRD_PARTY_NOTICES.md", "notices/bom.cdx.json",
                         "notices/all-MiniLM-L6-v2/LICENSE", "notices/all-MiniLM-L6-v2/provenance.json")
                for name in (main, *legal):
                    path = root / name
                    path.parent.mkdir(parents=True, exist_ok=True)
                    path.write_bytes(b"fictional single-image fixture")
                (root / "notices/inventory.json").write_text("[]", encoding="utf-8")
                if os_name == "macos":
                    for name, data in builder.macos_bundle_files("1.8.14").items():
                        path = root / name
                        path.parent.mkdir(parents=True, exist_ok=True)
                        path.write_bytes(data)
                metadata = dict(schema=2, version="1.8.14", os=os_name,
                                arch="aarch64" if os_name == "macos" else "x86_64", airk_sha256=package.sha256(root / main))
                def seal():
                    (root / "airk-runtime.json").write_text(json.dumps(metadata), encoding="utf-8")
                    (root / "airk-build.json").write_text(json.dumps(dict(schema=1, source=source, runtime=metadata)), encoding="utf-8")
                    install = {key: metadata[key] for key in ("version", "os", "arch")}
                    install.update(schema=1, files={name: value for name, value in package.inventory(root).items() if name != "airk-install.json"})
                    (root / "airk-install.json").write_text(json.dumps(install), encoding="utf-8")
                seal()
                files, executables = package.validate_runtime(root, "1.8.14", target, source)
                self.assertEqual(executables, (main,))
                self.assertIn(main, files)
                for forbidden in ("airk-embed", "airk-launcher-image", "foreign.dll", "foreign.dylib", "model.fp16.safetensors"):
                    (root / forbidden).write_bytes(b"must not ship")
                    seal()
                    with self.assertRaisesRegex(ValueError, "Unexpected runtime payload"):
                        package.validate_runtime(root, "1.8.14", target, source)
                    (root / forbidden).unlink()
                metadata["embed_sha256"] = "0" * 64
                seal()
                with self.assertRaisesRegex(ValueError, "executable digests"):
                    package.validate_runtime(root, "1.8.14", target, source)

    def test_current_mac_archive_requires_and_preserves_standalone_launcher_image(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            builder = package.runtime_builder()
            version = "1.8.8"
            for name in ("airk", "airk-embed"):
                (root / name).write_bytes(name.encode())
            builder.arrange_macos_bundle(root, version)
            main, helper = builder.runtime_names("macos")
            launcher = builder.launcher_name("macos", version)
            for name in ("LICENSE", "NOTICE", "THIRD_PARTY_NOTICES.md", "notices/bom.cdx.json", "notices/all-MiniLM-L6-v2/LICENSE", "notices/all-MiniLM-L6-v2/provenance.json"):
                target = root / name
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_bytes(b"fictional fixture legal metadata")
            (root / "notices/inventory.json").write_text("[]", encoding="utf-8")
            source = {"sha256": "1" * 64, "files": 4}
            pair = {"schema": 1, "version": version, "os": "macos", "arch": "aarch64",
                    "airk_sha256": package.sha256(root / main), "embed_sha256": package.sha256(root / helper)}
            (root / "airk-runtime.json").write_text(json.dumps(pair), encoding="utf-8")
            (root / "airk-build.json").write_text(json.dumps({"schema": 1, "source": source, "runtime": pair}), encoding="utf-8")
            install = {key: pair[key] for key in ("schema", "version", "os", "arch")}
            def seal():
                install["files"] = {name: value for name, value in package.inventory(root).items() if name != "airk-install.json"}
                (root / "airk-install.json").write_text(json.dumps(install), encoding="utf-8")
            seal()
            # These original format fixtures isolate launcher inventory/modes;
            # they do not qualify inference assets or actual signatures.
            with patch.object(package, "runtime_builder", return_value=builder):
                files, executables = package.validate_runtime(root, version, "aarch64-apple-darwin", source)
                self.assertEqual(executables, (main, helper, launcher))
                archive = root / "candidate.zip"
                package.write_archive(root, archive, files, executables)
                with zipfile.ZipFile(archive) as zipped:
                    self.assertEqual((zipped.getinfo(launcher).external_attr >> 16) & 0o777, 0o755)
                archive.unlink()
                (root / launcher).unlink()
                seal()
                with self.assertRaisesRegex(ValueError, "launcher image is missing"):
                    package.validate_runtime(root, version, "aarch64-apple-darwin", source)

    def test_signed_packaging_reuses_ci_metadata_without_invoking_rust(self):
        checked_in = "1.8.24"
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            for name in ("Cargo.lock", "rust-toolchain.toml"):
                (root / name).write_bytes((package.ROOT / name).read_bytes())
            (root / "Cargo.toml").write_text(f'[workspace.package]\nversion = "{checked_in}"\n', encoding="utf-8")
            target = "x86_64-pc-windows-msvc"
            receipt = {"schema": "airk-native-candidate/4", "target": target,
                       "version": checked_in, "tree": "a" * 40, "dirty_checkout": False,
                       "signed_distribution": False, "rustc": "rustc fixture\nhost: " + target,
                       "cargo": "cargo fixture", "cargo_lock_sha256": package.sha256(root / "Cargo.lock"),
                       "toolchain_file_sha256": package.sha256(root / "rust-toolchain.toml")}
            path = root / "manifest.json"
            def git_only(*command):
                self.assertEqual(command, ("git", "rev-parse", "HEAD^{tree}"))
                return "a" * 40
            with patch.object(package, "ROOT", root), patch.object(package, "capture", side_effect=git_only):
                for schema in ("airk-native-candidate/1", "airk-native-candidate/2", "airk-native-candidate/3"):
                    path.write_text(json.dumps({**receipt, "schema": schema}), encoding="utf-8")
                    with self.assertRaisesRegex(ValueError, "requires airk-native-candidate/4"):
                        package.source_packaging_metadata(path, target, True)
                for mutation in (None, "version", "target", "tree", "cargo_lock_sha256", "rustc"):
                    bad = {**receipt, **({mutation: "wrong"} if mutation else {})}
                    path.write_text(json.dumps(bad), encoding="utf-8")
                    if mutation:
                        with self.assertRaises(ValueError):
                            package.source_packaging_metadata(path, target, True)
                    else:
                        self.assertEqual(package.source_packaging_metadata(path, target, True), receipt)
                        with self.assertRaises(ValueError):
                            package.source_packaging_metadata(path, target, False)

    def test_mac_bundle_archive_has_two_executables_and_rejects_resealed_foreign_resources(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            builder = package.runtime_builder()
            main, helper = builder.runtime_names("macos")
            for name in ("airk", "airk-embed"):
                (root / name).write_bytes(name.encode())
            builder.arrange_macos_bundle(root, "1.4.0")
            for name in ("LICENSE", "NOTICE", "THIRD_PARTY_NOTICES.md", "notices/bom.cdx.json", "notices/all-MiniLM-L6-v2/LICENSE", "notices/all-MiniLM-L6-v2/provenance.json"):
                target = root / name
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_bytes(b"original fixture legal metadata")
            (root / "notices/inventory.json").write_text("[]", encoding="utf-8")
            source = {"sha256": "1" * 64, "files": 4}
            pair = {"schema": 1, "version": "1.4.0", "os": "macos", "arch": "aarch64",
                    "airk_sha256": package.sha256(root / main), "embed_sha256": package.sha256(root / helper)}
            (root / "airk-runtime.json").write_text(json.dumps(pair), encoding="utf-8")
            (root / "airk-build.json").write_text(json.dumps({"schema": 1, "source": source, "runtime": pair}), encoding="utf-8")
            install = {key: pair[key] for key in ("schema", "version", "os", "arch")}
            install["files"] = package.inventory(root)
            (root / "airk-install.json").write_text(json.dumps(install), encoding="utf-8")
            files, executable = package.validate_runtime(root, "1.4.0", "aarch64-apple-darwin", source)
            self.assertEqual(set(executable), {main, helper})
            archive = root / "fixture.zip"
            package.write_archive(root, archive, files, executable)
            with zipfile.ZipFile(archive) as zipped:
                for name in executable:
                    self.assertEqual((zipped.getinfo(name).external_attr >> 16) & 0o777, 0o755)
            archive.unlink()
            info = root / "AIRK.app/Contents/Info.plist"
            info.write_bytes(info.read_bytes().replace(b"<string>airk</string>", b"<string>foreign</string>"))
            install["files"][info.relative_to(root).as_posix()] = package.sha256(info)
            (root / "airk-install.json").write_text(json.dumps(install), encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "bundle resources differ"):
                package.validate_runtime(root, "1.4.0", "aarch64-apple-darwin", source)
    def test_payload_budget_precedes_hashing_and_hard_links_are_refused(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            original = root / "airk"
            original.write_bytes(b"oversize fixture")
            with patch.object(package, "MAX_PAYLOAD_BYTES", 8), patch.object(package, "sha256") as hashed:
                with self.assertRaisesRegex(ValueError, "installer budget"):
                    package.inventory(root)
                hashed.assert_not_called()
            alias = root / "alias"
            os.link(original, alias)
            with self.assertRaisesRegex(ValueError, "Aliased"):
                package.inventory(root)
            self.assertEqual(original.read_bytes(), b"oversize fixture")
            alias.unlink()
            with self.assertRaisesRegex(ValueError, "oversized"):
                package.bounded_json(original, 4)

    def test_pair_requires_exact_source_inventory_and_both_executable_permissions(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for name in ("airk", "airk-embed"):
                (root / name).write_bytes(name.encode())
            pair = {"schema": 1, "version": "1.4.0", "os": "linux", "arch": "x86_64",
                    "airk_sha256": package.sha256(root / "airk"), "embed_sha256": package.sha256(root / "airk-embed")}
            source = {"sha256": "1" * 64, "files": 4}
            for name in ("LICENSE", "NOTICE", "THIRD_PARTY_NOTICES.md", "notices/bom.cdx.json", "notices/all-MiniLM-L6-v2/LICENSE", "notices/all-MiniLM-L6-v2/provenance.json"):
                destination = root / name
                destination.parent.mkdir(parents=True, exist_ok=True)
                destination.write_bytes(b"fixture legal/metadata")
            (root / "notices/inventory.json").write_text("[]", encoding="utf-8")
            (root / "airk-runtime.json").write_text(json.dumps(pair), encoding="utf-8")
            (root / "airk-build.json").write_text(json.dumps({"schema": 1, "source": source, "runtime": pair}), encoding="utf-8")
            install = {key: pair[key] for key in ("schema", "version", "os", "arch")}
            install["files"] = package.inventory(root)
            (root / "airk-install.json").write_text(json.dumps(install), encoding="utf-8")
            files, executables = package.validate_runtime(root, "1.4.0", "x86_64-unknown-linux-gnu", source)
            archive = root.parent / (root.name + ".zip")
            try:
                package.write_archive(root, archive, files, executables)
                with zipfile.ZipFile(archive) as zipped:
                    for name in executables:
                        self.assertEqual((zipped.getinfo(name).external_attr >> 16) & 0o777, 0o755)
                with self.assertRaisesRegex(ValueError, "source/pair"):
                    package.validate_runtime(root, "1.4.0", "x86_64-unknown-linux-gnu", {"sha256": "2" * 64})
                (root / "airk-embed").write_bytes(b"modified")
                with self.assertRaisesRegex(ValueError, "inventory differs"):
                    package.validate_runtime(root, "1.4.0", "x86_64-unknown-linux-gnu", source)
            finally:
                archive.unlink(missing_ok=True)

    def test_allowlist_permissions_and_tamper_detection(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            stage = root / "stage"
            stage.mkdir()
            (stage / "airk").write_bytes(b"fictional executable fixture")
            (stage / "LICENSE").write_text("fixture license", encoding="utf-8")
            (root / "private.env").write_text("excluded fixture", encoding="utf-8")
            expected = package.inventory(stage)
            archive = root / "candidate.zip"
            package.write_archive(stage, archive, expected, "airk")
            with zipfile.ZipFile(archive) as zipped:
                self.assertEqual(set(zipped.namelist()), {"airk", "LICENSE"})
                self.assertEqual((zipped.getinfo("airk").external_attr >> 16) & 0o777, 0o755)
            changed = dict(expected, airk="0" * 64)
            with self.assertRaisesRegex(ValueError, "digest mismatch"):
                package.verify_archive(archive, changed, "airk")
            with zipfile.ZipFile(archive, "a") as zipped:
                zipped.writestr("unexpected.txt", "must fail")
            with self.assertRaisesRegex(ValueError, "entries differ"):
                package.verify_archive(archive, expected, "airk")

    def test_missing_executable_bit_rejected(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "airk").write_bytes(b"fixture")
            archive = root / "bad.zip"
            with zipfile.ZipFile(archive, "w") as zipped:
                info = zipfile.ZipInfo("airk")
                info.external_attr = 0o100644 << 16
                zipped.writestr(info, b"fixture")
            with self.assertRaisesRegex(ValueError, "executable permission"):
                package.verify_archive(archive, {"airk": package.sha256(root / "airk")}, "airk")


SPLIT_VERSION = "1.8.24"
# Reviewed literal expectations (split_receipts.IMAGES is the code under test's roster).
MACOS_SPLIT_IMAGES = ("AIRK.app/Contents/MacOS/airksvc", "AIRK.app/Contents/MacOS/airk")
SPLIT_IMAGES = {"x86_64-unknown-linux-gnu": ("airksvc", "airk"),
                "x86_64-pc-windows-msvc": ("airksvc.exe", "airk.exe"),
                "aarch64-apple-darwin": MACOS_SPLIT_IMAGES,
                "x86_64-apple-darwin": MACOS_SPLIT_IMAGES}
ADMIN_BLOCK = {"bundle_sha256": "4" * 64, "inventory_sha256": "3" * 64, "node": "v24.15.0", "npm": "11.6.2",
               "locks": {"packages/admin/package-lock.json": "9" * 64}}


MODEL_NOTICES = {
    "all-MiniLM-L6-v2/LICENSE": "third_party/models/minilm-LICENSE.txt",
    "all-MiniLM-L6-v2/provenance.json": "crates/airk-retrieval/src/model_catalog.json",
    "gte-reranker-modernbert-base/LICENSE-Apache-2.0.txt": "scripts/workbench-scoring/LICENSE-Apache-2.0.txt",
    "gte-reranker-modernbert-base/NOTICE.md": "scripts/workbench-scoring/NOTICE.md",
    "gte-reranker-modernbert-base/provenance.json": "scripts/workbench-scoring/gte-catalog.json",
}


def split_runtime(root, target, source, version=SPLIT_VERSION, admin=ADMIN_BLOCK, images=None):
    """A matched pair with a sealed Admin inventory and embedded-model smoke receipt."""
    builder = package.runtime_builder()
    os_name = "windows" if "windows" in target else "macos" if "apple" in target else "linux"
    arch = "aarch64" if target.startswith("aarch64-") else "x86_64"
    images = SPLIT_IMAGES[target] if images is None else images
    legal = ("LICENSE", "NOTICE", "THIRD_PARTY_NOTICES.md", "notices/bom.cdx.json",
             "notices/all-MiniLM-L6-v2/LICENSE", "notices/all-MiniLM-L6-v2/provenance.json")
    for name in (*images, *legal):
        path = root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(b"fictional split fixture " + name.encode())
    (root / "notices/inventory.json").write_text("[]", encoding="utf-8")
    if version == "1.8.234" or tuple(map(int, version.split("."))) >= (1, 9, 0):
        for name, source_name in MODEL_NOTICES.items():
            path = root / "notices" / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes((package.ROOT / source_name).read_bytes())
    if os_name == "macos":
        for name, data in builder.macos_bundle_files(version).items():
            path = root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)
    digests = [package.sha256(root / name) if (root / name).is_file() else "0" * 64 for name in SPLIT_IMAGES[target]]
    pair = {"schema": 4, "version": version, "os": os_name, "arch": arch, "airk_sha256": digests[0],
            "airkctl_sha256": digests[1], "i1_protocol": 1, "i2_contract": 1,
            "admin_inventory_sha256": admin["inventory_sha256"]}
    base = json.loads((package.ROOT / "fixtures/split/receipts/build_receipt_3.json").read_bytes())["base"]
    build = {**base, "source": source, "runtime": pair, "rustc": "rustc fixture\nhost: " + target,
             "admin_assets": admin}
    seal_split(root, pair, build)
    return pair, build


def seal_split(root, pair, build):
    (root / "airk-runtime.json").write_text(json.dumps(pair), encoding="utf-8")
    (root / "airk-build.json").write_text(json.dumps(build), encoding="utf-8")
    install = {"schema": 2, "version": pair["version"], "os": pair["os"], "arch": pair["arch"]}
    (root / "airk-install.json").unlink(missing_ok=True)
    install["files"] = package.inventory(root)
    (root / "airk-install.json").write_text(json.dumps(install), encoding="utf-8")


class SplitPairContracts(unittest.TestCase):
    source = {"sha256": "1" * 64, "files": 4}

    def test_current_model_notices_require_the_exact_five_files_even_after_reseal(self):
        versions = [("1.9.0", target) for target in SPLIT_IMAGES]
        versions.append(("1.8.234", "x86_64-pc-windows-msvc"))
        for version, target in versions:
            with self.subTest(version=version, target=target), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                pair, build = split_runtime(root, target, self.source, version=version)
                files, _ = package.validate_runtime(root, version, target, self.source)
                self.assertTrue(all("notices/" + name in files for name in MODEL_NOTICES))
                for name in MODEL_NOTICES:
                    path = root / "notices" / name
                    original = path.read_bytes()
                    for replacement in (None, original + b"tampered"):
                        if replacement is None:
                            path.unlink()
                        else:
                            path.write_bytes(replacement)
                        seal_split(root, pair, build)
                        with self.assertRaisesRegex(ValueError, "Pinned model notice"):
                            package.validate_runtime(root, version, target, self.source)
                        path.write_bytes(original)
                (root / "notices/unreviewed.txt").write_bytes(b"extra")
                seal_split(root, pair, build)
                with self.assertRaisesRegex(ValueError, "outside native/legal allowlist"):
                    package.validate_runtime(root, version, target, self.source)

    def test_split_pair_validates_both_images_by_name_on_every_platform(self):
        for target, images in SPLIT_IMAGES.items():
            with self.subTest(target=target), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                split_runtime(root, target, self.source)
                files, executables = package.validate_runtime(root, SPLIT_VERSION, target, self.source)
                self.assertEqual(executables, images)
                self.assertTrue(set(images) <= set(files))
                archive = root.parent / (root.name + ".zip")
                try:
                    package.write_archive(root, archive, files, executables)
                    with zipfile.ZipFile(archive) as zipped:
                        for name in images:
                            self.assertEqual((zipped.getinfo(name).external_attr >> 16) & 0o777, 0o755)
                finally:
                    archive.unlink(missing_ok=True)

    def test_split_pair_refuses_a_missing_image_including_airkctl_without_airk(self):
        target = "x86_64-pc-windows-msvc"
        for present, missing in ((("airk.exe",), "airksvc.exe"), (("airksvc.exe",), "airk.exe")):
            with self.subTest(missing=missing), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                split_runtime(root, target, self.source, images=present)
                with self.assertRaisesRegex(ValueError, "executable missing: " + missing.replace(".", r"\.")):
                    package.validate_runtime(root, SPLIT_VERSION, target, self.source)

    def test_split_and_pre_split_receipts_never_qualify_each_other(self):
        target = "x86_64-unknown-linux-gnu"
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            pair, build = split_runtime(root, target, self.source)
            # A split payload at a pre-split version is refused at its pair schema.
            with self.assertRaisesRegex(ValueError, "platform/version differs"):
                package.validate_runtime(root, "1.8.23", target, self.source)
            # A pre-split (schema 2 pair, schema 1 build) receipt at a split version is refused.
            single = {"schema": 2, "version": SPLIT_VERSION, "os": "linux", "arch": "x86_64", "airk_sha256": pair["airk_sha256"]}
            seal_split(root, single, {"schema": 1, "source": self.source, "runtime": single})
            with self.assertRaisesRegex(ValueError, "platform/version differs"):
                package.validate_runtime(root, SPLIT_VERSION, target, self.source)
            seal_split(root, pair, {**build, "schema": 1})
            with self.assertRaisesRegex(ValueError, "source/pair"):
                package.validate_runtime(root, SPLIT_VERSION, target, self.source)

    def test_split_pair_refuses_mismatched_admin_binding_and_image_digests(self):
        target = "x86_64-unknown-linux-gnu"
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            pair, build = split_runtime(root, target, self.source)
            other = {**build, "admin_assets": {**build["admin_assets"], "inventory_sha256": "5" * 64}}
            seal_split(root, pair, other)
            with self.assertRaisesRegex(ValueError, "split receipt contract: inventory_mismatch"):
                package.validate_runtime(root, SPLIT_VERSION, target, self.source)
            swapped = {**pair, "airk_sha256": pair["airkctl_sha256"], "airkctl_sha256": pair["airk_sha256"]}
            seal_split(root, swapped, {**build, "runtime": swapped})
            with self.assertRaisesRegex(ValueError, "executable digests"):
                package.validate_runtime(root, SPLIT_VERSION, target, self.source)

    def test_split_candidate_binds_both_images_admin_and_interfaces_without_vsix_target(self):
        target = "x86_64-pc-windows-msvc"
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            pair, build = split_runtime(root, target, self.source)
            files, executables = package.validate_runtime(root, SPLIT_VERSION, target, self.source)
            common = {"version": SPLIT_VERSION, "target": target, "commit": "c" * 40, "tree": "d" * 40,
                      "dirty_checkout": False, "source": self.source, "cargo_lock_sha256": "6" * 64,
                      "toolchain_file_sha256": "7" * 64, "rustc": "rustc fixture\nhost: " + target, "cargo": "cargo fixture",
                      "archive": f"airk-{SPLIT_VERSION}-{target}.zip", "archive_sha256": "8" * 64,
                      "install_manifest_sha256": files["airk-install.json"], "payload": files,
                      "bundled_model": {"manifest": "fixture.json"}, "embedded_models": {}, "signed_distribution": False,
                      "signing": None}
            smoke = build["embedded_model_smoke"]
            receipt = package.split_candidate(common, files, executables, root, smoke)
            self.assertEqual(receipt["schema"], "airk-native-candidate/4")
            self.assertNotIn("vsix_target", receipt)
            self.assertEqual((receipt["airk_sha256"], receipt["airkctl_sha256"]), (files["airksvc.exe"], files["airk.exe"]))
            self.assertEqual(receipt["admin_assets"], {"inventory_sha256": "3" * 64, "bundle_sha256": "4" * 64})
            self.assertEqual((receipt["i1_protocol"], receipt["i2_contract"]), (1, 1))
            with self.assertRaises(ValueError):
                package.split_candidate({**common, "archive": "airk-other.zip"}, files, executables, root, smoke)


class LocalSigningAdmission(unittest.TestCase):
    def test_local_flag_requires_windows_signed_pair_before_compiler_or_filesystem_work(self):
        for target, extra in (("x86_64-pc-windows-msvc", []), ("aarch64-apple-darwin", ["--signed-dir", "missing"])):
            with self.subTest(target=target), patch.object(sys, "argv", ["package-native.py", "--target", target,
                    "--runtime-dir", "missing", "--local-artifact-signing", *extra]), \
                    patch.object(package, "capture") as capture, patch("sys.stderr"), self.assertRaises(SystemExit):
                package.main()
            capture.assert_not_called()

    def test_only_explicit_local_packaging_opts_into_local_receipts(self):
        class ReachedSigning(Exception):
            pass
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for local in (False, True):
                with self.subTest(local=local):
                    reader = Mock(side_effect=ReachedSigning)
                    signer = SimpleNamespace(read_verified_pair=reader)
                    specification = SimpleNamespace(loader=SimpleNamespace(exec_module=Mock()))
                    argv = ["package-native.py", "--target", "x86_64-pc-windows-msvc", "--runtime-dir", str(root),
                            "--signed-dir", str(root), "--source-manifest", "fixture"]
                    if local:
                        argv.append("--local-artifact-signing")
                    with patch.object(sys, "argv", argv), \
                            patch.object(package, "source_packaging_metadata", return_value={"version": "1.8.24", "rustc": "rustc fixture"}), \
                            patch.object(package, "runtime_builder", return_value=SimpleNamespace(source_identity=lambda: "fixture", split_pair_version=lambda version: True)), \
                            patch.object(package, "validate_runtime", return_value=({}, ("airksvc.exe", "airk.exe"))), \
                            patch.object(package, "capture", return_value="a" * 40), \
                            patch.object(package.importlib.util, "spec_from_file_location", return_value=specification), \
                            patch.object(package.importlib.util, "module_from_spec", return_value=signer), self.assertRaises(ReachedSigning):
                        package.main()
                    self.assertEqual(reader.call_count, 1)
                    self.assertEqual(reader.call_args.kwargs, {"allow_local": True} if local else {})


if __name__ == "__main__":
    unittest.main()
