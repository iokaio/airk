# SPDX-License-Identifier: Apache-2.0
"""Build an installation-free AIRK runtime for this platform under builds/.

Shared by build.ps1 and build.sh. The output folder name starts with a UTC
timestamp (YYYYMMDD-HHMMSS) so folders sort chronologically. Nothing is
installed: no PATH, profile, login-startup or per-user runtime changes.
"""
import argparse
import hashlib
import importlib.util
import json
import os
import shutil
from datetime import datetime, timezone
from pathlib import Path
import platform
import subprocess
import sys
import tomllib

ROOT = Path(__file__).resolve().parents[1]
OPERATING_SYSTEMS = {"Windows": "windows", "Darwin": "macos", "Linux": "linux"}
ARCHITECTURES = {"amd64": "x86_64", "x86_64": "x86_64", "arm64": "aarch64", "aarch64": "aarch64"}

TARGETS = {("windows", "x86_64"): "x86_64-pc-windows-msvc",
           ("linux", "x86_64"): "x86_64-unknown-linux-gnu",
           ("macos", "x86_64"): "x86_64-apple-darwin",
           ("macos", "aarch64"): "aarch64-apple-darwin"}
# Exact public dependency closure for the copied canonical experiment. The model
# catalog also supports the explicit optional predecessor helper; no private or
# generated checkout state is copied.
SUPPORT_FILES = {
    "scripts/check-service-clients.py": "tools/check-service-clients.py",
    "scripts/registry-settlements.json": "tools/registry-settlements.json",
    "scripts/arbiter-answer-eval/tool_names.py": "tools/arbiter-answer-eval/tool_names.py",
    "fixtures/split/catalog/public_tool_names.json": "fixtures/split/catalog/public_tool_names.json",
    "scripts/check-runtime-upgrade.py": "tools/check-runtime-upgrade.py",
    "scripts/split_receipts.py": "tools/split_receipts.py",
    "scripts/standalone-installer-contract.py": "tools/standalone-installer-contract.py",
    "scripts/build-service-runtime.py": "tools/build-service-runtime.py",
    "scripts/dev/assert-human-execution.ps1": "tools/dev/assert-human-execution.ps1",
    "scripts/workbench-scoring/gte-catalog.json": "scripts/workbench-scoring/gte-catalog.json",
    "scripts/model-policy.py": "tools/model-policy.py",
    "fixtures/models/model-policy.json": "fixtures/models/model-policy.json",
    "scripts/http_fixture.py": "tools/http_fixture.py",
    "scripts/test_time.py": "tools/test_time.py",
    "scripts/owned-runtime-processes.py": "tools/owned-runtime-processes.py",
    "crates/airk-retrieval/src/model_catalog.json": "crates/airk-retrieval/src/model_catalog.json",
    "examples/local_http_client.py": "examples/local_http_client.py",
}


def load_script(name):
    specification = importlib.util.spec_from_file_location(name.replace("-", "_"), ROOT / "scripts" / (name + ".py"))
    module = importlib.util.module_from_spec(specification)
    specification.loader.exec_module(module)
    return module


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream,"sha256").hexdigest()


def stage_support(output):
    recorded = {}
    for source_name, destination_name in SUPPORT_FILES.items():
        source, destination = ROOT / source_name, output / destination_name
        metadata = source.lstat()
        if (not source.is_file() or source.is_symlink() or metadata.st_nlink != 1
                or getattr(metadata,"st_file_attributes",0)&0x400 or metadata.st_size > 1024*1024):
            raise RuntimeError("Local experiment support must be bounded public regular files")
        expected = digest(source)
        destination.parent.mkdir(parents=True,exist_ok=True)
        with source.open("rb") as reader, destination.open("xb") as writer:
            shutil.copyfileobj(reader,writer,1024*1024)
        if digest(destination) != expected or digest(source) != expected:
            raise RuntimeError("Local experiment support changed during its copy")
        recorded[destination_name] = {"source":source_name,"sha256":expected}
    (output / "tools/input-manifest.json").write_text(json.dumps({"schema":1,"files":recorded},indent=2)+"\n",encoding="utf-8")
    return recorded


