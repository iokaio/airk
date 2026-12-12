# SPDX-License-Identifier: Apache-2.0
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import ANY, mock_open, patch

spec = importlib.util.spec_from_file_location("ci_plan", Path(__file__).parents[1] / "ci-plan.py")
plan = importlib.util.module_from_spec(spec)
spec.loader.exec_module(plan)


class PlanTests(unittest.TestCase):
    def test_current_native_selection_uses_shipping_features_and_separate_component_compile(self):
        workflow = (Path(__file__).parents[2] / ".github/workflows/ci.yml").read_text(encoding="utf-8")
        regression = next(line for line in workflow.splitlines() if "--name platform-regressions --" in line)
        self.assertIn("-p airk-cli --no-default-features --features local-inference --lib",regression)
        self.assertIn("--profile ci --test-threads 2",regression)
        components = next(line for line in workflow.splitlines() if "--name platform-component-regressions --" in line)
        # Independent owner roster: public re-exports never run dependency-private tests.
        expected = {"airk-host", "airk-endpoint", "airk-inference", "airk-catalog-control",
                    "airk-installer", "airk-supervisor", "airk-frontend", "airk-https", "airk-service"}
        words = components.split()
        self.assertEqual({words[index + 1] for index, word in enumerate(words) if word == "-p"}, expected)
        self.assertIn("--no-default-features --features local-inference --lib", components)
        self.assertIn("--profile ci --test-threads 2", components)
        self.assertIn("cargo nextest run --profile ci -p airk-process --locked", workflow)
        self.assertNotIn("--test explorer_assistance", regression)
        self.assertIn("cargo check -p airk-cli --no-default-features --all-targets --locked --target ${{ matrix.target }}",workflow)
        extended = (Path(__file__).parents[2] / ".github/workflows/qualification.yml").read_text(encoding="utf-8")
        self.assertIn("target: x86_64-unknown-linux-gnu",extended)
        self.assertIn("target: x86_64-pc-windows-msvc",extended)
        self.assertIn("--destination artifacts/qualification/runtime --profile release",extended)
        # Reviewed literals: the same admin check, node pin and model input acquisition as
        # ci.yml, all before native compilation; the split pair's service and CLI images.
        admin = extended.index("run: python scripts/build-admin-assets.py --output artifacts/admin/admin-assets.json")
        acquire = extended.index('python -I -B scripts/model-build-inputs.py fetch --destination target/model-sources')
        model = extended.index("python -I -B scripts/provision-local-model.py --source-directory target/model-sources --destination target/local-vector-model\n")
        build = extended.index("python scripts/build-service-runtime.py")
        self.assertLess(extended.index("actions/setup-node@249970729cb0ef3589644e2896645e5dc5ba9c38"), admin)
        self.assertIn("node-version: '24.15.0'", extended)
        self.assertTrue(admin < acquire < model < build)
        self.assertNotIn("provision-local-model.py --destination target/local-vector-model --download", extended)
        self.assertNotIn("model_inputs_asset_id", extended)
        self.assertIn("target/local-vector-model/minilm-l6-v2-candle-fp16-v1", workflow)
        for os_name, service, cli in (("ubuntu-24.04", "airksvc", "airk"), ("windows-2025", "airksvc.exe", "airk.exe")):
            self.assertIn(f"- os: {os_name}\n", extended)
            self.assertIn(f"executable: {service}\n            airkctl: {cli}\n", extended)
        self.assertNotIn("executable: airk\n", extended)
        self.assertNotIn("executable: airk.exe\n", extended)
        self.assertIn("'--binary', $env:AIRK_BINARY, '--airkctl', $env:AIRK_CLI", extended)
        for script in ("check-publication-faults.py", "check-transformer-model.py"):
            self.assertIn(f"python scripts/{script} --binary artifacts/qualification/runtime/${{{{ matrix.executable }}}} "
                          "--airkctl artifacts/qualification/runtime/${{ matrix.airkctl }}", extended)

    def test_split_build_order_universal_vsix_and_airkctl_checks(self):
        workflow = (Path(__file__).parents[2] / ".github/workflows/ci.yml").read_text(encoding="utf-8")
        extension = workflow.split("\n  extension:\n", 1)[1].split("\n  native-build:\n", 1)[0]
        build = workflow.split("\n  native-build:\n", 1)[1].split("\n  native:\n", 1)[0]
        validation = workflow.split("\n  native:\n", 1)[1].split("\n  container:\n", 1)[0]
        # The universal VSIX is built from the extension's own outputs, without native bytes.
        self.assertIn('run: python scripts/package-extension.py --channel "$AIRK_CHANNEL"', extension)
        self.assertIn("name: airk-vsix-universal-${{ github.sha }}-${{ github.run_id }}-${{ github.run_attempt }}", extension)
        self.assertIn("path: artifacts/extension/universal/publish/", extension)
        self.assertNotIn("download-artifact", extension)
        self.assertNotIn("--target", extension)
        self.assertNotIn("package-extension.py", validation)
        self.assertNotIn("airk-vsix-${{ matrix.target }}", workflow)
        # Admin bundle check before any native compilation and before the runtime build.
        admin = build.index("run: python scripts/build-admin-assets.py --output artifacts/admin/admin-assets.json")
        self.assertLess(build.index("actions/setup-node@"), admin)
        for later in ("cargo nextest", "cargo check", "cargo clippy", "build-service-runtime.py"):
            self.assertLess(admin, build.index(later), later)
        self.assertIn("cargo nextest run --profile ci -p airkctl --locked --target ${{ matrix.target }}", build)
        self.assertIn("cargo tree --locked -p airkctl", build)
        self.assertIn("grep -Ex 'candle-.*|safetensors|tokenizers|tract-.*'", build)
        self.assertIn("cargo clippy -p airkctl --all-targets --locked --target ${{ matrix.target }} -- -D warnings", build)

    def test_docs_and_extension_content(self):
        self.assertFalse(any(plan.classify(["docs/a.md", "README.md"], "pull_request").values()))
        self.assertEqual(plan.classify(["packages/vscode/README.md"], "pull_request"),
                         dict(native=False, container=False, extension=True, contracts=False))

    def test_unknown_deleted_and_renamed_code_requires_full_validation(self):
        for paths in (["Cargo.lock"], ["new-file"], ["crates/old.rs", "docs/new.md"],
                      [".github/workflows/ci.yml"], ["Dockerfile"], [], ["scripts/package-native.py"]):
            with self.subTest(paths=paths):
                self.assertTrue(all(plan.classify(paths, "pull_request").values()))

    def test_shared_admin_contract_inputs_check_both_consumers_and_container(self):
        for source in ("packages/vscode/src/adminUiContract.ts", "packages/vscode/src/uiPilotContract.ts", "packages/vscode/src/generated/i2.ts"):
            with self.subTest(source=source):
                self.assertEqual(plan.classify([source], "pull_request"),
                                 dict(native=True, container=True, extension=True, contracts=True))

    def test_admin_bundle_inputs_rebuild_the_service_but_not_the_vsix(self):
        admin = dict(native=True, container=True, extension=False, contracts=True)
        for paths in (["packages/admin/src/main.tsx"], ["packages/admin/package-lock.json"],
                      ["packages/admin/build.mjs"], ["packages/admin/README.md"],
                      ["crates/airk-cli/admin-assets/manifest.json"],
                      # A rebuilt bundle deletes the old hashed name and adds the new one.
                      ["crates/airk-cli/admin-assets/app.d9071619.js", "crates/airk-cli/admin-assets/app.0123abcd.js"],
                      ["packages/admin/src/app.css", "docs/a.md"]):
            with self.subTest(paths=paths):
                self.assertEqual(plan.classify(paths, "pull_request"), admin)

    def test_split_inputs_outside_the_admin_bundle_fail_closed(self):
        for paths in (["crates/airkctl/src/main.rs"], ["crates/airkctl/Cargo.toml"],
                      ["packages/contracts-gen/generate.mjs"], ["packages/ui/src/view.ts"],
                      ["fixtures/split/receipts/vsix_universal.json"], ["scripts/build-admin-assets.py"],
                      ["scripts/split_receipts.py"], ["scripts/signing-identity.json"],
                      ["installers/windows/airk-service.iss"], ["packages/unknown/file.ts"],
                      ["crates/airk-cli/admin-assets-old/app.js"],
                      # A move out of the admin package into an unknown location.
                      ["packages/admin/src/view.tsx", "packages/shared/view.tsx"]):
            with self.subTest(paths=paths):
                self.assertTrue(all(plan.classify(paths, "pull_request").values()))

    def test_extension_only_changes_keep_the_current_native_adapter_policy(self):
        self.assertEqual(plan.classify(["packages/vscode/src/airkctl/index.ts"], "pull_request"),
                         dict(native=True, container=False, extension=True, contracts=False))
        # Moving code between the extension and the admin shell needs both products.
        self.assertTrue(all(plan.classify(["packages/vscode/src/view.ts", "packages/admin/src/view.tsx"],
                                          "pull_request").values()))

    def test_non_pr_events_select_all_check_families(self):
        for event in ("push", "workflow_dispatch", "workflow_call"):
            self.assertTrue(all(plan.classify(["docs/a.md"], event).values()))

    def test_typescript_requires_real_adapter(self):
        self.assertTrue(plan.classify(["packages/vscode/src/native.ts"], "pull_request")["native"])

    def test_emitted_canary_and_full_plans_match_required_job_results(self):
        canary_targets = ["x86_64-unknown-linux-gnu", "x86_64-pc-windows-msvc", "aarch64-apple-darwin"]
        full_targets = [*canary_targets, "x86_64-apple-darwin"]
        canary_checks = {"native-build": True, "native": False, "container": True, "extension": True, "contracts": True}
        full_checks = {**canary_checks, "native": True}
        canary_results = {"plan": "success", "quick": "success", "native-build": "success", "native": "skipped",
                          "container": "success", "extension": "success", "contracts": "success"}
        full_results = {**canary_results, "native": "success"}
        for event, qualification, file, full, targets, checks, results in (
                ("pull_request", "false", "ci.yml", "false", canary_targets, canary_checks, canary_results),
                ("workflow_dispatch", "false", "ci.yml", "false", canary_targets, canary_checks, canary_results),
                ("workflow_dispatch", "true", "ci.yml", "true", full_targets, full_checks, full_results),
                ("push", "false", "ci.yml", "true", full_targets, full_checks, full_results),
                ("workflow_call", "false", "github-release.yml", "true", full_targets, full_checks, full_results),
                ("workflow_dispatch", "false", "github-release.yml", "true", full_targets, full_checks, full_results)):
            with self.subTest(event=event, qualification=qualification, caller=file):
                environ = {"GITHUB_EVENT_NAME": event, "AIRK_QUALIFICATION": qualification,
                           "GITHUB_REPOSITORY": "iokaio/airk",
                           "GITHUB_WORKFLOW_REF": f"iokaio/airk/.github/workflows/{file}@refs/heads/main",
                           "GITHUB_EVENT_PATH": "event.json", "GITHUB_OUTPUT": "output"}
                payload = {"pull_request": {"base": {"sha": "a" * 40}, "head": {"sha": "b" * 40}}}
                with patch.dict(plan.os.environ, environ, clear=True), patch("sys.argv", ["ci-plan.py", "plan"]), \
                        patch.object(plan.Path, "read_text", return_value=json.dumps(payload)), \
                        patch.object(plan.subprocess, "check_output", return_value=b"Cargo.lock\0"), \
                        patch.object(plan, "open", mock_open(), create=True) as output, \
                        patch.object(plan, "try_promotion") as promotion:
                    plan.main()
                promotion.assert_not_called()
                writes = "".join(call.args[0] for call in output().write.call_args_list)
                emitted = dict(line.split("=", 1) for line in writes.splitlines())
                self.assertEqual(emitted["full"], full)
                self.assertEqual(emitted["promoted"], "false")
                self.assertEqual([row["target"] for row in json.loads(emitted["native_matrix"])["include"]], targets)
                self.assertEqual(json.loads(emitted["plan"]), checks)
                self.assertEqual(emitted["native-build"], "true")
                self.assertEqual(emitted["native"], full)
                plan.require_results(json.loads(emitted["plan"]), results)
                for wrong in ("failure", "cancelled", "skipped"):
                    with self.assertRaises(ValueError):
                        plan.require_results(checks, {**results, "native-build": wrong})
                with self.assertRaises(ValueError):
                    plan.require_results(checks, {**results, "native": "skipped" if full == "true" else "success"})

    def test_intel_canary_is_a_manual_intel_only_canary(self):
        # Owner decision, 12 December 2026: one manual run of only the macOS Intel canary.
        self.assertTrue(plan.intel_canary("workflow_dispatch", False, True))
        self.assertFalse(plan.intel_canary("workflow_dispatch", True, True), "qualification already covers Intel")
        self.assertFalse(plan.intel_canary("workflow_dispatch", False, False))
        for event in ("pull_request", "push", "workflow_call"):
            self.assertFalse(plan.intel_canary(event, False, True), event)
        self.assertEqual(plan.MAIN_TARGETS, ("x86_64-apple-darwin",))
        self.assertEqual(plan.job_plan(plan.promoted_plan(), False),
                         {"native": False, "native-build": True, "container": False, "extension": False, "contracts": False})
        self.assertEqual([row["os"] for row in plan.native_matrix(plan.MAIN_TARGETS)["include"]], ["macos-15-large"])

    def test_gate_accepts_only_the_exact_planned_results(self):
        selected = {"native-build": False, "native": False, "contracts": False, "extension": False, "container": False}
        results = {"plan": "success", "quick": "success", "native-build": "skipped", "native": "skipped",
                   "contracts": "skipped", "extension": "skipped", "container": "skipped"}
        plan.require_results(selected, results)
        for name in results:
            for wrong in ("failure", "cancelled", "unexpected"):
                with self.subTest(name=name, wrong=wrong), self.assertRaises(ValueError):
                    plan.require_results(selected, {**results, name: wrong})
        full = dict.fromkeys(selected, True)
        with self.assertRaises(ValueError):
            plan.require_results(full, results)

    def test_required_gate_preserves_pr_and_feature_refs_and_skips_only_main_cancellation(self):
        workflow = (Path(__file__).parents[2] / ".github/workflows/ci.yml").read_text(encoding="utf-8")
        required = workflow.split("\n  required:\n", 1)[1]
        condition = next(line.strip() for line in required.splitlines() if line.startswith("    if:"))
        # A skipped required job can satisfy branch protection. Preserve the
        # original always() behavior for PRs, even when their work is canceled.
        self.assertEqual(condition,
                         "if: ${{ always() && (github.event_name == 'pull_request' || github.ref != 'refs/heads/main' || !cancelled()) }}")
        self.assertIn("needs: [plan, quick, contracts, extension, native-build, native, container]", required)
        self.assertIn("run: python scripts/ci-plan.py gate", required)
        self.assertNotIn("continue-on-error", required)
        protected_event = condition.split("github.event_name == '", 1)[1].split("'", 1)[0]
        cancellation_ref = condition.split("github.ref != '", 1)[1].split("'", 1)[0]
        results = {"plan": "success", "quick": "success", "native-build": "success", "native": "success",
                   "container": "skipped", "extension": "skipped", "contracts": "skipped"}
        for event, ref, cancelled, native, runs, accepts in (
                ("pull_request", "refs/pull/54/merge", True, "cancelled", True, False),
                ("pull_request", "refs/pull/54/merge", True, "failure", True, False),
                ("pull_request", "refs/pull/54/merge", False, "failure", True, False),
                ("pull_request", "refs/pull/54/merge", False, "success", True, True),
                ("push", "refs/heads/main", True, "cancelled", False, False),
                ("push", "refs/heads/main", False, "cancelled", True, False),
                ("push", "refs/heads/main", False, "failure", True, False),
                ("push", "refs/heads/main", False, "success", True, True),
                ("workflow_dispatch", "refs/heads/main", True, "cancelled", False, False),
                ("workflow_dispatch", "refs/heads/feature", True, "cancelled", True, False),
                ("workflow_dispatch", "refs/heads/feature", False, "success", True, True)):
            with self.subTest(event=event, ref=ref, cancelled=cancelled, native=native), \
                    patch.object(plan, "require_results", wraps=plan.require_results) as gate:
                should_run = event == protected_event or ref != cancellation_ref or not cancelled
                self.assertEqual(should_run, runs)
                if should_run:
                    observed = {**results, "native": native}
                    if accepts:
                        gate(plan.job_plan(plan.promoted_plan(), True), observed)
                    else:
                        with self.assertRaises(ValueError):
                            gate(plan.job_plan(plan.promoted_plan(), True), observed)
                    gate.assert_called_once()
                else:
                    gate.assert_not_called()

    def test_promoted_gate_still_rejects_interrupted_missing_and_failed_work(self):
        selected = plan.job_plan(plan.promoted_plan(), True)
        results = {"plan": "success", "quick": "success", "native-build": "success", "native": "success",
                   "container": "skipped", "extension": "skipped", "contracts": "skipped"}
        for name in ("plan", "quick", "native-build", "native"):
            for wrong in ("failure", "cancelled", "skipped", "", None):
                with self.subTest(name=name, wrong=wrong), self.assertRaises(ValueError):
                    plan.require_results(selected, {**results, name: wrong})
        for name in results:
            missing = {key: value for key, value in results.items() if key != name}
            with self.subTest(missing=name), self.assertRaises(ValueError):
                plan.require_results(selected, missing)
        with self.assertRaises(ValueError):
            plan.require_results(selected, {**results, "unexpected_job": "success"})

    def test_manually_invoked_gate_never_accepts_cancelled_native_as_success(self):
        selected = {"native-build": True, "native": True, "container": True, "extension": True, "contracts": True}
        results = {"plan": "success", "quick": "success", "native-build": "success", "native": "cancelled",
                   "container": "success", "extension": "success", "contracts": "success"}
        needs = {name: {"result": result} for name, result in results.items()}
        needs["plan"]["outputs"] = {"plan": json.dumps(selected)}
        with patch.dict(plan.os.environ, {"AIRK_NEEDS": json.dumps(needs)}, clear=True), \
                patch("sys.argv", ["ci-plan.py", "gate"]), \
                self.assertRaisesRegex(ValueError, "Required check results differ"):
            plan.main()

    def test_native_matrix_gates_three_hosts_on_prs_and_intel_only_after_promotion(self):
        targets = lambda *args: [row["target"] for row in plan.native_matrix(plan.native_targets(*args))["include"]]
        every = ["x86_64-unknown-linux-gnu", "x86_64-pc-windows-msvc", "aarch64-apple-darwin", "x86_64-apple-darwin"]
        self.assertEqual(targets("pull_request", False), ["x86_64-unknown-linux-gnu", "x86_64-pc-windows-msvc", "aarch64-apple-darwin"])
        self.assertEqual(targets("push", True), ["x86_64-apple-darwin"])
        self.assertEqual(targets("push", False), every)
        self.assertEqual(targets("workflow_dispatch", False), ["x86_64-unknown-linux-gnu", "x86_64-pc-windows-msvc", "aarch64-apple-darwin"],
                         "manual canaries omit Intel")
        self.assertEqual(targets("workflow_dispatch", False, True), every)
        self.assertEqual(targets("workflow_call", False), every)
        self.assertEqual(targets("pull_request", False, True), every, "qualification always covers all hosts")
        self.assertEqual(plan.NATIVE_ROWS[3]["timeout_minutes"], 120)
        with self.assertRaises(ValueError):
            plan.native_matrix(("unknown-target",))

    def test_native_rows_name_the_service_and_cli_images_of_each_split_pair(self):
        # Reviewed literals: harness steps pass `executable` (airksvc, the service) and
        # `airkctl` (the airk CLI) from the restored runtime directory.
        expected = {
            "x86_64-unknown-linux-gnu": ("airksvc", "airk"),
            "x86_64-pc-windows-msvc": ("airksvc.exe", "airk.exe"),
            "aarch64-apple-darwin": ("AIRK.app/Contents/MacOS/airksvc", "AIRK.app/Contents/MacOS/airk"),
            "x86_64-apple-darwin": ("AIRK.app/Contents/MacOS/airksvc", "AIRK.app/Contents/MacOS/airk"),
        }
        self.assertEqual({row["target"]: (row["executable"], row["airkctl"]) for row in plan.NATIVE_ROWS}, expected)
        for row in plan.native_matrix(plan.native_targets("pull_request", False))["include"]:
            self.assertEqual((row["executable"], row["airkctl"]), expected[row["target"]])
        # The packaging owner agrees with the reviewed table (no derived expectation).
        specification = importlib.util.spec_from_file_location("ci_plan_split_receipts", Path(__file__).parents[1] / "split_receipts.py")
        receipts = importlib.util.module_from_spec(specification)
        specification.loader.exec_module(receipts)
        for target, images in expected.items():
            named = receipts.IMAGES[receipts.platform_of(target)[0]]
            self.assertEqual((named["airk"], named["airkctl"]), images)

    def test_native_rows_use_the_approved_runners_and_keep_qualified_test_limits(self):
        # Reviewed runner labels and compiler/test limits (decisions 101 and 103).
        expected = {
            "x86_64-unknown-linux-gnu": ("airk-linux-8", 4, 4),
            "x86_64-pc-windows-msvc": ("airk-windows-8", 4, 4),
            "aarch64-apple-darwin": ("macos-15-xlarge", 4, 2),
            "x86_64-apple-darwin": ("macos-15-large", 4, 4),
        }
        self.assertEqual({row["target"]: (row["os"], row["cargo_jobs"], row["test_threads"])
                          for row in plan.NATIVE_ROWS}, expected)
        emitted = plan.native_matrix(plan.native_targets("workflow_dispatch", False, True))["include"]
        self.assertEqual({row["target"]: row["os"] for row in emitted},
                         {target: values[0] for target, values in expected.items()})

    @staticmethod
    def job_runners(workflow):
        """Each job's literal `runs-on` value; reusable-workflow jobs have none."""
        runners, job = {}, None
        for line in workflow.split("\njobs:\n", 1)[1].splitlines():
            if line.startswith("  ") and not line.startswith("   ") and line.endswith(":"):
                job = line.strip()[:-1]
            elif line.startswith("    runs-on: "):
                runners[job] = line[len("    runs-on: "):]
        return runners

    def test_billed_runners_serve_only_the_native_container_and_signing_jobs(self):
        # Decisions 101 and 103 cover native CI, the container and release signing.
        workflows = Path(__file__).parents[2] / ".github/workflows"
        standard, matrix = "ubuntu-24.04", "${{ matrix.os }}"
        ci = (workflows / "ci.yml").read_text(encoding="utf-8")
        self.assertEqual(self.job_runners(ci), {
            "plan": standard, "quick": standard, "contracts": matrix, "extension": standard,
            "native-build": matrix, "native": matrix, "container": "airk-linux-8", "required": standard})
        contracts = ci.split("\n  contracts:\n", 1)[1].split("\n  extension:\n", 1)[0]
        self.assertIn("        os: [ubuntu-24.04, windows-2025, macos-15, macos-15-intel]\n", contracts)
        for job in ("native-build", "native"):
            block = ci.split(f"\n  {job}:\n", 1)[1].split("\n    steps:\n", 1)[0]
            self.assertIn("      matrix: ${{ fromJSON(needs.plan.outputs.native_matrix) }}\n", block, job)
        release = (workflows / "github-release.yml").read_text(encoding="utf-8")
        self.assertEqual(self.job_runners(release), {
            "validate": standard, "preflight": standard, "version-pr": standard, "sign": matrix,
            "package-linux": standard, "assemble": standard, "publish": standard, "publish_qualified": standard})
        sign = release.split("\n  sign:\n", 1)[1].split("\n    runs-on:", 1)[0]
        rows = [tuple(part.split(": ", 1)[1] for part in entry.splitlines()[:3])
                for entry in sign.split("          - ")[1:]]
        self.assertEqual(rows, [("airk-windows-8", "x86_64-pc-windows-msvc", "native-signing"),
                                ("macos-15-xlarge", "aarch64-apple-darwin", "macos-signing"),
                                ("macos-15-large", "x86_64-apple-darwin", "macos-signing")])
        # No other workflow names a runner outside the four free standard labels.
        free = {"ubuntu-24.04", "windows-2025", "macos-15", "macos-15-intel"}
        others = sorted(path for path in workflows.glob("*.yml") if path.name not in ("ci.yml", "github-release.yml"))
        self.assertEqual([path.name for path in others],
                         ["dco.yml", "dependency-audit.yml", "downloads.yml", "extension-release.yml",
                          "macos-signing.yml", "qualification.yml", "release-tag.yml"])
        for path in others:
            named = set()
            for line in path.read_text(encoding="utf-8").splitlines():
                text = line.split(" #", 1)[0].strip()
                if text.startswith("runs-on: "):
                    named.add(text[len("runs-on: "):])
                elif text.startswith("- os: "):
                    named.add(text[len("- os: "):])
            with self.subTest(workflow=path.name):
                self.assertTrue(named, "a workflow without a runner is unexpected")
                self.assertLessEqual(named - {matrix}, free)
        # actionlint accepts the two custom organization runner names.
        config = (workflows.parent / "actionlint.yaml").read_text(encoding="utf-8")
        labels = config.split("\nself-hosted-runner:\n  labels:\n", 1)[1].splitlines()
        self.assertEqual(labels, ["    - airk-linux-8", "    - airk-windows-8"])

    def test_canary_builds_once_and_checks_the_release_runtime_on_each_platform(self):
        # PRs and ordinary manual runs do one release build per selected platform,
        # three checks of its binaries and the container smoke. They skip Rust
        # suites and Clippy. Debug suites run locally on Windows, Linux (WSL) and
        # Mac Neo before each release PR (CONTRIBUTING.md, Before a release PR).
        # Qualification, main pushes and workflow_call keep the full steps.
        workflow = (Path(__file__).parents[2] / ".github/workflows/ci.yml").read_text(encoding="utf-8")
        build = workflow.split("\n  native-build:\n", 1)[1].split("\n  native:\n", 1)[0]
        steps = build.split("\n      - ")[1:]
        before_build = [
            "uses: actions/checkout",
            "uses: actions/setup-python",
        ]
        after_platform_setup = [
            "Install pinned compiler and checks",
            "Restore dependency compiler cache",
            "uses: actions/setup-node",
            "Check the locked admin bundle before the native build",
            "Record runner capacity before native compilation",
            "Prepare pinned bundled model build inputs",
            "Build pinned native candidate",
            "Set up Python for the runtime canary",
            "Prepare runtime canary diagnostics",
            "Installed process roles and client lifetime",
            "Real embedded model indexing and vector retrieval",
            "Abrupt process termination preserves a coherent published revision",
            "Summarize build phase durations and slow tests",
        ]
        platform_conditions = {
            "${{ runner.os == 'Windows' && steps.resume.outputs.restored != 'true' }}": "Windows",
            "${{ runner.os == 'Linux' && steps.resume.outputs.restored != 'true' }}": "Linux",
        }
        for platform, target, setup, service, cli in (
                ("Linux", "x86_64-unknown-linux-gnu", ["Prepare private Linux native test paths"], "airksvc", "airk"),
                ("Windows", "x86_64-pc-windows-msvc", ["Prepare private Windows native test paths"], "airksvc.exe", "airk.exe"),
                ("macOS", "aarch64-apple-darwin", [], "AIRK.app/Contents/MacOS/airksvc", "AIRK.app/Contents/MacOS/airk")):
            with self.subTest(platform=platform):
                selected = {}
                for step in steps:
                    lines = step.splitlines()
                    condition = next((line.removeprefix("        if: ") for line in lines
                                      if line.startswith("        if: ")), "")
                    if ("needs.plan.outputs.full == 'true'" in condition or condition in (
                            "${{ steps.resume.outputs.restored != 'true' && inputs.qualification }}", "failure()")):
                        continue
                    if condition in platform_conditions:
                        if platform_conditions[condition] != platform:
                            continue
                    else:
                        self.assertIn(condition, ("", "steps.resume.outputs.restored != 'true'",
                                                  "${{ !inputs.fresh_build && steps.resume.outputs.restored != 'true' }}",
                                                  "needs.plan.outputs.full == 'false'", "always()"))
                    name = lines[0].removeprefix("name: ").split("@", 1)[0]
                    self.assertNotIn(name, selected)
                    command = next((line.removeprefix("        run: ") for line in lines
                                    if line.startswith("        run: ")), "")
                    selected[name] = (command.replace("${{ matrix.target }}", target)
                                      .replace("${{ matrix.executable }}", service)
                                      .replace("${{ matrix.airkctl }}", cli))
                self.assertEqual(list(selected), before_build + setup + after_platform_setup)
                runtime = f"artifacts/runtime/{target}"
                pair = f"--binary {runtime}/{service} --airkctl {runtime}/{cli}"
                self.assertEqual(selected["Build pinned native candidate"],
                                 "python scripts/ci-metrics.py run --name release-runtime -- "
                                 f"python scripts/build-service-runtime.py --profile release --destination {runtime} "
                                 "${{ runner.os == 'Windows' && '--diagnose-publish' || '' }}")
                self.assertEqual(list(selected.values())[-4:-1], [
                    f"python scripts/check-service-install.py --runtime {runtime} --preserve-pair-metadata",
                    f"python scripts/check-transformer-model.py {pair} --preserve-pair-metadata",
                    f"python scripts/check-publication-faults.py {pair} --preserve-pair-metadata "
                    "--attempts 1 --output artifacts/ci/publication-faults.json",
                ])

    def test_native_build_steps_select_the_platform_by_runner_os_not_by_label(self):
        # This workflow must select platform behavior by runner.os.
        workflow = (Path(__file__).parents[2] / ".github/workflows/ci.yml").read_text(encoding="utf-8")
        for comparison in ("matrix.os ==", "matrix.os !=", "(matrix.os", "matrix.os,"):
            self.assertNotIn(comparison, workflow)
        build = workflow.split("\n  native-build:\n", 1)[1].split("\n  native:\n", 1)[0]
        conditions, step = {}, None
        for line in build.split("\n    steps:\n", 1)[1].splitlines():
            text = line.strip()
            if line.startswith("      - "):
                step = text[len("- name: "):] if text.startswith("- name: ") else None
            elif text.startswith("if: ") and step is not None:
                conditions[step] = text[len("if: "):]
        full = "${{ needs.plan.outputs.full == 'true' && steps.resume.outputs.restored != 'true' }}"
        focused = ("${{ needs.plan.outputs.full == 'true' && steps.resume.outputs.restored != 'true' "
                   "&& runner.os != 'Linux' && !inputs.qualification }}")
        workspace = ("${{ needs.plan.outputs.full == 'true' && steps.resume.outputs.restored != 'true' "
                     "&& (runner.os == 'Linux' || inputs.qualification) }}")
        validate = workflow.split("\n  native:\n", 1)[1].split("\n  container:\n", 1)[0]
        self.assertIn("needs.plan.outputs.native-build == 'true'", build)
        self.assertIn("needs.plan.outputs.native == 'true' && needs.native-build.result == 'success'", validate)
        for name, condition in {
                "Prepare private Windows native test paths": "${{ runner.os == 'Windows' && steps.resume.outputs.restored != 'true' }}",
                "Prepare private Linux native test paths": "${{ runner.os == 'Linux' && steps.resume.outputs.restored != 'true' }}",
                "Clippy for the airk CLI on hosts without workspace Clippy": focused,
                "Native platform ownership and retrieval regressions": focused,
                "Extracted native component regressions": focused,
                "Clippy for this native platform": workspace,
                "Reuse a successful build from this exact run when rerunning validation":
                    "${{ needs.plan.outputs.full == 'true' && !inputs.fresh_build }}",
                "Install pinned process-isolated test runner": full,
                "Verify native child ownership before workspace qualification": full,
                "Compile the separate lightweight CLI component configuration": full,
                "Prove the airkctl CLI carries no inference dependency": full,
                "airkctl unit and contract tests": full,
                "Compile workspace tests": workspace,
                "Run isolated workspace tests": workspace,
                "Run documentation tests": workspace,
                "Kernel real-model cache and incremental-work regressions":
                    "${{ steps.resume.outputs.restored != 'true' && inputs.qualification }}",
                "Build pinned native candidate": "steps.resume.outputs.restored != 'true'",
                "Seal the exact runtime handoff": full,
                "Retain build output for validation and same-run reruns": full,
                "Retain build timing evidence even on failure":
                    "${{ always() && needs.plan.outputs.full == 'true' }}"}.items():
            with self.subTest(step=name):
                self.assertEqual(conditions.get(name), condition)

    def test_hosted_windows_excludes_only_the_untrusted_junction_fixture(self):
        root = Path(__file__).parents[2]
        workflow = (root / ".github/workflows/ci.yml").read_text(encoding="utf-8")
        fixture = "setup_role::shortcuts::tests::windows_alias_probe_skips_a_real_untrusted_junction_on_path"
        expected_filter = f"AIRK_HOSTED_WINDOWS_TEST_FILTER: 'not (package(airk-service) & test(={fixture}))'"
        declared_filters = [
            line.strip() for line in workflow.splitlines()
            if line.strip().startswith("AIRK_HOSTED_WINDOWS_TEST_FILTER:")
        ]
        self.assertEqual(declared_filters, [expected_filter])
        expected_condition = (
            "-E '${{ runner.os == 'Windows' && runner.environment == 'github-hosted' "
            "&& env.AIRK_HOSTED_WINDOWS_TEST_FILTER || 'all()' }}'"
        )
        selected_steps = [
            line for line in workflow.splitlines() if "env.AIRK_HOSTED_WINDOWS_TEST_FILTER" in line
        ]
        self.assertEqual(len(selected_steps), 2)
        for step, line in zip(("platform-component-regressions", "test-execution"), selected_steps):
            self.assertIn(f"--name {step} -- cargo nextest run", line)
            self.assertTrue(line.endswith(expected_condition), line)
        local_profile = (root / ".config/nextest.toml").read_text(encoding="utf-8")
        self.assertNotIn(fixture, local_profile)

    def test_windows_ci_runs_only_tests_whose_fixture_its_build_provides(self):
        # On Windows an owned service needs the private I4 installed pair, a debug
        # test-i4-fixture build that hosted CI does not produce. Windows therefore leaves out
        # the pdf_worker and combined_reads binaries, and three named tests are ignored in a
        # Windows build without the fixture. Full CI still runs them on macOS in this
        # focused step and on Linux in the workspace run. Reviewed literals throughout.
        root = Path(__file__).parents[2]
        workflow = (root / ".github/workflows/ci.yml").read_text(encoding="utf-8")
        build = workflow.split("\n  native-build:\n", 1)[1].split("\n  native:\n", 1)[0]
        regression = next(line for line in build.splitlines() if "--name platform-regressions --" in line)
        self.assertIn(" --lib --test native_read_retry --test legacy_native "
                      "${{ runner.os != 'Windows' && '--test pdf_worker --test combined_reads' || '' }} "
                      "--test unix_guardian --test native_worker_storage --locked ", regression)
        for binary in ("pdf_worker", "combined_reads", "native_read_retry", "legacy_native",
                       "unix_guardian", "native_worker_storage"):
            self.assertEqual(regression.count(f"--test {binary}"), 1, binary)
        self.assertEqual(regression.count("runner.os"), 1, "one Windows-only omission, nothing else")
        # Linux covers the same binaries through the complete workspace selection.
        self.assertIn("cargo nextest run --profile ci --workspace --all-features --locked --target ${{ matrix.target }} "
                      "${{ inputs.qualification && '--ignore-default-filter' || '' }}", build)
        # The fixture's own gate, and its exact complement on each test that needs it.
        common = (root / "crates/airk-cli/tests/common/mod.rs").read_text(encoding="utf-8")
        self.assertIn('    #[cfg(not(all(debug_assertions, feature = "test-i4-fixture")))]\n    {\n'
                      '        let _ = owner;\n'
                      '        anyhow::bail!("owned HTTP service requires a debug test-i4-fixture build")\n', common)
        attribute = ('#[test]\n#[cfg_attr(\n'
                     '    all(windows, not(all(debug_assertions, feature = "test-i4-fixture"))),\n'
                     '    ignore = "Windows needs the debug test-i4-fixture build; Linux and macOS CI run this"\n'
                     ')]\nfn ')
        expected = {
            "legacy_native.rs": ["explicit_old_derived_cleanup_uses_actual_cli_and_keeps_originals_and_settings",
                                 "legacy_review_never_executes_the_selected_old_binary_or_creates_project_state"],
            "native_read_retry.rs": ["publication_retries_keep_exact_cursor_revision_and_retained_bytes"],
        }
        for name, tests in expected.items():
            source = (root / "crates/airk-cli/tests" / name).read_text(encoding="utf-8")
            with self.subTest(source=name):
                self.assertEqual([part.split("(", 1)[0] for part in source.split(attribute)[1:]], tests)
                self.assertEqual(source.count("cfg_attr("), len(tests), "no other conditional ignore")

    def test_dependency_toolchain_and_ci_changes_rebuild_every_target_on_main(self):
        for paths in ([], ["Cargo.lock"], ["crates/airk-core/Cargo.toml"], ["rust-toolchain.toml"], [".cargo/config.toml"],
                      ["Dockerfile"], ["scripts/ci-prune-target.py"], [".github/workflows/ci.yml"], [".config/nextest.toml"],
                      ["crates/airk-core/src/lib.rs", "Cargo.lock"]):
            with self.subTest(paths=paths):
                self.assertTrue(plan.requires_full_main(paths))
        for paths in (["crates/airk-core/src/lib.rs"], ["docs/a.md"], ["packages/vscode/src/native.ts", "scripts/ci-plan.py"]):
            with self.subTest(paths=paths):
                self.assertFalse(plan.requires_full_main(paths))

    def test_promoted_main_requires_only_the_intel_native_job(self):
        promoted = plan.job_plan(plan.promoted_plan(), True)
        plan.require_results(promoted, {"plan": "success", "quick": "success", "native-build": "success", "native": "success",
                                        "container": "skipped", "extension": "skipped", "contracts": "skipped"})
        with self.assertRaises(ValueError):
            plan.require_results(promoted, {"plan": "success", "quick": "success", "native-build": "success", "native": "skipped",
                                            "container": "skipped", "extension": "skipped", "contracts": "skipped"})

    def run_push_plan(self, diff, promote=True):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root / "event.json").write_text(json.dumps({"before": "b" * 40, "after": "a" * 40}), encoding="utf-8")
            environment = {"GITHUB_EVENT_NAME": "push", "GITHUB_REF": "refs/heads/main", "GITHUB_SHA": "a" * 40,
                           "GITHUB_EVENT_PATH": str(root / "event.json"), "GITHUB_OUTPUT": str(root / "output")}
            def check_output(command, *args, **kwargs):
                if command[:2] == ["git", "diff"]:
                    if isinstance(diff, Exception):
                        raise diff
                    return "\0".join(diff).encode()
                raise AssertionError(command)
            with patch.dict(plan.os.environ, environment), patch("sys.argv", ["ci-plan.py", "plan", "--promotion", str(root / "promotion")]), \
                    patch.object(plan.subprocess, "check_output", side_effect=check_output), \
                    patch.object(plan, "try_promotion", return_value=promote) as attempted:
                plan.main()
            outputs = dict(line.split("=", 1) for line in (root / "output").read_text(encoding="utf-8").splitlines())
            return outputs, attempted

    def test_push_plans_promote_code_changes_and_rebuild_everything_otherwise(self):
        outputs, attempted = self.run_push_plan(["crates/airk-core/src/lib.rs"])
        attempted.assert_called_once()
        self.assertEqual((outputs["promoted"], json.loads(outputs["plan"])), ("true", plan.job_plan(plan.promoted_plan(), True)))
        self.assertEqual([row["target"] for row in json.loads(outputs["native_matrix"])["include"]], list(plan.MAIN_TARGETS))
        for diff in (["Cargo.lock"], plan.subprocess.CalledProcessError(128, ["git", "diff"])):
            with self.subTest(diff=diff):
                outputs, attempted = self.run_push_plan(diff)
                attempted.assert_not_called()
                self.assertEqual(outputs["promoted"], "false")
                self.assertTrue(all(json.loads(outputs["plan"]).values()))
                self.assertEqual(len(json.loads(outputs["native_matrix"])["include"]), 4)
        outputs, _ = self.run_push_plan(["crates/airk-core/src/lib.rs"], promote=False)
        self.assertEqual((outputs["promoted"], len(json.loads(outputs["native_matrix"])["include"])), ("false", 4))

    def test_any_promotion_doubt_falls_back_to_the_complete_build(self):
        commit = "a" * 40
        def checkout(command, text):
            return commit if command[-1] == "HEAD" else "c" * 40
        for failure in (ValueError("tree differs"), RuntimeError("API unavailable"), KeyError("artifacts")):
            with self.subTest(failure=failure), tempfile.TemporaryDirectory() as temporary, \
                    patch.object(plan.subprocess, "check_output", side_effect=checkout), \
                    patch.object(plan, "candidates") as module:
                module.return_value.promote.side_effect = failure
                self.assertFalse(plan.try_promotion(commit, Path(temporary) / "promotion"))
                self.assertFalse((Path(temporary) / "promotion").exists())
        with tempfile.TemporaryDirectory() as temporary, \
                patch.object(plan.subprocess, "check_output", side_effect=lambda command, text: "b" * 40), \
                patch.object(plan, "candidates") as module:
            self.assertFalse(plan.try_promotion(commit, Path(temporary) / "promotion"), "another checkout never promotes")
            module.return_value.promote.assert_not_called()
        record = dict(schema="airk-ci-promotion/1", pull_request=5, producer=dict(run_id="777"))
        with tempfile.TemporaryDirectory() as temporary, \
                patch.object(plan.subprocess, "check_output", side_effect=checkout), \
                patch.object(plan, "candidates") as module:
            module.return_value.promote.return_value = record
            self.assertTrue(plan.try_promotion(commit, Path(temporary) / "promotion"))
            self.assertEqual(json.loads((Path(temporary) / "promotion/promotion.json").read_text(encoding="utf-8")), record)

    def test_promotion_selects_the_checked_in_versions_producer_catalog(self):
        # Promotion binds the current checked-in version and refuses a pre-split checkout.
        commit = "a" * 40
        real = plan.candidates()
        for checked_in in ("1.8.24", "1.8.23"):
            with self.subTest(version=checked_in), tempfile.TemporaryDirectory() as temporary, \
                    patch.object(plan.subprocess, "check_output",
                                 side_effect=lambda command, text: commit if command[-1] == "HEAD" else "c" * 40), \
                    patch.object(plan, "candidates") as module:
                module.return_value.checkout_version.return_value = checked_in
                module.return_value.catalog_args.side_effect = real.catalog_args
                module.return_value.promote.return_value = dict(pull_request=5, producer=dict(run_id="777"))
                output = Path(temporary) / "promotion"
                if checked_in == "1.8.23":
                    self.assertFalse(plan.try_promotion(commit, output))
                    module.return_value.promote.assert_not_called()
                    self.assertFalse(output.exists())
                else:
                    self.assertTrue(plan.try_promotion(commit, output))
                    module.return_value.promote.assert_called_once_with(commit, "c" * 40, ANY, version=checked_in)


if __name__ == "__main__":
    unittest.main()
