# SPDX-License-Identifier: Apache-2.0
import importlib.util
import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
import zipfile

ROOT = Path(__file__).parents[2]


def load(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    result = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(result)
    return result


promotion = load("promote_vsix", ROOT / "scripts/promote-vsix.py")
fixtures = load("promotion_fixtures", Path(__file__).with_name("test_github_release.py"))
candidates = load("producer_fixtures", Path(__file__).with_name("test_ci_candidates.py"))
release = promotion.release
COMMIT = fixtures.COMMIT
VERSION = fixtures.SPLIT
universal = load("universal_fixtures", Path(__file__).with_name("test_package_extension.py"))


class PromotionContracts(unittest.TestCase):
    def setUp(self):
        fixtures.use_own_screenshots(self, release, fixtures.release)

    def signed_bundle(self, root):
        fixture = fixtures.SplitReleaseContracts()
        inputs, producer = fixture.split_inputs(root, "stable")
        fixture.assemble(inputs, root / "bundle", "stable", producer)
        return producer

    def test_marketplace_refuses_a_different_channel(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            self.signed_bundle(root)
            with patch.object(release.producers, "verify_record"):
                with self.assertRaisesRegex(ValueError, "different channel"):
                    release.stage_marketplace_bundle(root / "bundle", root / "wrong", COMMIT, VERSION,
                                                     "preview", "456", "1")
            self.assertFalse((root / "wrong").exists())

    def test_marketplace_publication_requires_exact_already_published_signed_set(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            self.signed_bundle(root)
            published = dict(draft=False, tag_name="v" + VERSION, target_commitish=COMMIT, prerelease=False,
                             assets=[dict(name=p.name, digest="sha256:" + release.digest(p))
                                     for p in (root / "bundle").iterdir()])
            tag = dict(object=dict(sha=COMMIT))
            for mutation in (None, "missing", "draft", "tag", "channel", "different_signed_run", "duplicate"):
                altered = json.loads(json.dumps(published))
                altered_tag = tag
                if mutation == "missing": altered = None
                elif mutation == "draft": altered["draft"] = True
                elif mutation == "tag": altered_tag = dict(object=dict(sha="b" * 40))
                elif mutation == "channel": altered["prerelease"] = True
                elif mutation == "different_signed_run": altered["assets"][0]["digest"] = "sha256:" + "b" * 64
                elif mutation == "duplicate": altered["assets"].append(altered["assets"][0])
                output = root / (mutation or "valid")
                with self.subTest(mutation=mutation), patch.object(release.producers, "verify_record"), \
                        patch.object(release, "github", side_effect=[altered, altered_tag]), \
                        patch.object(release.media, "public_screenshot") as screenshot:
                    if mutation:
                        with self.assertRaises(ValueError):
                            release.stage_marketplace_bundle(root / "bundle", output, COMMIT, VERSION,
                                                             "stable", "456", "1", published_only=True)
                        self.assertFalse(output.exists())
                    else:
                        release.stage_marketplace_bundle(root / "bundle", output, COMMIT, VERSION,
                                                         "stable", "456", "1", published_only=True)
                        # Each published screenshot is read back; the reader has its own tests.
                        self.assertEqual({call.args[1]["name"] for call in screenshot.call_args_list},
                                         {"airk-admin-web.png", "airk-workbench-web.png", "airk-workbench-vscode.png",
                                          "airk-admin-vscode.png"})
                        self.assertEqual(sorted(p.name for p in output.iterdir()),
                                         ["darwin-arm64", "darwin-x64", "linux-x64", "win32-x64"])

    def test_marketplace_detects_byte_drift_during_final_copy(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            self.signed_bundle(root)
            copytree = release.shutil.copytree
            def changed(source, destination, *args, **kwargs):
                result = copytree(source, destination, *args, **kwargs)
                if Path(source).name == "vsix":
                    path = Path(destination) / "linux-x64" / f"airk-{VERSION}-linux-x64.vsix"
                    path.write_bytes(b"changed after verification")
                return result
            with patch.object(release.producers, "verify_record"), \
                    patch.object(release.shutil, "copytree", side_effect=changed):
                with self.assertRaisesRegex(ValueError, "changed the signed producer"):
                    release.stage_marketplace_bundle(root / "bundle", root / "out", COMMIT, VERSION,
                                                     "stable", "456", "1")

    def test_assembly_inputs_require_same_run_digests_and_all_platform_outputs(self):
        run = {**candidates.run_fixture(), "id": 456, "event": "workflow_dispatch",
               "path": ".github/workflows/github-release.yml", "status": "in_progress", "conclusion": None}
        entries = []
        for target in release.producers.TARGETS:
            prefix = "airk" if target == "x86_64-unknown-linux-gnu" else "airk-signed"
            names = [f"{prefix}-native-{target}-{COMMIT}-456",
                     *(f"airk-{kind}-{target}-{COMMIT}-456" for kind in ("source", "installer", "vsix", "portable"))]
            for name in names:
                entries.append(dict(id=len(entries) + 1, name=name, expired=False, digest="sha256:" + "a" * 64,
                                    workflow_run=dict(id=456, head_sha=COMMIT, head_branch="main")))
        for mutation in (None, "missing", "duplicate", "digest", "origin", "expired"):
            altered = json.loads(json.dumps(entries))
            if mutation == "missing":
                altered.pop()
            elif mutation == "duplicate":
                altered.append(altered[0])
            elif mutation == "origin":
                altered[0]["workflow_run"]["id"] = 123
            elif mutation:
                altered[0][mutation] = True if mutation == "expired" else "bad"
            def api(path, paginate=False):
                if path == "actions/runs/456":
                    return run
                self.assertEqual(path, "actions/runs/456/artifacts?per_page=100")
                return [dict(artifacts=altered)]
            def download(_artifact, destination):
                destination.mkdir()
                (destination / ("source.json" if destination.name.startswith("airk-source-") else "manifest.json")).write_text("{}")
            with self.subTest(mutation=mutation), tempfile.TemporaryDirectory() as temporary, \
                    patch.object(release.producers, "api", side_effect=api), \
                    patch.object(release.producers, "download", side_effect=download) as fetched:
                destination = Path(temporary) / "inputs"
                if mutation:
                    with self.assertRaises(ValueError):
                        release.producers.release_inputs(COMMIT, "456", destination, version=VERSION)
                    fetched.assert_not_called()
                else:
                    release.producers.release_inputs(COMMIT, "456", destination, version=VERSION)
                    self.assertEqual(fetched.call_count, 20)

    def test_pinned_record_checks_are_local_and_refuse_incomplete_or_changed_identity(self):
        for mutation in (None, "commit", "artifact", "digest", "extra", "duplicate_id"):
            record = fixtures.split_producer()
            names = list(record["artifacts"])
            if mutation == "commit":
                record["commit"] = "b" * 40
            elif mutation == "artifact":
                del record["artifacts"][names[0]]
            elif mutation == "digest":
                record["artifacts"][names[0]]["digest"] = "bad"
            elif mutation == "extra":
                record["artifacts"]["extra"] = record["artifacts"][names[0]]
            elif mutation == "duplicate_id":
                record["artifacts"][names[0]]["id"] = record["artifacts"][names[1]]["id"]
            with self.subTest(mutation=mutation), patch.object(release.producers, "api") as api:
                if mutation:
                    with self.assertRaises(ValueError):
                        release.producers.validate_record(record, COMMIT, version=VERSION)
                else:
                    release.producers.validate_record(record, COMMIT, version=VERSION)
                api.assert_not_called()

    def test_assembly_uses_verified_source_receipts_without_live_queries_or_original_archives(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            fixture = fixtures.SplitReleaseContracts()
            inputs, record = fixture.split_inputs(root, "preview")
            with patch.object(release.producers, "verify_record") as remote:
                result = fixture.assemble(inputs, root / "out", "preview", record)
                remote.assert_not_called()
            self.assertEqual(len(result["assets"]), 32)
            source = root / "in" / f"airk-source-x86_64-unknown-linux-gnu-{COMMIT}-456"
            original = json.loads((source / "source.json").read_text())
            for key, bad in (("producer_sha256", "0" * 64), ("manifest_json", "{}"), ("artifact", {})):
                with self.subTest(key=key):
                    (source / "source.json").write_text(json.dumps({**original, key: bad}))
                    with self.assertRaises(ValueError):
                        release.source_receipt(source, record, "x86_64-unknown-linux-gnu", COMMIT, VERSION)
            with patch.object(release, "context", return_value=(COMMIT, VERSION, "v" + VERSION)), \
                    patch.dict(os.environ, {"GITHUB_RUN_ID": "456", "GITHUB_RUN_ATTEMPT": "1"}), \
                    patch.object(release.producers, "verify_record", side_effect=ValueError("producer changed")) as remote, \
                    patch.object(release, "github") as github, patch.object(release.subprocess, "run") as mutation:
                with self.assertRaisesRegex(ValueError, "producer changed"):
                    release.publish(root / "out")
                remote.assert_called_once_with(record, COMMIT, version=VERSION)
                github.assert_not_called()
                mutation.assert_not_called()


    def test_base_channel_rewrite_changes_only_the_prerelease_property(self):
        package = release.extension.package
        for start, channel in (("stable", "preview"), ("preview", "stable"), ("stable", "stable")):
            with self.subTest(start=start, channel=channel), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                original, archive = universal.universal_candidate(root / "ci", preview=start == "preview", commit=COMMIT)
                result = promotion.promote_universal(root / "ci", root / "out", COMMIT, universal.SPLIT, channel)
                promoted = root / "out" / archive.name
                self.assertEqual(sorted(path.name for path in (root / "out").iterdir()),
                                 sorted([archive.name, "manifest.json", "SHA256SUMS"]))
                self.assertIs(result["pre_release"], channel == "preview")
                self.assertEqual(result["payload"], original["payload"])
                self.assertEqual(result["ui_inventory_sha256"], original["ui_inventory_sha256"])
                package.receipts.validate_vsix(result)
                with zipfile.ZipFile(archive) as before, zipfile.ZipFile(promoted) as after:
                    self.assertEqual(sorted(before.namelist()), sorted(after.namelist()))
                    for name in before.namelist():
                        if name != "extension.vsixmanifest":
                            self.assertEqual(before.read(name), after.read(name), name)
                package.verify_vsix(promoted, result["payload"], version=universal.SPLIT,
                                    pre_release=channel == "preview", display_name="AIRK")
                self.assertEqual(json.loads((root / "out" / "manifest.json").read_text()), result)

    def test_base_promotion_refuses_drift_and_mixed_paths(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            receipt, archive = universal.universal_candidate(root / "ci", commit=COMMIT)
            with self.assertRaisesRegex(ValueError, "source/lock/version"):
                promotion.promote_universal(root / "ci", root / "other", "b" * 40, universal.SPLIT, "preview")
            self.assertFalse((root / "other").exists())
            with self.assertRaisesRegex(ValueError, "requires a split version"):
                promotion.promote_universal(root / "ci", root / "old", COMMIT, "1.8.23", "preview")
            # Bytes changed after the receipt was sealed: refused before any output.
            values = universal.universal_values()
            values["out/extension.js"] = b"fictional tampered host"
            universal.write_vsix(archive, values, universal.vsix_manifest(universal.SPLIT))
            receipt["archive_sha256"] = release.digest(archive)
            (root / "ci" / "manifest.json").write_text(json.dumps(receipt), encoding="utf-8")
            (root / "ci" / "SHA256SUMS").write_text(
                f"{release.digest(archive)}  {archive.name}\n{release.digest(root / 'ci' / 'manifest.json')}  manifest.json\n",
                encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "payload differs|update inventory"):
                promotion.promote_universal(root / "ci", root / "tampered", COMMIT, universal.SPLIT, "preview")
            self.assertFalse((root / "tampered").exists())

    def test_workflow_keeps_publication_manual_and_uses_tested_packages(self):
        workflow = (ROOT / ".github/workflows/github-release.yml").read_text()
        marketplace = (ROOT / ".github/workflows/extension-release.yml").read_text()
        self.assertNotIn("workflow_run:", marketplace)
        self.assertNotIn("  push:", marketplace)
        self.assertIn("default: false", marketplace)
        for command in ("run: cargo fetch", "run: rustup show", "run: npm ci", "run: npm run compile"):
            self.assertNotIn(command, workflow.split("\n  sign:\n", 1)[1])
        self.assertIn("--pinned-producer --source-records", workflow)
        self.assertIn("--source-manifest artifacts/tested-native/manifest.json", workflow)
        self.assertIn("signed_run_id:", marketplace)
        self.assertIn("signed-release-download --record artifacts/signed-producer.json", marketplace)
        self.assertNotIn("scripts/package-extension.py", marketplace)
        self.assertNotIn("run: npm run compile", marketplace)
        self.assertNotIn("scripts/ci-candidates.py download --target", marketplace)
        self.assertNotIn("rehearsal_run_id", marketplace)
        self.assertIn("--output artifacts/release --published-only", marketplace)

    def test_marketplace_verification_can_be_rerun_by_itself(self):
        text = (ROOT / ".github/workflows/extension-release.yml").read_text(encoding="utf-8")
        publish, verify = text.split("\n  publish:\n", 1)[1].split("\n  verify-marketplace:\n", 1)
        self.assertIn("node packages/vscode/scripts/publish.cjs", publish)
        self.assertNotIn("verify-published", publish)
        self.assertIn("needs: [preflight, publish]", verify)
        self.assertIn("needs.publish.result == 'success'", verify)
        self.assertIn("timeout-minutes: 40", verify)
        self.assertIn("permissions:\n      contents: read\n      actions: read\n", verify)
        for forbidden in ("environment:", "azure/login", "id-token:", "publish.cjs", "prepare-pr", "upload-artifact"):
            self.assertNotIn(forbidden, verify)
        steps = [
            "needs.preflight.outputs.signed_producer_artifact",
            "signed-release-download --record artifacts/signed-producer.json",
            "verify-extension-release.py --directory artifacts/release",
            "verify-published --destination marketplace",
        ]
        offsets = [verify.index(step) for step in steps]
        self.assertEqual(offsets, sorted(offsets))
        self.assertIn("--output artifacts/release --published-only", verify)
        self.assertIn('--commit "$AIRK_COMMIT" --version "$AIRK_VERSION" --channel "$AIRK_CHANNEL"', verify)
        self.assertIn("signed_producer_artifact: ${{ steps.signed-producer.outputs.artifact }}", text)
        self.assertNotIn("github.run_attempt", verify)
        preflight = text.split("\n  preflight:\n", 1)[1].split("\n  version-pr:\n", 1)[0]
        warning = preflight.split("- name: Warn when no Marketplace packages were compared", 1)[1].split("\n      - ", 1)[0]
        self.assertIn("inputs.publish && steps.version.outputs.action == 'skip'", warning)
        self.assertIn("This run compared no Marketplace packages.", warning)
        self.assertIn("::warning::", warning)
        self.assertIn("GITHUB_STEP_SUMMARY", warning)
        self.assertIn("needs.preflight.outputs.action == 'publish'", publish.split("runs-on:", 1)[0])

    def test_release_builds_each_package_from_the_one_checked_before_it(self):
        workflow = (ROOT / ".github/workflows/github-release.yml").read_text(encoding="utf-8")
        def job(name, following):
            return workflow.split(f"\n  {name}:\n", 1)[1].split(f"\n  {following}:\n", 1)[0]
        for text, target, order in (
            (job("sign", "package-linux"), "${{ matrix.target }}",
             ["package-standalone-windows.py record", "ci-macos-sign.py --target ${{ matrix.target }} --pair --standalone-installer",
              "package-native.py --target ${{ matrix.target }}", "promote-vsix.py channel", "package-vsix.py --target",
              "package-portable.py --native-dir"]),
            (job("package-linux", "assemble"), "x86_64-unknown-linux-gnu",
             ["ci-candidates.py download --pinned --target x86_64-unknown-linux-gnu", "package-standalone-linux.py --native-dir",
              "promote-vsix.py channel", "package-vsix.py --target", "package-portable.py --native-dir"])):
            with self.subTest(target=target):
                self.assertEqual([text.count(command) for command in order], [1] * len(order))
                positions = [text.index(command) for command in order]
                self.assertEqual(positions, sorted(positions))
                self.assertIn("ci-candidates.py download --pinned --kind vsix --output artifacts/tested-vsix", text)
                vsix = next(line for line in text.splitlines() if "package-vsix.py --target" in line)
                portable = next(line for line in text.splitlines() if "package-portable.py --native-dir" in line)
                for line in (vsix, portable):
                    self.assertIn(f"--native-dir artifacts/native/{target}/publish", line)
                    self.assertIn(f"--installer-dir artifacts/standalone/{target}/publish", line)
                self.assertIn("--vsix artifacts/base-vsix", vsix)
                self.assertIn(f"--output artifacts/extension/{target}", vsix)
                self.assertIn(f"--vsix-dir artifacts/extension/{target}", portable)
                # Every channel gets every package: no packaging step or upload has a condition.
                for step in text.split("\n      - ")[1:]:
                    if "upload-artifact" in step or "package-vsix.py" in step or "package-portable.py" in step:
                        self.assertNotIn("\n        if:", step)
                for kind in ("installer", "vsix", "portable", "source"):
                    self.assertEqual(text.count(f"name: airk-{kind}-{target}-${{{{ needs.preflight.outputs.source_commit }}}}"), 1)
        steps = workflow.split("\n      - ")
        sign, = [text for text in steps if "name: Download and bind the pinned native candidate" in text]
        self.assertIn("scripts/github-release.py source-record --directory artifacts/tested-native", sign)
        assemble = job("assemble", "publish_qualified")
        self.assertLess(assemble.index("ci-candidates.py release-inputs --output artifacts/candidates"),
                        assemble.index("ci-candidates.py download --pinned --kind vsix --output artifacts/candidates"))
        # Only the extension job's build input is platform independent, and no release run renames it.
        uploads = [text for text in steps if "name: airk-vsix-universal-" in text and "upload-artifact" in text]
        self.assertEqual(len(uploads), 1)
        self.assertIn("github.run_attempt", uploads[0])
        self.assertNotIn("airk-signed-vsix-", workflow)
        self.assertNotIn("channel == 'stable'", workflow)
        # The release-assembly TODOs are resolved; scoped ones (signing §9.4, harness row) remain.
        for path in (".github/workflows/github-release.yml", ".github/workflows/extension-release.yml",
                     ".github/workflows/release-tag.yml", ".github/workflows/ci.yml"):
            self.assertNotIn("TODO(split 10.5.2):", (ROOT / path).read_text(encoding="utf-8"), path)
