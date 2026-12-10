# SPDX-License-Identifier: Apache-2.0
"""Compile and link a Release probe with the pinned Windows static-build tools."""

import argparse
import csv
import os
from pathlib import Path, PureWindowsPath
import runpy
import subprocess
import sys


HELPERS = {"vctip.exe", "mspdbsrv.exe"}


def running_helpers():
    tasklist = Path(os.environ["SystemRoot"]) / "System32/tasklist.exe"
    result = subprocess.run([str(tasklist), "/FO", "CSV", "/NH"], check=True,
                            stdout=subprocess.PIPE, timeout=20)
    # Only the two ASCII image names are significant.
    return {int(row[1]): row[0].lower()
            for row in csv.reader(result.stdout.decode("ascii", errors="replace").splitlines())
            if row and row[0].lower() in HELPERS}


class MsvcLingeringProcess(ValueError):
    """A Visual Studio helper survived the pinned MSVC preflight."""


def require_no_unverified_helpers(stage, result, active, log, attest):
    if not result["owned_descendants_settled"] or result.get("owned_job_forced_termination"):
        observed = {PureWindowsPath(row["image"]).name.lower()
                    for row in result.get("owned_job_observed_member_images", ()) if row.get("image")}
        helpers = sorted(observed & HELPERS)
        if helpers:
            raise MsvcLingeringProcess(
                f"{stage}: owned MSVC job did not settle naturally, observed {', '.join(helpers)}. See {log}"
            )
    accepted = result.get("tolerated_vctip")
    if not active:
        return accepted
    if len(active) == 1:
        (pid, name), = active.items()
        observed = attest(pid) if name == "vctip.exe" else None
        if observed and (accepted is None or observed == accepted):
            return observed
    raise MsvcLingeringProcess(f"{stage}: unexpected live helpers {active}. See {log}")


def probe(destination):
    core = runpy.run_path(str(Path(__file__).resolve().parents[1] / "provision-static-onnx-runtime.py"))
    toolset = core["WINDOWS_MSVC_TOOLSET"]
    vs, compiler_bin = core["windows_msvc"](None, toolset, "nmake.exe")
    linker = compiler_bin / "link.exe"
    if not linker.is_file():
        raise ValueError(f"Pinned MSVC linker unavailable at {linker}")
    tools = {
        "vcvars": {"path": str(vs / core["WINDOWS_VCVARS"])},
        "msvc_toolset": toolset,
        "windows_sdk": core["WINDOWS_SDK_VERSION"],
    }
    destination = core["plain"](destination)
    (destination / "logs").mkdir(parents=True, exist_ok=False)
    with (destination / "probe.cpp").open("x", encoding="ascii") as source:
        source.write("int main() { return 0; }\n")
    # Mirror the Release compiler checks without compiler or linker PDBs.
    stages = (
        ("compile", [str(compiler_bin / "cl.exe"), "/nologo", "/MD", "/O2", "/c", "probe.cpp", "/Foprobe.obj"]),
        ("link", [str(linker), "/NOLOGO", "/DEBUG:NONE", "/INCREMENTAL:NO",
                  "probe.obj", "/OUT:probe.exe"]),
    )
    print(f"Pinned MSVC {toolset}, Windows SDK {tools['windows_sdk']}, Visual Studio at {vs}", flush=True)
    for stage, argv in stages:
        log = destination / "logs" / (stage + ".log")
        command = core["windows_command"](argv, tools, destination, stage)
        result = core["run_owned"](command, destination, log, 60)
        def attest(pid):
            return core["verified_vctip"](pid, core["windows_process_image"](pid), command.vctip_image)

        accepted = require_no_unverified_helpers(stage, result, running_helpers(), log, attest)
        core["require_build_stage"](result, log, "MSVC probe " + stage)
        if accepted:
            if "tolerated_vctip" not in result:
                print(core["vctip_notice"](accepted), flush=True)
                result["external_vctip"] = accepted
        core["write_json"](destination / f"{stage}-receipt.json", result)
        print(f"Pinned MSVC {stage} settled")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--destination", type=Path, required=True)
    args = parser.parse_args()
    if os.name != "nt":
        parser.error("the MSVC probe requires Windows")
    try:
        probe(args.destination)
    except MsvcLingeringProcess as error:
        sys.exit(f"AIRK_MSVC_LINGERING_PROCESS: {error}")
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        sys.exit(f"AIRK_MSVC_PROBE_FAILED: {error}")


if __name__ == "__main__":
    main()
