# SPDX-License-Identifier: Apache-2.0
"""Build and seal a host-native runtime; never package/publish a VSIX."""
import argparse
import contextlib
import functools
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import platform
import plistlib
import re
import secrets
import shutil
import subprocess
import tempfile
import tomllib


ROOT = Path(__file__).resolve().parents[1]


def load_script(name):
    specification = importlib.util.spec_from_file_location(name.replace("-", "_"), Path(__file__).with_name(name + ".py"))
    module = importlib.util.module_from_spec(specification)
    specification.loader.exec_module(module)
    return module


@functools.cache
def split_receipts():
    """The C7 owner, loaded beside this file (not through ROOT, which tests may relocate)."""
    specification = importlib.util.spec_from_file_location("airk_split_receipts", Path(__file__).with_name("split_receipts.py"))
    module = importlib.util.module_from_spec(specification)
    specification.loader.exec_module(module)
    return module


def staged_output(command, operating_system, timeout=None):
    # An executable path and its process working directory are independent.
    # Windows probes use the repository directory, including when called from elsewhere.
    cwd = None
    if operating_system == "windows":
        command = [str(Path(command[0]).absolute()), *command[1:]]
        cwd = ROOT
    return subprocess.check_output(command, cwd=cwd, text=True, encoding="utf-8", timeout=timeout)


def verify_embedded_models(staging, operating_system, version="1.8.13"):
    executable = (service_executable(operating_system, version) if single_image_version(version)
                  else runtime_executables(operating_system, version)[1])
    report = json.loads(staged_output([str(staging / executable), "--verify-bundled-models"], operating_system))
    return load_script("model-policy").verify_embedded(report)


def profile_arguments(profile):
    """Cargo's profile selection: `debug`, `release` (CI and published builds) or `release-local`."""
    if profile == "release":
        return ["--release"]
    if profile == "release-local":
        return ["--profile", "release-local"]
    if profile == "debug":
        return []
    raise ValueError(f"unknown build profile {profile!r}")


def msvc_environment(environment=None):
    # Limit the VS developer-shell telemetry setting to the tool process tree.
    source = os.environ if environment is None else environment
    return {**source, "VSCMD_SKIP_SENDTELEMETRY": "1"}


def cargo_binary(name, profile, features, package="airk-cli", environment=None):
    """The one Cargo build owner: `airksvc` from airk-cli (shipping features), `airk` from its crate."""
    command = ["cargo", "build", "--locked", "-p", package, "--bin", name,
               "--no-default-features", "--message-format=json-render-diagnostics", "--timings"]
    command += profile_arguments(profile)
    if features:
        command += ["--features", features]
    if os.name == "nt":
        environment = msvc_environment(environment)
    result = subprocess.run(command, cwd=ROOT, text=True, encoding="utf-8",
                            stdout=subprocess.PIPE, check=True,
                            **({"env": environment} if environment is not None else {}))
    executable = None
    for line in result.stdout.splitlines():
        event = json.loads(line)
        if event.get("reason") == "compiler-artifact" and event.get("target", {}).get("name") == name:
            if event.get("executable"):
                executable = Path(event["executable"])
    if not executable or not executable.is_file():
        raise RuntimeError(f"Cargo did not produce {name}")
    return executable


PAIR_FEATURES = "airk-cli/local-inference"


def cargo_pair(profile, features=PAIR_FEATURES, environment=None):
    """Local installer builds: `airksvc` (shipping features) and `airk` in one Cargo invocation, so
    the crates both share compile once. Feature unification can change the features of crates already
    in `airkctl`'s graph, never add a crate; `check_lightweight_dependencies(unified=True)` proves the
    closure of this exact resolution."""
    command = ["cargo", "build", "--locked", "-p", "airk-cli", "--bin", "airksvc", "-p", "airkctl",
               "--bin", "airk", "--no-default-features", "--features", features,
               "--message-format=json-render-diagnostics", "--timings", *profile_arguments(profile)]
    if os.name == "nt":
        environment = msvc_environment(environment)
    result = subprocess.run(command, cwd=ROOT, text=True, encoding="utf-8",
                            stdout=subprocess.PIPE, check=True,
                            **({"env": environment} if environment is not None else {}))
    found = {}
    for line in result.stdout.splitlines():
        event = json.loads(line)
        name = event.get("target", {}).get("name")
        if event.get("reason") == "compiler-artifact" and name in ("airksvc", "airk") and event.get("executable"):
            found[name] = Path(event["executable"])
    for name in ("airksvc", "airk"):
        if name not in found or not found[name].is_file():
            raise RuntimeError(f"Cargo did not produce {name}")
    return found["airksvc"], found["airk"]


