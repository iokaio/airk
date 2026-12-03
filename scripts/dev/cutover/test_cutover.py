# SPDX-License-Identifier: Apache-2.0
"""Protect the mechanical boundary between executable roles and stable identities."""

import unittest

from cutover import exclusion, generated, inspect_generated, plan_file


class CutoverRules(unittest.TestCase):
    def test_client_manifest_preserves_package_and_switches_output_once(self):
        path = "crates/airkctl/Cargo.toml"
        original = (
            b'[package]\r\nname = "airkctl"\r\n\r\n'
            b'[[bin]]\r\nname = "airkctl"\r\npath = "src/main.rs"\r\n'
        )
        expected = original.replace(b'[[bin]]\r\nname = "airkctl"', b'[[bin]]\r\nname = "airk"')
        after, _, problems = plan_file(path, original)
        self.assertEqual([], problems)
        self.assertEqual(expected, after)
        again, _, problems = plan_file(path, after)
        self.assertEqual([], problems)
        self.assertEqual(after, again)

    def test_service_and_client_test_selectors_keep_distinct_roles(self):
        service = "crates/airk-cli/tests/common/probe.rs"
        client = "crates/airkctl/tests/probe.rs"
        base = b'let binary = env!("CARGO_BIN_EXE_airk");\n'
        old_client = b'let binary = env!("CARGO_BIN_EXE_airkctl");\n'
        expected = b'let binary = env!("CARGO_BIN_EXE_airksvc");\n'
        self.assertEqual(expected, plan_file(service, base)[0])
        self.assertEqual([], plan_file(service, expected)[2])
        self.assertEqual(base, plan_file(client, old_client)[0])
        self.assertEqual([], plan_file(client, base)[2])

    def test_test_selector_never_changes_another_binary(self):
        path = "crates/airk-cli/tests/helper.rs"
        original = b'let helper = env!("CARGO_BIN_EXE_airk-embed");'
        self.assertEqual(original, plan_file(path, original)[0])

    def test_new_launcher_paths_are_reported_by_line(self):
        path = "scripts/future-runner.py"
        original = b'# comment\nclient = "airkctl"\n'
        after, _, problems = plan_file(path, original)
        self.assertEqual(original, after)
        self.assertEqual([{"line": 2, "token": "airkctl", "reason": "Unclassified content"}], problems)

    def test_digest_fields_and_packages_remain_stable(self):
        original = b'cargo build -p airkctl\n{"airkctl_sha256":"x","airk_sha256":"y"}\n'
        after, _, problems = plan_file("scripts/fixture.py", original)
        self.assertEqual(original, after)
        self.assertEqual([], problems)

    def test_history_exclusions_have_explicit_reasons(self):
        for path in (
            "docs/Bearing/FAILURE.md",
            "docs/Workbench-v2/decisions.md",
            "docs/Workbench-v2/ledger.md",
            "docs/Workbench-v2/analysis/frozen.md",
        ):
            with self.subTest(path=path):
                self.assertTrue(exclusion(path))
        self.assertIsNone(exclusion("docs/Workbench-v2/rename-plan.md"))
        self.assertTrue(exclusion("fixtures/split/i4/i4_cases.json"))
        self.assertIsNone(exclusion("fixtures/split/i4/i4_records_2.json"))

    def test_installer_rules_keep_service_and_client_roles_distinct(self):
        old = b"source=service\\airk.exe client=bin\\airkctl.exe"
        current = b"source=service\\airksvc.exe client=bin\\airk.exe"
        windows = "installers/windows/airk-service.iss"
        self.assertEqual(current, plan_file(windows, old)[0])
        self.assertEqual((current, []), (plan_file(windows, current)[0], plan_file(windows, current)[2]))
        self.assertEqual(old, plan_file("installers/windows/airk.iss", old)[0])

    def test_internal_identities_are_stable_beside_visible_argv(self):
        before = (b'use airkctl::cli;\nfn run_airkctl_fixture() {\n'
                  b'    Cargo::arg("-p").arg("airkctl");\n'
                  b'    let airkctl = build_client();\n'
                  b'    Command::new("airkctl.exe").arg("help");\n'
                  b'    println!("Run airkctl service status");\n}\n')
        after, counts, refusals = plan_file("crates/example/src/lib.rs", before)
        self.assertEqual([], refusals)
        self.assertEqual(before.replace(b'airkctl.exe', b'airk.exe').replace(b'airkctl service', b'airk service'), after)
        self.assertGreaterEqual(counts["identity: unchanged"], 3)
        self.assertEqual(after, plan_file("crates/example/src/lib.rs", after)[0])

    def test_unqualified_process_basename_still_refuses(self):
        _, _, refusals = plan_file("crates/example/src/main.rs", b'Command::new("airk");')
        self.assertEqual("Executable context needs a reviewed client or service role", refusals[0]["reason"])

    def test_bin_selector_requires_a_role_owner(self):
        commands = b'cargo build -p airk-cli --bin airk -p airkctl --bin airkctl\n'
        result, _, problems = plan_file("docs/build.md", commands)
        self.assertEqual(b'cargo build -p airk-cli --bin airksvc -p airkctl --bin airk\n', result)
        self.assertEqual([], problems)
        _, _, unknown = plan_file("docs/build.md", b'cargo build --bin airk\n')
        self.assertEqual("airk", unknown[0]["token"])

    def test_process_roster_keeps_the_rust_function_name(self):
        original = (b'("crates/airk-installer/src/manual_start.rs", "airkctl"):\n'
                    b'    "starts the installed airkctl executable"\n')
        after, counts, refusals = plan_file("scripts/check-self-spawn.py", original)
        self.assertEqual([], refusals)
        self.assertEqual(original.replace(b"airkctl executable", b"airk executable"), after)
        self.assertGreaterEqual(counts["identity: unchanged"], 1)

    def test_live_outputs_and_fixtures_are_audited(self):
        for path in (
            "crates/airk-cli/admin-assets/app.js",
            "crates/airk-mcp/src/help/content.json",
            "fixtures/split/ui_pilot/help_native.json",
        ):
            with self.subTest(path=path):
                self.assertIsNone(exclusion(path))
                self.assertTrue(generated(path))
                content = b'"Run airkctl usage report"'
                edited, _, refusals = inspect_generated(path, content)
                self.assertEqual(content, edited)
                self.assertTrue(refusals)
        for path in (
            "crates/airkctl/tests/fixtures/dotnet-test/example.json",
            "crates/airk-core/src/install_record/payload_inventory/tests.rs",
            "scripts/dev/cutover/rules.py",
        ):
            self.assertIsNone(exclusion(path))

    def test_generated_bundle_reports_physical_lines_and_preserves_module_paths(self):
        path = "crates/airk-cli/admin-assets/app.js"
        content = b'airkctl usage report\nconst s="line\\nUse bin/airkctl.exe";import "./airkctl/verify";'
        edited, _, refusals = inspect_generated(path, content)
        self.assertEqual(content, edited)
        self.assertEqual([1, 2], [item["line"] for item in refusals])

    def test_multiline_rust_strings_are_visible(self):
        for content in (
            b'let s = "Line one.\nOther operations are available through airkctl.";',
            b'let s = r##"Line one.\nOther operations are available through airkctl."##;',
        ):
            edited, _, issues = plan_file("crates/example/src/help.rs", content)
            self.assertEqual(content.replace(b"airkctl", b"airk"), edited)
            self.assertEqual([], issues)

    def test_jsx_text_and_usage_commands_are_visible(self):
        content = b"<p>Add it with airkctl.</p><code>airkctl usage report</code>"
        edited, _, issues = plan_file("packages/example/src/view.tsx", content)
        self.assertEqual(content.replace(b"airkctl", b"airk"), edited)
        self.assertEqual([], issues)

    def test_wire_identity_does_not_cover_string_arrays_or_match_patterns(self):
        for path, content in (
            ("scripts/future.py", b'images = ["airk", "airkctl"]'),
            ("crates/example/src/hook.rs", b'matches!(name, "airkctl" | "airk.exe" | "rk")'),
        ):
            with self.subTest(path=path):
                _, _, issues = plan_file(path, content)
                self.assertIn("airkctl", [row["token"] for row in issues])

    def test_long_cli_heading_anchor_is_an_executable_reference(self):
        content = b"[Configure](#airkctl-usage-configure)"
        edited, _, issues = plan_file("docs/example.md", content)
        self.assertEqual(b"[Configure](#airk-usage-configure)", edited)
        self.assertEqual([], issues)

    def test_private_service_role_does_not_keep_the_old_service_bare_name(self):
        content = b'argv = ["airk", "__airk_role", "service-login-current"]'
        edited, _, issues = plan_file("scripts/future.py", content)
        self.assertEqual(content.replace(b'"airk"', b'"airksvc"'), edited)
        self.assertEqual([], issues)

    def test_mac_login_role_and_path_require_the_service_image(self):
        path = "crates/airk-installer/src/service_manager.rs"
        source = b'let main = bundle.join("Contents/MacOS/airk");'
        edited, _, issues = plan_file(path, source)
        self.assertEqual(b'let main = bundle.join("Contents/MacOS/airksvc");', edited)
        self.assertEqual([], issues)
        objc = b'@[@"airk", @"__airk_role", @"service-login-current"]'
        edited, _, issues = plan_file("crates/example/service.m", objc)
        self.assertEqual(objc.replace(b'"airk"', b'"airksvc"'), edited)
        self.assertEqual([], issues)

    def test_scoring_signing_fixture_keeps_distinct_service_and_client_images(self):
        cases = (
            (
                "crates/airk-service/src/scoring_qualification/producer/artifacts.rs",
                b'"airk.exe":service.sha256,"airkctl.exe":client.sha256',
                b'"airksvc.exe":service.sha256,"airk.exe":client.sha256',
            ),
            (
                "scripts/workbench-scoring/test_signing_transfer.py",
                b'names = ("airk.exe", "airkctl.exe")',
                b'names = ("airksvc.exe", "airk.exe")',
            ),
        )
        for path, before, expected in cases:
            with self.subTest(path=path):
                after, _, refusals = plan_file(path, before)
                self.assertEqual((expected, []), (after, refusals))
                self.assertEqual(after, plan_file(path, after)[0])

    def test_cli_diagnostic_prefix_is_distinct_from_wire_discriminator(self):
        content = b'let output = "airkctl: missing argument"; let code = "airkctl_error";'
        expected = b'let output = "airk: missing argument"; let code = "airkctl_error";'
        after, _, refusals = plan_file("crates/airkctl/src/cli/tests.rs", content)
        self.assertEqual((expected, []), (after, refusals))

    def test_posix_fixture_documentation_names_the_current_client(self):
        path = "crates/airkctl/tests/README.md"
        before = b'python3 -B workbench_console_posix.py <path-to-airkctl>'
        after, _, refusals = plan_file(path, before)
        self.assertEqual(b'python3 -B workbench_console_posix.py <path-to-airk>', after)
        self.assertEqual([], refusals)

    def test_cli_map_preserves_explicit_predecessor_side(self):
        path = "docs/Workbench-v2/cli-map.md"
        content = b'| After \x60airkctl\x60 | After \x60airk\x60 | Change |'
        after, _, refusals = plan_file(path, content)
        self.assertEqual(content, after)
        self.assertEqual([], refusals)

    def test_binary_fixtures_need_an_explicit_disposition(self):
        original = b"\0airk.exe\r\n"
        after, _, problems = plan_file("fixtures/new.bin", original)
        self.assertEqual(original, after)
        self.assertEqual([{"reason": "Matching binary data needs review"}], problems)


if __name__ == "__main__":
    unittest.main()
