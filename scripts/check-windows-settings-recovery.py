# SPDX-License-Identifier: Apache-2.0
"""Exercise compiled Inno Setup with the native role in a private test account root."""

import argparse
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time
from unittest.mock import patch

TEST_PREFIX = "setup_role::in_place_journey::compiled_settings::"
CASES = ("damaged", "missing", "settled-stop", "interactive-missing")
WRAPPER = Path(__file__).with_name("check-windows-installer-wrapper.py")

# This launcher passes the compiled wrapper's actual arguments to a private
# native test process. Platform signature, startup and registration are inert.
# The native mutex call cannot operate on that test process's Inno grandparent,
# so the launcher passes Inno a handle to a unique fixture mutex itself.
LAUNCHER = r'''
using System;
using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Runtime.InteropServices;

class NativeSetupFixture {
    [DllImport("kernel32.dll")]
    static extern IntPtr GetCurrentProcess();
    [DllImport("ntdll.dll")]
    static extern int NtQueryInformationProcess(IntPtr process, int kind, IntPtr buffer, int length, out int written);
    [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
    static extern IntPtr CreateMutex(IntPtr attributes, bool initialOwner, string name);
    [DllImport("kernel32.dll", SetLastError=true)]
    static extern IntPtr OpenProcess(int access, bool inherit, int pid);
    [DllImport("kernel32.dll", SetLastError=true)]
    static extern bool DuplicateHandle(IntPtr from, IntPtr source, IntPtr to, out IntPtr target, int access, bool inherit, int options);
    [DllImport("kernel32.dll")]
    static extern bool CloseHandle(IntPtr handle);

    static int ParentPid() {
        IntPtr data = Marshal.AllocHGlobal(IntPtr.Size * 6);
        try {
            int length;
            if (NtQueryInformationProcess(GetCurrentProcess(), 0, data, IntPtr.Size * 6, out length) != 0)
                throw new InvalidOperationException("could not read the compiler fixture's Inno parent");
            return Marshal.ReadIntPtr(data, IntPtr.Size * 5).ToInt32();
        } finally {
            Marshal.FreeHGlobal(data);
        }
    }

    static string WrapperHandle() {
        IntPtr parent = OpenProcess(0x40, false, ParentPid());
        if (parent == IntPtr.Zero) throw new Win32Exception();
        try {
            IntPtr mutex = CreateMutex(IntPtr.Zero, false, "Local\\MUTEX_NAME");
            if (mutex == IntPtr.Zero) throw new Win32Exception();
            try {
                IntPtr result;
                if (!DuplicateHandle(GetCurrentProcess(), mutex, parent, out result, 0, false, 2))
                    throw new Win32Exception();
                return result.ToInt64().ToString();
            } finally {
                CloseHandle(mutex);
            }
        } finally {
            CloseHandle(parent);
        }
    }

    static int Main(string[] args) {
        if (args.Length < 2 || args[0] != "__airk_role") return 0;
        if (args[1] != "setup") throw new InvalidOperationException("unexpected native test role");
        string root = SCENARIO_ROOT;
        int operation = Array.IndexOf(args, "--operation");
        string working = operation < 0 ? root : Path.GetDirectoryName(args[operation + 1]);
        if (!Path.GetFullPath(working).StartsWith(root + "\\", StringComparison.OrdinalIgnoreCase) && working != root)
            throw new InvalidOperationException("native fixture request escaped its scenario");
        if (args.Contains("wrapper-lock-handle")) {
            File.WriteAllText(Path.Combine(working, "recovery-wrapper-lock-handle.txt"), WrapperHandle());
            return 0;
        }
        var start = new ProcessStartInfo(TEST_BINARY, "--exact TEST_CALL --ignored --nocapture") {
            UseShellExecute = false, WorkingDirectory = working, RedirectStandardError = true
        };
        start.EnvironmentVariables["AIRK_TEST_COMPILED_SETTINGS_ARGS"] = String.Join("\u0001", args.Skip(2).ToArray());
        start.EnvironmentVariables["AIRK_TEST_COMPILED_SETTINGS_ROOT"] = root;
        start.EnvironmentVariables["AIRK_TEST_COMPILED_SETTINGS_IMAGE"] = Assembly.GetExecutingAssembly().Location;
        start.EnvironmentVariables["TEMP"] = start.EnvironmentVariables["TMP"] = TEST_TEMP;
        using (var child = Process.Start(start)) {
            string error = child.StandardError.ReadToEnd();
            child.WaitForExit();
            if (error.Length != 0) File.AppendAllText(Path.Combine(root, "native.log"), error);
            return child.ExitCode;
        }
    }
}
'''


def load_wrapper():
    spec = importlib.util.spec_from_file_location("_windows_installer_wrapper", WRAPPER)
    wrapper = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(wrapper)
    return wrapper