def airkctl_closure(tree_output):
    """Package names under the `airkctl` root of `cargo tree --prefix depth` output."""
    names, inside = set(), False
    for line in tree_output.splitlines():
        line = line.strip()
        if not line:
            continue
        digits = len(line) - len(line.lstrip("0123456789"))
        if digits == 0:
            continue
        depth, package = int(line[:digits]), line[digits:].split()[0]
        if depth == 0:
            inside = package == "airkctl"
        if inside:
            names.add(package)
    return names


def check_lightweight_dependencies(unified=False, features=PAIR_FEATURES, environment=None):
    """The CLI image's normal dependency closure has no inference crate (split plan §10.5.2).
    `unified` checks the closure under the paired build's feature resolution (`cargo_pair`)."""
    roots = ["-p", "airkctl"] + (["-p", "airk-cli", "--features", features] if unified else [])
    result = subprocess.check_output([
        "cargo", "tree", "--locked", *roots, "--no-default-features",
        "--edges", "normal", "--prefix", "depth", "--format", "{p}"],
        cwd=ROOT, text=True, encoding="utf-8",
        **({"env": environment} if environment is not None else {}))
    dependencies = airkctl_closure(result)
    if "airkctl" not in dependencies:
        raise RuntimeError("Cargo tree did not report the airkctl package")
    forbidden = sorted(name for name in dependencies
                       if name in ("tokenizers", "safetensors") or name.startswith(("candle-", "tract-")))
    if forbidden:
        raise RuntimeError(f"airk includes inference dependencies: {forbidden}")


def windows_import_tool():
    available = shutil.which("dumpbin")
    if available:
        return available
    # Plain PowerShell need not have loaded the Visual Studio developer shell.
    locator = Path(os.environ["ProgramFiles(x86)"]) / "Microsoft Visual Studio/Installer/vswhere.exe"
    installation = subprocess.check_output([str(locator), "-latest", "-products", "*", "-requires",
        "Microsoft.VisualStudio.Component.VC.Tools.x86.x64", "-property", "installationPath"], cwd=ROOT, text=True).strip()
    if not installation:
        raise RuntimeError("The installed Windows C toolchain has no import inspector")
    vc = Path(installation) / "VC"
    version = (vc / "Auxiliary/Build/Microsoft.VCToolsVersion.default.txt").read_text().strip()
    tool = vc / "Tools/MSVC" / version / "bin/Hostx64/x64/dumpbin.exe"
    if not tool.is_file():
        raise RuntimeError("The default Windows toolchain is missing dumpbin.exe")
    return str(tool)


def verify_static_imports(executable, operating_system):
    """Inspect the produced image's actual imports; missing tools fail closed."""
    command = {"windows": [windows_import_tool(), "/NOLOGO", "/DEPENDENTS"] if operating_system == "windows" else [],
               "macos": ["/usr/bin/otool", "-L"],
               "linux": ["readelf", "-d"]}[operating_system]
    windows = operating_system == "windows"
    command.append(str(Path(executable).absolute() if windows else executable))
    completed = subprocess.run(command, check=True, text=True, encoding="utf-8",
                               cwd=ROOT if windows else None, env=msvc_environment() if windows else None,
                               stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=60)
    report = completed.stdout
    if not report.strip() or len(report.encode("utf-8")) > 8192:
        raise RuntimeError("Native import report is empty or exceeds its bound")
    return {"schema": 1, "command": command, "stdout": report}


# The service links model inference. The separately shipped CLI must not link these crates.
INFERENCE_MARKERS = (b"candle-core-", b"candle-nn-", b"candle-transformers-", b"safetensors-", b"tokenizers-0.")
MAX_CLI_IMAGE_BYTES = 256 << 20


def scan_inference_markers(path):
    """Bounded, chunked scan of the CLI image for INFERENCE_MARKERS; oversize fails closed."""
    size = path.stat().st_size
    if not 0 < size <= MAX_CLI_IMAGE_BYTES:
        raise RuntimeError("CLI image is empty or exceeds its inspection bound")
    overlap = max(len(marker) for marker in INFERENCE_MARKERS) - 1
    found, tail = set(), b""
    with path.open("rb") as stream:
        while block := stream.read(1 << 20):
            window = tail + block
            found.update(marker for marker in INFERENCE_MARKERS if marker in window)
            tail = window[-overlap:]
    return sorted(marker.decode() for marker in found)


