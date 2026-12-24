# SPDX-License-Identifier: Apache-2.0
import hashlib
import importlib.util
import json
import posixpath
import re
import subprocess
import sys
from pathlib import Path
import tempfile
import unittest
from unittest import mock
import zipfile

spec = importlib.util.spec_from_file_location("package_extension", Path(__file__).parents[1] / "package-extension.py")
package = importlib.util.module_from_spec(spec)
spec.loader.exec_module(package)

SPLIT = "1.8.24"
COMMIT = "a" * 40
TREE = "c" * 40
MANIFEST = '<PackageManifest><Metadata><Identity Id="airk" Publisher="iokaio" Version="{version}"{platform}/><DisplayName>AIRK</DisplayName><Properties>{flag}</Properties></Metadata></PackageManifest>'


def vsix_manifest(version, platform=None, preview=False):
    return MANIFEST.format(version=version, platform=f' TargetPlatform="{platform}"' if platform else "",
                           flag='<Property Id="Microsoft.VisualStudio.Code.PreRelease" Value="true"/>' if preview else "")


def vsce_content_types(names):
    """[Content_Types].xml as vsce writes it: one dotted default for each file extension."""
    known = {".json": "application/json", ".vsixmanifest": "text/xml"}
    # vsce stores LICENSE as LICENSE.txt.
    suffixes = sorted({Path(name).suffix.lower() for name in names} - {""} | {".txt", *known})
    return ('<?xml version="1.0" encoding="utf-8"?>\n'
            '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
            + "".join(f'<Default Extension="{suffix}" ContentType="{known.get(suffix, "text/plain")}"/>'
                      for suffix in suffixes) + "</Types>\n")


def write_vsix(archive, values, manifest, modes=None):
    with zipfile.ZipFile(archive, "w") as zipped:
        for name, data in values.items():
            stored = "readme.md" if name == "README.md" else "LICENSE.txt" if name == "LICENSE" else name
            info = zipfile.ZipInfo("extension/" + stored)
            info.external_attr = (modes or {}).get(name, 0o100644) << 16
            zipped.writestr(info, data)
        for name, data in (("[Content_Types].xml", vsce_content_types(values)), ("extension.vsixmanifest", manifest)):
            info = zipfile.ZipInfo(name)
            info.external_attr = 0o100644 << 16
            zipped.writestr(info, data)


def universal_values(version=SPLIT, listing=b"Fictional listing without images"):
    """A sealed, fictional universal stage: the loader graph, legal files and its inventory."""
    values = {name: b"fictional sealed interface asset: " + name.encode() for name in package.update_inventory_paths()}
    values["package.json"] = json.dumps({"name": "airk", "publisher": "iokaio", "version": version}).encode()
    values["README.md"] = listing
    values["LICENSE"] = b"fixture license"
    values["airk-update.json"] = package.encode_update_inventory(
        {name: package.digest(values[name]) for name in package.update_inventory_paths()},
        version, values["package.json"].decode())
    return values


def universal_candidate(directory, version=SPLIT, preview=False, commit=COMMIT, tree=TREE, **values):
    """A complete universal candidate directory (archive, C7 receipt, SHA256SUMS)."""
    directory.mkdir(parents=True)
    values = universal_values(version, **values)
    archive = directory / f"airk-{version}.vsix"
    write_vsix(archive, values, vsix_manifest(version, preview=preview))
    expected = {name: package.digest(data) for name, data in values.items()}
    receipt = {"schema": "airk-extension-candidate/2", "version": version, "commit": commit, "tree": tree,
               "extension_id": "iokaio.airk", "display_name": "AIRK", "pre_release": preview, "target": "universal",
               "i2_contracts": [1], "required_capabilities": ["session/2", "tools/1"],
               "ui_inventory_sha256": package.digest(values["airk-update.json"]),
               "locks": {"packages/vscode/package-lock.json": package.digest((package.ROOT / package.LOCK).read_bytes())},
               "node": "v24.15.0", "vsce": "4.0.1-3", "archive": archive.name,
               "archive_sha256": package.digest(archive.read_bytes()), "payload": expected,
               "qualification": "verified universal package; installed-editor qualification separate"}
    package.receipts.validate_vsix(receipt)
    (directory / "manifest.json").write_text(json.dumps(receipt, indent=2) + "\n", encoding="utf-8")
    (directory / "SHA256SUMS").write_text(
        f"{package.digest(archive.read_bytes())}  {archive.name}\n"
        f"{package.digest((directory / 'manifest.json').read_bytes())}  manifest.json\n", encoding="utf-8")
    return receipt, archive


def imports_of(compiled, *entries):
    """The modules below `compiled` that the compiled entry points load, read from the output itself."""
    names = {file.relative_to(compiled).as_posix() for file in compiled.rglob("*.js")}
    found, pending = set(), list(entries)
    while pending:
        name = pending.pop()
        if name in found:
            continue
        found.add(name)
        for request in re.findall(r'''\brequire\(["'](\.[^"']*)["']\)''', (compiled / name).read_text(encoding="utf-8")):
            target = posixpath.normpath(posixpath.join(posixpath.dirname(name), request))
            pending.append(target if target in names else target + ".js")
    return found