def native(test, root, selector, **extra):
    env = {
        **os.environ,
        "AIRK_TEST_COMPILED_SETTINGS_ROOT": str(root),
        "AIRK_TEST_COMPILED_SETTINGS_IMAGE": str(root / "payload/service/airksvc.exe"),
        **extra,
    }
    result = subprocess.run(
        [str(test), "--exact", TEST_PREFIX + selector, "--ignored", "--nocapture"],
        env=env, capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=90,
    )
    print(result.stdout, end="")
    if result.returncode or "1 passed" not in result.stdout:
        raise RuntimeError(f"native {selector} failed:\n{result.stderr}")


def run_case(wrapper, case, output, iscc, test, temp):
    directory = "window" if case == "interactive-missing" else case
    work = output / directory / "uninstall-discover"
    launcher = (
        LAUNCHER.replace("TEST_BINARY", json.dumps(str(test)))
        .replace("TEST_CALL", TEST_PREFIX + "call_role")
        .replace("TEST_TEMP", json.dumps(str(temp)))
    )
    isolate = wrapper.isolate_source

    def isolate_with_inventory(source, scenario, name):
        native(test, scenario, "prepare_payload")
        source = isolate(source, scenario, name)
        if case == "interactive-missing":
            # The fixture leaves no Windows uninstall registration. Keep the
            # existing-folder Inno prompt from masking the native review.
            source = source.replace("[Setup]\n", "[Setup]\nDirExistsWarning=no\n", 1)
            source = wrapper.track_retry_wizard(source, scenario)
        return source

    with patch.object(wrapper, "STUB", launcher), patch.object(wrapper, "isolate_source", isolate_with_inventory):
        wrapper.scenario(work.parent, work.name, 0, False, iscc, compile_only=True)

    def setup(label, *flags, success=True, **wizard):
        print(f"{case} / {label}", flush=True)
        result = wrapper.run_installer(
            work, work / "fixture.exe", "/DIR=" + str(work / "program"),
            "/SKIPPATHALIASCHECK", "/LOG=" + str(work / f"{label}.log"),
            "/AIRKRESULT=" + str(work / f"{label}.json"), *flags, **wizard,
        )
        if (result.returncode == 0) != success:
            log = work / "native.log"
            detail = log.read_text(encoding="utf-8") if log.exists() else "native role was not called"
            raise RuntimeError(f"{label}: exit {result.returncode}\n{detail}\nSee {work / (label + '.log')}")
        result_file = work / f"{label}.json"
        return json.loads(result_file.read_text(encoding="utf-8-sig")) if result_file.exists() else {}

    def step(name):
        native(test, work, "inspect_installation", AIRK_TEST_COMPILED_SETTINGS_STEP=name)

    fresh = setup("fresh")
    assert fresh["state"] == "complete" and fresh["action"] == "install", fresh
    step("first-index")
    if case == "interactive-missing":
        (work / "program/notices/LICENSE").unlink()  # Ask the healthy installation for Repair.
        attempts = work / "interactive-attempts.txt"
        attempts.touch()
        controls = work / "wizard-review-controls.txt"
        saw_healthy = removed_database = saw_missing = False
        confirmation = "The AIRK settings database is missing."
        log = work / "setup.log"

        def observe(page, form):
            nonlocal saw_healthy, removed_database, saw_missing
            try:
                ready, disclosure, ready_memo, disclosure_memo, acknowledgement = map(
                    int, controls.read_text(encoding="utf-8-sig").split())
            except (FileNotFoundError, PermissionError, ValueError):
                # Inno may still be writing the next private page observation.
                return False
            if page == disclosure and not removed_database:
                review = wrapper.visible_wizard_control(form, disclosure_memo)
                if not review or "keeps its indexes, state, cache and logs" not in review:
                    return False
                saw_healthy = True
                (work / "healthy-review.txt").write_text(review, encoding="utf-8")
            elif page == ready and not removed_database:
                assert saw_healthy, "the wizard did not display the healthy review first"
                step("missing")
                removed_database = True
            elif page == ready and "PrepareToInstall failed:" in log.read_text(encoding="utf-8"):
                review = wrapper.visible_wizard_control(form, ready_memo)
                if not review or confirmation not in review:
                    return False
                assert "Setup keeps the earlier folders under these new names:" in review, review
                assert wrapper.visible_wizard_control(form, acknowledgement) is None
                saw_missing = True
                (work / "new-settings-review.txt").write_text(review, encoding="utf-8")

        finished = setup("setup", retry_wizard=attempts, observe_page=observe)
        assert saw_healthy and removed_database and saw_missing
        assert log.read_text(encoding="utf-8").count("PrepareToInstall failed:") == 1
        ready = controls.read_text(encoding="utf-8-sig").split()[0]
        steps = (work / "wizard-steps.txt").read_text(encoding="utf-8").splitlines()
        assert len([line for line in steps if f"page={ready} " in line and "action='next'" in line]) == 2
        assert len([line for line in steps if "action='back'" in line]) == 1
        assert finished["state"] == "complete" and finished["action"] == "repair", finished
        assert "Setup kept the earlier folders under these new names:" in finished["summary"], finished
        step("second-index")
        print(f"{case}: passed", flush=True)
        return
    if case == "missing":
        with patch.dict(os.environ, AIRK_TEST_COMPILED_SETTINGS_VANISH="1"):
            setup("missing-between-review-and-confirmation", "/AIRKAPPROVE=repair", success=False)
        assert "setup_review_changed:" in (work / "native.log").read_text(encoding="utf-8")
        assert (work / "missing-after-review.sqlite3").is_file()
        assert not (work / "install-pointer/settings-reset.json").exists()
    step("missing" if case == "missing" else "damage")
    review = setup("review", "/AIRKREVIEW=1")
    expected = "repair" if case == "missing" else "new-settings"
    assert review["action"] == expected, review
    assert "Setup keeps the earlier folders under these new names:" in review["summary"], review

    journal = work / "install-pointer/settings-reset.json"
    if case == "damaged":
        database = Path(review["locations"]["state"]) / "service-1.4.sqlite3"
        original = database.read_bytes()
        for label, flags in (("without-approval", ()), ("wrong-approval", ("/AIRKAPPROVE=repair",))):
            blocked = setup(label, *flags, success=False)
            assert blocked["state"] == "reviewed" and blocked["action"] == "new-settings", blocked
            assert database.read_bytes() == original and not journal.exists()
    if case == "settled-stop":
        with patch.dict(os.environ, AIRK_TEST_COMPILED_SETTINGS_STOP="settings-before-archive"):
            setup("stopped", "/AIRKAPPROVE=new-settings", success=False)
        pending = journal.read_bytes()
        preview = setup("review-after-stop", "/AIRKREVIEW=1")
        assert preview["action"] == "reuse" and not preview["blockers"], preview
        assert journal.read_bytes() == pending and not journal.with_name("settings-reset-history").exists()
        (work / "program/notices/LICENSE").unlink()
        finished = setup("repair-after-stop", "/AIRKAPPROVE=repair")
        history = list(journal.with_name("settings-reset-history").glob("*.json"))
        assert len(history) == 1 and history[0].read_bytes() == pending
    else:
        flags = () if case == "missing" else ("/AIRKAPPROVE=new-settings",)
        finished = setup("approved", *flags)
        assert "Setup kept the earlier folders under these new names:" in finished["summary"], finished
    assert finished["state"] == "complete" and finished["action"] == "repair", finished
    step("second-index")
    final = setup("already-installed", "/AIRKREVIEW=1")
    assert final["action"] == "reuse", final
    print(f"{case}: passed", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--iscc", type=Path, required=True, help="pinned Inno Setup compiler")
    parser.add_argument("--test-binary", type=Path, required=True, help="airk-service test executable from Cargo")
    parser.add_argument("--output", type=Path, required=True, help="new directory inside the test TEMP")
    parser.add_argument("--case", choices=CASES, help="run just one case")
    args = parser.parse_args()
    if os.name != "nt":
        parser.error("run the compiled Inno check on Windows")
    temp = Path(tempfile.gettempdir()).resolve(strict=True)
    output = args.output.resolve()
    if output == temp or not output.is_relative_to(temp):
        parser.error("--output must be a new directory below TEMP")
    test = args.test_binary.resolve(strict=True)
    iscc = args.iscc.resolve(strict=True)
    wrapper = load_wrapper()
    compiler = wrapper.inno_setup.compiler_identity(iscc)
    with test.open("rb") as executable:
        executable_sha256 = hashlib.file_digest(executable, "sha256").hexdigest()
    print(f"Native test executable SHA-256 {executable_sha256}", flush=True)
    output.mkdir(parents=True, exist_ok=False)
    selected = (args.case,) if args.case else CASES
    passed, failure = [], None
    started = time.perf_counter()
    try:
        for case in selected:
            run_case(wrapper, case, output, iscc, test, temp)
            passed.append(case)
    except Exception as error:
        failure = str(error)
        raise
    finally:
        receipt = {
            "selected": selected,
            "passed": passed,
            "failure": failure,
            "elapsed_seconds": time.perf_counter() - started,
            "compiler": compiler,
            "test_executable_sha256": executable_sha256,
            "installer_source_sha256": hashlib.sha256(wrapper.SOURCE.read_bytes()).hexdigest(),
            "commands": wrapper.RUNS,
        }
        (output / "receipt.json").write_text(json.dumps(receipt, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