def verify_cli_imports(executable, operating_system):
    """Inspect the client imports and reject images containing inference code."""
    report = verify_static_imports(executable, operating_system)
    markers = scan_inference_markers(Path(executable))
    if markers:
        raise RuntimeError(f"airk image contains inference code markers: {markers}")
    return {**report, "inference_symbols": False}


def verify_model_smoke(staging, operating_system, version):
    executable = service_executable(operating_system, version)
    report = json.loads(staged_output([str(staging / executable), "--verify-model-smoke"],
                                     operating_system, timeout=120))
    try:
        return load_script("model-policy").verify_model_smoke(report)
    except ValueError as error:
        raise RuntimeError("Single-image embedded inference smoke contract differs") from error


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


# Admin/UI production inputs embedded in airk (split §10.5.4): sources, manifests, locks,
# the build script, generated contracts and the operations table build.mjs reads. Exact
# VSCode rows include the transitive shared-presentation/type closure and metadata
# codec browser alias, generated Node/declaration bytes and their canonical producer.
# The sealed bundle crates/airk-cli/admin-assets is already under "crates". No Node toolchain pin file
# exists (the pin is the workflow node-version); receipts record the Node/npm actually used.
FRONTEND_INPUTS = ("packages/admin", "packages/ui", "packages/contracts-gen",
                   # The browser and editor share the progress formatter under packages/ui.
                   "packages/vscode/package-lock.json",
                   "packages/vscode/package.json",
                   "packages/vscode/scripts/build-metadata-codec.cjs",
                   "packages/vscode/src/explorerContracts.ts",
                   "packages/vscode/src/explorerErrors.ts",
                   "packages/vscode/src/explorerEvidenceCore.ts",
                   "packages/vscode/src/explorerFacts.ts",
                   "packages/vscode/src/explorerReviewCore.ts",
                   "packages/vscode/src/explorerSearch.ts",
                   "packages/vscode/src/explorerStatus.ts",
                   "packages/vscode/src/generated/readBudget.ts",
                   "packages/vscode/src/indexingCatalog.ts",
                   "packages/vscode/src/managementStatus.ts",
                   "packages/vscode/src/nativeMessageLimits.ts",
                   "packages/vscode/src/nativeMetadataCodec.d.ts",
                   "packages/vscode/src/nativeMetadataCodec.js",
                   "packages/vscode/src/publications.ts",
                   "packages/vscode/src/serviceLifecycle.ts",
                   "packages/vscode/src/sourceVerification.ts",
                   "packages/vscode/src/evidenceRows.ts",
                   "packages/vscode/src/uiPilotContract.ts", "packages/vscode/src/adminUiContract.ts", "packages/vscode/src/generated/i2.ts",
                   "packages/vscode/src/agentFacts.ts",
                   "packages/vscode/src/editorWebview/evidenceDesk.ts",
                   "packages/vscode/src/editorWebview/evidencePage.ts",
                   "packages/vscode/src/errorCatalog.d.ts",
                   "packages/vscode/src/generated/i3.d.ts",
                   "packages/vscode/src/management/pageState.ts",
                   "packages/vscode/src/management/serviceRequestPage.ts",
                   "packages/vscode/src/savedSourceObservation.ts",
                   "packages/vscode/src/scoringPresentation.ts",
                   "packages/vscode/src/workbench/contracts.ts",
                   "packages/vscode/src/workbenchRecordIntents.ts",
                   "packages/vscode/src/workbench/reviewIntents.ts",
                   "packages/vscode/src/workbench/evidenceReads.ts",
                   "packages/vscode/src/workbenchRecipeScope.ts",
                   "fixtures/split/i3/admin_operations.json", "scripts/build-admin-assets.py",
                   "scripts/split_receipts.py", "scripts/standalone-installer-contract.py")


