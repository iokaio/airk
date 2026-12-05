# SPDX-License-Identifier: Apache-2.0
"""Build the Windows debug pair for a private portable I4 journey."""
import argparse
import importlib.util
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import tomllib

ROOT = Path(__file__).resolve().parent.parent


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--destination", type=Path, required=True)
    parser.add_argument("--staging-parent", type=Path, required=True)
    parser.add_argument("--admin-inventory", type=Path, required=True)
    args = parser.parse_args()
    if platform.system() != "Windows" or platform.machine().lower() not in ("amd64", "x86_64"):
        parser.error("This fixture requires the native Windows x64 host")
    if os.environ.get("GITHUB_ACTIONS"):
        parser.error("The private fixture cannot be built in the release workflow")
    destination = args.destination.absolute()
    boundary = ROOT / "artifacts/portable-i4-fixture"
    if (not boundary.is_dir() or boundary.resolve(strict=True) != boundary
            or destination.parent.resolve(strict=True) != destination.parent
            or not destination.parent.is_relative_to(boundary)
            or destination.exists() or destination.is_symlink()):
        parser.error("Use a new destination below the checked private portable-i4-fixture artifact root")

    spec = importlib.util.spec_from_file_location(
        "private_fixture_runtime", ROOT / "scripts/build-service-runtime.py")
    builder = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(builder)
    if subprocess.check_output(
            ["git", "--no-optional-locks", "status", "--porcelain=v1"], cwd=ROOT).strip():
        parser.error("Build the fixture from a clean committed tree")

    admin_inventory = json.loads(args.admin_inventory.read_text(encoding="utf-8"))
    admin_block = builder.load_script("build-admin-assets").block_from_inventory(admin_inventory)
    version = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["workspace"]["package"]["version"]
    # The CLI is only a dev-dependency of airk-cli. Enable its feature on the CLI build root.
    features = builder.PAIR_FEATURES + ",airk-cli/test-i4-fixture,airkctl/test-i4-fixture"
    builder.check_lightweight_dependencies(unified=True, features=features)
    builder.load_script("int8-policy").catalog()
    source = builder.source_identity()
    static_inputs = builder.verify_static_inputs()
    with builder.runtime_staging(destination, args.staging_parent) as staging:
        for binary in builder.cargo_pair("debug", features=features):
            shutil.copy2(binary, staging / binary.name)
        # Clap exits at --version before fixture admission or any profile lookup.
        cli = staging / "airk.exe"
        result = subprocess.run(
            [str(cli), "--fixture-i4-root", str(staging / "absent"), "--version"],
            check=True, capture_output=True, text=True, encoding="utf-8", timeout=10,
        )
        if result.stdout.strip() != f"airk {version}":
            raise ValueError("Private CLI does not recognize the fixture selector")
        builder.qualify_staged_runtime(
            staging, version, "windows", "x86_64", "debug", source, static_inputs,
            admin_inventory, admin_block,
        )
        builder.publish_staging(staging, destination)
    print(f"Staged private Windows I4 debug runtime at {destination}")


if __name__ == "__main__":
    main()
