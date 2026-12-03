# SPDX-License-Identifier: Apache-2.0
"""Drive an isolated service/installer fixture and a separate headless Edge job."""
import concurrent.futures
import os
from pathlib import Path
import runpy
import secrets
import shutil
import subprocess
import sys


def fixture_result(runner, root, out, environment, args, log_name):
    with runner["private_desktop"]() as desktop:
        probe = out / (desktop + ".txt")
        result = runner["run_on_desktop"](
            [sys.executable, "-B", "-c", runner["DESKTOP_PROBE"], str(probe)],
            desktop, str(root), 10, environment)
        if result.returncode or probe.read_text(encoding="utf-8") != desktop:
            raise RuntimeError("Installer fixture desktop probe failed")
        capture = ("import subprocess,sys\nwith open(sys.argv[1],'wb') as log:\n"
                   "    sys.exit(subprocess.call(sys.argv[2:],stdout=log,stderr=subprocess.STDOUT))")
        return runner["run_on_desktop"](
            [sys.executable, "-B", "-c", capture, str(out / log_name), *args],
            desktop, str(root), 1800, environment).returncode


def main():
    root = Path(__file__).resolve().parents[4]
    out = root / "temp" / "wb-mgmt-catalog"
    environment = dict(os.environ)
    for name in ("TEMP", "TMP", "CARGO_HOME", "CARGO_TARGET_DIR"):
        if not Path(environment[name]).resolve().is_relative_to(root):
            raise ValueError(f"{name} must be isolated under {root}")
    binary = Path(environment["CARGO_TARGET_DIR"]) / "debug" / "airkctl.exe"
    if not binary.is_file():
        raise FileNotFoundError(binary)
    environment["AIRK_TEST_CATALOG_UI_CLI"] = str(binary)
    environment["AIRK_TEST_CATALOG_CLIENT_NONCE"] = secrets.token_hex(32)
    scripts = Path(sys.argv[1]).resolve().parent
    sys.path.insert(0, str(scripts))
    runner = runpy.run_path(str(scripts / "check-windows-installer-wrapper.py"))
    export_run = "--exports" in sys.argv[2:]
    selection = "test(catalog_exports_after_reload_and_source_movement)" if export_run else "test(catalog_management::)"
    framed = "--framed-split" in sys.argv[2:]
    if framed:
        if export_run:
            raise ValueError("Choose one fixture mode")
        selection = "test(split_review_and_original_recovery_receipt)"
    args = [shutil.which("cargo"), "nextest", "run", "--profile", "ci", "-p", "airk-cli",
            "--test", "admin_plane", "--locked", "--offline", "--no-default-features",
            "--features", "local-inference", "--timings", "--test-threads", "1", "-E", selection]
    if export_run:
        args.extend(["--run-ignored", "only"])
    if framed:
        environment.pop("AIRK_TEST_CATALOG_CLIENT_PORT", None)
        return fixture_result(runner, root, out, environment, args, "framed-split-nextest.log")
    with (out / "browser-client.log").open("wb") as browser_log, subprocess.Popen(
        [shutil.which("node"), str(root / "packages/admin/test/catalogJourney.mjs"), "--browser-client"],
        stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=browser_log,
        env=environment, cwd=root, creationflags=subprocess.CREATE_NO_WINDOW
    ) as client:
        try:
            with concurrent.futures.ThreadPoolExecutor(max_workers=1) as pool:
                startup = pool.submit(client.stdout.readline)
                try:
                    port = int(startup.result(timeout=15))
                except BaseException:
                    client.terminate()
                    raise
            if not 0 < port < 65536:
                raise ValueError("Invalid catalog client port")
            environment["AIRK_TEST_CATALOG_CLIENT_PORT"] = str(port)
            code = fixture_result(runner, root, out, environment, args, "catalog-nextest.log")
            if code:
                return code
            return client.wait(timeout=15)
        finally:
            if client.poll() is None:
                client.terminate()
            client.wait(timeout=15)
            browser_log.write(client.stdout.read())


if __name__ == "__main__":
    sys.exit(main())