def page_module(preact, script="(()=>{document.body;})();"):
    """views/assets.js as build-views.cjs writes it."""
    banner = f"/*! AIRK for VS Code. Includes Preact {preact} (MIT).\nPermission is hereby granted\n*/\n"
    return ("// SPDX-License-Identifier: Apache-2.0\nexports.views = "
            + json.dumps({"folders": {"script": banner + script, "style": ""}}) + ";\n")


class VsixContracts(unittest.TestCase):
    def test_vsix_manifest_patterns_cover_exactly_the_shipped_runtime_outputs(self):
        manifest = json.loads((package.EXTENSION / "package.json").read_text(encoding="utf-8"))
        with tempfile.TemporaryDirectory() as directory:
            stage = Path(directory)
            outputs = {package.HELP, *("out/" + name for name in package.MODULES)}
            for name in outputs:
                (stage / name).parent.mkdir(parents=True, exist_ok=True)
                (stage / name).touch()
            matched = set()
            for pattern in package.runtime_package(manifest)["files"]:
                if not pattern.startswith("out/"):
                    continue
                matches = {file.relative_to(stage).as_posix() for file in stage.glob(pattern) if file.is_file()}
                self.assertTrue(matches, f"Unused VSCE output pattern: {pattern}")
                matched.update(matches)
            self.assertEqual(matched, outputs, "VSCE must ship every runtime module and the Help")

    def test_the_loader_rule_and_import_resolution_refuse_near_names(self):
        for importer, request, module in (("airkctl/session.js", "../generated/readBudget", "generated/readBudget.js"),
                                          ("agentSetupHost.js", "./generated/skillName", "generated/skillName.js"),
                                          ("views/page.js", "./assets", "views/assets.js"),
                                          ("extension.js", "./setup/controller.js", "setup/controller.js")):
            self.assertEqual(package.resolve_import(importer, request), module)
            self.assertIsNotNone(package.LOADER_NAME.fullmatch("out/" + module))
        for name in ("out/generated/readBudget.json", "out/generated/readBudget.js/other.js", "out/generated/../readBudget.js",
                     "out/views/deep/page.js", "out/workbench/index.js", "out/help-manifest.json", "installer/setup.json",
                     "node_modules/jsonc-parser/package.json"):
            with self.subTest(name=name):
                self.assertIsNone(package.LOADER_NAME.fullmatch(name))
        for request in ("../generated/other", "../generated/i2", "../generated/readbudget", "../views", "../../escape"):
            with self.subTest(request=request):
                self.assertIsNone(package.resolve_import("airkctl/session.js", request))

    def test_vsix_manifest_includes_only_the_reviewed_generated_runtime_modules(self):
        source = json.loads((package.EXTENSION / "package.json").read_text(encoding="utf-8"))
        files = package.runtime_package(source)["files"]
        # compile.cjs also writes modules that hold only types, and the tests.
        self.assertEqual([name for name in files if "generated" in name],
                         ["out/generated/readBudget.js", "out/generated/skillName.js"])
        self.assertEqual([name for name in files if "**" in name], [])

    def test_the_module_list_is_staged_exactly_and_a_missing_or_extra_import_refuses(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            compiled = root / "compiled"
            (compiled / "generated").mkdir(parents=True)
            consumer = compiled / "airkctl" / "session.js"
            consumer.parent.mkdir(parents=True, exist_ok=True)
            budget = compiled / "generated/readBudget.js"
            consumer.write_text('require("../generated/readBudget");', encoding="utf-8")
            expected = b"exports.READ_OPERATION_DEADLINE_MS=120000;"
            budget.write_bytes(expected)
            with mock.patch.object(package, "MODULES", ("airkctl/session.js", "generated/readBudget.js")):
                package.stage_runtime_modules(compiled, root / "stage")
                self.assertEqual((root / "stage/generated/readBudget.js").read_bytes(), expected)
                (compiled / "generated/other.js").write_text("exports.unreviewed=true;", encoding="utf-8")
                # A new module, an npm package and a directory import are no part of the captured graph.
                for request in ("../generated/other", "jsonc-parser", "../generated"):
                    consumer.write_text(f'require("{request}");', encoding="utf-8")
                    with self.subTest(request=request), self.assertRaisesRegex(ValueError, "Runtime import outside allowlisted stage"):
                        package.stage_runtime_modules(compiled, root / "unreviewed")
                    self.assertFalse((root / "unreviewed").exists())
                consumer.write_text('require("../generated/readBudget");', encoding="utf-8")
                budget.unlink()
                with self.assertRaisesRegex(ValueError, "Invalid or oversized runtime module: generated/readBudget.js"):
                    package.stage_runtime_modules(compiled, root / "missing")
                self.assertFalse((root / "missing").exists())

    def test_finished_vsix_refuses_unresolvable_listing_images_even_with_valid_hashes(self):
        for image in ('![Workbench](images/workbench.png)', '<img src="images/explorer.png">',
                      '![Workbench](http://example.com/workbench.png)',
                      '![Workbench](https://example.com/workbench.png)'):
            with self.subTest(image=image), tempfile.TemporaryDirectory() as temporary:
                archive = Path(temporary) / "fixture.vsix"
                files = {**universal_values(), "README.md": image.encode()}
                expected = {name: package.digest(data) for name, data in files.items()}
                write_vsix(archive, files, vsix_manifest(SPLIT))
                if image.startswith('![Workbench](https:'):
                    package.verify_vsix(archive, expected)
                else:
                    with self.assertRaisesRegex(ValueError, "absolute HTTPS"):
                        package.verify_vsix(archive, expected)

    def test_uninstall_hook_survives_packaging_without_development_scripts(self):
        source = json.loads((package.EXTENSION / "package.json").read_text(encoding="utf-8"))
        staged = package.runtime_package(source)
        self.assertEqual(staged["scripts"], {"vscode:uninstall": "node ./out/uninstallHook.js"})
        self.assertIn("uninstallHook.js", package.MODULES)
        self.assertNotIn("devDependencies", staged)
        self.assertIn("test", source["scripts"])
        self.assertIn("devDependencies", source, "packaging must not change the source manifest")
        source["scripts"]["vscode:uninstall"] = "node ./missing.js"
        with self.assertRaisesRegex(ValueError, "uninstall hook"):
            package.runtime_package(source)

    @unittest.skipUnless((package.EXTENSION / "node_modules/@vscode/vsce").is_dir(), "npm dependencies unavailable")
    def test_vsce_packages_exactly_the_stage_and_refuses_a_target_platform(self):
        with tempfile.TemporaryDirectory() as directory:
            # VSCE resolves collected file paths; use the same canonical root
            # when macOS gives tempfile the /var -> /private/var alias.
            root = Path(directory).resolve(strict=True)
            manifest = json.loads((package.EXTENSION / "package.json").read_text(encoding="utf-8"))
            (root / "package.json").write_text(json.dumps({"name": "airk", "publisher": "iokaio", "version": SPLIT,
                "engines": {"vscode": "^1.99.0"}, "repository": {"type": "git", "url": "https://github.com/iokaio/airk"},
                "license": "Apache-2.0", "files": package.runtime_package(manifest)["files"]}), encoding="utf-8")
            (root / "README.md").write_text("AIRK packaging fixture", encoding="utf-8")
            (root / "LICENSE").write_text("Fixture legal file", encoding="utf-8")
            for name in (*package.update_inventory_paths(), package.HELP, "images/icon.png", "NOTICE", "THIRD_PARTY_NOTICES.md"):
                file = root / name
                if not file.exists():
                    file.parent.mkdir(parents=True, exist_ok=True)
                    file.write_bytes(b"public packaging fixture")
            package.write_update_inventory(root, SPLIT)
            expected = {file.relative_to(root).as_posix(): package.digest(file.read_bytes()) for file in root.rglob("*") if file.is_file()}
            archive = root / "fixture.vsix"
            subprocess.run(["node", str(package.EXTENSION / "scripts" / "package.cjs"), str(root), str(archive)], check=True, capture_output=True)
            # The base VSIX: VSCE wrote no TargetPlatform and the archive holds only the stage.
            package.verify_vsix(archive, expected, version=SPLIT, pre_release=False)

            refused = subprocess.run(["node", str(package.EXTENSION / "scripts" / "package.cjs"), str(root),
                                      "win32-x64", str(root / "platform.vsix")], capture_output=True)
            self.assertNotEqual(refused.returncode, 0, "the packager never accepts a target platform")
            self.assertFalse((root / "platform.vsix").exists())

    def test_runtime_manifest_refuses_every_npm_dependency(self):
        source = json.loads((package.EXTENSION / "package.json").read_text(encoding="utf-8"))
        self.assertNotIn("dependencies", package.runtime_package(source))
        source["dependencies"] = {"unreviewed-package": "1.0.0"}
        with self.assertRaisesRegex(ValueError, "Unreviewed external"):
            package.runtime_package(source)

    def test_update_inventory_seals_the_complete_staged_host_and_page_graph(self):
        with tempfile.TemporaryDirectory() as temporary:
            stage = Path(temporary)
            expected_paths = {"package.json", "images/airk.svg"}
            expected_paths.update("out/" + name for name in package.MODULES)
            self.assertEqual(set(package.update_inventory_paths()), expected_paths)
            for name in expected_paths:
                file = stage / name
                file.parent.mkdir(parents=True, exist_ok=True)
                file.write_text("fictional staged bytes: " + name, encoding="utf-8")
            manifest_bytes = b'{"name":"airk","publisher":"iokaio","version":"1.8.12","floating":1e-7,"unicode":"\\u00e9"}\n'
            (stage / "package.json").write_bytes(manifest_bytes)
            package.write_update_inventory(stage, "1.8.12")
            inventory = json.loads((stage / "airk-update.json").read_text(encoding="utf-8"))
            self.assertEqual(inventory["schema"], "airk-extension-update/1")
            self.assertEqual(inventory["version"], "1.8.12")
            self.assertEqual(inventory["package_manifest"].encode("utf-8"), manifest_bytes)
            self.assertEqual(package.digest(inventory["package_manifest"].encode("utf-8")), inventory["files"]["package.json"])
            self.assertEqual(set(inventory["files"]), expected_paths)
            self.assertEqual(inventory["files"], {name: package.digest((stage / name).read_bytes())
                                                 for name in expected_paths})
            before = inventory["files"]["out/views/page.js"]
            (stage / "out/views/page.js").write_text("fictional replacement", encoding="utf-8")
            package.write_update_inventory(stage, "1.8.12")
            self.assertNotEqual(json.loads((stage / "airk-update.json").read_text())["files"]["out/views/page.js"], before)
            (stage / "out/airkctl/index.js").unlink()
            with self.assertRaises(FileNotFoundError):
                package.write_update_inventory(stage, "1.8.12")

    def test_sealed_names_follow_the_update_loader_rule(self):
        # The loader (extensionUpdateLoader.ts) refuses any inventory name outside its
        # pattern; read it from the TypeScript owner rather than trusting the copy here.
        loader = (package.EXTENSION / "src" / "extensionUpdateLoader.ts").read_text(encoding="utf-8")
        pattern = re.search(r"if \(!/\^\(\?:(.*?)\)\$/\.test\(name\)", loader)
        self.assertIsNotNone(pattern, "update loader name rule not found")
        rule = re.compile("(?:" + pattern.group(1).replace("\\/", "/") + ")")
        self.assertEqual(rule.pattern, package.LOADER_NAME.pattern)
        for name in package.update_inventory_paths():
            self.assertRegex(name, package.LOADER_NAME)
        # The loader's required set is part of every sealed inventory.
        required = re.search(r"for \(const required of \[(.*?)\]\)", loader).group(1)
        for name in re.findall(r"'([^']+)'", required):
            self.assertIn(name, package.update_inventory_paths())

    def test_finished_vsix_checks_the_loader_inventory_even_when_outer_hashes_are_resealed(self):
        original = universal_values()
        with tempfile.TemporaryDirectory() as temporary:
            archive = Path(temporary) / "fixture.vsix"
            for mutation in (None, "native_entry", "ui", "missing", "incomplete", "snapshot", "metadata", "outside_rule"):
                with self.subTest(mutation=mutation):
                    values = dict(original)
                    if mutation == "native_entry":
                        inventory = json.loads(values["airk-update.json"])
                        values["native/manifest.json"] = b'{"version": "1.8.24"}'
                        inventory["files"]["native/manifest.json"] = package.digest(values["native/manifest.json"])
                        values["airk-update.json"] = json.dumps(inventory).encode()
                    elif mutation == "ui":
                        values["out/views/assets.js"] += b" changed"
                    elif mutation == "missing":
                        del values["airk-update.json"]
                    elif mutation in ("incomplete", "snapshot", "outside_rule"):
                        inventory = json.loads(values["airk-update.json"])
                        if mutation == "incomplete":
                            del inventory["files"]["out/views/page.js"]
                        elif mutation == "outside_rule":
                            values["out/generated/i2.js"] = b"fictional unreachable module"
                            inventory["files"]["out/generated/i2.js"] = package.digest(values["out/generated/i2.js"])
                        else:
                            inventory["package_manifest"] += " "
                        values["airk-update.json"] = json.dumps(inventory).encode()
                    elif mutation == "metadata":
                        # Archives seal source bytes. Only the installed loader,
                        # after VS Code installation, accepts __metadata rewrites.
                        manifest = json.loads(values["package.json"])
                        values["package.json"] = json.dumps({**manifest, "__metadata": {"installedTimestamp": 1}}).encode()
                    write_vsix(archive, values, vsix_manifest(SPLIT))
                    expected = {name: package.digest(data) for name, data in values.items()}
                    if mutation is None:
                        package.verify_vsix(archive, expected, version=SPLIT)
                    elif mutation == "native_entry":
                        with self.assertRaisesRegex(ValueError, r"forbidden content \(native subtree\)"):
                            package.verify_vsix(archive, expected, version=SPLIT)
                    elif mutation == "outside_rule":
                        with self.assertRaisesRegex(ValueError, "outside the reviewed client file inventory"):
                            package.verify_vsix(archive, expected, version=SPLIT)
                    else:
                        with self.assertRaisesRegex(ValueError, "update inventory|Reviewed extension"):
                            package.verify_vsix(archive, expected, version=SPLIT)

    def test_integrated_inventory_accepts_only_the_setup_a_target_package_declares(self):
        inventory = Path(__file__).resolve().parents[1] / "integrated-suite" / "extension-inventory.py"
        spec = importlib.util.spec_from_file_location("target_inventory", inventory)
        installed = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(installed)
        installer = "airk-1.9.201-x86_64-pc-windows-msvc-installer.exe"
        facts = {"schema": "airk-extension-setup/1", "version": "1.9.201", "platform": "win32-x64", "guide": "guide.md",
                 "installer": {"file": installer, "bytes": 5, "sha256": hashlib.sha256(b"setup").hexdigest()}}
        entries = {"extension/installer/setup.json": json.dumps(facts).encode(), "extension/installer/guide.md": b"guide",
                   "extension/installer/" + installer: b"setup"}
        cases = (("target", "win32-x64", {}, {"installer/setup.json", "installer/guide.md", "installer/" + installer}),
                 ("base", None, {}, set()),
                 ("another platform", "linux-x64", {}, "another package"),
                 ("changed installer", "win32-x64", {"extension/installer/" + installer: b"other"}, "differs from its setup"))
        for name, platform, changes, expected in cases:
            with self.subTest(name=name), tempfile.TemporaryDirectory() as temporary:
                path = Path(temporary) / "package.vsix"
                with zipfile.ZipFile(path, "w") as archive:
                    archive.writestr("extension.vsixmanifest", vsix_manifest("1.9.201", platform))
                    for entry, data in {**entries, **changes}.items():
                        archive.writestr(entry, data)
                with zipfile.ZipFile(path) as archive:
                    if isinstance(expected, set):
                        self.assertEqual(installed.setup_files(archive, {"version": "1.9.201"}), expected)
                    else:
                        with self.assertRaisesRegex(ValueError, expected):
                            installed.setup_files(archive, {"version": "1.9.201"})

    def test_integrated_inventory_uses_the_exact_published_190_predecessor_roster(self):
        inventory = Path(__file__).resolve().parents[1] / "integrated-suite" / "extension-inventory.py"
        spec = importlib.util.spec_from_file_location("release_inventory", inventory)
        release = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(release)
        version = "1.9.0"
        sealed = [name for name in inventory.with_name("expected-vsix-files-1.9.0.txt").read_text().splitlines()
                  if name and not name.startswith("#")]

        def predecessor(archive, version, sealed):
            values = {name: b"fixture content" for name in (
                *sealed, "README.md", "LICENSE", "NOTICE", "THIRD_PARTY_NOTICES.md", "node_modules/jsonc-parser/LICENSE.md",
                "images/icon.png", "images/local-evidence.png", "images/index-to-context.png")}
            values["package.json"] = json.dumps({"name": "airk", "publisher": "iokaio", "version": version}).encode()
            values["airk-update.json"] = package.encode_update_inventory(
                {name: package.digest(values[name]) for name in sealed}, version, values["package.json"].decode())
            write_vsix(archive, values, vsix_manifest(version))
            return package.digest(archive.read_bytes())

        with tempfile.TemporaryDirectory() as temporary:
            archive = Path(temporary) / "predecessor.vsix"
            digest = predecessor(archive, version, sealed)
            manifest, _, _ = release.archive_payload(archive, digest, predecessor=True)
            self.assertEqual(manifest["version"], "1.9.0")
            with self.assertRaisesRegex(ValueError, "outside the reviewed client file inventory"):
                release.archive_payload(archive, digest)
            digest = predecessor(archive, version, [*sealed, "out/unreviewed.js"])
            with self.assertRaisesRegex(ValueError, r"VSIX payload extension/out/unreviewed\.js: outside"):
                release.archive_payload(archive, digest, predecessor=True)
            digest = predecessor(archive, "1.9.99", sealed)
            with self.assertRaisesRegex(ValueError, "No reviewed VSIX inventory"):
                release.archive_payload(archive, digest, predecessor=True)

    def test_integrated_inventory_refuses_safetensors_disguised_as_a_notice(self):
        inventory = Path(__file__).resolve().parents[1] / "integrated-suite" / "extension-inventory.py"
        values = universal_values()
        for name in ("NOTICE", "THIRD_PARTY_NOTICES.md", "images/icon.png", package.HELP):
            values[name] = b"fixture content"

        with tempfile.TemporaryDirectory() as temporary:
            archive = Path(temporary) / "fixture.vsix"

            def inspect():
                write_vsix(archive, values, vsix_manifest(SPLIT))
                return subprocess.run([sys.executable, "-B", str(inventory), str(archive),
                                       package.digest(archive.read_bytes())],
                                      capture_output=True, text=True)

            original = inspect()
            self.assertEqual(original.returncode, 0, original.stderr)
            header = b'{"w":{"dtype":"F16","shape":[1],"data_offsets":[0,2]}}'.ljust(56)
            values["NOTICE"] = len(header).to_bytes(8, "little") + header + bytes(2)
            disguised = inspect()
            self.assertNotEqual(disguised.returncode, 0)
            self.assertIn("VSIX payload extension/NOTICE: service model payload", disguised.stderr)

    def test_universal_vsix_refuses_native_and_executable_content(self):
        cases = {
            "native/runtime/airk.exe": (b"fictional", 0o100644, "native subtree"),
            "out/payload.safetensors": (b"weights", 0o100644, "service model payload"),
            "out/extension.js": ((304).to_bytes(8, "little") + b'{"embedding":{}', 0o100644, "service model payload"),
            "out/disguised.js": (b"PK\x03\x04archive", 0o100644, "nested archive"),
            "out/helper.dll": (b"fictional", 0o100644, "suffix"),
            "out/addon.node": (b"fictional", 0o100644, "suffix"),
            "out/libfixture.so": (b"fictional", 0o100644, "suffix"),
            "out/tool.js": (b"console.log(1)", 0o100755, "executable permission"),
            "images/disguised.png": (b"MZ\x90\x00fictional PE", 0o100644, "executable image header"),
            "images/elf.png": (b"\x7fELF fictional", 0o100644, "executable image header"),
            "images/macho.png": (b"\xcf\xfa\xed\xfe fictional", 0o100644, "executable image header"),
        }
        with tempfile.TemporaryDirectory() as temporary:
            archive = Path(temporary) / "fixture.vsix"
            for name, (data, mode, reason) in cases.items():
                with self.subTest(name=name):
                    values = {**universal_values(), name: data}
                    write_vsix(archive, values, vsix_manifest(SPLIT), {name: mode})
                    expected = {key: package.digest(value) for key, value in values.items()}
                    with self.assertRaisesRegex(ValueError, "forbidden content.*" + reason):
                        package.verify_vsix(archive, expected, version=SPLIT)
            # The same rule runs on the stage before VSCE, so nothing is packaged.
            stage = Path(temporary) / "stage"
            (stage / "out").mkdir(parents=True)
            (stage / "out" / "extension.js").write_text("'use strict';", encoding="utf-8")
            package.check_stage_content(stage)
            (stage / "out" / "helper.exe").write_bytes(b"fictional")
            with self.assertRaisesRegex(ValueError, "stage contains forbidden content"):
                package.check_stage_content(stage)

    def test_universal_identity_channel_and_tampering(self):
        values = universal_values()
        expected = {name: package.digest(data) for name, data in values.items()}
        with tempfile.TemporaryDirectory() as directory:
            archive = Path(directory) / "fixture.vsix"
            write_vsix(archive, values, vsix_manifest(SPLIT, preview=True))
            package.verify_vsix(archive, expected, version=SPLIT, pre_release=True, display_name="AIRK")
            with self.assertRaisesRegex(ValueError, "pre-release flag differs"):
                package.verify_vsix(archive, expected, pre_release=False)
            with self.assertRaisesRegex(ValueError, "display name differs"):
                package.verify_vsix(archive, expected, display_name="Other label")
            # The sealed inventory names the version too; it refuses first.
            with self.assertRaisesRegex(ValueError, "inventory manifest identity differs"):
                package.verify_vsix(archive, expected, version="1.8.25")
            with self.assertRaisesRegex(ValueError, "payload differs"):
                package.verify_vsix(archive, dict(expected, **{"out/extension.js": "0" * 64}))
            write_vsix(archive, values, vsix_manifest(SPLIT, platform="win32-x64"))
            with self.assertRaisesRegex(ValueError, "must not declare a TargetPlatform"):
                package.verify_vsix(archive, expected, version=SPLIT)
            with zipfile.ZipFile(archive, "w") as zipped:
                for name, data in values.items():
                    stored = "readme.md" if name == "README.md" else "LICENSE.txt" if name == "LICENSE" else name
                    zipped.writestr("extension/" + stored, data)
                zipped.writestr("extension/private.env", "fixture must fail")
                zipped.writestr("[Content_Types].xml", "<Types/>")
                zipped.writestr("extension.vsixmanifest", vsix_manifest(SPLIT))
            with self.assertRaisesRegex(ValueError, "outside the reviewed client file inventory"):
                package.verify_vsix(archive, expected)

    def test_universal_receipt_is_the_validated_c7_shape(self):
        with tempfile.TemporaryDirectory() as directory:
            receipt, archive = universal_candidate(Path(directory) / "candidate")
            stage = Path(directory) / "stage"
            stage.mkdir()
            (stage / "airk-update.json").write_bytes(universal_values()["airk-update.json"])
            package_json = {"name": "airk", "publisher": "iokaio", "version": SPLIT, "displayName": "AIRK",
                            "devDependencies": {"@vscode/vsce": "4.0.1-3"}}
            built = package.universal_receipt(package=package_json, commit=COMMIT, tree=TREE, pre_release=False,
                                              stage=stage, vsix=archive, expected=receipt["payload"],
                                              node_version="v24.15.0", requirements=([1], ["session/2", "tools/1"]))
            self.assertEqual(built, receipt)
            for name in ("native/runtime/airk.exe", "out/helper.dll"):
                with self.assertRaises(package.receipts.ReceiptError):
                    package.universal_receipt(package=package_json, commit=COMMIT, tree=TREE, pre_release=False,
                                              stage=stage, vsix=archive, expected={**receipt["payload"], name: "0" * 64},
                                              node_version="v24.15.0", requirements=([1], []))

    def test_universal_packaging_starts_at_the_split_version(self):
        self.assertEqual(package.receipts.SPLIT_VERSION, (1, 8, 24))
        self.assertFalse(package.receipts.split_version("1.8.23"))
        self.assertTrue(package.receipts.split_version("1.8.24"))
        self.assertTrue(package.receipts.split_version("1.9.0"))
        for invalid in ("1.8", "v1.8.24", "1.08.24", ""):
            with self.assertRaises(ValueError):
                package.receipts.split_version(invalid)


    def test_listing_rejects_nonliteral_or_relative_links_before_packaging(self):
        for listing in ("[Docs](../docs/README.md)", "[Docs](http://example.com/)",
                        "[Docs][manual]\n\n[manual]: https://example.com/",
                        '<a href="./docs">Docs</a>'):
            with self.subTest(listing=listing), self.assertRaisesRegex(ValueError, "absolute HTTPS"):
                package.verify_listing_images(listing)

    def test_listing_branding_uses_a_bundled_png_and_dark_banner(self):
        manifest = json.loads((package.EXTENSION / "package.json").read_text(encoding="utf-8"))
        self.assertEqual(manifest["icon"], "images/icon.png")
        self.assertEqual(manifest["galleryBanner"], {"color": "#112e3c", "theme": "dark"})
        icon = (package.EXTENSION / manifest["icon"]).read_bytes()
        self.assertEqual(icon[:8], b"\x89PNG\r\n\x1a\n")
        self.assertEqual([int.from_bytes(icon[offset:offset + 4], "big") for offset in (16, 20)], [256, 256])

    def test_walkthrough_commands_and_media_are_packaged(self):
        manifest = json.loads((package.EXTENSION / "package.json").read_text(encoding="utf-8"))
        commands = {entry["command"] for entry in manifest["contributes"]["commands"]}
        walkthroughs = manifest["contributes"]["walkthroughs"]
        self.assertEqual(len(walkthroughs), 1)
        steps = {step["id"]: re.findall(r"\(command:([^\)]+)\)", step["description"]) for step in walkthroughs[0]["steps"]}
        self.assertEqual(steps, {"airk.setupStep": ["airk.setup"], "airk.trustStep": ["airk.manageWorkspaceTrust"],
                                 "airk.folderStep": ["airk.addFolder"], "airk.searchStep": ["airk.openWorkbench"],
                                 "airk.agentStep": ["airk.openAgentSetup"]})
        self.assertTrue({command for links in steps.values() for command in links} <= commands)
        for step in walkthroughs[0]["steps"]:
            self.assertTrue(step["media"]["altText"])
            self.assertEqual(len(step["completionEvents"]), 1)
            kind, _, subject = step["completionEvents"][0].partition(":")
            self.assertIn(kind, ("onCommand", "onContext"))
            self.assertTrue(kind == "onContext" or subject in commands, subject)
        # Every picture that the manifest names: walkthrough media, view icons and the listing icon.
        named = set(re.findall(r'"(images/[^"]+)"', json.dumps({**manifest, "files": []})))
        self.assertEqual(named, {"images/" + name for name in package.ICONS})
        for name in named:
            self.assertTrue((package.EXTENSION / name).is_file(), name)

    def test_only_listed_modules_are_staged_beside_tests_and_type_modules(self):
        with tempfile.TemporaryDirectory() as directory:
            compiled = Path(directory) / "compiled"
            extras = ("test/private.test.js", "generated/i2.js", "views/extra.js", "extension.js.map")
            for name in (*package.MODULES, *extras):
                (compiled / name).parent.mkdir(parents=True, exist_ok=True)
                (compiled / name).write_text('"use strict";\n', encoding="utf-8")
            (compiled / package.PAGES).write_bytes(page_module("10.0.0").encode())
            (compiled / "extension.js").write_text(
                'require("vscode"); require("node:fs"); require("./serviceExtension"); require("./airkctl/index.js");', encoding="utf-8")
            stage = Path(directory) / "stage"
            package.stage_runtime_modules(compiled, stage, "10.0.0")
            self.assertEqual({p.relative_to(stage).as_posix() for p in stage.rglob("*") if p.is_file()}, set(package.MODULES))
            for name in package.MODULES:
                self.assertEqual((stage / name).read_bytes(), (compiled / name).read_bytes())
            # A directory import is unloadable by the isolated update loader (x, x.js, x.json only).
            for source, missing in (("serviceExtension.js", "./future"), ("serviceExtension.js", "./test/private.test"),
                                    ("serviceExtension.js", "../outside"), ("serviceExtension.js", "./airkctl"),
                                    ("serviceExtension.js", "./generated/i2"), ("airkctl/index.js", "../../escape"),
                                    ("views/page.js", "./extra")):
                with self.subTest(source=source, request=missing):
                    original = (compiled / source).read_bytes()
                    (compiled / source).write_text('require("' + missing + '");', encoding="utf-8")
                    rejected = Path(directory) / "rejected"
                    with self.assertRaisesRegex(ValueError, "Runtime import outside allowlisted stage"):
                        package.stage_runtime_modules(compiled, rejected, "10.0.0")
                    self.assertFalse(rejected.exists(), "Validate closure before staging any runtime modules")
                    (compiled / source).write_bytes(original)

    def test_the_module_list_is_exactly_what_the_compiled_extension_loads(self):
        package.verify_compiled_inputs()
        compiled = package.EXTENSION / "out"
        manifest = json.loads((package.EXTENSION / "package.json").read_text(encoding="utf-8"))
        main = manifest["main"].removeprefix("./out/")
        hook = manifest["scripts"]["vscode:uninstall"].removeprefix("node ./out/")
        # The update loader starts the extension from its sealed files, not through an import.
        started = re.findall(r"\bload\('out/([^']+)'\)", (compiled / "extensionUpdateLoader.js").read_text(encoding="utf-8"))
        self.assertEqual(len(started), 1)
        self.assertEqual(set(package.MODULES), imports_of(compiled, main, hook, *started))
        self.assertEqual(imports_of(compiled, hook), {hook}, "The uninstall hook runs without the rest of the extension")

    def test_compiled_runtime_graph_is_accepted_by_vsce_and_the_real_update_loader(self):
        package.verify_compiled_inputs()
        # stage_extension follows literal imports in every compiled host module and checks the sealed inventory.
        # Reachability alone must never grant a new module permission to ship or load.
        with tempfile.TemporaryDirectory() as directory:
            stage = Path(directory).resolve(strict=True)
            source = json.loads((package.EXTENSION / "package.json").read_text(encoding="utf-8"))
            # This also checks the pages for the pinned Preact license and the Help for its version.
            package.stage_extension(stage, source)
            self.assertEqual((stage / package.HELP).read_bytes(), (package.EXTENSION / package.HELP).read_bytes())
            contracts, capabilities = package.extension_requirements(stage)
            self.assertEqual(contracts, [1])
            self.assertIn("session/2", capabilities)
            files = json.loads((stage / "airk-update.json").read_text(encoding="utf-8"))["files"]
            for name in files:
                self.assertIsNotNone(package.LOADER_NAME.fullmatch(name), name)
            manifest = json.loads((stage / "package.json").read_text(encoding="utf-8"))
            shipped = {p.relative_to(stage).as_posix() for pattern in manifest["files"]
                       for p in stage.glob(pattern) if p.is_file()}
            self.assertEqual(set(files) - shipped - {"package.json"}, set(), "VSCE excludes an inventoried module or asset")
            # VS Code supplies this external module. The loader itself reads and verifies the real stage bytes.
            probe = """
                const Module = require('node:module');
                const load = Module._load;
                Module._load = function (id, ...args) {
                    return id === 'vscode' ? {} : load.call(this, id, ...args);
                };
                const loader = require(process.argv[1]);
                Module._load = load;
                loader.readUpdatePayload(process.argv[2]).then(p => console.log(JSON.stringify([...p.files.keys()])));
            """
            accepted = subprocess.check_output(["node", "-e", probe, str(stage / "out/extensionUpdateLoader.js"),
                                                str(stage)], text=True)
            self.assertEqual(set(json.loads(accepted)), set(files))

    def test_pages_carry_the_pinned_preact_license_and_load_nothing(self):
        package.check_pages(page_module("10.0.0"), "10.0.0")
        for text, message in (("exports.views = {};\n", "unknown form"), (page_module("10.0.0") + "extra();\n", "unknown form"),
                              (page_module("10.0.1"), "pinned Preact notice"),
                              (page_module("10.0.0").replace("Permission is hereby granted", ""), "pinned Preact notice"),
                              (page_module("10.0.0", 'require("node:fs");'), "loads a module"),
                              (page_module("10.0.0", "import('./other.js');"), "loads a module")):
            with self.subTest(message=message, text=text[-60:]), self.assertRaisesRegex(ValueError, message):
                package.check_pages(text, "10.0.0")

    def test_help_ships_only_with_its_generated_bytes_and_version(self):
        version = json.loads((package.EXTENSION / "package.json").read_text(encoding="utf-8"))["version"]
        native = {"version": version, "schema": "airk.help.native-content/1", "cliCommands": {}, "helpRequestSchema": {}, "tools": []}
        document = {"schema": "airk.help.manifest/1", "productVersion": version, "extensionVersion": version, "channel": None,
                    "catalogVersion": 1, "topics": [], "cliCommands": {}, "helpRequestSchema": {}, "tools": [], "native": native}
        with tempfile.TemporaryDirectory() as directory:
            compiled, source, staged = (Path(directory) / name for name in ("compiled.json", "source.json", "staged.json"))
            for change, stale, message in (({}, b"", None), ({}, b"\n", "Help manifest is stale"),
                                           ({"extensionVersion": "0.0.0"}, b"", "invalid schema or version"),
                                           ({"tools": ["other"]}, b"", "invalid schema or version")):
                with self.subTest(change=change, stale=stale):
                    data = json.dumps({**document, **change}).encode()
                    source.write_bytes(data)
                    compiled.write_bytes(data + stale)
                    if message is None:
                        package.stage_help(compiled, staged, source)
                        self.assertEqual(staged.read_bytes(), data)
                        staged.unlink()
                    else:
                        with self.assertRaisesRegex(ValueError, message):
                            package.stage_help(compiled, staged, source)
                        self.assertFalse(staged.exists())

    def test_lock_pins_esbuild_binaries_for_release_targets(self):
        # The universal VSIX is built on any CI host; each host compiles with the locked esbuild.
        lock = json.loads((package.EXTENSION / "package-lock.json").read_text(encoding="utf-8"))["packages"]
        manifest = json.loads((package.EXTENSION / "package.json").read_text(encoding="utf-8"))
        version = manifest["devDependencies"]["esbuild"]
        self.assertEqual(lock["node_modules/esbuild"]["version"], version)
        for platform in ("win32-x64", "linux-x64", "darwin-arm64", "darwin-x64"):
            entry = lock.get("node_modules/@esbuild/" + platform)
            self.assertIsNotNone(entry, "lockfile lacks the esbuild binary for " + platform)
            self.assertEqual(entry["version"], version)
            self.assertTrue(entry.get("optional"))

    def test_path_escape_refused(self):
        for name in ("../private", "/private", "native/../../private", "C:/private", "native\\private",
                     "native/./airk", "native//airk", "", "native/airk/"):
            with self.assertRaises(ValueError):
                package.safe_name(name)

    def test_merge_ref_candidates_match_only_an_identical_source_tree(self):
        commit, tree = "a" * 40, "c" * 40
        self.assertTrue(package.same_source({"commit": commit}, commit, None))
        self.assertTrue(package.same_source({"commit": "d" * 40, "tree": tree}, commit, tree))
        for receipt, expected_tree in (({"commit": "d" * 40, "tree": tree}, None),
                                       ({"commit": "d" * 40, "tree": "b" * 40}, tree),
                                       ({"commit": "d" * 40}, tree),
                                       ({"commit": "d" * 40, "tree": tree.upper()}, tree.upper()),
                                       ({"commit": "d" * 40, "tree": None}, None)):
            with self.subTest(receipt=receipt, tree=expected_tree):
                self.assertFalse(package.same_source(receipt, commit, expected_tree))
        actual = package.source_tree()
        self.assertRegex(actual, r"^[0-9a-f]{40}$")
        self.assertEqual(actual, subprocess.check_output(["git", "rev-parse", "HEAD^{tree}"], cwd=package.ROOT, text=True).strip())
        self.assertIsNone(package.source_tree("0" * 40), "an unknown revision fails comparisons closed")


if __name__ == "__main__":
    unittest.main()