def build_environment(args):
    environment = dict(os.environ)
    models = Path(environment.get("AIRK_BUNDLED_MODEL_DIR",ROOT / "target/local-vector-model"))
    if not models.is_absolute():
        raise RuntimeError("AIRK_BUNDLED_MODEL_DIR must be absolute")
    model_command = [sys.executable, "-I", "-B", str(ROOT / "scripts/provision-local-model.py"),"--destination",str(models)]
    if args.source_directory:
        model_command.extend(["--source-directory", str(args.source_directory.resolve(strict=True))])
    subprocess.run(model_command,cwd=ROOT,env=environment,check=True)
    environment["AIRK_BUNDLED_MODEL_DIR"] = str(models)
    return environment


def git(*args):
    try:
        return subprocess.check_output(["git", "-c",f"safe.directory={ROOT.as_posix()}",*args], cwd=ROOT, text=True).strip()
    except (OSError, subprocess.CalledProcessError):
        return None


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--profile", choices=["release", "debug"], default="release")
    parser.add_argument("--source-directory", type=Path, help="Pinned publisher checkpoints and tokenizers for offline conversion")
    args = parser.parse_args()
    operating_system = OPERATING_SYSTEMS.get(platform.system())
    architecture = ARCHITECTURES.get(platform.machine().lower())
    target = TARGETS.get((operating_system,architecture))
    if not target:
        raise SystemExit(f"Unsupported build host: {platform.system()} {platform.machine()}")
    built = datetime.now(timezone.utc)
    name = f"{built:%Y%m%d-%H%M%S}-{operating_system}-{architecture}"
    output = ROOT / "builds" / name
    if output.exists():
        raise SystemExit(f"Build folder already exists: {output}")
    version = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["workspace"]["package"]["version"]
    builder = load_script("build-service-runtime")
    if not builder.split_pair_version(version):
        raise SystemExit("Use the version-matched build script for predecessor runtimes")
    output.mkdir(parents=True)
    environment = build_environment(args)
    # The runtime builder stages, verifies and seals the complete offline payload.
    subprocess.run([sys.executable, str(ROOT / "scripts" / "build-service-runtime.py"),
                    "--destination", str(output / "runtime"), "--profile", args.profile], cwd=ROOT, env=environment, check=True)
    relative_binary, relative_cli = builder.runtime_executables(operating_system, version)
    runtime = output / "runtime"
    manifest = json.loads((runtime / "airk-install.json").read_text(encoding="utf-8"))
    metadata = json.loads((runtime / "airk-runtime.json").read_text(encoding="utf-8"))
    if (any(manifest.get(name) != value for name,value in (("schema",builder.split_receipts().INSTALL_MANIFEST),("version",version),("os",operating_system),("arch",architecture)))
            or not builder.runtime_metadata_matches(metadata,version,operating_system,architecture,manifest["files"])
            or metadata["schema"] != builder.split_receipts().PAIR_METADATA or digest(runtime / relative_binary) != metadata["airk_sha256"]
            or digest(runtime / relative_cli) != metadata["airkctl_sha256"]):
        raise SystemExit("The runtime builder did not produce the current service and CLI inventory")
    forbidden = {"airk-embed","airk-embed.exe","airk-launcher","airk-launcher.exe","airk-service","airk-service.exe","airk-index","airk-index.exe","airk-source","airk-source.exe"}
    if any(Path(name).name in forbidden for name in manifest["files"]):
        raise SystemExit("Current runtime inventory contains a retired sidecar or alias")
    stage_support(output)
    binary = "runtime/" + relative_binary
    status = git("status","--porcelain")
    values = {"VERSION":version,"PLATFORM":f"{operating_system}-{architecture}","BUILT":f"{built:%Y-%m-%d %H:%M:%S} UTC",
              "COMMIT":git("rev-parse","HEAD") or "unknown","DIRTY":" (working-tree state unavailable)" if status is None else " (with uncommitted changes)" if status else "",
              "PROFILE":args.profile,"BIN":binary}
    readme = (ROOT / "scripts" / "local-build-README.md").read_text(encoding="utf-8")
    for key, value in values.items():
        readme = readme.replace("{{" + key + "}}", value)
    (output / "README.md").write_text(readme, encoding="utf-8", newline="\n")
    print(f"Local AIRK {version} build ({args.profile}): {output}")
    print(f"Run the owned canonical experiment: {sys.executable} {output / 'tools/check-service-clients.py'} --runtime-dir {output / 'runtime'} --files 1; see README.md")


if __name__ == "__main__":
    main()
