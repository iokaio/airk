# SPDX-License-Identifier: Apache-2.0
"""Select the hosted CI jobs and native targets.

PRs and manual runs without qualification use one release build per selected
native platform, three black-box checks on that build, and the container smoke.
Canary CI skips Rust suites and Clippy. Before each release PR, the debug suites
run locally on Windows, Linux (WSL) and Mac Neo. See CONTRIBUTING.md, Before a
release PR. Qualification, main pushes and workflow_call keep the full steps.
"""
import argparse
import importlib.util
import json
import os
from pathlib import Path, PurePosixPath
import subprocess
import tempfile

# The first three rows serve canary runs. Full manual qualification adds Intel.
# The executable and airkctl fields name the service and CLI of the split pair.
# The runs-on labels and the qualified concurrency limits follow decisions 101 and 103.
NATIVE_ROWS = (
    dict(os="airk-linux-8", target="x86_64-unknown-linux-gnu", executable="airksvc", airkctl="airk",
         cargo_jobs=4, test_threads=4),
    dict(os="airk-windows-8", target="x86_64-pc-windows-msvc", executable="airksvc.exe", airkctl="airk.exe",
         cargo_jobs=4, test_threads=4),
    dict(os="macos-15-xlarge", target="aarch64-apple-darwin", executable="AIRK.app/Contents/MacOS/airksvc",
         airkctl="AIRK.app/Contents/MacOS/airk", cargo_jobs=4, test_threads=2),
    dict(os="macos-15-large", target="x86_64-apple-darwin", executable="AIRK.app/Contents/MacOS/airksvc",
         airkctl="AIRK.app/Contents/MacOS/airk", cargo_jobs=4, test_threads=4, timeout_minutes=120),
)
PR_TARGETS = tuple(row["target"] for row in NATIVE_ROWS[:3])
MAIN_TARGETS = tuple(row["target"] for row in NATIVE_ROWS[3:])

# Dependency caches are written only by main push. A change to their key inputs,
# or to CI itself, therefore rebuilds every target on main instead of promoting.
FULL_MAIN_INPUTS = ("Cargo.lock", "Cargo.toml", "rust-toolchain.toml", "Dockerfile", "scripts/ci-prune-target.py",
                    ".github/workflows/ci.yml", ".config/nextest.toml")
FULL_MAIN_PREFIXES = (".cargo/",)
# The admin shell (split §10.4) is embedded in `airk`; its source, lock, build script and
# committed bundle need the admin check, a native rebuild with served-asset validation and the
# container (split §10.5.3). The universal VSIX does not consume it. Every other new split
# input (crates/airkctl, packages/contracts-gen, fixtures/split, packages/ui, installers,
# scripts) stays on the fail-closed full plan below.
ADMIN_PREFIXES = ("packages/admin/", "crates/airk-cli/admin-assets/")
# Pure shared presentation contract and its generated type input are consumed by Admin.
SHARED_ADMIN_INPUTS = {"packages/vscode/src/adminUiContract.ts", "packages/vscode/src/uiPilotContract.ts", "packages/vscode/src/generated/i2.ts"}


def candidates():
    specification = importlib.util.spec_from_file_location("ci_candidates", Path(__file__).with_name("ci-candidates.py"))
    module = importlib.util.module_from_spec(specification)
    specification.loader.exec_module(module)
    return module


def requires_full_main(paths):
    return not paths or any(path in FULL_MAIN_INPUTS or path.endswith("/Cargo.toml")
                            or path.startswith(FULL_MAIN_PREFIXES) for path in paths)


def try_promotion(commit, destination):
    """Any doubt, including API failure, leaves main to build every target."""
    try:
        if subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip() != commit:
            raise ValueError("Promotion requires the exact main checkout")
        tree = subprocess.check_output(["git", "rev-parse", "HEAD^{tree}"], text=True).strip()
        module = candidates()
        with tempfile.TemporaryDirectory(prefix="airk-promote-") as temporary:
            # The checked-in version selects the producer catalog (one universal VSIX when split).
            record = module.promote(commit, tree, Path(temporary), **module.catalog_args(module.checkout_version()))
    except Exception as error:  # The fallback is the complete four-target build.
        print(f"::notice title=Complete main build::{type(error).__name__}: {error}")
        return False
    destination.mkdir(parents=True, exist_ok=False)
    (destination / "promotion.json").write_text(json.dumps(record, indent=2) + "\n", encoding="utf-8")
    print(f"Promoted PR #{record['pull_request']} CI {record['producer']['run_id']} for main tree {tree}")
    return True


def classify(paths, event):
    plan = dict(native=False, container=False, extension=False, contracts=False)
    if event != "pull_request" or not paths:
        return dict.fromkeys(plan, True)
    for path in paths:
        if path in SHARED_ADMIN_INPUTS:
            plan["native"] = plan["container"] = plan["extension"] = plan["contracts"] = True
        elif path.startswith("packages/vscode/"):
            plan["extension"] = True
            # TS/manifest changes require the real native adapter on every OS.
            if not (path.endswith(".md") or path.startswith("packages/vscode/media/")):
                plan["native"] = True
        elif path.startswith(ADMIN_PREFIXES):
            plan["native"] = plan["container"] = plan["contracts"] = True
        elif path.startswith("scripts/"):
            plan["contracts"] = True
            # Packaging and smoke tests operate on compiled outputs. Changes to
            # them need actual payload verification, not only mocked contracts.
            if not path.startswith("scripts/tests/"):
                return dict.fromkeys(plan, True)
        elif path.startswith("docs/images/"):
            plan["extension"] = True
            plan["contracts"] = True
        elif (path.startswith("docs/") and path.endswith(".md")) or ("/" not in path and path.endswith(".md")):
            pass
        else:
            return dict.fromkeys(plan, True)
    return plan