def compiled_literal_inputs(files, audit=None):
    """Conservatively seal literal Rust data includes, including test includes.

    Literal and manifest-relative forms name source bytes directly. Generated
    OUT_DIR model data is owned by airk-host/build.rs and the qualified bundled
    model catalog/provisioner; generated Admin data is owned by airk-https's
    build script and FRONTEND_INPUTS. Those generator sources are already under
    crates. The service authenticates the model inputs against its catalogs.
    This is a bounded source inventory, not a Rust macro expansion engine.
    """
    string = r'"(?:[^"\\]|\\.)*"'
    literal = re.compile(r'include_(?:str|bytes)!\s*\(\s*(' + string + r')\s*,?\s*\)')
    manifest = re.compile(r'include_(?:str|bytes)!\s*\(\s*concat!\s*\(\s*env!\s*\(\s*"CARGO_MANIFEST_DIR"\s*\)\s*,((?:\s*' + string + r'\s*,?)+)\s*\)\s*,?\s*\)')
    dependencies = set()
    for name in files:
        path = ROOT / os.fsdecode(name)
        if path.suffix != ".rs" or not path.is_file() or not path.is_relative_to(ROOT / "crates"):
            continue
        text = path.read_text(encoding="utf-8")
        if len(text.encode("utf-8")) > 4 * 1024 * 1024:
            raise RuntimeError("Rust embed source inventory exceeds file bound")
        crate = ROOT / "crates" / path.relative_to(ROOT / "crates").parts[0]
        paths = [(path.parent, json.loads(match[1])) for match in literal.finditer(text)]
        paths += [(crate, "".join(json.loads(value) for value in re.findall(string, match[1])).lstrip("/"))
                  for match in manifest.finditer(text)]
        for parent, value in paths:
            selected = parent / value
            resolved = selected.resolve()
            if selected.is_symlink() or not resolved.is_relative_to(ROOT) or not selected.is_file():
                raise RuntimeError("Compiled source input is missing or escapes the runtime workspace")
            for ancestor in selected.parents:
                if ancestor == ROOT:
                    break
                if ancestor.is_symlink():
                    raise RuntimeError("Compiled source input is redirected")
            dependencies.add(os.fsencode(resolved.relative_to(ROOT).as_posix()))
            if audit is not None:
                audit.append({"source": path.relative_to(ROOT).as_posix(),
                              "input": resolved.relative_to(ROOT).as_posix(), "owner": "runtime source seal"})
    if len(dependencies) > 16_384:
        raise RuntimeError("Compiled source dependency inventory exceeds bound")
    return dependencies


def source_identity():
    names = subprocess.check_output([
        "git", "-c", f"safe.directory={ROOT.as_posix()}", "ls-files", "-z",
        "--cached", "--others", "--exclude-standard", "--", "Cargo.toml", "Cargo.lock",
        "rust-toolchain.toml", ".cargo", "crates", "scripts/build-service-runtime.py",
        "scripts/provision-local-model.py", "scripts/model-build-inputs.py", "scripts/model-policy.py",
        "scripts/indexing-plan/convert_checkpoints.py",
        # airk-process::signature embeds this policy into both native images.
        "scripts/signing-identity.json", "fixtures/models/model-policy.json",
        "scripts/macho-identity.py",
        "scripts/license-notices.py", "LICENSE", "NOTICE", "THIRD_PARTY_NOTICES.md", "third_party",
        "scripts/workbench-scoring/gte-catalog.json",
        "scripts/workbench-scoring/LICENSE-Apache-2.0.txt", "scripts/workbench-scoring/NOTICE.md",
        *FRONTEND_INPUTS], cwd=ROOT)
    result = hashlib.sha256()
    files = set(name for name in names.split(b"\0") if name)
    files.update(compiled_literal_inputs(files))
    files = sorted(files)
    for name in files:
        path = ROOT / os.fsdecode(name)
        if path.is_symlink() or not path.resolve().is_relative_to(ROOT):
            raise RuntimeError("Source input escapes the runtime workspace")
        result.update(len(name).to_bytes(8, "big"))
        result.update(name)
        result.update(bytes.fromhex(digest(path)) if path.is_file() else b"missing")
    return {"sha256": result.hexdigest(), "files": len(files)}


@contextlib.contextmanager
def runtime_staging(destination, private_parent=None):
    if private_parent is None:
        with tempfile.TemporaryDirectory(prefix=".airk-runtime-stage-", dir=destination.parent) as path:
            yield Path(path)
        return

    parent = Path(private_parent).absolute()
    destination_parent = destination.parent.resolve(strict=True)
    if parent != parent.resolve(strict=True) or not parent.is_dir() or parent.parent != destination_parent:
        raise ValueError("Explicit private staging parent must be a real directory immediately under the destination parent")
    path = parent / (".airk-runtime-stage-" + secrets.token_hex(16))
    # Python 3.13 implements 0700 on Windows with an OWNER RIGHTS DACL.
    # The caller selected this dedicated private parent for its inherited DACL.
    path.mkdir(mode=0o777 if os.name == "nt" else 0o700)
    identity = path.stat(follow_symlinks=False)
    try:
        yield path
    finally:
        if os.path.lexists(path):
            if path.resolve(strict=True).parent != parent or not os.path.samestat(identity, path.stat(follow_symlinks=False)):
                raise RuntimeError("The original private staging directory was replaced")
            shutil.rmtree(path)


