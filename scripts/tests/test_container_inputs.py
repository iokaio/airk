# SPDX-License-Identifier: Apache-2.0
"""Keep the container's exact external input graph complete without running Docker."""
import importlib.util
import json
from pathlib import Path, PurePosixPath
import re
import runpy
import shlex
import shutil
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("container_inventory_build", ROOT / "scripts/build-service-container.py")
BUILD = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(BUILD)
STRING = r'"(?:[^"\\]|\\.)*"'


def rust_strings(value):
    return [json.loads(match) for match in re.findall(STRING, value)]


def context_admitted(name, rules):
    """Model this file's literal/*/** rules, including Docker parent matches.

    Docker's patternmatcher MatchesOrParentMatches applies each ordered pattern
    to the path and every parent, including negations. This intentionally small
    matcher rejects grammar outside the reviewed context policy.
    """
    ignored = False
    parts = name.split("/")
    candidates = ["/".join(parts[:length]) for length in range(1, len(parts) + 1)]
    for line in rules:
        if not line or line.startswith("#"):
            continue
        negated = line.startswith("!")
        pattern = line[1:] if negated else line
        pattern = pattern.rstrip("/")
        if any(char in pattern for char in "?[]\\"):
            raise AssertionError("Unreviewed Docker ignore pattern grammar: " + pattern)
        regex = ""
        offset = 0
        while offset < len(pattern):
            if pattern[offset:offset + 3] == "**/":
                regex += "(?:.*/)?"
                offset += 3
            elif pattern[offset:offset + 2] == "**":
                regex += ".*"
                offset += 2
            elif pattern[offset] == "*":
                regex += "[^/]*"
                offset += 1
            else:
                regex += re.escape(pattern[offset])
                offset += 1
        if any(re.fullmatch(regex, path) for path in candidates):
            ignored = not negated
    return not ignored


def external_rust_inputs(root):
    """Resolve static includes and manifest-relative reads plus the CLI source map."""
    generated = {
        "crates/airkctl/tests/start_retained_fixture.rs": "artifacts",
    }
    found = set()
    for source in (root / "crates").rglob("*.rs"):
        text = source.read_text(encoding="utf-8")
        crate = root / "crates" / source.relative_to(root / "crates").parts[0]
        paths = []
        for match in re.finditer(r'include(?:_str|_bytes)?!\s*\(\s*(' + STRING + r')\s*,?\s*\)', text):
            paths.append((source.parent, json.loads(match[1])))
        for match in re.finditer(r'concat!\s*\(\s*env!\s*\(\s*"CARGO_MANIFEST_DIR"\s*\)\s*,((?:\s*' + STRING + r'\s*,?)+)\s*\)', text):
            paths.append((crate, "".join(rust_strings(match[1])).lstrip("/")))
        for match in re.finditer(r'Path::new\(\s*env!\(\s*"CARGO_MANIFEST_DIR"\s*\)\s*\)\s*\.join\(([^)]+)\)', text):
            argument = re.fullmatch(r'\s*(' + STRING + r')\s*,?\s*', match[1])
            if argument is None:
                raise AssertionError("Dynamic manifest-relative join needs an explicit inventory: " + str(source))
            paths.append((crate, json.loads(argument[1])))
        for base, name in paths:
            path = (base / name).resolve()
            relative = path.relative_to(root).as_posix()
            if relative == '.':
                # Repository-root helpers are resolved by the ELSEWHERE table.
                continue
            if generated.get(source.relative_to(root).as_posix()) == relative:
                # These opt-in tests use a private output root or retained installation.
                continue
            if relative == "fixtures/workbench-v2/workspace":
                found.update(
                    file.relative_to(root).as_posix()
                    for file in path.rglob("*") if file.is_file()
                )
            elif relative == "fixtures/split/i3":
                found.update({
                    "fixtures/split/i3/browser_feedback_owner_cases.json",
                })
            elif relative == "fixtures/vector-engine-predecessor":
                found.update(f"{relative}/{name}" for name in ("local.sqlite", "local.f32", "local-manifest.json"))
            elif relative == "packages/admin/test":
                found.add("packages/admin/test/catalogJourney.mjs")
            elif not relative.startswith("crates/"):
                found.add(relative)
    table = (root / "crates/airk-cli/tests/cli_commands.rs").read_text(encoding="utf-8")
    # The pre-split parser-coverage table leaves with the user CLI (split Phase 4).
    table = table.split("const ELSEWHERE:", 1)[1].split("\n];", 1)[0] if "const ELSEWHERE:" in table else ""
    for row in re.finditer(r'\(\s*(' + STRING + r')\s*,\s*(' + STRING + r')\s*,\s*(' + STRING + r')\s*,?\s*\)', table):
        name = json.loads(row[2])
        if name != "this file" and not name.startswith("crates/"):
            found.add(name)
    # Other constructed manifest-root paths in combined_reads.rs point to
    # generated artifacts; common/reviewed.rs obtains the repository root only.
    # Their public CLI source-map reads are represented by ELSEWHERE above.
    return found