def full_run(event, qualification=False, workflow_ref="", repository=""):
    """Keep full steps for qualification, main pushes and workflow_call.

    PRs and ordinary manual runs get one release build per selected platform,
    three black-box checks on it and the container smoke. They skip Rust suites
    and Clippy. The debug suites run locally on Windows, Linux (WSL) and Mac Neo
    before each release PR per CONTRIBUTING.md.
    """
    # Called workflows see the caller's event and workflow ref. A caller that
    # was dispatched manually still gets full CI, even with qualification false.
    called = workflow_ref and not workflow_ref.startswith(f"{repository}/.github/workflows/ci.yml@")
    return bool(qualification or called or event not in ("pull_request", "workflow_dispatch"))


def native_targets(event, promoted, qualification=False):
    """Canaries exclude Intel. Explicit legacy promotion builds Intel only."""
    if qualification or event not in ("pull_request", "push", "workflow_dispatch"):
        return tuple(row["target"] for row in NATIVE_ROWS)
    if event in ("pull_request", "workflow_dispatch"):
        return PR_TARGETS
    return MAIN_TARGETS if promoted else tuple(row["target"] for row in NATIVE_ROWS)


def intel_canary(event, qualification, requested):
    """A manual Intel-only canary: the macOS Intel release build and its checks,
    on the costly macos-15-large runner, without re-running the other platforms
    (owner decision, 12 December 2026). Qualification already covers Intel."""
    return bool(requested and event == "workflow_dispatch" and not qualification)


def promoted_plan():
    # The promoted PR run already passed container, extension and contract gates
    # on this exact tree; main repeats only the macOS Intel native candidate.
    return dict(native=True, container=False, extension=False, contracts=False)


def native_matrix(targets):
    rows = [row for row in NATIVE_ROWS if row["target"] in targets]
    if not rows or len(rows) != len(set(targets)):
        raise ValueError("Native matrix lacks a requested target")
    return {"include": rows}


def job_plan(checks, full):
    return {**checks, "native-build": checks["native"], "native": checks["native"] and full}


def require_results(plan, results):
    if (set(plan) != {"native-build", "native", "container", "extension", "contracts"}
            or any(type(needed) is not bool for needed in plan.values())
            or (plan["native"] and not plan["native-build"])):
        raise ValueError("Invalid CI plan")
    expected = {"plan": "success", "quick": "success"}
    expected.update({name: "success" if needed else "skipped" for name, needed in plan.items()})
    if results != expected:
        raise ValueError(f"Required check results differ: expected {expected}, received {results}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=("plan", "gate"))
    parser.add_argument("--promotion", type=Path, help="Verified promotion record written by ci-candidates.py promote")
    args = parser.parse_args()
    if args.command == "gate":
        needs = json.loads(os.environ["AIRK_NEEDS"])
        plan = json.loads(needs["plan"]["outputs"]["plan"])
        require_results(plan, {name: value["result"] for name, value in needs.items()})
        return
    event = os.environ.get("GITHUB_EVENT_NAME", "workflow_dispatch")
    paths = []
    if event == "pull_request" or (event == "push" and args.promotion is not None):
        payload = json.loads(Path(os.environ["GITHUB_EVENT_PATH"]).read_text(encoding="utf-8"))
        if event == "pull_request":
            span = f'{payload["pull_request"]["base"]["sha"]}...{payload["pull_request"]["head"]["sha"]}'
        else:
            before, after = str(payload.get("before", "")), str(payload.get("after", ""))
            span = f"{before}..{after}" if before.strip("0") and after else None
        # Complete history is checked out by this job. Disabling rename detection
        # makes both sides visible, including moves from code into documentation.
        try:
            result = subprocess.check_output(["git", "diff", "--name-only", "--no-renames", "-z", span]) if span else b""
        except subprocess.CalledProcessError:
            if event == "pull_request":
                raise
            result = b""  # An unknown push base selects the complete main build.
        paths = [p for p in result.decode("utf-8", errors="strict").split("\0") if p]
        if any(PurePosixPath(p).is_absolute() or ".." in PurePosixPath(p).parts for p in paths):
            raise ValueError("Invalid diff path")
    promoted = (event == "push" and os.environ.get("GITHUB_REF") == "refs/heads/main" and args.promotion is not None
                and not requires_full_main(paths) and try_promotion(os.environ["GITHUB_SHA"], args.promotion))
    qualification = os.environ.get("AIRK_QUALIFICATION") == "true"
    full = full_run(event, qualification, os.environ.get("GITHUB_WORKFLOW_REF", ""),
                    os.environ.get("GITHUB_REPOSITORY", ""))
    intel = intel_canary(event, qualification, os.environ.get("AIRK_INTEL_CANARY") == "true")
    # Only a direct PR canary narrows its jobs by changed paths.
    plan = job_plan(promoted_plan() if promoted or intel else classify([] if full else paths, event), full)
    value = json.dumps(plan, separators=(",", ":"))
    targets = MAIN_TARGETS if intel else native_targets(event, promoted, full and not promoted)
    matrix = json.dumps(native_matrix(targets), separators=(",", ":"))
    print(value)
    print(matrix)
    with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
        output.write(f"plan={value}\nfull={str(full).lower()}\nnative_matrix={matrix}\npromoted={str(promoted).lower()}\n")
        for name, required in plan.items():
            output.write(f"{name}={str(required).lower()}\n")


if __name__ == "__main__":
    main()