@contextlib.contextmanager
def runtime_output(destination, private_parent=None, *, diagnose=False):
    """Reserve the final Windows path before writing any executable."""
    if os.name != "nt":
        with runtime_staging(destination, private_parent) as staging:
            yield staging
            os.rename(staging, destination)
        return

    if private_parent is None:
        destination.mkdir(mode=0o700)
    else:
        # Carry the explicitly selected private DACL across on an EMPTY directory.
        # No executable has been written or launched when this reservation happens.
        with runtime_staging(destination, private_parent) as empty:
            os.rename(empty, destination)
    try:
        yield destination
    except Exception as error:
        if diagnose:
            try:
                evidence = load_script("windows-staging-diagnostics").snapshot(destination, destination)
                error.add_note(json.dumps(evidence))
            except Exception as diagnostic_error:
                error.add_note(f"Windows file-user diagnostic failed: {diagnostic_error}")
        # A scanner may still have these files open. Leave the incomplete output
        # for inspection. Packaging requires the final install manifest.
        raise


def publish_install_manifest(directory, contents):
    """Commit a new inventory or restore its exact archived bytes, metadata last."""
    if isinstance(contents, str):
        contents = contents.replace("\n", os.linesep).encode("utf-8")
    pending = directory / ".airk-install.pending"
    with pending.open("xb") as stream:
        stream.write(contents)
    pending.replace(directory / "airk-install.json")


def seal_install_payload(staging, version, operating_system, architecture):
    """Inventory the complete offline payload; its digest needs independent approval."""
    for name in ("LICENSE", "NOTICE", "THIRD_PARTY_NOTICES.md"):
        shutil.copyfile(ROOT / name, staging / name)
    # Every sealed payload is distributable: unresolved license dispositions block it.
    subprocess.run([os.sys.executable, str(ROOT / "scripts" / "license-notices.py"),
                    "--output", str(staging / "notices"), "--release"], cwd=ROOT, check=True)
    files = {item.relative_to(staging).as_posix(): digest(item)
             for item in sorted(staging.rglob("*")) if item.is_file()}
    if len(files) > 2048:
        raise RuntimeError("Offline runtime inventory exceeds installer file budget")
    schema = split_receipts().INSTALL_MANIFEST if split_pair_version(version) else 1
    manifest = {"schema": schema, "version": version, "os": operating_system,
                "arch": architecture, "files": files}
    return json.dumps(manifest, indent=2) + "\n"