def admin_source_inputs(root):
    admin = root / "packages/admin"
    producer = admin / "build.mjs"
    source = producer.read_text(encoding="utf-8")
    entries = re.findall(r"\bentryPoints\s*:\s*\[([^\]]*)\]", source)
    if not entries or len(entries) != len(re.findall(r"\bentryPoints\s*:", source)):
        raise AssertionError("Unreviewed Admin entry point form")
    entrypoints = []
    for entry in entries:
        path = re.fullmatch(r"\s*join\(here((?:,\s*'[^']+')+)\)\s*,?\s*", entry)
        if path is None:
            raise AssertionError("Unreviewed Admin entry point: " + entry)
        entrypoints.append(admin.joinpath(*re.findall(r"'([^']+)'", path[1])))
    return relative_frontend_inputs(root, (
        *entrypoints, producer, admin / "src/index.html", admin / "package.json",
        admin / "package-lock.json", admin / "tsconfig.json",
    ))


def relative_frontend_inputs(root, entrypoints=()):
    """Follow local imports and CSS asset references, including erased TS types."""
    # The page is what its entry points reach. Without one, follow every source.
    pending = list(entrypoints) or list((root / "packages/admin/src").rglob("*.ts*"))
    # esbuild uses this package's browser map, while tsc consumes the generated
    # declaration. Seal both products plus their single canonical producer.
    codec = root / "packages/vscode/src/nativeMetadataCodec"
    codec_inputs = (
        "packages/vscode/package.json", "packages/vscode/package-lock.json",
        "packages/vscode/scripts/build-metadata-codec.cjs",
        "packages/vscode/src/nativeMetadataCodec.js",
        "packages/vscode/src/nativeMetadataCodec.d.ts",
        "packages/ui/src/nativeMetadataCodec.ts",
    )
    found = set()
    script_import = re.compile(r"""\b(?:from\s*|import\s*(?:\(\s*)?|require\s*\(\s*|new\s+URL\(\s*)["'](\.[^"']+)["']""")
    css_import = re.compile(r"""@import\s+(["'])([^"']+)\1|url\(\s*(?:"([^"]+)"|'([^']+)'|([^\s)'"]+))\s*\)""",
                            re.IGNORECASE)
    while pending:
        path = pending.pop().resolve()
        if not path.is_relative_to(root.resolve()):
            raise AssertionError("Admin source import escapes the repository")
        name = path.relative_to(root.resolve()).as_posix()
        if name in found:
            continue
        if not path.is_file():
            raise AssertionError("Admin local input is missing: " + name)
        found.add(name)
        if path.suffix == ".css":
            css = re.sub(r"/\*.*?\*/", "", path.read_text(encoding="utf-8"), flags=re.DOTALL)
            references = (next(group for group in match.groups()[1:] if group is not None)
                          for match in css_import.finditer(css))
            # External URLs and fragment-only references add no local files.
            pending.extend(path.parent / reference.split("#", 1)[0].split("?", 1)[0]
                           for reference in references
                           if not re.match(r"(?:[a-z][a-z0-9+.-]*:|//|#)", reference, re.IGNORECASE))
            continue
        if path.suffix not in (".ts", ".tsx", ".mjs", ".js"):
            continue
        for match in script_import.finditer(path.read_text(encoding="utf-8")):
            base = path.parent / match[1]
            if base.resolve() in (codec.resolve(), Path(str(codec) + ".js").resolve()):
                package = json.loads((root / codec_inputs[0]).read_text(encoding="utf-8"))
                if package.get("browser") != {"./src/nativeMetadataCodec.js": "../ui/src/nativeMetadataCodec.ts"}:
                    raise AssertionError("Unreviewed metadata codec browser alias")
                for dependency in codec_inputs:
                    if not (root / dependency).is_file():
                        raise AssertionError("Metadata codec input is missing: " + dependency)
                    pending.append(root / dependency)
                continue
            candidates = [base, *(Path(str(base) + suffix) for suffix in (".ts", ".tsx", ".d.ts", ".json", ".css", ".js")), base / "index.ts", base / "index.tsx"]
            resolved = next((candidate for candidate in candidates if candidate.is_file()), None)
            if resolved is None:
                raise AssertionError("Admin local import is missing: " + name + " -> " + match[1])
            pending.append(resolved)
    return found


