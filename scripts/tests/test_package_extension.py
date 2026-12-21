# SPDX-License-Identifier: Apache-2.0
import hashlib
import importlib.util
import json
import re
import shutil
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


class VsixContracts(unittest.TestCase):
    def test_update_inventory_is_accepted_by_published_190_loader(self):
        # This is the path rule published by the 1.9.0 loader. Do not update it
        # with the current loader: an already running 1.9.0 window uses this rule.
        published = re.compile(
            r"(?:package\.json|images/airk\.svg"
            r"|out/help-manifest\.json"
            r"|out/generated/readBudget\.js"
            r"|out/workbench/(?:index|panel|contracts|model|webview|evidencePanel|evidenceReads|export|releaseInstructions|searchProjection|reviewIntents|reviewOperations)\.js"
            r"|out/management/(?:catalog|index|panel|contracts|native|helpPanel|webview|serviceWebview|serviceRequestPage|impact/(?:impact|resultData|resultPanel))\.js"
            r"|out/airkctl/bootstrap/(?:controller|release|system|provenance)\.js"
            r"|out/(?:airkctl/(?:(?:agents|features|status)/)?)?[A-Za-z0-9_-]+\.(?:js|css)"
            r"|node_modules/jsonc-parser/(?:package\.json|lib/umd/(?:main|impl/[A-Za-z-]+)\.js))"
        )
        rejected = [name for name in package.update_inventory_paths() if not published.fullmatch(name)]
        self.assertEqual(rejected, [], "The published 1.9.0 loader rejects these update inventory paths")

    def test_vsix_manifest_patterns_cover_exactly_the_sealed_runtime_outputs(self):
        manifest = json.loads((package.EXTENSION / "package.json").read_text(encoding="utf-8"))
        with tempfile.TemporaryDirectory() as directory:
            stage = Path(directory)
            outputs = {"out/" + name for name in package.MODULES + package.BUNDLES}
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
            self.assertEqual(matched, outputs, "VSCE must ship every sealed runtime module and bundle")

    def test_native_budget_constants_have_one_exact_reviewed_module_and_loader_path(self):
        self.assertIn("generated/readBudget.js", package.MODULES)
        self.assertIn("out/generated/readBudget.js", package.update_inventory_paths())
        self.assertEqual(package.resolve_import("workbench/contracts.js", "../generated/readBudget"), "generated/readBudget.js")
        self.assertEqual(package.resolve_import("airkctl/session.js", "../generated/readBudget"), "generated/readBudget.js")
        self.assertIsNotNone(package.LOADER_NAME.fullmatch("out/generated/readBudget.js"))
        for name in ("out/workbench/index.js", "out/workbench/export.js", "out/workbench/panel.js", "out/workbench/contracts.js", "out/workbench/model.js", "out/workbench/webview.js"):
            self.assertIsNotNone(package.LOADER_NAME.fullmatch(name))
        self.assertEqual(package.resolve_import("workbench/webview.js", "./releaseInstructions"), "workbench/releaseInstructions.js")
        self.assertIn("out/workbench/releaseInstructions.js", package.update_inventory_paths())
        self.assertIsNotNone(package.LOADER_NAME.fullmatch("out/workbench/releaseInstructions.js"))
        self.assertIn("out/workbench/export.js", package.update_inventory_paths())
        self.assertIsNotNone(package.LOADER_NAME.fullmatch("out/workbench/export.js"))
        for importer, name in (("contracts", "reviewIntents"), ("panel", "reviewOperations")):
            target = "workbench/" + name + ".js"
            self.assertEqual(package.resolve_import("workbench/" + importer + ".js", "./" + name), target)
            self.assertIn("out/" + target, package.update_inventory_paths())
            self.assertIsNotNone(package.LOADER_NAME.fullmatch("out/" + target))
        self.assertIsNone(package.LOADER_NAME.fullmatch("out/workbench/extra.js"))
        for name in ("out/management/catalog.js", "out/management/index.js", "out/management/panel.js", "out/management/contracts.js",
                     "out/management/native.js", "out/management/helpPanel.js", "out/management/webview.js",
                     "out/management/serviceWebview.js", "out/management/serviceRequestPage.js"):
            self.assertIn(name[4:], package.MODULES)
            self.assertIsNotNone(package.LOADER_NAME.fullmatch(name))
        self.assertIsNone(package.LOADER_NAME.fullmatch("out/management/extra.js"))
        for importer, request, module in [
            ("management/native.js", "./catalog", "management/catalog.js"),
            ("management/webview.js", "./serviceWebview", "management/serviceWebview.js"),
            ("management/serviceWebview.js", "./serviceRequestPage", "management/serviceRequestPage.js"),
        ]:
            self.assertEqual(package.resolve_import(importer, request), module)
            self.assertIn(f"out/{module}", package.update_inventory_paths())
        for name in ("out/generated/other.js", "out/generated/readbudget.js", "out/generated/readBudget.json", "out/generated/readBudget.js/other.js", "out/generated/../readBudget.js"):
            with self.subTest(name=name):
                self.assertIsNone(package.LOADER_NAME.fullmatch(name))
        self.assertIsNone(package.resolve_import("workbench/contracts.js", "../generated/other"))

    def test_agent_management_modules_are_in_the_update_inventory(self):
        for name in ("management.js", "managementHost.js", "managementWebview.js"):
            path = f"out/airkctl/agents/{name}"
            with self.subTest(path=path):
                self.assertIn(path, package.update_inventory_paths())
                self.assertIsNotNone(package.LOADER_NAME.fullmatch(path))

    def test_vsix_manifest_includes_only_the_exact_native_budget_generated_module(self):
        source = json.loads((package.EXTENSION / "package.json").read_text(encoding="utf-8"))
        result = package.runtime_package(source)
        self.assertEqual([name for name in result["files"] if "generated" in name],
                         ["out/generated/readBudget.js"])
        for refused in ("out/generated/*.js", "out/generated/**", "out/**/*.js",
                        "out/generated/i2.js", "out/generated/other.js"):
            with self.subTest(refused=refused):
                self.assertNotIn(refused, result["files"])
        self.assertNotIn("out/generated/readBudget.js", source["files"],
                         "packaging must not mutate the source manifest")

    def test_native_budget_module_closure_is_staged_exactly_and_missing_or_extra_import_refuses(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            compiled = root / "compiled"
            (compiled / "generated").mkdir(parents=True)
            consumer = compiled / "workbench" / "contracts.js"
            consumer.parent.mkdir(parents=True, exist_ok=True)
            budget = compiled / "generated/readBudget.js"
            consumer.write_text('require("../generated/readBudget");', encoding="utf-8")
            expected = b"exports.READ_OPERATION_DEADLINE_MS=120000;"
            budget.write_bytes(expected)
            with mock.patch.object(package, "MODULES", ("workbench/contracts.js", "generated/readBudget.js")):
                package.stage_runtime_modules(compiled, root / "stage")
                self.assertEqual((root / "stage/generated/readBudget.js").read_bytes(), expected)
                consumer.write_text('require("./generated/other");', encoding="utf-8")
                (compiled / "generated/other.js").write_text("exports.unreviewed=true;", encoding="utf-8")
                with self.assertRaisesRegex(ValueError, "Runtime import outside allowlisted stage"):
                    package.stage_runtime_modules(compiled, root / "unreviewed")
                self.assertFalse((root / "unreviewed").exists())
                consumer.write_text('require("../generated/readBudget");', encoding="utf-8")
                budget.unlink()
                with self.assertRaisesRegex(ValueError, "Invalid or oversized runtime module: generated/readBudget.js"):
                    package.stage_runtime_modules(compiled, root / "missing")
                self.assertFalse((root / "missing").exists())

    def test_retired_host_modules_are_outside_the_update_inventory(self):
        retired = {"answerDeadline.js", "answerPresentation.js",
                   "workbenchAnswerClient.js", "workbenchAnswerNavigation.js",
                   "explorerPlanFiles.js", "explorerStrategies.js", "explorerStrategyDrafts.js",
                   "explorerStrategyPlanner.js", "explorerStrategyRunnerCore.js"}
        self.assertTrue(retired.isdisjoint(package.MODULES))
        self.assertTrue({"out/" + name for name in retired}.isdisjoint(package.update_inventory_paths()))

    def test_agent_facts_is_an_exact_runtime_dependency_and_rejects_extra_modules(self):
        consumer = "management/impact/impact.js"
        names = (consumer, "agentFacts.js")
        self.assertTrue(set(names).issubset(package.MODULES))
        self.assertEqual(package.resolve_import(consumer, "../../agentFacts"), "agentFacts.js")
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            compiled = root / "compiled"
            (compiled / consumer).parent.mkdir(parents=True)
            (compiled / consumer).write_text('require("../../agentFacts");', encoding="utf-8")
            (compiled / "agentFacts.js").write_text("exports.SESSIONS_ARGV=[];", encoding="utf-8")
            with mock.patch.object(package, "MODULES", names):
                package.stage_runtime_modules(compiled, root / "stage")
                self.assertEqual({p.relative_to(root / "stage").as_posix() for p in (root / "stage").rglob("*") if p.is_file()}, set(names))
                (compiled / "unrelatedExtra.js").write_text("exports.unreviewed=true;", encoding="utf-8")
                (compiled / consumer).write_text('require("../../unrelatedExtra");', encoding="utf-8")
                with self.assertRaisesRegex(ValueError, "Runtime import outside allowlisted stage"):
                    package.stage_runtime_modules(compiled, root / "rejected")
                self.assertFalse((root / "rejected").exists())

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
        self.assertEqual(staged["dependencies"], {"jsonc-parser": "3.3.1"})
        self.assertIn("@sigstore/verify", source["dependencies"], "development pins remain intact")
        source["scripts"]["vscode:uninstall"] = "node ./missing.js"
        with self.assertRaisesRegex(ValueError, "uninstall hook"):
            package.runtime_package(source)

    @unittest.skipUnless((package.EXTENSION / "node_modules" / "jsonc-parser").is_dir(), "npm dependencies unavailable")
    def test_packaged_parser_closure_and_license(self):
        with tempfile.TemporaryDirectory() as directory:
            # VSCE resolves collected file paths; use the same canonical root
            # when macOS gives tempfile the /var -> /private/var alias.
            root = Path(directory).resolve(strict=True)
            stage = root / "node_modules" / "jsonc-parser"
            package.stage_jsonc_parser(package.EXTENSION / "node_modules" / "jsonc-parser", stage)
            self.assertEqual({p.relative_to(stage).as_posix() for p in stage.rglob("*") if p.is_file()}, set(package.JSONC_FILES))
            self.assertIn("Permission is hereby granted", (stage / "LICENSE.md").read_text(encoding="utf-8"))
            if shutil.which("node"):
                subprocess.run(["node", "-e", 'const p=require(process.argv[1]); if(p.parse("{/*comment*/ \\\"value\\\": 2}").value!==2)process.exit(1);', str(stage)], check=True)
                manifest = json.loads((package.EXTENSION / "package.json").read_text(encoding="utf-8"))
                (root / "package.json").write_text(json.dumps({"name": "airk", "publisher": "iokaio", "version": SPLIT,
                    "engines": {"vscode": "^1.99.0"}, "repository": {"type": "git", "url": "https://github.com/iokaio/airk"},
                    "license": "Apache-2.0", "files": package.runtime_package(manifest)["files"],
                    "dependencies": package.runtime_package(manifest)["dependencies"]}), encoding="utf-8")
                (root / "README.md").write_text("AIRK packaging fixture", encoding="utf-8")
                (root / "LICENSE").write_text("Fixture legal file", encoding="utf-8")
                for name in ("out/extension.js", "images/icon.png", "images/airk.svg", "NOTICE", "THIRD_PARTY_NOTICES.md",
                             *(name for name in package.runtime_package(manifest)["files"]
                               if name.startswith("out/") and "*" not in name)):
                    file = root / name
                    file.parent.mkdir(parents=True, exist_ok=True)
                    file.write_bytes(b"public packaging fixture")
                for name in package.update_inventory_paths():
                    file = root / name
                    if not file.exists():
                        file.parent.mkdir(parents=True, exist_ok=True)
                        file.write_bytes(b"fictional host module")
                package.write_update_inventory(root, SPLIT)
                expected = {file.relative_to(root).as_posix(): package.digest(file.read_bytes()) for file in root.rglob("*") if file.is_file()}
                archive = root / "fixture.vsix"
                subprocess.run(["node", str(package.EXTENSION / "scripts" / "package.cjs"), str(root), str(archive)], check=True, capture_output=True)
                # Universal: VSCE wrote no TargetPlatform and the archive holds only the stage.
                package.verify_vsix(archive, expected, version=SPLIT, pre_release=False)

                refused = subprocess.run(["node", str(package.EXTENSION / "scripts" / "package.cjs"), str(root),
                                          "win32-x64", str(root / "platform.vsix")], capture_output=True)
                self.assertNotEqual(refused.returncode, 0, "the packager never accepts a target platform")
                self.assertFalse((root / "platform.vsix").exists())
            source = stage / "lib" / "umd" / "main.js"
            source.write_text('require("./missing");', encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "Unpackaged jsonc-parser dependency"):
                package.stage_jsonc_parser(stage, root / "rejected")

    def test_runtime_manifest_refuses_unknown_externals_and_parser_drift(self):
        source = json.loads((package.EXTENSION / "package.json").read_text(encoding="utf-8"))
        source["dependencies"] = {**source["dependencies"], "unreviewed-package": "1.0.0"}
        with self.assertRaisesRegex(ValueError, "Unreviewed external"):
            package.runtime_package(source)
        del source["dependencies"]["unreviewed-package"]
        source["dependencies"]["jsonc-parser"] = "0.0.0"
        with self.assertRaisesRegex(ValueError, "shipped pinned jsonc-parser"):
            package.runtime_package(source)

    def test_update_inventory_seals_the_complete_staged_host_ui_and_parser_graph(self):
        with tempfile.TemporaryDirectory() as temporary:
            stage = Path(temporary)
            expected_paths = {"package.json", "images/airk.svg"}
            expected_paths.update("out/" + name for name in package.MODULES + package.BUNDLES)
            expected_paths.update("node_modules/jsonc-parser/" + name for name in package.JSONC_FILES
                                  if name.endswith((".js", ".json")))
            self.assertNotIn("native/manifest.json", package.update_inventory_paths())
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
            before = inventory["files"]["out/workbench/webview.js"]
            (stage / "out/workbench/webview.js").write_text("fictional replacement", encoding="utf-8")
            package.write_update_inventory(stage, "1.8.12")
            self.assertNotEqual(json.loads((stage / "airk-update.json").read_text())["files"]["out/workbench/webview.js"], before)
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
                        values["out/workbenchHelpWebview.js"] += b" changed"
                    elif mutation == "missing":
                        del values["airk-update.json"]
                    elif mutation in ("incomplete", "snapshot", "outside_rule"):
                        inventory = json.loads(values["airk-update.json"])
                        if mutation == "incomplete":
                            del inventory["files"]["out/workbench/panel.js"]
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
        values = universal_values(version)
        for name in ("NOTICE", "THIRD_PARTY_NOTICES.md", "node_modules/jsonc-parser/LICENSE.md",
                     "images/icon.png", "images/local-evidence.png", "images/index-to-context.png"):
            values[name] = b"fixture content"
        update = json.loads(values["airk-update.json"])
        scoring = "out/scoringPresentation.js"
        values[scoring] = b"fictional published predecessor presentation"
        update["files"][scoring] = package.digest(values[scoring])
        # The fixture starts with the current payload. These runtime files
        # were added in 1.9.1 and cannot occur in a published 1.9.0 predecessor.
        for path in (
            "out/airkctl/agents/locations.js", "out/managementStatus.js",
            "out/explorerStatus.js", "out/publications.js", "out/recentSetupProjects.js",
            "out/setupObservation.js", "out/setupReadiness.js",
            "out/workbenchImpact.js", "out/workingTree.js",
            "out/agentCatalog.js", "out/indexProgress.js",
            "out/workbenchRecordIntents.js", "out/workbenchRecordOperations.js",
            "out/workbenchSavedDecisions.js", "out/workbenchSearchRows.js", "out/workbenchSetupStep.js",
        ):
            del values[path]
            del update["files"][path]
        values["airk-update.json"] = json.dumps(update).encode()
        with tempfile.TemporaryDirectory() as temporary:
            archive = Path(temporary) / "predecessor.vsix"
            write_vsix(archive, values, vsix_manifest(version))
            digest = package.digest(archive.read_bytes())
            manifest, _, _ = release.archive_payload(archive, digest, predecessor=True)
            self.assertEqual(manifest["version"], "1.9.0")
            with self.assertRaisesRegex(ValueError, r"VSIX payload extension/out/scoringPresentation\.js: outside"):
                release.archive_payload(archive, digest)

            values["package.json"] = json.dumps({"name": "airk", "publisher": "iokaio", "version": "1.9.99"}).encode()
            write_vsix(archive, values, vsix_manifest("1.9.99"))
            with self.assertRaisesRegex(ValueError, "No reviewed VSIX inventory"):
                release.archive_payload(archive, package.digest(archive.read_bytes()), predecessor=True)

    def test_integrated_inventory_refuses_safetensors_disguised_as_a_notice(self):
        inventory = Path(__file__).resolve().parents[1] / "integrated-suite" / "extension-inventory.py"
        values = universal_values()
        for name in ("NOTICE", "THIRD_PARTY_NOTICES.md", "node_modules/jsonc-parser/LICENSE.md",
                     "images/icon.png", "images/local-evidence.png", "images/index-to-context.png"):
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

    def test_listing_shows_the_approved_190_screens_stored_on_main(self):
        # Owner decision, 12 December 2026: the listing points at the owner-approved
        # screens archived in docs/design/screens on main, including Management.
        listing = (package.EXTENSION / "README.md").read_text(encoding="utf-8")
        images = package.verify_listing_images(listing)
        base = "https://raw.githubusercontent.com/iokaio/airk/main/docs/design/screens/"
        expected = [
            "host/w08-outgoing-evidence-human-readable-covering-tests-and-exact-attachment-disclosure/dark-wide.png",
            "host/c07-search-indexed-passages-and-pagination/dark-120-columns.png",
            "management/008-indexes-and-sources-index-list/dark-wide.png",
            "admin/001-overview-service-running-and-named-index-observations/dark-wide.png",
        ]
        self.assertEqual([image for image in images if image.startswith(base)], [base + path for path in expected])
        for path in expected:
            self.assertTrue((package.ROOT / "docs/design/screens" / path).is_file(), path)
        self.assertFalse([image for image in images if "/releases/download/" in image], "screenshots come from main, not release assets")
        for older in ("1.7.", "1.8.", "Explorer"):
            self.assertNotIn(older, listing)

    def test_walkthrough_commands_and_media_are_packaged(self):
        manifest = json.loads((package.EXTENSION / "package.json").read_text(encoding="utf-8"))
        commands = {entry["command"] for entry in manifest["contributes"]["commands"]}
        walkthroughs = manifest["contributes"]["walkthroughs"]
        self.assertEqual(len(walkthroughs), 1)
        steps = walkthroughs[0]["steps"]
        expected = [
            ("airk.installServiceStep", "airk.serviceState == ready", ["airk.downloadService", "airk.serviceStart"]),
            ("airk.trustWorkspaceStep", "isWorkspaceTrusted && config.airk.runtime.nativeExecution",
             ["airk.manageWorkspaceTrust", "airk.enableNativeExecution"]),
            ("airk.indexStep", "airk.setup.indexed", ["airk.management2.indexes"]),
            ("airk.searchStep", "airk.setup.searched", ["airk.workbench2.open"]),
            ("airk.setupAgentStep", "airk.setup.agentConnected", ["airk.setupAgent", "airk.management2.agents"]),
        ]
        self.assertEqual(len(steps), len(expected))
        for step, (identifier, context, links) in zip(steps, expected):
            self.assertEqual(step["id"], identifier)
            self.assertEqual(step["completionEvents"], ["onContext:" + context])
            self.assertEqual(re.findall(r"\(command:([^\)]+)\)", step["description"]), links)
            self.assertTrue(set(links) <= commands)
            image = step["media"]["image"]
            self.assertTrue(step["media"]["altText"])
            self.assertIn(image, {"images/" + name for name in package.ILLUSTRATIONS})
            self.assertTrue((package.ROOT / "docs" / image).is_file())

    @mock.patch.object(package, "verify_metadata_runtime")
    @mock.patch.object(package, "verify_bootstrap_runtime")
    @mock.patch.object(package, "verify_bootstrap_release_runtime")
    def test_shared_evidence_modules_are_required_and_cannot_expand_the_stage(self, _release, _bootstrap, _metadata):
        # This independent graph reproduces the new host-to-pure-module edges;
        # deriving expected names from MODULES would miss an omitted module.
        required = {"explorerEvidenceCore.js", "evidenceRows.js", "reviewGitChanges.js"}
        self.assertTrue(required.issubset(package.MODULES))
        edges = {
            "workbench/evidenceReads.js": 'require("../explorerEvidenceCore");',
            "explorerSearch.js": 'require("./evidenceRows");',
            "management/impact/impact.js": 'require("../../reviewGitChanges");',
        }
        with tempfile.TemporaryDirectory() as directory:
            compiled = Path(directory) / "compiled"
            for name in package.MODULES:
                target = compiled / name
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_text(edges.get(name, '"use strict";\n'), encoding="utf-8")
            stage = Path(directory) / "stage"
            package.stage_runtime_modules(compiled, stage)
            for name in required:
                self.assertEqual((stage / name).read_bytes(), (compiled / name).read_bytes())
            # A plausible future module's presence does not grant packaging authority.
            (compiled / "futureEvidence.js").write_text("exports.extra = true;", encoding="utf-8")
            for source in sorted(required):
                original = (compiled / source).read_bytes()
                (compiled / source).write_text('require("./futureEvidence");', encoding="utf-8")
                rejected = Path(directory) / "rejected"
                with self.subTest(source=source), self.assertRaisesRegex(ValueError, "Runtime import outside allowlisted stage"):
                    package.stage_runtime_modules(compiled, rejected)
                self.assertFalse(rejected.exists())
                (compiled / source).write_bytes(original)

    @mock.patch.object(package, "verify_metadata_runtime")
    @mock.patch.object(package, "verify_bootstrap_runtime")
    @mock.patch.object(package, "verify_bootstrap_release_runtime")
    def test_runtime_import_closure_includes_controls_without_test_extras(self, verify_release, verify_bootstrap, verify_metadata):
        with tempfile.TemporaryDirectory() as directory:
            compiled = Path(directory) / "compiled"
            for name in package.MODULES:
                (compiled / name).parent.mkdir(parents=True, exist_ok=True)
                (compiled / name).write_text('"use strict";\n', encoding="utf-8")
            (compiled / "extension.js").write_text(
                'require("vscode"); require("./serviceExtension"); require("./extensionUpdateLoader.js");', encoding="utf-8")
            (compiled / "serviceExtension.js").write_text(
                'require("./airkctl/index"); require("./airkctl/agents/index.js");', encoding="utf-8")
            (compiled / "airkctl" / "index.js").write_text('require("node:fs"); require("./runner");', encoding="utf-8")
            (compiled / "workbench" / "index.js").write_text('require("./export");', encoding="utf-8")
            export_bytes = b"exports.chooseWorkbenchExport = function() {};\n"
            (compiled / "workbench" / "export.js").write_bytes(export_bytes)
            (compiled / "workbench" / "extra.js").write_text("not reviewed", encoding="utf-8")
            (compiled / "test").mkdir()
            (compiled / "test" / "private.test.js").write_text("not runtime", encoding="utf-8")
            (compiled / "extension.js.map").write_text("not runtime", encoding="utf-8")
            (compiled / "generated").mkdir(exist_ok=True)
            (compiled / "generated" / "i2.js").write_text("not runtime", encoding="utf-8")
            stage = Path(directory) / "stage"
            package.stage_runtime_modules(compiled, stage)
            verify_metadata.assert_called_once_with((compiled / "nativeMetadataCodec.js").read_bytes())
            verify_bootstrap.assert_called_once_with((compiled / "airkctl/bootstrap/provenance.js").read_bytes())
            verify_release.assert_called_once_with((compiled / "airkctl/bootstrap/release.js").read_bytes())
            self.assertEqual({p.relative_to(stage).as_posix() for p in stage.rglob("*") if p.is_file()}, set(package.MODULES))
            for name in package.MODULES:
                self.assertEqual((stage / name).read_bytes(), (compiled / name).read_bytes())
            self.assertEqual((stage / "workbench" / "export.js").read_bytes(), export_bytes)
            self.assertFalse((stage / "workbench" / "extra.js").exists())
            # A directory import is unloadable by the isolated update loader (x, x.js, x.json only).
            for source, missing in (("serviceExtension.js", "./futureControl"), ("serviceExtension.js", "./test/private.test"),
                                    ("serviceExtension.js", "../outside"), ("serviceExtension.js", "./airkctl"),
                                    ("serviceExtension.js", "./generated/i2"), ("airkctl/index.js", "../../escape"),
                                    ("airkctl/index.js", "./agents"), ("workbench/index.js", "./extra")):
                with self.subTest(source=source, request=missing):
                    original = (compiled / source).read_bytes()
                    (compiled / source).write_text('require("' + missing + '");', encoding="utf-8")
                    rejected = Path(directory) / "rejected"
                    with self.assertRaisesRegex(ValueError, "Runtime import outside allowlisted stage"):
                        package.stage_runtime_modules(compiled, rejected)
                    self.assertFalse(rejected.exists(), "Validate closure before staging any runtime modules")
                    (compiled / source).write_bytes(original)



    def test_metadata_runtime_uses_owner_on_exact_captured_bytes(self):
        captured = b"// captured pure metadata runtime, not a mutable reread\n"
        self.assertIn("nativeMetadataCodec.js", package.MODULES)
        self.assertIn("nativeMetadataOwner.js", package.MODULES)
        with mock.patch.object(package.subprocess, "run", return_value=subprocess.CompletedProcess([], 0, b"verified\n", b"")) as run:
            package.verify_metadata_runtime(captured)
            self.assertEqual(run.call_args.args[0], ["node", str(package.ROOT / "packages/vscode/scripts/build-metadata-codec.cjs"), "--verify-stdin"])
            self.assertEqual(run.call_args.kwargs["input"], captured)
        for result in (subprocess.CompletedProcess([], 1, b"", b"changed source"), subprocess.CompletedProcess([], 0, b"verified\nextra\n", b"")):
            with self.subTest(result=result), mock.patch.object(package.subprocess, "run", return_value=result):
                with self.assertRaisesRegex(ValueError, "failed owner verification"):
                    package.verify_metadata_runtime(captured)
        with mock.patch.object(package.subprocess, "run", side_effect=subprocess.TimeoutExpired("node", 30)):
            with self.assertRaisesRegex(ValueError, "verification unavailable"):
                package.verify_metadata_runtime(captured)

    def test_bootstrap_runtime_uses_owning_node_verifier_on_exact_captured_bytes(self):
        captured = b"// exact captured bundle, not a reread\n"
        with mock.patch.object(package.subprocess, "run", return_value=subprocess.CompletedProcess([], 0, b"verified\n", b"")) as run:
            package.verify_bootstrap_runtime(captured)
            self.assertEqual(run.call_args.args[0], ["node", str(package.ROOT / "packages/vscode/scripts/build-bootstrap.cjs"), "--verify-stdin"])
            self.assertEqual(run.call_args.kwargs["input"], captured)
            self.assertEqual(run.call_args.kwargs["cwd"], package.ROOT)
            self.assertEqual(run.call_args.kwargs["timeout"], 30)
        for result in [subprocess.CompletedProcess([], 1, b"", b"refused"), subprocess.CompletedProcess([], 0, b"", b""),
                       subprocess.CompletedProcess([], 0, b"verified\nextra\n", b"")]:
            with self.subTest(returncode=result.returncode, stdout=result.stdout), mock.patch.object(package.subprocess, "run", return_value=result):
                with self.assertRaisesRegex(ValueError, "failed owner verification"):
                    package.verify_bootstrap_runtime(captured)
        with mock.patch.object(package.subprocess, "run", side_effect=subprocess.TimeoutExpired("node", 30)):
            with self.assertRaisesRegex(ValueError, "verification unavailable"):
                package.verify_bootstrap_runtime(captured)

    def test_bootstrap_release_uses_native_binding_owner_on_exact_captured_bytes(self):
        captured = b"// captured release bundle\n"
        with mock.patch.object(package.subprocess, "run", return_value=subprocess.CompletedProcess([], 0, b"verified\n", b"")) as run:
            package.verify_bootstrap_release_runtime(captured)
            self.assertEqual(run.call_args.args[0][-1], "--verify-release-stdin")
            self.assertEqual(run.call_args.kwargs["input"], captured)
        for result in (subprocess.CompletedProcess([], 1, b"", b"missing native capture"),
                       subprocess.CompletedProcess([], 0, b"verified\nextra\n", b"")):
            with self.subTest(result=result), mock.patch.object(package.subprocess, "run", return_value=result):
                with self.assertRaisesRegex(ValueError, "release bundle failed owner verification"):
                    package.verify_bootstrap_release_runtime(captured)

    def test_actual_compiled_runtime_imports_are_all_staged(self):
        package.verify_compiled_inputs()
        with tempfile.TemporaryDirectory() as directory:
            stage = Path(directory) / "out"
            package.stage_runtime_modules(package.EXTENSION / "out", stage)
            self.assertEqual({p.relative_to(stage).as_posix() for p in stage.rglob("*") if p.is_file()}, set(package.MODULES))
            self.assertFalse((stage / "scoringPresentation.js").exists())
            self.assertEqual((stage / "airkctl/tools.js").read_bytes(),
                             (package.EXTENSION / "out/airkctl/tools.js").read_bytes())
            contracts, capabilities = package.extension_requirements(Path(directory))
            self.assertEqual(contracts, [1])
            self.assertIn("session/2", capabilities)

    def test_compiled_runtime_graph_is_accepted_by_vsce_and_the_real_update_loader(self):
        package.verify_compiled_inputs()
        # stage_extension follows literal imports in every compiled host module and checks the sealed inventory.
        # Reachability alone must never grant a new module permission to ship or load.
        with tempfile.TemporaryDirectory() as directory:
            stage = Path(directory).resolve(strict=True)
            source = json.loads((package.EXTENSION / "package.json").read_text(encoding="utf-8"))
            package.stage_extension(stage, source)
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

    def test_bundles_are_self_contained_and_carry_the_preact_notice(self):
        banner = "/*! AIRK Workbench webview. Includes Preact 10.0.0 (MIT).\nPermission is hereby granted\n*/\n"
        with tempfile.TemporaryDirectory() as directory:
            compiled = Path(directory) / "compiled"
            compiled.mkdir()
            webview_bytes = (banner + "(()=>{document.body;})();\n").encode("utf-8")
            for name in package.BUNDLES:
                if name.endswith(".js"):
                    (compiled / name).write_bytes(webview_bytes)
            version = json.loads((package.EXTENSION / "package.json").read_text(encoding="utf-8"))["version"]
            cli = {"example": 'require("./documented-example")'}
            help_bytes = json.dumps({"schema": "airk.help.manifest/1", "productVersion": version, "extensionVersion": version,
                                     "channel": None, "catalogVersion": 1, "topics": [], "cliCommands": cli,
                                     "helpRequestSchema": {}, "tools": [], "native": {"version": version,
                                         "schema": "airk.help.native-content/1", "cliCommands": cli, "helpRequestSchema": {}, "tools": []}}).encode("utf-8")
            help_source = Path(directory) / "source-help.json"
            help_source.write_bytes(help_bytes)
            (compiled / "help-manifest.json").write_bytes(help_bytes)
            stage = Path(directory) / "stage"
            package.stage_bundles(compiled, stage, "10.0.0", help_source)
            self.assertEqual({p.name for p in stage.iterdir()}, set(package.BUNDLES))
            self.assertEqual((stage / "help-manifest.json").read_bytes(), help_bytes)
            (compiled / "help-manifest.json").write_bytes(help_bytes + b"\n")
            with self.assertRaisesRegex(ValueError, "Help manifest is stale"):
                package.stage_bundles(compiled, Path(directory) / "stale-help", "10.0.0", help_source)
            self.assertFalse((Path(directory) / "stale-help").exists())
            changed_help = json.loads(help_bytes)
            changed_help["extensionVersion"] = "0.0.0"
            invalid_help = json.dumps(changed_help).encode("utf-8")
            (compiled / "help-manifest.json").write_bytes(invalid_help)
            help_source.write_bytes(invalid_help)
            with self.assertRaisesRegex(ValueError, "invalid schema or version"):
                package.stage_bundles(compiled, Path(directory) / "wrong-help-version", "10.0.0", help_source)
            self.assertFalse((Path(directory) / "wrong-help-version").exists())
            (compiled / "help-manifest.json").write_bytes(help_bytes)
            help_source.write_bytes(help_bytes)
            rejected = {
                'require("./serviceClient");': "local module",
                'import("./serviceClient");': "local module",
                'require("vscode");': "VS Code API",
                "class ServiceClient {}": "host implementation",
                "class IntentJournal {}": "host implementation",
                'require("node:fs");': "must not require",
            }
            for body, message in rejected.items():
                (compiled / "workbenchHelpWebview.js").write_bytes((banner + body).encode("utf-8"))
                target = Path(directory) / "rejected"
                with self.assertRaisesRegex(ValueError, message):
                    package.stage_bundles(compiled, target, "10.0.0", help_source)
                self.assertFalse(target.exists(), "Validate every bundle before staging any")
            (compiled / "workbenchHelpWebview.js").write_bytes(banner.encode("utf-8"))
            with self.assertRaisesRegex(ValueError, "pinned Preact notice"):
                package.stage_bundles(compiled, Path(directory) / "wrong-version", "10.0.1", help_source)
            (compiled / "workbenchHelpWebview.js").unlink()
            with self.assertRaisesRegex(ValueError, "Invalid or oversized bundle"):
                package.stage_bundles(compiled, Path(directory) / "missing", "10.0.0", help_source)

    def test_actual_bundles_stage_with_the_pinned_preact_notice(self):
        package.verify_compiled_inputs()
        manifest = json.loads((package.EXTENSION / "package.json").read_text(encoding="utf-8"))
        with tempfile.TemporaryDirectory() as directory:
            stage = Path(directory) / "out"
            package.stage_bundles(package.EXTENSION / "out", stage, manifest["devDependencies"]["preact"])
            self.assertIn("Permission is hereby granted", (stage / "workbenchHelpWebview.js").read_text(encoding="utf-8"))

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
