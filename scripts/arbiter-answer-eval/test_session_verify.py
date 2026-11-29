# SPDX-License-Identifier: Apache-2.0
"""Unit regressions and optional checked Windows model-free fail/edit/pass smoke."""
import argparse
import json
from pathlib import Path
import subprocess
import sys
import unittest
from unittest.mock import patch

import agent_cost_run as runner
import session_verify as verify


class VerificationTest(unittest.TestCase):
    def test_cross_package_validation_rejects_before_reserving_a_process_slot(self):
        server = verify.Server.__new__(verify.Server)
        server.session = server.work = server.records = Path.cwd()
        server.guarded, server.calls = True, 0
        server.data = {"kind": "cargo-test", "runtime": "cargo", "packages": ["core", "store"]}
        with patch.object(verify, "guard") as guard, patch.object(subprocess, "Popen") as launch:
            with self.assertRaisesRegex(ValueError, "Run one project or package a call"):
                server.execute({"selectors": ["core", "store"]})
            guard.assert_not_called()
            launch.assert_not_called()
        self.assertEqual(server.calls, 0)

    def test_unpinned_incomplete_process_slots_stay_unresolved(self):
        pending = {"incomplete_calls": ["1"]}
        root = Path.cwd() / "Heron-part2-r4-product-b" / "munarium-G4.small-map.r1"
        self.assertEqual(verify.unresolved_calls(root.with_name("other"), pending), ["1"])
        with patch.object(Path, "read_bytes", return_value=b"unrelated evidence"):
            self.assertEqual(verify.unresolved_calls(root, pending), ["1"])
        self.assertEqual(verify.unresolved_calls(root, {"incomplete_calls": ["1", "2"]}), ["1", "2"])

    def test_selector_validation(self):
        module = "clients/python/tests/test_sse.py"
        profile = {"kind": "pytest", "modules": [module]}
        self.assertEqual(verify.selection(profile, {}), [module])
        self.assertEqual(verify.selection(profile, {"selectors": [module+"::test_one[ok]"]}), [module+"::test_one[ok]"])
        for bad in ("-q", "../other.py", module+"::test[x/y]", module+"::test_one;cmd"):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                verify.selection(profile, {"selectors": [bad]})
        with self.assertRaises(ValueError):
            verify.selection(profile, {"argv": ["other"]})

    def test_build_kinds_accept_listed_units_and_name_filters_only(self):
        # Expected values are literals, not read from the tool's own tables.
        dotnet = {"kind": "dotnet-test", "projects": ["src/Tests/Unit.csproj", "src/Other/Other.Tests.csproj"]}
        self.assertEqual(verify.selection(dotnet, {}), ["src/Tests/Unit.csproj", "src/Other/Other.Tests.csproj"])
        self.assertEqual(verify.selection(dotnet, {"selectors": ["src/Tests/Unit.csproj::Namespace.Class.Method"]}),
                         ["src/Tests/Unit.csproj::Namespace.Class.Method"])
        for bad in ("src/Tests/Missing.csproj", "src/Tests/Unit.csproj::A|B", "src/Tests/Unit.csproj::a b",
                    "src/Tests/Unit.csproj::--help", "--help", "../Unit.csproj"):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                verify.selection(dotnet, {"selectors": [bad]})
        cargo = {"kind": "cargo-test", "packages": ["munarium-server", "api_types"]}
        self.assertEqual(verify.selection(cargo, {"selectors": ["api_types::reports::parses_window"]}),
                         ["api_types::reports::parses_window"])
        for bad in ("other", "api_types::-- --nocapture", "api_types::a b", "api_types::--exact"):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                verify.selection(cargo, {"selectors": [bad]})

    def test_exact_visible_methods_cannot_expand_to_the_whole_project(self):
        project = "src/Tests/Unit.csproj"
        method = project + "::App.UnitTests.RoundTrip"
        scoped = {"kind": "dotnet-test", "projects": [project], "allowed_selectors": [method]}
        self.assertEqual(verify.selection(scoped, {}), [method])
        self.assertEqual(verify.selection(scoped, {"selectors": [method]}), [method])
        for selector in (project, project + "::RoundTrip", project + "::App.OtherTests.RoundTrip"):
            with self.subTest(selector=selector), self.assertRaises(ValueError):
                verify.selection(scoped, {"selectors": [selector]})

    def test_windows_xunit_uses_original_test_assembly(self):
        # Read a source project rather than running any framework or compiler.
        from unittest.mock import Mock, patch
        project = Mock()
        project.is_file.return_value = True
        xml = '<Project><ItemGroup><PackageReference Include="xunit.runner.visualstudio"/></ItemGroup></Project>'
        with patch.object(verify.ET, "parse", return_value=verify.ET.ElementTree(verify.ET.fromstring(xml))):
            self.assertEqual(verify.dotnet_run_settings(project, False, True),
                             ["--", "RunConfiguration.TreatNoTestsAsError=true", "xUnit.ShadowCopy=false"])
            self.assertEqual(verify.dotnet_run_settings(project, True, False),
                             ["--", "RunConfiguration.TreatNoTestsAsError=true"])
        with patch.object(verify.ET, "parse", return_value=verify.ET.ElementTree(verify.ET.fromstring("<Project/>"))):
            self.assertEqual(verify.dotnet_run_settings(project, False, True), [])

    def test_build_profiles_are_validated(self):
        import tempfile
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            dotnet, cargo, other = root / "dotnet.exe", root / "cargo.exe", root / "python.exe"
            for runtime in (dotnet, cargo, other):
                runtime.write_bytes(b"")
            target = root / "target"
            target.mkdir()

            def load(data):
                path = root / "profile.json"
                path.write_text(json.dumps(data), encoding="utf-8")
                return verify.profile(path)

            good = load({"kind": "dotnet-test", "runtime": str(dotnet), "projects": ["a/B.Tests.csproj"], "timeout": 600})
            self.assertEqual(good["timeout"], 600)
            self.assertEqual(load({"kind": "cargo-test", "runtime": str(cargo), "packages": ["api_types"],
                                   "manifest": "server/Cargo.toml"})["target_dir"], "session")
            with_env = load({"kind": "dotnet-test", "runtime": str(dotnet), "projects": ["a/B.Tests.csproj"],
                             "env": {"EXAMPLE_TEST_DATABASE": "Host=127.0.0.1;Port=5"}})
            self.assertEqual(with_env["env"], {"EXAMPLE_TEST_DATABASE": "Host=127.0.0.1;Port=5"})
            for bad_env in ({"PATH": "x"}, {"lower": "x"}, {"CARGO_HOME": "x"}, {"GOOD_NAME": 5}, {"NUGET_PACKAGES": "x"}):
                with self.subTest(env=bad_env), self.assertRaises(ValueError):
                    load({"kind": "dotnet-test", "runtime": str(dotnet), "projects": ["a/B.Tests.csproj"], "env": bad_env})
            for bad in ({"kind": "dotnet-test", "runtime": str(other), "projects": ["a/B.csproj"]},
                        {"kind": "dotnet-test", "runtime": str(dotnet), "projects": []},
                        {"kind": "dotnet-test", "runtime": str(dotnet), "projects": ["../B.csproj"]},
                        {"kind": "dotnet-test", "runtime": str(dotnet), "projects": ["a/B.csproj"], "timeout": 901},
                        {"kind": "cargo-test", "runtime": str(cargo), "packages": ["a b"]},
                        {"kind": "cargo-test", "runtime": str(cargo), "packages": ["a"], "target_dir": str(target)},
                        {"kind": "cargo-test", "runtime": str(cargo), "packages": ["a"], "features": ["bad feature"]},
                        {"kind": "cargo-test", "runtime": str(cargo), "packages": ["a"], "manifest": "../Cargo.toml"}):
                with self.subTest(bad=bad), self.assertRaises(ValueError):
                    load(bad)

    def test_access_is_identical_across_arms(self):
        for arm in ("tool", "live", "plain"):
            argv = runner.command("claude", "m", arm, Path("config.json"), 8, product=arm != "plain", verification=True)
            for opt in ("--tools", "--allowedTools"):
                self.assertIn(verify.NAME, argv[argv.index(opt)+1].split(","))
            self.assertIn("Bash", argv[argv.index("--disallowedTools")+1].split(","))
            self.assertIn("run_tests", argv[argv.index("--system-prompt")+1])

    def test_no_verification_preserves_previous_modes(self):
        argv = runner.command("claude", "m", "plain", Path("config.json"), 8)
        self.assertNotIn(verify.NAME, argv[argv.index("--tools")+1])
        self.assertEqual(argv[argv.index("--system-prompt")+1], runner.SYSTEM_PROMPT)


