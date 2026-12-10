# SPDX-License-Identifier: Apache-2.0
"""Link the fixture observer to a completed, pinned predecessor Cargo build."""
import argparse
import json
from pathlib import Path
import subprocess

PIN = "3f2d6dbd814d48147d91854c80a62ad8b05a7469"
DIRECT = {"airk_kernel", "airk_core", "airk_store", "airk_retrieval", "anyhow", "serde_json"}


def build(checkout, build_log, output):
    if subprocess.check_output(["git", "-C", checkout, "rev-parse", "HEAD"], text=True).strip() != PIN:
        raise ValueError("unexpected predecessor checkout")
    if subprocess.check_output(["git", "--no-optional-locks", "-C", checkout, "status",
                                "--porcelain", "--untracked-files=no"]):
        raise ValueError("modified predecessor sources")
    libs = {}
    paths = set()
    for line in build_log.read_text(encoding="utf-8-sig").splitlines():
        row = json.loads(line)
        if row["reason"] == "build-script-executed":
            paths.update(row["linked_paths"])
        if row["reason"] != "compiler-artifact":
            continue
        name = row["target"]["name"]
        for path in map(Path, row["filenames"]):
            if path.suffix in {".rlib", ".dll", ".so", ".dylib"}:
                paths.add("dependency=" + str(path.parent))
            if path.suffix == ".rlib" and name in DIRECT:
                if name.startswith("airk_") and not Path(row["manifest_path"]).resolve().is_relative_to(checkout.resolve()):
                    raise ValueError("AIRK artifact belongs to a different checkout")
                libs[name] = path
    if set(libs) != DIRECT or output.exists():
        raise ValueError("incomplete build or existing output")
    # Cargo reports the top-level requested crate under its public alias. Its
    # transitive dependencies remain in the target's hashed deps directory.
    paths.add("dependency=" + str(libs["airk_kernel"].parent / "deps"))
    command = ["rustc", "--edition=2024", "-C", "debuginfo=0", "-o", output,
               Path(__file__).with_name("capture.rs")]
    for path in sorted(paths):
        command.extend(["-L", path])
    for name, path in sorted(libs.items()):
        command.extend(["--extern", f"{name}={path}"])
    arguments = output.with_suffix(".args")
    with arguments.open("x", encoding="utf-8", newline="\n") as handle:
        for argument in command[1:]:
            handle.write(str(argument) + "\n")
    subprocess.run(["rustc", "@" + str(arguments)], check=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("checkout", type=Path)
    parser.add_argument("cargo_json", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    build(args.checkout, args.cargo_json, args.output)