def write_pair_metadata(staging, version, operating_system, architecture, admin_inventory_sha256=None):
    executables = runtime_executables(operating_system, version)
    if split_pair_version(version):
        i1, i2 = interface_versions()
        manifest = {"schema": split_receipts().PAIR_METADATA, "version": version, "os": operating_system, "arch": architecture,
                    "airk_sha256": digest(staging / executables[0]), "airkctl_sha256": digest(staging / executables[1]),
                    "i1_protocol": i1, "i2_contract": i2, "admin_inventory_sha256": admin_inventory_sha256}
        split_receipts().validate_pair_metadata(manifest)
        (staging / "airk-runtime.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
        for executable in executables:
            identity = staged_output(version_command(staging, executable, version), operating_system).strip()
            if identity != f"{Path(executable).stem} {version}":
                raise RuntimeError(f"Unexpected executable identity: {identity}")
        return manifest
    manifest = {"schema": 2 if single_image_version(version) else 1,
                "version": version, "os": operating_system, "arch": architecture,
                "airk_sha256": digest(staging / executables[0])}
    if not single_image_version(version):
        manifest["embed_sha256"] = digest(staging / executables[1])
    (staging / "airk-runtime.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    for executable in executables:
        identity = staged_output([str(staging / executable), "--version"], operating_system).strip()
        if identity != f"{Path(executable).stem} {version}":
            raise RuntimeError(f"Unexpected executable identity: {identity}")
    return manifest


def runtime_names(operating_system):
    """Historical schema-1 pair names; modern callers use runtime_executables."""
    if operating_system == "macos":
        return ("AIRK.app/Contents/MacOS/airk", "AIRK.app/Contents/MacOS/airk-embed")
    return ("airk.exe", "airk-embed.exe") if operating_system == "windows" else ("airk", "airk-embed")


def single_image_version(version):
    return tuple(int(value) for value in version.split(".")) >= (1, 8, 14)


def split_pair_version(version):
    """The split pair gate (`airksvc` service + `airk` CLI); one owner in split_receipts.py."""
    return split_receipts().split_version(version)


def split_images(operating_system):
    images = split_receipts().IMAGES[operating_system]
    return (images["airk"], images["airkctl"])


def runtime_executables(operating_system, version):
    if split_pair_version(version):
        return split_images(operating_system)
    names = runtime_names(operating_system)
    return names[:1] if single_image_version(version) else names


def service_executable(operating_system, version):
    """The service image by name: model checks, smoke and self-test never run on airk."""
    if split_pair_version(version):
        return split_images(operating_system)[0]
    return runtime_executables(operating_system, version)[0]


def version_command(staging, executable, version):
    """`--version` probe. The split service image parses arguments only behind the U93 interim role."""
    path = str(staging / executable)
    if split_pair_version(version) and Path(executable).stem == "airksvc":
        return [path, "__airk_role", "setup-interim", "--version"]
    return [path, "--version"]


def _rust_constant(relative, name):
    text = (ROOT / relative).read_text(encoding="utf-8")
    values = re.findall(rf"^pub const {name}: u32 = ([0-9]+);$", text, re.MULTILINE)
    if len(values) != 1:
        raise RuntimeError(f"Expected exactly one {name} in {relative}")
    return int(values[0])


def interface_versions():
    """(I1 protocol, I2 contract) read from their Rust owners, which source_identity() covers."""
    return (_rust_constant("crates/airk-core/src/service.rs", "PROTOCOL_VERSION"),
            _rust_constant("crates/airkctl/src/contract/mod.rs", "I2_CONTRACT"))


def runtime_metadata_matches(metadata, version, operating_system, architecture, files):
    """Strict versioned decoder: absence of a legacy helper is never inferred."""
    names = runtime_executables(operating_system, version)
    if split_pair_version(version):
        try:
            split_receipts().validate_pair_metadata(metadata)
        except ValueError:
            return False
        return (all(files.get(name) for name in names) and metadata["version"] == version
                and (metadata["os"], metadata["arch"]) == (operating_system, architecture)
                and (metadata["airk_sha256"], metadata["airkctl_sha256"]) == (files[names[0]], files[names[1]]))
    expected = {"schema": 2 if single_image_version(version) else 1,
                "version": version, "os": operating_system, "arch": architecture,
                "airk_sha256": files.get(names[0])}
    if not single_image_version(version):
        expected["embed_sha256"] = files.get(names[1])
    return all(files.get(name) for name in names) and metadata == expected


def signing_names(operating_system, version="1.6.0"):
    names = runtime_executables(operating_system, version)
    if operating_system == "macos":
        if standalone_launcher_version(version):
            names += (launcher_name(operating_system, version),)
    return names


def standalone_launcher_version(version):
    return (1, 8, 8) <= tuple(int(v) for v in version.split(".")) < (1, 8, 14)


def launcher_name(operating_system, version):
    if operating_system == "macos" and standalone_launcher_version(version):
        return "AIRK.app/Contents/MacOS/airk-launcher-image"
    return service_executable(operating_system, version)


def macos_bundle_files(version):
    """Static signed resources; mutable install/control paths never enter the bundle."""
    entry = "login-serve" if tuple(map(int, version.split("."))) >= (1, 8, 14) else "login-foreground"
    direct = tuple(map(int, version.split("."))) >= (1, 8, 201)
    service = Path(service_executable("macos", version)).name if direct else "airk"
    files = {"AIRK.app/Contents/Info.plist": plistlib.dumps({
        "CFBundleIdentifier": "io.iokaio.airk.service", "CFBundleName": "AIRK Service",
        "CFBundleExecutable": service, "CFBundlePackageType": "APPL",
        "CFBundleVersion": version, "CFBundleShortVersionString": version,
        "LSMinimumSystemVersion": "13.3" if tuple(map(int, version.split("."))) >= (1, 6, 0) else "13.0", "LSBackgroundOnly": True,
    }, sort_keys=True)}
    for channel in ("stable", "preview"):
        label = "io.iokaio.airk.service." + channel
        files[f"AIRK.app/Contents/Library/LaunchAgents/{label}.plist"] = plistlib.dumps({
            "Label": label, "BundleProgram": f"Contents/MacOS/{service}",
            "ProgramArguments": ([service, "__airk_role", "service-login-current"]
                                 if direct
                                 else ["airk", "runtime", entry, "--channel", channel]),
            "RunAtLoad": True, "KeepAlive": {"SuccessfulExit": False},
            "ThrottleInterval": 30, "ProcessType": "Background",
        }, sort_keys=True)
    return files


def arrange_macos_bundle(staging, version):
    executables = runtime_executables("macos", version)
    sources = tuple(Path(image).name for image in executables) if split_pair_version(version) else ("airk", "airk-embed")
    for source, destination in zip(sources, executables):
        target = staging / destination
        target.parent.mkdir(parents=True, exist_ok=True)
        (staging / source).rename(target)
    if standalone_launcher_version(version):
        # Outer bundle signing binds CFBundleExecutable to its resource seal.
        # Keep a distinct nested standalone image, signed before sealing the app;
        # only this separately inventoried file is copied into the stable launcher.
        image = staging / launcher_name("macos", version)
        shutil.copyfile(staging / executables[0], image)
        image.chmod(0o755)
    for name, data in macos_bundle_files(version).items():
        target = staging / name
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(data)


def sign_development_macos_bundle(staging):
    # An ad-hoc signature enables native development fixtures. It is never a
    # Developer ID, notarization or independent distribution-approval claim.
    # Ad-hoc code has no Team ID for hardened-runtime library validation.
    # Clear runtime flags on these development copies; sign-native.py applies
    # Developer ID and hardened runtime to every release signing component.
    version = plistlib.loads((staging / "AIRK.app/Contents/Info.plist").read_bytes())["CFBundleVersion"]
    # The split CLI is nested code: sign it before sealing the bundle.
    if split_pair_version(version):
        cli = staging / split_images("macos")[1]
        subprocess.run(["/usr/bin/codesign", "--force", "--sign", "-", "--options", "0",
                        "--timestamp=none", str(cli)], check=True)
    image = staging / "AIRK.app/Contents/MacOS/airk-launcher-image"
    if image.exists():
        subprocess.run(["/usr/bin/codesign", "--force", "--sign", "-", "--options", "0",
                        "--timestamp=none", str(image)], check=True)
    subprocess.run(["/usr/bin/codesign", "--force", "--sign", "-", "--options", "0",
                    "--timestamp=none", str(staging / "AIRK.app")], check=True)
    subprocess.run(["/usr/bin/codesign", "--verify", "--strict", str(staging / "AIRK.app")], check=True)


def qualify_staged_runtime(staging, version, operating_system, architecture, profile,
                           source, admin_inventory=None, admin_block=None,
                           observe_source=None, development_macos_signing=False, before_seal=None):
    """Qualify and seal the actual staged images, without invoking Cargo.

    Every producer freezes inputs before compiling and passes those observations
    here. Signing precedes this boundary, so metadata and import/model probes
    describe the exact signed copies that packaging consumes. Containers supply
    their bounded COPY-input observer instead of inventing Git provenance.
    """
    observe_source = source_identity if observe_source is None else observe_source
    split = split_pair_version(version)
    if split and (admin_inventory is None or admin_block is None):
        raise RuntimeError("Split staging requires the checked Admin inventory")
    # These are the producer's post-signing copies, before any probe can run.
    # Metadata must describe exactly these bytes, not a replacement introduced
    # between a successful probe and the later metadata/hash observation.
    images = {name: digest(staging / name) for name in runtime_executables(operating_system, version)}
    verify_embedded_models(staging, operating_system, version)
    if observe_source() != source:
        raise RuntimeError("Native source changed during the runtime build; staging was not published")
    if development_macos_signing and operating_system == "macos":
        sign_development_macos_bundle(staging)
        # The canonical developer-Mac route signs here, before import/smoke
        # probes; its final metadata intentionally identifies those signed bytes.
        images = {name: digest(staging / name) for name in images}
    imports = verify_static_imports(staging / service_executable(operating_system, version), operating_system)
    cli_imports = (verify_cli_imports(staging / runtime_executables(operating_system, version)[1], operating_system)
                   if split else None)
    if any(digest(staging / name) != expected for name, expected in images.items()):
        raise RuntimeError("Staged runtime images changed during qualification")
    if split:
        manifest = write_pair_metadata(staging, version, operating_system, architecture, admin_block["inventory_sha256"])
    else:
        manifest = write_pair_metadata(staging, version, operating_system, architecture)
    if any(digest(staging / name) != expected for name, expected in images.items()):
        raise RuntimeError("Staged runtime images changed during metadata publication")
    # Exercise the final executable receipt, not a receipt-less development
    # directory. A runtime that cannot consume its own emitted metadata fails.
    model_smoke = verify_model_smoke(staging, operating_system, version)
    if observe_source() != source:
        raise RuntimeError("Native source changed during the paired build; staging was not published")
    rustc = subprocess.check_output(["rustc", "--version", "--verbose"], text=True, encoding="utf-8").strip()
    if split:
        if load_script("build-admin-assets").block_from_inventory(admin_inventory) != admin_block:
            raise RuntimeError("Admin bundle changed during the build; staging was not published")
        receipt = {"schema": split_receipts().BUILD_RECEIPT, "source": source, "profile": profile, "runtime": manifest, "rustc": rustc,
                   "static_imports": imports, "airkctl_static_imports": cli_imports,
                   "embedded_model_smoke": model_smoke, "admin_assets": admin_block}
        split_receipts().validate_build_receipt(receipt)
    else:
        receipt = {"schema": 1, "source": source, "profile": profile,
                   "runtime": manifest, "rustc": rustc,
                   "static_imports": imports, "embedded_model_smoke": model_smoke}
    receipt_text = json.dumps(receipt, indent=2) + "\n"
    if len(receipt_text.encode("utf-8")) > 16_384:
        raise RuntimeError("Complete build receipt exceeds the native metadata bound")
    (staging / "airk-build.json").write_text(receipt_text, encoding="utf-8")
    if before_seal is not None:
        before_seal(receipt)
    install_manifest = seal_install_payload(staging, version, operating_system, architecture)
    if observe_source() != source:
        raise RuntimeError("Native source changed during offline payload staging")
    if split and load_script("build-admin-assets").block_from_inventory(admin_inventory) != admin_block:
        raise RuntimeError("Admin inputs changed during offline payload staging")
    if any(digest(staging / name) != expected for name, expected in images.items()):
        raise RuntimeError("Staged runtime images changed during offline payload staging")
    publish_install_manifest(staging, install_manifest)
    return receipt


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--destination", type=Path, required=True)
    parser.add_argument("--diagnose-publish", action="store_true",
                        help="On a Windows publish failure, report file holders at the final runtime path")
    parser.add_argument("--staging-parent", type=Path,
                        help="Dedicated, access-checked private directory under the destination parent")
    parser.add_argument("--profile", choices=["debug", "release", "release-local"], default="debug")
    parser.add_argument("--admin-inventory", type=Path, default=ROOT / "artifacts/admin/admin-assets.json",
                        help="Split versions: the inventory scripts/build-admin-assets.py wrote after its checks")
    args = parser.parse_args()
    if platform.system() == "Darwin":
        configured = os.environ.get("MACOSX_DEPLOYMENT_TARGET", "13.3")
        if configured != "13.3":
            raise RuntimeError("The Mac bundle requires MACOSX_DEPLOYMENT_TARGET=13.3; qualify another baseline separately")
        os.environ["MACOSX_DEPLOYMENT_TARGET"] = "13.3"
    destination = args.destination.absolute()
    if destination.exists() or destination.is_symlink():
        raise SystemExit("Destination already exists; select a fresh runtime directory")
    destination.parent.mkdir(parents=True, exist_ok=True)
    version = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["workspace"]["package"]["version"]
    if not single_image_version(version):
        # This tree no longer contains the airk-embed helper target. Historical
        # pair payloads are built from their tagged sources and build scripts.
        raise SystemExit(f"Version {version} needs a historical runtime pair; build it from its tagged source")
    split = split_pair_version(version)
    admin_block = None
    if split:
        # The sealed admin bundle is verified before compiling: the checked inventory must
        # equal the committed bundle (a stale or edited bundle stops the build).
        if not args.admin_inventory.is_file():
            raise SystemExit("Split builds need the admin inventory; run scripts/build-admin-assets.py first")
        admin = load_script("build-admin-assets")
        admin_inventory = json.loads(args.admin_inventory.read_text(encoding="utf-8"))
        admin_block = admin.block_from_inventory(admin_inventory)
        check_lightweight_dependencies()
    source = source_identity()
    load_script("model-policy").catalog()
    with runtime_output(destination, args.staging_parent, diagnose=args.diagnose_publish) as staging:
        main_binary = cargo_binary("airksvc", args.profile, "local-inference")
        shutil.copy2(main_binary, staging / main_binary.name)
        if split:
            cli_binary = cargo_binary("airk", args.profile, None, package="airkctl")
            shutil.copy2(cli_binary, staging / cli_binary.name)
        operating_system = {"Windows": "windows", "Darwin": "macos", "Linux": "linux"}.get(platform.system())
        architecture = {"amd64": "x86_64", "x86_64": "x86_64", "arm64": "aarch64", "aarch64": "aarch64"}.get(platform.machine().lower())
        if not operating_system or not architecture:
            raise RuntimeError("Unsupported host runtime pair target")
        if operating_system == "macos":
            arrange_macos_bundle(staging, version)
        qualify_staged_runtime(staging, version, operating_system, architecture, args.profile,
                               source, admin_inventory if split else None, admin_block,
                               development_macos_signing=True)
    print(f"Staged {version} {args.profile} runtime: {destination}")


if __name__ == "__main__":
    main()
