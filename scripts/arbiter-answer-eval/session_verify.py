# SPDX-License-Identifier: Apache-2.0
"""Model-callable, session-scoped verification for the end-to-end experiment.

Four profile kinds. ``pytest`` and ``node-cases`` run one repository's public
checks inside a tight offline worker. ``dotnet-test`` and ``cargo-test``
(added 28 November 2026 for the agent study, ``docs/history/campaigns/arbiter/agent-needs-sessions.md``)
run a repository's own .NET or Rust tests: the acting agent picks among the
profile's listed projects or packages and may add a test-name filter, and never
supplies command text. Those two kinds build and run the edited checkout's code
under the launching account, as a developer's own test run would; they are not
a sandbox.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import threading
import time
import xml.etree.ElementTree as ET

import common
import mcp_wrapper

HERE = Path(__file__).resolve().parent
NAME = "mcp__verification__run_tests"
RAW_LIMIT = 2 * 1024 * 1024
DISPLAY_LIMIT = 48 * 1024
TIMEOUT = 120
MAX_TIMEOUT = 900
PROJECT = re.compile(r"(?:[A-Za-z0-9_-][A-Za-z0-9_.-]*/)*[A-Za-z0-9_-][A-Za-z0-9_.-]*\.csproj")
PACKAGE = re.compile(r"[A-Za-z0-9_-]+")
MANIFEST = re.compile(r"(?:[A-Za-z0-9_-][A-Za-z0-9_.-]*/)*Cargo\.toml")
DOTNET_FILTER = re.compile(r"[A-Za-z_][A-Za-z0-9_.]*")
CARGO_FILTER = re.compile(r"[A-Za-z_][A-Za-z0-9_:]*")
BUILD_KINDS = ("dotnet-test", "cargo-test")
# A profile's author (never the acting agent) may pass settings a repository's tests need, such as the
# address of its own local test database. Names that steer the tool chain itself are refused.
ENV_NAME = re.compile(r"[A-Z][A-Z0-9_]{2,63}")
RESERVED_ENV = frozenset({"PATH", "TEMP", "TMP", "TMPDIR", "USERPROFILE", "APPDATA", "LOCALAPPDATA", "SYSTEMROOT", "WINDIR",
                          "COMSPEC", "NUGET_PACKAGES", "CARGO_HOME", "RUSTUP_HOME", "RUSTUP_TOOLCHAIN", "DOTNET_ROOT",
                          "RUSTFLAGS", "RUSTC", "RUSTC_WRAPPER", "CARGO_TARGET_DIR", "MSBUILDDISABLENODEREUSE",
                          "DOTNET_CLI_USE_MSBUILD_SERVER"})
# What a compiler and test host need from the launching environment. No secrets are named here.
BUILD_ENV = ("USERPROFILE", "HOMEDRIVE", "HOMEPATH", "APPDATA", "LOCALAPPDATA", "ProgramData", "ProgramFiles",
             "ProgramFiles(x86)", "ProgramW6432", "CommonProgramFiles", "CommonProgramFiles(x86)", "PATHEXT",
             "NUMBER_OF_PROCESSORS", "PROCESSOR_ARCHITECTURE", "OS", "DOTNET_ROOT", "NUGET_PACKAGES",
             "CARGO_HOME", "RUSTUP_HOME", "RUSTUP_TOOLCHAIN", "VSINSTALLDIR", "VCINSTALLDIR")
NODE_MODULE = re.compile(r"pro/src/WritingForgePro-ui/src/(?:[A-Za-z0-9_-]+/)*[A-Za-z0-9_-]+\.ts")


def profile(path):
    data = common.read_json(path)
    executable = Path(data["runtime"]).resolve(strict=True)
    if not executable.is_file():
        raise ValueError("Verification runtime must be a file")
    if data["kind"] == "pytest":
        if executable.name.lower() not in ("python.exe", "python", "python3") or not data.get("modules"):
            raise ValueError("Provide the tested Python runtime and public pytest modules")
        for module in data["modules"]:
            if not re.fullmatch(r"clients/python/tests/(?:[A-Za-z0-9_]+/)*test_[A-Za-z0-9_]+\.py", module):
                raise ValueError(f"Invalid public pytest module: {module}")
    elif data["kind"] == "node-cases":
        if executable.name.lower() not in ("node.exe", "node") or not NODE_MODULE.fullmatch(data.get("module", "")) or not re.fullmatch(r"[A-Za-z_$][A-Za-z0-9_$]*", data.get("export", "")):
            raise ValueError("Invalid Bookbuilder verification runtime, module or export")
        cases = data["cases"]
        if not isinstance(cases, list) or not cases:
            raise ValueError("Provide public Node contract examples")
        for case in cases:
            if not isinstance(case["name"], str) or not case["name"].strip() or not isinstance(case["args"], list) or "expected" not in case:
                raise ValueError("Invalid public Node case")
        if len({c["name"] for c in cases}) != len(cases):
            raise ValueError("Public Node cases must have distinct names")
    elif data["kind"] == "dotnet-test":
        projects = data.get("projects")
        if executable.name.lower() not in ("dotnet.exe", "dotnet") or not isinstance(projects, list) or not projects:
            raise ValueError("Provide the dotnet runtime and the listed test projects")
        if any(not isinstance(item, str) or not PROJECT.fullmatch(item) for item in projects) or len(set(projects)) != len(projects):
            raise ValueError("Invalid or repeated test project")
    elif data["kind"] == "cargo-test":
        packages = data.get("packages")
        if executable.name.lower() not in ("cargo.exe", "cargo") or not isinstance(packages, list) or not packages:
            raise ValueError("Provide the cargo runtime and the listed packages")
        if any(not isinstance(item, str) or not PACKAGE.fullmatch(item) for item in packages) or len(set(packages)) != len(packages):
            raise ValueError("Invalid or repeated package")
        if not MANIFEST.fullmatch(data.get("manifest", "Cargo.toml")):
            raise ValueError("Invalid workspace manifest path")
        features = data.get("features", [])
        if not isinstance(features, list) or len(features) > 8 or any(
                not isinstance(item, str) or not PACKAGE.fullmatch(item) for item in features):
            raise ValueError("features must be up to 8 plain Cargo feature names")
        # The build folder belongs to one checkout. Cargo names a workspace package by its path inside
        # the workspace, so two copies of a repository sharing a folder look identical to it, and a
        # copy whose files are older than the last build runs the other copy's binary.
        if data.get("target_dir", "session") != "session":
            raise ValueError('target_dir must be "session": each checkout builds in its own folder')
        data = dict(data, target_dir="session")
    else:
        raise ValueError("Unknown verification profile")
    if "allowed_selectors" in data:
        allowed = data["allowed_selectors"]
        if data["kind"] != "dotnet-test" or not isinstance(allowed, list) or not allowed:
            raise ValueError("allowed_selectors requires a nonempty list of exact .NET test selectors")
        selection(data, {"selectors": allowed})
        if any("::" not in item for item in allowed) or len({item.partition("::")[0] for item in allowed}) != 1:
            raise ValueError("List exact .NET test methods from one project")
    extra = data.get("env", {})
    if extra and data["kind"] not in BUILD_KINDS:
        raise ValueError("Only the build kinds take profile environment settings")
    if not isinstance(extra, dict) or len(extra) > 8 or any(
            not isinstance(name, str) or not ENV_NAME.fullmatch(name) or name in RESERVED_ENV
            or not isinstance(value, str) or len(value) > 1024 or chr(0) in value for name, value in extra.items()):
        raise ValueError("Profile env must be up to 8 upper-case names with string values, none reserved")
    limit = data.get("timeout", TIMEOUT)
    if not isinstance(limit, int) or isinstance(limit, bool) or not 1 <= limit <= MAX_TIMEOUT:
        raise ValueError(f"timeout must be 1 to {MAX_TIMEOUT} seconds")
    return dict(data, runtime=str(executable), timeout=limit)


def selection(data, args):
    if not isinstance(args, dict) or set(args) - {"selectors"}:
        raise ValueError("Expected an optional selectors array")
    selected = args.get("selectors", [])
    if not isinstance(selected, list) or len(selected) > 32 or any(not isinstance(s, str) or len(s) > 512 for s in selected):
        raise ValueError("Choose up to 32 public selectors")
    if len(set(selected)) != len(selected):
        raise ValueError("Repeated selector")
    if data["kind"] == "pytest":
        for item in selected:
            module, sep, node = item.partition("::")
            if module not in data["modules"] or (sep and not re.fullmatch(r"(?:[A-Za-z_]\w*::)*[A-Za-z_]\w*(?:\[[^\x00-\x1f\\/:\]]+\])?", node)):
                raise ValueError(f"Select a listed module or exact pytest node: {item}")
        return selected or list(data["modules"])
    if data["kind"] in BUILD_KINDS:
        units = data["projects"] if data["kind"] == "dotnet-test" else data["packages"]
        pattern = DOTNET_FILTER if data["kind"] == "dotnet-test" else CARGO_FILTER
        for item in selected:
            unit, sep, name = item.partition("::")
            if unit not in units or (sep and not pattern.fullmatch(name)):
                raise ValueError(f"Select a listed {'project' if data['kind'] == 'dotnet-test' else 'package'}, "
                                 f"optionally followed by :: and a test name: {item}")
        if "allowed_selectors" in data:
            allowed = data["allowed_selectors"]
            if any(item not in allowed for item in selected):
                raise ValueError("Choose only test methods listed in this profile")
            return selected or list(allowed)
        return selected or list(units)
    names = [case["name"] for case in data["cases"]]
    if any(x not in names for x in selected):
        raise ValueError("Select a listed public contract case")
    return selected or names


def dotnet_run_settings(project, exact, windows):
    settings = ["RunConfiguration.TreatNoTestsAsError=true"] if exact else []
    if windows and project.is_file():
        try:
            references = ET.parse(project).getroot().iterfind(".//{*}PackageReference")
            xunit = any(ref.get("Include", "").casefold() == "xunit.runner.visualstudio" for ref in references)
        except ET.ParseError:
            xunit = False  # Let the normal build report the malformed project.
        if xunit:
            # The checkout is already isolated. The .NET Framework adapter otherwise builds a
            # second shadow path under the verifier's long private TEMP and discovers zero tests.
            return ["--", "RunConfiguration.TreatNoTestsAsError=true", "xUnit.ShadowCopy=false"]
    return ["--", *settings] if settings else []


def unresolved_calls(folder, verification):
    """Return outstanding process slots after verifying the original G4 input rejection."""
    pending = verification.get("incomplete_calls", [])
    if (pending != ["1"] or folder is None or folder.name != "munarium-G4.small-map.r1"
            or folder.parent.name != "Heron-part2-r4-product-b"):
        return pending
    # Original stream 346/364 binds the two-package request to the pre-launch validation error.
    # The immutable terminal receipt lists three real runs; all three must also survive on disk.
    pinned = {
        "session.json": "51db16ad5f64c5460b674c67299dc8da52b1e36bc6e15d63a0fa6288a7d842f4",
        "stream.jsonl": "d074230259b30907f3aa72f8beafd42dd6da9af91a8d27447f999582dfce1a52",
    }
    for name, digest in pinned.items():
        if hashlib.sha256((folder / name).read_bytes()).hexdigest() != digest:
            return pending
    if verification != json.loads((folder / "session.json").read_bytes()).get("verification"):
        return pending
    calls = folder / "verification"
    if ({p.name for p in calls.iterdir()} != {"1", "2", "3", "4"}
            or {p.relative_to(calls / "1").as_posix() for p in (calls / "1").rglob("*")} != {"tmp"}
            or not (calls / "1" / "tmp").is_dir()):
        return pending
    for number, run in enumerate(verification["runs"], 2):
        path = calls / str(number)
        if (json.loads((path / "result.json").read_bytes()) != run
                or hashlib.sha256((path / "output.log").read_bytes()).hexdigest() != run["sha256"]):
            return pending
    return []


def guard(mode, session, number=None, *, output_root=None):
    argv = ["pwsh", "-NoProfile", "-File", str(HERE / "checked_cost_fixture.ps1"),
            "-Mode", mode, "-Session", str(session)]
    if number is not None:
        argv += ["-Call", str(number)]
    if output_root is not None:
        argv += ["-OutputRoot", str(output_root)]
    subprocess.run(argv, stdin=subprocess.DEVNULL, stdout=sys.stderr, check=True)


class Server:
    def __init__(self, session, data, guarded=True):
        # ``guarded=False`` is for offline task checks (``study_task_check.py``): no acting agent, so the
        # checked-session procedure around each call is skipped and the call's record folder is made here.
        self.session, self.data, self.guarded = session.resolve(strict=True), data, guarded
        self.work = self.session / "work"
        if Path(data["runtime"]).resolve().is_relative_to(self.session):
            raise ValueError("Verification runtime must be outside the editable session")
        self.records = self.session / "verification"
        self.records.resolve(strict=True)
        self.calls = max((int(p.name) for p in self.records.iterdir() if p.is_dir() and p.name.isdigit()), default=0)
        choices = selection(data, {})
        label = {"pytest": "public pytest modules or exact module::test node IDs",
                 "node-cases": "public Node contract cases",
                 "dotnet-test": "the listed .NET test projects, or project::Name to run tests whose full name contains Name,",
                 "cargo-test": "the listed Rust packages, or package::name to run tests whose path contains name,"}[data["kind"]]
        if "allowed_selectors" in data:
            label = "the listed exact .NET test methods"
        if data["kind"] == "cargo-test":
            # Beside the editable checkout, never inside it, and never shared with another checkout.
            target = self.session / "cargo-target"
            target.mkdir(exist_ok=True)
            self.data = dict(data, target_dir=str(target))
        self.tool = {"name": "run_tests", "description": f"Run {label} on your current checkout. Omit selectors to run all configured checks. "
                     + "Available: " + ", ".join(choices),
                     "inputSchema": {"type": "object", "additionalProperties": False, "properties": {
                         "selectors": {"type": "array", "maxItems": 32, "uniqueItems": True, "items": {"type": "string"}}}}}

    def execute(self, args):
        selected = selection(self.data, args)
        if self.data["kind"] == "pytest" and not args.get("selectors"):
            # "Run everything" runs the listed modules present in the checkout. A study task may list a hidden
            # check module that only grading lays back; naming it here would fail every unselected run.
            selected = [module for module in selected if (self.work / module).is_file()] or selected
        # Pass the actual source paths only to the worker. The acting agent selects tests, never argv.
        kind = self.data["kind"]
        paths = (self.data["modules"] if kind == "pytest" else self.data["projects"] if kind == "dotnet-test"
                 else [self.data.get("manifest", "Cargo.toml")] if kind == "cargo-test" else [self.data["module"]])
        for name in paths:
            path = self.work / name
            if path.exists() and not path.resolve().is_relative_to(self.work):
                raise ValueError("Test input escapes the session checkout")
        exe = self.data["runtime"]
        payload = None
        if kind in BUILD_KINDS:
            # One project or package a call keeps each run's output attributable; the first selector decides.
            chosen = {}
            for item in selected:
                unit, _, name = item.partition("::")
                chosen.setdefault(unit, []).append(name)
            if len(chosen) != 1:
                raise ValueError("Run one project or package a call; add ::name filters for several tests in it")
            unit, names = next(iter(chosen.items()))
            names = [name for name in names if name]
            if kind == "dotnet-test":
                # Restore from the machine's package cache only: a missing package fails here, never downloads.
                cache = os.environ.get("NUGET_PACKAGES") or str(Path(os.environ.get("USERPROFILE", "")) / ".nuget" / "packages")
                argv = [exe, "test", str((self.work / unit).resolve()), "--nologo", "--verbosity", "quiet",
                        f"-p:RestoreSources={cache}", "-consoleLoggerParameters:ErrorsOnly;NoSummary",
                        # Quiet the build, not the tests: a failing test's message and stack are what the
                        # caller needs. "minimal" prints those and the totals; "normal" also lists every
                        # passing test, which made a passing run cost tens of kilobytes (Egret, section 5.7).
                        "--logger", "console;verbosity=minimal",
                        # Leave no compiler or build server running after the call: a lingering one
                        # holds files in the session and outlives the run.
                        "-p:UseSharedCompilation=false", "-nodeReuse:false"]
                if names:
                    predicate = "FullyQualifiedName=" if "allowed_selectors" in self.data else "FullyQualifiedName~"
                    argv += ["--filter", "|".join(f"{predicate}{name}" for name in names)]
                argv += dotnet_run_settings(self.work / unit, "allowed_selectors" in self.data, os.name == "nt")
            else:
                manifest = (self.work / self.data.get("manifest", "Cargo.toml")).resolve()
                argv = [exe, "test", "--offline", "--manifest-path", str(manifest), "--target-dir", self.data["target_dir"],
                        "-p", unit,
                        # Features are the profile author's choice, for tests behind a non-default feature.
                        *(["--features", ",".join(self.data["features"])] if self.data.get("features") else []),
                        "--", *names]
        elif kind == "pytest":
            argv = [exe, "-I", "-B", str(HERE / "session_verify_pytest.py")]
            payload = selected
        else:
            worker = HERE / "session_verify_node.mjs"
            subject = (self.work / self.data["module"]).resolve()
            argv = [exe, "--permission", f"--allow-fs-read={worker}", f"--allow-fs-read={subject}",
                    "--experimental-vm-modules", "--disable-warning=ExperimentalWarning", str(worker)]
            cases = {case["name"]: case for case in self.data["cases"]}
            payload = {"module": str(subject), "exported": self.data["export"], "cases": [cases[s] for s in selected]}
        self.calls += 1
        folder = self.records / str(self.calls)
        scratch = folder / "tmp"
        if self.guarded:
            guard("BeforeVerification", self.session, self.calls)
        else:
            scratch.mkdir(parents=True)
        env = {key: os.environ[key] for key in ("SYSTEMROOT", "WINDIR", "COMSPEC", "SystemDrive") if key in os.environ}
        env.update({"TEMP": str(scratch), "TMP": str(scratch), "TMPDIR": str(scratch),
                    "PYTEST_DISABLE_PLUGIN_AUTOLOAD": "1", "NO_COLOR": "1", "PATH": str(Path(exe).parent)})
        if kind in BUILD_KINDS:
            env.update({key: os.environ[key] for key in BUILD_ENV if key in os.environ})
            system = Path(os.environ.get("SYSTEMROOT", r"C:\Windows"))
            env["PATH"] = os.pathsep.join([str(Path(exe).parent), str(system / "System32"), str(system)])
            env.update({"DOTNET_CLI_TELEMETRY_OPTOUT": "1", "DOTNET_NOLOGO": "1", "DOTNET_CLI_UI_LANGUAGE": "en",
                        "MSBUILDDISABLENODEREUSE": "1", "DOTNET_CLI_USE_MSBUILD_SERVER": "0",
                        "CARGO_TERM_COLOR": "never", "CARGO_NET_OFFLINE": "true"})
            env.update(self.data.get("env", {}))
        start = time.monotonic()
        proc = subprocess.Popen(argv, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                cwd=self.work, env=env, creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        buf = bytearray()
        limit = threading.Event()
        def collect():
            while chunk := proc.stdout.read(16384):
                remaining = RAW_LIMIT - len(buf)
                buf.extend(chunk[:remaining])
                if len(chunk) > remaining:
                    limit.set()
                    common.kill_tree(proc.pid)
                    return

        reader = threading.Thread(target=collect, daemon=True)
        reader.start()
        timed_out = False
        try:
            try:
                if payload is not None:
                    proc.stdin.write(json.dumps(payload, ensure_ascii=True).encode())
                proc.stdin.close()
            except BrokenPipeError:
                pass
            proc.wait(timeout=self.data["timeout"])
        except subprocess.TimeoutExpired:
            timed_out = True
            common.kill_tree(proc.pid)
            proc.wait(timeout=10)
        except BaseException:
            if proc.poll() is None:
                common.kill_tree(proc.pid)
                proc.wait(timeout=10)
            raise
        finally:
            reader.join(timeout=10)
            proc.stdout.close()
        if reader.is_alive():
            raise RuntimeError("Verifier output pipe failed to close")
        raw = bytes(buf)
        (folder / "output.log").write_bytes(raw)
        receipt = {"kind": self.data["kind"], "selectors": selected, "all_configured": selected == selection(self.data, {}),
                   "argv": argv, "exit_code": proc.returncode, "seconds": round(time.monotonic()-start, 3),
                   "timed_out": timed_out, "output_limit_hit": limit.is_set(), "raw_bytes": len(raw),
                   "sha256": hashlib.sha256(raw).hexdigest(), "display_truncated": len(raw) > DISPLAY_LIMIT}
        (folder / "result.json").write_text(json.dumps(receipt, indent=2), encoding="utf-8")
        if self.guarded:
            guard("AfterVerification", self.session, self.calls)
        shown = raw if len(raw) <= DISPLAY_LIMIT else raw[:DISPLAY_LIMIT//2] + b"\n[... middle of test output omitted ...]\n" + raw[-DISPLAY_LIMIT//2:]
        state = " (timed out)" if timed_out else " (output limit reached)" if limit.is_set() else ""
        text = f"Test exit {proc.returncode}{state}\n{shown.decode('utf-8', errors='replace')}"
        return {"content": [{"type": "text", "text": text}], "isError": bool(proc.returncode or timed_out or limit.is_set())}

    def handle_message(self, message):
        if not isinstance(message, dict) or message.get("jsonrpc") != "2.0":
            return mcp_wrapper._error(None, -32600, "Invalid request")
        if "id" not in message:
            return None
        method, ident, params = message.get("method"), message["id"], message.get("params", {})
        if method == "initialize":
            version = params.get("protocolVersion")
            result = {"protocolVersion": version if version in mcp_wrapper.PROTOCOL_VERSIONS else mcp_wrapper.PROTOCOL_VERSIONS[0],
                      "capabilities": {"tools": {}}, "serverInfo": {"name": "verification", "version": "1"}}
        elif method == "tools/list":
            result = {"tools": [self.tool]}
        elif method == "ping":
            result = {}
        elif method == "tools/call" and isinstance(params, dict) and params.get("name") == "run_tests":
            try:
                result = self.execute(params.get("arguments", {}))
            except (ValueError, OSError, subprocess.SubprocessError) as error:
                result = {"content": [{"type": "text", "text": str(error)}], "isError": True}
        else:
            return mcp_wrapper._error(ident, -32601, "Unknown method or test tool")
        return mcp_wrapper._result(ident, result)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--session", required=True, type=Path)
    parser.add_argument("--profile", required=True, type=Path)
    args = parser.parse_args()
    mcp_wrapper.serve(Server(args.session, profile(args.profile)), sys.stdin.buffer, sys.stdout.buffer)