class ContainerInputInventoryTests(unittest.TestCase):
    def test_metadata_alias_keeps_generated_declaration_runtime_and_source_closure(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary).resolve()
            files = {
                "packages/admin/src/main.ts": "import type {Codec} from '../../vscode/src/nativeMetadataCodec';",
                "packages/vscode/package.json": json.dumps({"browser": {"./src/nativeMetadataCodec.js": "../ui/src/nativeMetadataCodec.ts"}}),
                "packages/vscode/package-lock.json": "{}",
                "packages/vscode/scripts/build-metadata-codec.cjs": "// synthetic producer",
                "packages/vscode/src/nativeMetadataCodec.js": "exports.value = 1;",
                "packages/vscode/src/nativeMetadataCodec.d.ts": "export interface Codec {}",
                "packages/ui/src/nativeMetadataCodec.ts": "export const value = 1;",
            }
            for name, content in files.items():
                path = root / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(content)
            self.assertEqual(relative_frontend_inputs(root), set(files))
            owner = root / "packages/ui/src/nativeMetadataCodec.ts"
            owner.write_text("import './missing';")
            with self.assertRaisesRegex(AssertionError, "local import is missing"):
                relative_frontend_inputs(root)
            owner.write_text("export const value = 1;")
            (root / "packages/vscode/src/nativeMetadataCodec.d.ts").unlink()
            with self.assertRaisesRegex(AssertionError, "codec input is missing"):
                relative_frontend_inputs(root)
            (root / "packages/vscode/src/nativeMetadataCodec.d.ts").write_text("")
            (root / "packages/vscode/package.json").write_text(json.dumps({"browser": {"./src/nativeMetadataCodec.js": "../ui/src/foreign.ts"}}))
            with self.assertRaisesRegex(AssertionError, "Unreviewed metadata codec browser alias"):
                relative_frontend_inputs(root)

    def test_frontend_javascript_imports_remain_transitive_and_cannot_escape(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary).resolve() / "repository"
            source = root / "packages/admin/src/main.ts"
            source.parent.mkdir(parents=True)
            source.write_text("import './runtime.js';")
            runtime = source.with_name("runtime.js")
            runtime.write_text("require('./missing');")
            with self.assertRaisesRegex(AssertionError, "local import is missing"):
                relative_frontend_inputs(root)
            runtime.write_text("require('../../../../outside.js');")
            outside = root.parent / "outside.js"
            outside.write_text("")
            # The resolver checks repository containment before admitting inputs.
            with self.assertRaisesRegex(AssertionError, "escapes the repository"):
                relative_frontend_inputs(root)

    def test_admin_stylesheet_entrypoints_follow_nested_styles_and_asset_urls(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary).resolve()
            admin = root / "packages/admin"
            entries = {
                "build.mjs": "esbuild.build({entryPoints: [join(here, 'src', 'entry.css')]});",
                "package.json": "{}",
                "package-lock.json": "{}",
                "tsconfig.json": "{}",
                "src/index.html": "",
                "src/entry.css": '@import url("./shared/base.css");',
                "src/shared/base.css": "@import 'colors.css';",
                "src/shared/colors.css": ".card { background: url(icon.svg?v=1#part); } /* url(absent.svg) */",
                "src/shared/icon.svg": "<svg/>",
            }
            for name, text in entries.items():
                path = admin / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(text, encoding="utf-8")
            self.assertEqual(admin_source_inputs(root), {"packages/admin/" + name for name in entries})
            (admin / "src/shared/icon.svg").unlink()
            with self.assertRaisesRegex(AssertionError, "Admin local input is missing:.*icon.svg"):
                admin_source_inputs(root)

    def copy_source_stage_inputs(self, stage, required, *, stage_name="source", before_run=()):
        required = tuple(map(PurePosixPath, required))
        copied = {}
        source_stage = False
        for opcode, arguments in BUILD.docker_instructions((ROOT / "Dockerfile").read_text()):
            if opcode == "FROM":
                if source_stage:
                    if before_run:
                        self.fail(f"No source stage RUN matched {before_run}")
                    break
                source_stage = shlex.split(arguments)[-2:] == ["AS", stage_name]
            if not source_stage:
                continue
            if opcode == "RUN" and before_run and all(command in arguments for command in before_run):
                break
            if opcode != "COPY":
                continue
            words = shlex.split(arguments)
            if words[0].startswith("--from="):
                continue
            target = PurePosixPath(words[-1])
            for source in map(PurePosixPath, words[:-1]):
                if (ROOT / source).is_dir():
                    for path in required:
                        if path.is_relative_to(target):
                            copied[path] = source / path.relative_to(target)
                else:
                    destination = target / source.name if words[-1].endswith("/") else target
                    if destination in required:
                        copied[destination] = source
        else:
            self.fail("The source stage did not end at the expected instruction")

        rules = (ROOT / ".dockerignore").read_text().splitlines()
        for path in required:
            self.assertIn(path, copied, f"{path} is missing at its point of use in the container")
            self.assertTrue(context_admitted(copied[path].as_posix(), rules))
            destination = stage / path
            destination.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(ROOT / copied[path], destination)

    def test_only_cargo_cache_mount_runs_use_the_cache_ownership_wrapper(self):
        instructions = BUILD.docker_instructions((ROOT / "Dockerfile").read_text())
        runs = [args for opcode, args in instructions if opcode == "RUN"]
        wrappers = [args for args in runs if "sh scripts/container-build-user.sh" in args]
        self.assertEqual(len(wrappers), 2)
        for command in wrappers:
            with self.subTest(command=command):
                mounts = re.findall(r"--mount=type=cache,[^ ]*,target=([^, ]+)", command)
                self.assertEqual(set(mounts), {"/usr/local/cargo/registry", "/usr/local/cargo/git", "/build/target"})

    def test_effective_context_admits_only_manifest_external_files_and_owning_trees(self):
        manifest = json.loads((ROOT / "scripts/container-inputs.json").read_text())
        rules = (ROOT / ".dockerignore").read_text().splitlines()
        self.assertTrue(context_admitted("scripts/neighbor.py", ["**", "!scripts/"]))
        self.assertFalse(context_admitted("scripts/neighbor.py", ["**", "!scripts/", "scripts/**", "!scripts/allowed.py"]))
        for name in manifest["files"]:
            with self.subTest(admitted=name):
                self.assertTrue(context_admitted(name, rules))
        for tree in manifest["trees"]:
            self.assertTrue(context_admitted(tree + "/fictional/public.txt", rules))
        parents = {parent.as_posix() for name in manifest["files"] for parent in Path(name).parents}
        neighbors = {(parent + "/" if parent != "." else "") + "not-admitted-neighbor.txt" for parent in parents}
        neighbors.update({"scripts/tests/private-test.py", "tools/parser-train/unreviewed.json",
                          "packages/vscode/src/private.ts", "docs/research/unreviewed.md"})
        for name in neighbors:
            with self.subTest(excluded=name):
                self.assertFalse(context_admitted(name, rules))
        for name in ("temp/private.txt", "artifacts/private.txt", "crates/fictional/.airk/state.json", "crates/fictional/target/private.txt",
                     "crates/fictional/.env.local", "crates/fictional/private.pem", "crates/fictional/private.key"):
            with self.subTest(private=name):
                self.assertFalse(context_admitted(name, rules))

    def test_inventory_resolves_each_supported_form_and_the_dynamic_cli_table(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary).resolve()
            source = root / "crates/fictional/src/lib.rs"
            source.parent.mkdir(parents=True)
            source.write_text('''
include_str!("../../../docs/literal.txt",);
include_bytes!("../../../docs/bytes.bin");
include!("../../../tools/native.rs");
include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/", "joined.txt"));
std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/runtime.txt"));
std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
    .join("../../docs/path.txt",);
''')
            table = root / "crates/airk-cli/tests/cli_commands.rs"
            table.parent.mkdir(parents=True)
            table.write_text('const ELSEWHERE: &[(&str, &str, &str)] = &[\n'
                             '("command", "scripts/check-fictional.py", "assertion"),\n'
                             '("local", "this file", "assertion"),\n];')
            self.assertEqual(external_rust_inputs(root), {
                "docs/literal.txt", "docs/bytes.bin", "tools/native.rs", "docs/joined.txt",
                "docs/runtime.txt", "docs/path.txt", "scripts/check-fictional.py"})
            with source.open("a") as output:
                output.write('Path::new(env!("CARGO_MANIFEST_DIR")).join(dynamic_name);')
            with self.assertRaisesRegex(AssertionError, "explicit inventory"):
                external_rust_inputs(root)

    def test_manifest_matches_source_copy_and_dockerignore_admissions(self):
        manifest = json.loads((ROOT / "scripts/container-inputs.json").read_text())
        expected = set(manifest["files"]) | set(manifest["trees"])
        self.assertEqual([name for name in sorted(expected) if not (ROOT / name).exists()], [])
        actual = set()
        source = False
        for opcode, arguments in BUILD.docker_instructions((ROOT / "Dockerfile").read_text()):
            words = shlex.split(arguments)
            if opcode == "FROM":
                if source:
                    break
                source = words[-2:] == ["AS", "source"]
            elif source and opcode == "COPY" and not words[0].startswith("--from="):
                actual.update(words[:-1])
        self.assertEqual(actual, expected)
        ignores = (ROOT / ".dockerignore").read_text().splitlines()
        admitted_files = {line[1:] for line in ignores if line.startswith("!") and not line.endswith(("/", "/**"))}
        admitted_trees = {line[1:-3] for line in ignores if line.startswith("!") and line.endswith("/**")}
        self.assertEqual(admitted_files, set(manifest["files"]))
        self.assertEqual(admitted_trees, set(manifest["trees"]))
        expected_parents = {parent.as_posix() for name in manifest["files"] + manifest["trees"]
                            for parent in Path(name).parents if parent.as_posix() != "."} | set(manifest["trees"])
        admitted_parents = {line[1:-1] for line in ignores if line.startswith("!") and line.endswith("/")}
        self.assertEqual(admitted_parents, expected_parents)
        exclusions = [line for line in ignores if line and not line.startswith(("#", "!"))]
        self.assertEqual(exclusions[0], "**")
        self.assertEqual(exclusions[-6:], ["temp/", "**/.airk/", "**/target/", "**/.env*", "**/*.pem", "**/*.key"])
        self.assertEqual(set(exclusions[1:-6]), {parent + "/**" for parent in expected_parents})

    def test_admin_relative_imports_are_copied_and_covered_by_the_runtime_source_seal(self):
        manifest = json.loads((ROOT / "scripts/container-inputs.json").read_text())
        needed = admin_source_inputs(ROOT)
        admitted = set(manifest["files"])
        missing = {name for name in needed if name not in admitted and not any(name.startswith(tree + "/") for tree in manifest["trees"])}
        self.assertEqual(missing, set())
        builder = BUILD.builder
        pathspec = builder.FRONTEND_INPUTS
        unsealed = {name for name in needed if not any(name == source or name.startswith(source + "/") for source in pathspec)}
        self.assertEqual(unsealed, set())
        self.assertIn("packages/admin/src/manage/AdminPage.tsx", needed)
        self.assertIn("packages/ui/src/evidence/controller.ts", needed)
        # The pages carry nothing that they do not reach.
        self.assertEqual({name for name in admitted if name.startswith(("packages/admin/src/", "packages/ui/src/"))} - needed
                         - external_rust_inputs(ROOT), set())
        with tempfile.TemporaryDirectory() as temporary:
            stage = Path(temporary)
            self.copy_source_stage_inputs(stage, needed, before_run=("python3 scripts/build-admin-assets.py",))
            self.assertEqual(admin_source_inputs(stage), needed)

    def test_budget_metadata_and_native_transport_fixture_have_exact_container_admission(self):
        manifest = json.loads((ROOT / "scripts/container-inputs.json").read_text())
        rules = (ROOT / ".dockerignore").read_text().splitlines()
        metadata = "packages/vscode/src/generated/readBudget.ts"
        fixture = "fixtures/split/i2/transport_budget.json"
        self.assertIn(metadata, external_rust_inputs(ROOT))
        for name in (metadata, fixture):
            with self.subTest(required=name):
                self.assertIn(name, manifest["files"])
                self.assertTrue((ROOT / name).is_file())
                self.assertFalse(any(name.startswith(tree + "/") for tree in manifest["trees"]))
                self.assertTrue(context_admitted(name, rules))
                neighbor = Path(name).with_name("unreviewed-budget-neighbor.txt").as_posix()
                self.assertFalse(context_admitted(neighbor, rules))

    def test_all_external_rust_test_inputs_are_exact_manifest_files(self):
        manifest = json.loads((ROOT / "scripts/container-inputs.json").read_text())
        required = external_rust_inputs(ROOT)
        self.assertGreaterEqual(len(required), 24)
        # A test that reads named files from a fixture folder (U95 parity
        # expectations) is admitted as a manifest tree.
        covered = {name for name in required if any(name == tree or name.startswith(tree + "/") for tree in manifest["trees"])}
        self.assertEqual(required - set(manifest["files"]) - covered, set())
        for name in required:
            if name in manifest["trees"]:
                self.assertTrue((ROOT / name).is_dir(), name)
            else:
                self.assertTrue((ROOT / name).is_file(), name)


if __name__ == "__main__":
    unittest.main()
