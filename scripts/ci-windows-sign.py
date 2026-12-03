# SPDX-License-Identifier: Apache-2.0
"""Stage and attest the exact Windows helper signed by the Azure action."""
import argparse
import importlib.util
import json
import os
from pathlib import Path
import shutil
import sys

ROOT = Path(__file__).resolve().parent.parent
spec = importlib.util.spec_from_file_location("sign_native", ROOT / "scripts/sign-native.py")
signer = importlib.util.module_from_spec(spec)
spec.loader.exec_module(signer)
spec = importlib.util.spec_from_file_location("release_authority", ROOT / "scripts/release-authority.py")
authority = importlib.util.module_from_spec(spec)
spec.loader.exec_module(authority)
TARGET = "x86_64-pc-windows-msvc"


def guard():
    if os.environ.get("GITHUB_REF") == "refs/heads/" + authority.CAMPAIGN_BRANCH:
        authority.manual_context(os.environ, "github-release.yml")
        if (sys.platform != "win32" or os.environ.get("GITHUB_ACTIONS") != "true"
                or os.environ.get("RUNNER_ENVIRONMENT") != "github-hosted"):
            raise ValueError("Campaign Azure signing requires the hosted Windows release workflow")
        return
    ref = os.environ.get("GITHUB_REF")
    if (sys.platform != "win32" or os.environ.get("GITHUB_ACTIONS") != "true"
            or os.environ.get("RUNNER_ENVIRONMENT") != "github-hosted"
            or ref not in {"refs/heads/main", "refs/heads/staging"}
            or os.environ.get("GITHUB_EVENT_NAME") != "workflow_dispatch"
            or os.environ.get("GITHUB_WORKFLOW_REF") !=
            f"iokaio/airk/.github/workflows/github-release.yml@{ref}"):
        raise ValueError("Azure signing requires the manual AIRK main or staging hosted workflow")


def paths():
    return (ROOT / "target" / TARGET / "release/airk.exe", ROOT / "artifacts/signed" / TARGET)


def prepare(paired=False):
    guard()
    if paired:
        signer.prepare_pair(ROOT / "artifacts/runtime" / TARGET, ROOT / "artifacts/signed" / TARGET, TARGET)
        return add_signtool()
    source, output = paths()
    if source.is_symlink() or not source.is_file():
        raise ValueError("Verified source binary required")
    output.mkdir(parents=True, exist_ok=False)
    shutil.copyfile(source, output / "airk.exe")
    add_signtool()


def add_signtool():
    sdk = Path(os.environ["ProgramFiles(x86)"]) / "Windows Kits/10/bin"
    signtools = sorted(sdk.glob("*/x64/signtool.exe"))
    if not signtools:
        raise ValueError("Runner Windows SDK SignTool unavailable")
    with open(os.environ["GITHUB_PATH"], "a", encoding="utf-8") as path:
        path.write(str(signtools[-1].parent) + "\n")


def record(paired=False):
    guard()
    if paired:
        return record_pair()
    source, output = paths()
    binary = output / "airk.exe"
    if binary.is_symlink() or source.is_symlink() or (output / "signing.json").exists():
        raise ValueError("Linked binary or existing signing receipt rejected")
    policy = signer.AZURE_SIGNING
    identity = json.loads(signer.run([
        "pwsh", "-NoProfile", "-NonInteractive", "-File", ROOT / "scripts/verify-authenticode.ps1",
        "-Binary", binary, "-Publisher", policy["publisher"], "-IdentityEku", policy["identity_eku"]]))
    receipt = {"schema": "airk-native-signing/1", "platform": "Windows", "target": TARGET,
               "identity": identity["thumbprint"], "team_id": None, "azure": policy,
               "source_sha256": signer.digest(source), "binary_sha256": signer.digest(binary),
               "commit": signer.run(["git", "rev-parse", "HEAD"]).strip(),
               "cargo_lock_sha256": signer.digest(ROOT / "Cargo.lock"), "notarization": None}
    receipt["verification"] = signer.verify(binary, receipt)
    (output / "signing.json").write_text(json.dumps(receipt, indent=2) + "\n", encoding="utf-8")
    print("Verified Azure-signed Windows helper")


def signed_component(binary, source_sha256, commit, lock_digest):
    policy = signer.AZURE_SIGNING
    identity = json.loads(signer.run(["pwsh", "-NoProfile", "-NonInteractive", "-File", ROOT / "scripts/verify-authenticode.ps1",
                                     "-Binary", binary, "-Publisher", policy["publisher"], "-IdentityEku", policy["identity_eku"]]))
    return {"schema": "airk-native-signing/1", "platform": "Windows", "target": TARGET,
            "identity": identity["thumbprint"], "team_id": None, "azure": policy,
            "source_sha256": source_sha256, "binary_sha256": signer.digest(binary),
            "commit": commit, "cargo_lock_sha256": lock_digest, "notarization": None}


def record_pair():
    source = (ROOT / "artifacts/runtime" / TARGET).resolve(strict=True)
    output = (ROOT / "artifacts/signed" / TARGET).resolve(strict=True)
    if (output / "signing.json").exists():
        raise ValueError("Existing pair signing receipt rejected")
    commit = signer.run(["git", "rev-parse", "HEAD"]).strip()
    lock_digest = signer.digest(ROOT / "Cargo.lock")
    components = {}
    original = signer.pair_package().bounded_json(source / "airk-install.json")
    for name in signer.pair_package().runtime_builder().signing_names("windows", original["version"]):
        binary = output / "runtime" / name
        if binary.is_symlink() or (source / name).is_symlink():
            raise ValueError("Linked service component rejected")
        components[name] = signed_component(binary, signer.digest(source / name), commit, lock_digest)
    signer.finish_pair(source, output, TARGET, components, commit, lock_digest)


def signing_files(runtime):
    """Export only the exact versioned components already staged and verified."""
    guard()
    package = signer.pair_package()
    runtime = runtime.resolve(strict=True)
    install = package.bounded_json(runtime / "airk-install.json")
    build = package.bounded_json(runtime / "airk-build.json", 65_536)
    package.validate_runtime(runtime, install["version"], TARGET, build["source"])
    files = [str(runtime / name) for name in package.runtime_builder().signing_names("windows", install["version"])]
    if any("\n" in name or "\r" in name for name in files):
        raise ValueError("Unsafe signing component output")
    with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
        output.write("files<<AIRK_SIGNING_COMPONENTS\n" + "\n".join(files) + "\nAIRK_SIGNING_COMPONENTS\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("stage", choices=("prepare", "record", "list"))
    parser.add_argument("--pair", action="store_true")
    parser.add_argument("--runtime-dir", type=Path)
    args = parser.parse_args()
    if args.stage == "list":
        if args.runtime_dir is None:
            parser.error("list requires --runtime-dir")
        signing_files(args.runtime_dir)
    else:
        prepare(args.pair) if args.stage == "prepare" else record(args.pair)