def checked_edit(session, path, contents):
    cmd = ["pwsh", "-NoProfile", "-File", str(verify.HERE/"checked_cost_fixture.ps1"), "-Session", str(session)]
    frame = json.dumps({"tool_input": {"file_path": str(path)}}).encode()
    subprocess.run(cmd + ["-Mode", "BeforeTool"], input=frame, check=True)
    path.write_text(contents, encoding="utf-8")
    subprocess.run(cmd + ["-Mode", "AfterTool"], input=frame, check=True)


def smoke(session, kind, runtime):
    # Caller pre-creates a checked empty session/work and its verification receipt directory.
    before = len(list((session/"verification").glob("*/result.json")))
    work = session/"work"
    if kind == "pytest":
        module = "clients/python/tests/test_offline.py"
        data = {"kind":kind, "modules":[module], "runtime":str(runtime)}
        editable = work/"clients/python/src/example.py"
        checked_edit(session, work/module, "from example import size\ndef test_size():\n    assert size() == 2\n")
        wrong, right = "def size():\n    return 1\n", "def size():\n    return 2\n"
        narrow = module+"::test_size"
    else:
        data = {"kind":kind, "module":"pro/src/WritingForgePro-ui/src/utils/example.ts", "export":"example", "runtime":str(runtime),
                "cases":[{"name":"empty","args":["",""],"expected":[]}, {"name":"same","args":["x","x"],"expected":[]}]}
        editable = work/data["module"]
        wrong, right = ("export function example(a: string,b: string) { return [a]; }",
                        "export function example(a: string,b: string) { return []; }")
        narrow = "empty"
    profile_path = session/"verification-profile.json"
    profile_path.write_text(json.dumps(data),encoding="utf-8")
    checked_edit(session, editable, wrong)
    def run(args):
        req = [{"jsonrpc":"2.0","id":1,"method":"tools/list"},
               {"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"run_tests","arguments":args}}]
        process = subprocess.run([sys.executable,"-B",str(verify.HERE/"session_verify.py"),"--session",str(session),
                                  "--profile",str(profile_path)], input=b"".join((json.dumps(r)+"\n").encode() for r in req),
                                 capture_output=True, timeout=180)
        if process.returncode:
            raise RuntimeError(process.stderr.decode(errors="replace"))
        listed, result = [json.loads(line)["result"] for line in process.stdout.splitlines()]
        assert listed["tools"][0]["name"]=="run_tests"
        return result
    failed = run({"selectors":[narrow]})
    print(failed["content"][0]["text"][-3000:])
    assert failed["isError"] and "1 failed" in failed["content"][0]["text"]
    checked_edit(session,editable,right)
    passed = run({})
    print(passed["content"][0]["text"][-3000:])
    assert not passed["isError"] and "passed" in passed["content"][0]["text"]
    denied = run({"selectors":["--help"]})
    assert denied["isError"] and len(list((session/"verification").glob("*/result.json"))) == before + 2


if __name__ == "__main__":
    if "--smoke" in sys.argv:
        p=argparse.ArgumentParser()
        p.add_argument("--smoke", required=True, type=Path)
        p.add_argument("--kind", required=True, choices=("pytest","node-cases"))
        p.add_argument("--runtime", required=True, type=Path)
        a=p.parse_args()
        smoke(a.smoke, a.kind, a.runtime)
    else:
        unittest.main()