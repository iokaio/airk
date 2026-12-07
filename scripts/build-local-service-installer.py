# SPDX-License-Identifier: Apache-2.0
"""Force a local Windows AIRK Service installer build (split plan §10.5.1, U21, U22, U37).

Entry point: scripts/build-local-service-installer.ps1 -ForceBuild. Steps, stopping at the first
failure: prerequisites; the admin bundle check (scripts/build-admin-assets.py: `npm ci` and
`npm run check` in packages/admin); release `airksvc` (shipping inference) and lightweight `airk`,
both through build-service-runtime.py's one Cargo owner, with its verified static ORT inputs and
client Cargo dependency proof; the §9.5 staged layout (bin/, service/, notices/) with
`payload-inventory.json` (airk-service-payload/1, setup_role CONTRACT.md); signing; the Inno
script installers/windows/airk-service.iss; a receipt. Nothing is installed, started, trusted or
published.

Alternatively, --runtime-dir consumes one already tested canonical Windows pair
with --admin-inventory naming its sealed inventory. No Cargo or npm command runs
in this mode. Source, complete payload, static ORT and Admin closure must match
this checkout. Fresh signed copies still pass the canonical post-sign import,
model, metadata and complete-inventory checks; original pair bytes stay unchanged.

Signing (U22, U70): scripts/local_signing.py signs fresh copies of `airksvc.exe` and `airk.exe`
(the staged images), the Inno uninstaller (ISCC's manual-signing first pass stops after writing
it; the signed copy replaces it and ISCC runs again) and the outer installer EXE, each with an
`airk-native-signing-local/1` receipt in the run folder. Without Azure CLI access to the
Artifact Signing account the build stops; --unsigned labels everything unsigned (inventory `signing: null`,
artifact name `...-UNSIGNED-installer.exe`); setup refuses such a payload at placement
(`payload_unsigned`), so an unsigned installer is a packaging check, never an installable product.
"""
import argparse
import hashlib
import importlib.util
import json
from pathlib import Path
import shutil
import subprocess
import sys
import time
import tomllib

ROOT = Path(__file__).resolve().parent.parent
TARGET = "x86_64-pc-windows-msvc"
SCRIPT = ROOT / "installers/windows/airk-service.iss"
INVENTORY_SCHEMA = "airk-service-payload/1"
OUTPUT = ROOT / "artifacts/local-service-installer"


def load_script(name):
    spec = importlib.util.spec_from_file_location(name.replace("-", "_"), ROOT / "scripts" / f"{name}.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def digest(path):
    with path.open("rb") as source:
        return hashlib.file_digest(source, "sha256").hexdigest()


def admin_digests():
    """The I4 admin digests the airk image computes from its embedded bundle; one owner:
    scripts/build-admin-assets.py."""
    return load_script("build-admin-assets").digests()


class Steps:
    """Timed, logged steps; the receipt records each one."""

    def __init__(self, folder):
        self.folder = folder
        self.records = []

    def run(self, name, command, cwd=ROOT):
        started = time.monotonic()
        log = self.folder / f"{len(self.records):02d}-{name}.log"
        with log.open("w", encoding="utf-8") as stream:
            result = subprocess.run([str(part) for part in command], cwd=cwd, stdout=stream,
                                    stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL)
        self.records.append({"step": name, "command": [str(part) for part in command],
                             "seconds": round(time.monotonic() - started, 1),
                             "exit_code": result.returncode, "log": log.name})
        if result.returncode:
            raise RuntimeError(f"{name} failed ({result.returncode}); see {log}")

    def call(self, name, action):
        started = time.monotonic()
        value = action()
        self.records.append({"step": name, "seconds": round(time.monotonic() - started, 1)})
        return value


def prerequisites(iscc, *, consume=False):
    if sys.platform != "win32":
        raise SystemExit("The local service installer is built on Windows")
    tools = ("rustc", "pwsh", "git") if consume else ("cargo", "rustc", "npm", "node", "pwsh", "git")
    missing = [tool for tool in tools if shutil.which(tool) is None]
    if not iscc.is_file():
        missing.append(f"Inno Setup ISCC ({iscc})")
    if missing:
        raise SystemExit("Missing prerequisites: " + ", ".join(missing))


def stage(layout, airk, airkctl, version, signing, verified_notices=None, *, cuda=None, gte_cache=None, qualified_runtime=None):
    (layout / "bin").mkdir(parents=True)
    (layout / "service").mkdir()
    shutil.copy2(airkctl, layout / "bin/airk.exe")
    shutil.copy2(airk, layout / "service/airksvc.exe")
    if qualified_runtime is not None:
        for name in ("airk-install.json", "airk-runtime.json", "airk-build.json"):
            shutil.copyfile(qualified_runtime / name, layout / name)
    notices = layout / "notices"
    notices.mkdir()
    for name in ("LICENSE", "NOTICE", "THIRD_PARTY_NOTICES.md"):
        shutil.copyfile(ROOT / name, notices / name)
    if verified_notices is not None:
        shutil.copytree(verified_notices, notices / "dependencies")
    else:
        subprocess.run([sys.executable, str(ROOT / "scripts/license-notices.py"), "--output",
                        str(notices / "dependencies"), "--release"], cwd=ROOT, check=True)
    if cuda is not None and cuda.get("decision76"):
        # The Decision 76 owner stages and rechecks its exact roster.
        load_script("build-service-runtime").stage_cuda_projection(cuda, layout / "service")
    elif cuda is not None:
        load_script("cuda-package-provenance").stage_native_projection(
            cuda["projection"], layout / "service", cuda["handoff"])
    embedded_scorer = load_script("package-workbench-model")
    if embedded_scorer.required(version):
        embedded_scorer.stage(layout, "windows", cache=gte_cache)
    files = {item.relative_to(layout).as_posix(): {"sha256": digest(item), "bytes": item.stat().st_size}
             for item in sorted(layout.rglob("*")) if item.is_file()}
    inventory = {"schema": INVENTORY_SCHEMA, "version": version, "channel": "stable", "target": TARGET,
                 "executables": {"airkctl": "bin/airk.exe", "airk": "service/airksvc.exe"},
                 "files": files, "admin_assets": admin_digests(), "signing": signing}
    (layout / "payload-inventory.json").write_text(json.dumps(inventory, indent=1) + "\n", encoding="utf-8")
    return inventory


def windows_signing():
    """The install record's signing claim (I4 `Signing::Windows`), from the C10 identity."""
    identity = json.loads((ROOT / "scripts/signing-identity.json").read_text(encoding="utf-8"))["windows"]
    return {"platform": "windows", "publisher": identity["publisher"], "identity_eku": identity["identity_eku"]}


class Signer:
    """Signs fresh copies through the U70 adapter and keeps each receipt beside the run."""

    def __init__(self, folder, commit):
        self.adapter = load_script("local_signing")
        self.folder = folder
        self.commit = commit
        self.lock_sha256 = digest(ROOT / "Cargo.lock")
        self.receipts = {}

    def sign(self, name, source, output):
        document = self.adapter.sign(source, output, TARGET, self.commit, self.lock_sha256)
        (self.folder / f"signing-{name}.json").write_text(json.dumps(document, indent=1) + "\n", encoding="utf-8")
        self.receipts[name] = {"source_sha256": document["source_sha256"],
                               "binary_sha256": document["binary_sha256"], "identity": document["identity"]}
        return output


def compile_installer(steps, iscc, layout, output, artifact, uninstallers=None, name="iscc", allow_failure=False):
    version = json.loads((layout / "payload-inventory.json").read_text())["version"]
    definitions = {"AirkVersion": version,
                   "AirkPayload": layout, "AirkOutput": output, "AirkArtifact": artifact,
                   "AirkInventorySHA": digest(layout / "payload-inventory.json"),
                   "AirkBinarySHA": digest(layout / "service/airksvc.exe"),
                   "AirkCtlBinarySHA": digest(layout / "bin/airk.exe")}
    if not load_script("package-workbench-model").required(version):
        definitions["AirkLegacyLayout"] = "1"
    if (layout / "airk-install.json").is_file():
        definitions["AirkBuildMetadata"] = "1"
    if uninstallers is not None:
        definitions["AirkUninstallers"] = uninstallers
    if any(any(char in str(value) for char in ("\r", "\n", '"')) for value in definitions.values()):
        raise ValueError("Unsafe Inno Setup definition")
    command = [iscc, "/Qp", *[f"/D{key}={value}" for key, value in definitions.items()], SCRIPT]
    if allow_failure:
        try:
            steps.run(name, command)
        except RuntimeError:
            return False
        return True
    steps.run(name, command)
    return True


def signed_installer(steps, signer, iscc, layout, compiled, artifact, run):
    """Inno manual signing: pass one writes the unsigned uninstaller and stops; its signed copy
    replaces it; pass two embeds it; the outer EXE is signed as a fresh copy."""
    uninstallers = run / "uninstallers"
    uninstallers.mkdir()
    if compile_installer(steps, iscc, layout, compiled, artifact, uninstallers, "iscc-prepare", allow_failure=True):
        raise RuntimeError("ISCC did not stop at its unsigned-uninstaller boundary")
    candidates = [*uninstallers.glob("*.e32"), *uninstallers.glob("*.e64")]
    if len(candidates) != 1 or (compiled / f"{artifact}.exe").exists():
        raise RuntimeError("ISCC did not stop at its single unsigned-uninstaller boundary")
    cache = candidates[0]
    unsigned = digest(cache)
    signed = steps.call("sign-uninstaller", lambda: signer.sign("uninstaller", cache, run / "signed/uninstaller.exe"))
    shutil.copyfile(signed, cache)
    compile_installer(steps, iscc, layout, compiled, artifact, uninstallers, "iscc-build")
    if digest(cache) != digest(signed):
        raise RuntimeError("ISCC changed the signed uninstaller")
    built = compiled / f"{artifact}.exe"
    if not built.is_file():
        raise RuntimeError("ISCC did not produce the installer")
    final = run / f"{artifact}.exe"
    steps.call("sign-installer", lambda: signer.sign("installer", built, final))
    return final, unsigned



def verified_runtime(directory, version, source, static_inputs, admin_block, *, cuda=None):
    """Use the canonical complete C7 validator; never reconstruct missing metadata."""
    if directory.is_symlink() or not directory.is_dir():
        raise ValueError("Expected an existing tested runtime directory without redirection")
    directory = directory.resolve(strict=True)
    package = load_script("package-native")
    files, executables = package.validate_runtime(directory, version, TARGET, source, **({"cuda": cuda} if cuda is not None else {}))
    if tuple(executables) != ("airksvc.exe", "airk.exe"):
        raise ValueError("Tested Windows runtime must contain its exact service/client pair")
    build = package.bounded_json(directory / "airk-build.json", 65_536)
    if build["static_ort"] != static_inputs or build["admin_assets"] != admin_block:
        raise ValueError("Tested runtime static ORT or Admin inputs differ from this checkout")
    return {"directory": str(directory), "files": files, "build": build}


def runtime_input_receipt(verified):
    files = verified["files"]
    return {"directory": verified["directory"], "profile": verified["build"]["profile"],
            "source": verified["build"]["source"],
            "metadata": {name: files[name] for name in ("airk-install.json", "airk-runtime.json", "airk-build.json")},
            "images": {name: files[name] for name in ("airksvc.exe", "airk.exe")}}


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    inputs = parser.add_mutually_exclusive_group(required=True)
    inputs.add_argument("--force-build", action="store_true",
                        help="Build from this checkout; completed artifacts are never reused")
    inputs.add_argument("--runtime-dir", type=Path,
                        help="Consume one existing tested canonical Windows runtime pair without Cargo/npm")
    parser.add_argument("--admin-inventory", type=Path,
                        help="Consume mode: exact sealed build-admin-assets.py inventory for the tested pair")
    parser.add_argument("--unsigned", action="store_true",
                        help="Label the payload and installer unsigned instead of stopping without signing access")
    parser.add_argument("--iscc", type=Path, required=True, help="Explicit path from inno_setup.py provision")
    load_script("package-native").add_cuda_arguments(parser)
    args = parser.parse_args()
    cuda_requested = any(getattr(args, name) is not None for name in (
        "cuda_environment", "cuda_environment_sha256", "cuda_projection", "cuda_projection_sha256",
        "cuda_native_execution_receipt", "cuda_native_execution_receipt_sha256",
        "cuda_decision76", "cuda_decision76_sha256"))
    if cuda_requested and args.runtime_dir is None:
        parser.error("Optional CUDA installer inputs require --runtime-dir consume mode")
    cuda = (load_script("package-native").cuda_from_args(args, load_script("build-service-runtime"))
            if cuda_requested else None)
    if args.runtime_dir is not None:
        if args.admin_inventory is None:
            parser.error("--runtime-dir requires --admin-inventory")
        prerequisites(args.iscc, consume=True)
    else:
        if args.admin_inventory is not None:
            parser.error("--admin-inventory requires --runtime-dir")
        prerequisites(args.iscc)
    inno = load_script("inno_setup")
    compiler = inno.compiler_identity(args.iscc)
    args.iscc = args.iscc.absolute()
    version = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["workspace"]["package"]["version"]
    if not load_script("split_receipts").split_version(version):
        raise SystemExit(f"Version {version} predates the split; increment the patch version before a local build")
    commit = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
    dirty = bool(subprocess.check_output(["git", "status", "--porcelain"], cwd=ROOT, text=True).strip())
    run = OUTPUT / time.strftime("%Y%m%d-%H%M%S")
    run.mkdir(parents=True, exist_ok=False)
    steps = Steps(run)
    receipt = {"schema": "airk-local-service-installer/1", "version": version, "target": TARGET,
               "commit": commit, "dirty": dirty, "signed": False, "result": "failed", "compiler": compiler}
    try:
        admin = load_script("build-admin-assets")
        runtime = load_script("build-service-runtime")
        consumed = None
        profile = "release-local"
        if args.runtime_dir is None:
            # The build owner retains its existing npm check and single Cargo invocation.
            admin.check(run / "admin-assets.json", runner=lambda command, cwd: steps.run(
                "admin-" + command[1], [admin._resolve(command[0]), *command[1:]], cwd=cwd))
            admin_inventory = json.loads((run / "admin-assets.json").read_text(encoding="utf-8"))
        else:
            package = load_script("package-native")
            admin_inventory = package.bounded_json(args.admin_inventory, 1 << 20)
        admin_block = admin.block_from_inventory(admin_inventory)
        source = steps.call("source-inputs", runtime.source_identity)
        static_inputs = steps.call("static-ort-inputs", (lambda: runtime.verify_static_inputs(cuda)) if cuda is not None else runtime.verify_static_inputs)
        if args.runtime_dir is None:
            steps.call("airkctl-dependencies", lambda: runtime.check_lightweight_dependencies(unified=True))
            airk, airkctl = steps.call("native", lambda: runtime.cargo_pair(profile))
        else:
            consumed = steps.call("tested-runtime", lambda: verified_runtime(
                args.runtime_dir, version, source, static_inputs, admin_block, **({"cuda": cuda} if cuda is not None else {})))
            receipt["input_runtime"] = runtime_input_receipt(consumed)
            profile = consumed["build"]["profile"]
            # Pin fresh complete copies before signing; the original remains read-only.
            copied = run / "tested-runtime"
            shutil.copytree(Path(consumed["directory"]), copied)
            pinned = verified_runtime(copied, version, source, static_inputs, admin_block, **({"cuda": cuda} if cuda is not None else {}))
            if pinned["files"] != consumed["files"] or pinned["build"] != consumed["build"]:
                raise RuntimeError("Tested runtime changed while its private signing input was copied")
            airk, airkctl = copied / "airksvc.exe", copied / "airk.exe"
        layout = run / "layout"
        embedded_scorer = load_script("package-workbench-model")
        model_layout = embedded_scorer.payload_directory("windows")
        gte_cache = (copied / model_layout if args.runtime_dir is not None
                     and embedded_scorer.required(version) else None)
        signing = None
        signer = None
        if not args.unsigned:
            signer = Signer(run, commit)
            steps.call("signing-client", signer.adapter.provision)
            airk = steps.call("sign-airk", lambda: signer.sign("airk", airk, run / "signed/service/airksvc.exe"))
            airkctl = steps.call("sign-airkctl", lambda: signer.sign("airkctl", airkctl,
                                                                     run / "signed/bin/airk.exe"))
            signing = windows_signing()
        # Qualify the signed copies, through the same no-Cargo sealing owner as
        # the canonical runtime builder. Packaging never substitutes build-tree
        # executables after these import/model/identity observations.
        qualified = run / "qualified-runtime"
        qualified.mkdir()
        shutil.copy2(airk, qualified / "airksvc.exe")
        shutil.copy2(airkctl, qualified / "airk.exe")
        build = steps.call("runtime-qualification", lambda: runtime.qualify_staged_runtime(
            qualified, version, "windows", "x86_64", profile, source, static_inputs,
            admin_inventory, admin_block, gte_cache=gte_cache, **({"cuda": cuda} if cuda is not None else {})))
        airk, airkctl = qualified / "airksvc.exe", qualified / "airk.exe"
        inventory = steps.call("stage", lambda: stage(layout, airk, airkctl, version, signing,
                                                       verified_notices=qualified / "notices",
                                                       gte_cache=qualified / model_layout, qualified_runtime=qualified,
                                                       **({"cuda": cuda} if cuda is not None else {})))
        if (inventory["files"]["service/airksvc.exe"]["sha256"] != build["runtime"]["airk_sha256"]
                or inventory["files"]["bin/airk.exe"]["sha256"] != build["runtime"]["airkctl_sha256"]
                or inventory["admin_assets"] != {key: admin_block[key] for key in ("inventory_sha256", "bundle_sha256")}):
            raise RuntimeError("Installer layout differs from the qualified runtime")
        artifact = f"airk-service-{version}-{TARGET}-{'installer' if signing else 'UNSIGNED-installer'}"
        compiled = run / "compiled"
        compiled.mkdir()
        if signer is None:
            compile_installer(steps, args.iscc, layout, compiled, artifact)
            installer = compiled / f"{artifact}.exe"
            if not installer.is_file():
                raise RuntimeError("ISCC did not produce the installer")
        else:
            installer, unsigned_uninstaller = signed_installer(steps, signer, args.iscc, layout, compiled,
                                                               artifact, run)
            receipt["signing"] = {"provenance": "local", "claim": signing, "artifacts": signer.receipts,
                                  "uninstaller_unsigned_sha256": unsigned_uninstaller}
        steps.call("verify-compiled-model", lambda: load_script("package-standalone-windows").verify_compiled_model(
            installer, args.iscc, version,
            expected={name: row["sha256"] for name, row in inventory["files"].items()}
            | {"payload-inventory.json": digest(layout / "payload-inventory.json")}))
        if inno.compiler_identity(args.iscc) != compiler:
            raise RuntimeError("Inno Setup compiler changed during installer packaging")
        if (runtime.source_identity() != source or (runtime.verify_static_inputs(cuda) if cuda is not None else runtime.verify_static_inputs()) != static_inputs
                or admin.block_from_inventory(admin_inventory) != admin_block):
            raise RuntimeError("Runtime inputs changed during installer packaging")
        if consumed is not None:
            final_input = verified_runtime(args.runtime_dir, version, source, static_inputs, admin_block, **({"cuda": cuda} if cuda is not None else {}))
            final_copy = verified_runtime(copied, version, source, static_inputs, admin_block, **({"cuda": cuda} if cuda is not None else {}))
            if (final_input != consumed or final_copy["files"] != consumed["files"]
                    or final_copy["build"] != consumed["build"]):
                raise RuntimeError("Tested runtime changed during installer packaging")
            if signer is not None and any(
                    signer.receipts[name]["source_sha256"] != consumed["files"][image]
                    for name, image in (("airk", "airksvc.exe"), ("airkctl", "airk.exe"))):
                raise RuntimeError("Signed inputs differ from the tested runtime images")
        if any(not (layout / name).is_file() or digest(layout / name) != row["sha256"]
               for name, row in inventory["files"].items()):
            raise RuntimeError("Installer payload changed during compilation")
        receipt.update({"result": "built", "signed": signing is not None, "installer": str(installer),
                        "runtime_build": build,
                        "installer_sha256": digest(installer),
                        "payload_inventory_sha256": digest(layout / "payload-inventory.json"),
                        "files": inventory["files"], "admin_assets": inventory["admin_assets"]})
    except Exception as error:  # Reported with the receipt; no older installer is announced.
        receipt["error"] = f"{type(error).__name__}: {error}"
    finally:
        receipt["steps"] = steps.records
        (run / "receipt.json").write_text(json.dumps(receipt, indent=2) + "\n", encoding="utf-8")
    if receipt["result"] != "built":
        print(f"FAILED: {receipt['error']}", file=sys.stderr)
        print(f"Receipt: {run / 'receipt.json'}", file=sys.stderr)
        return 1
    print(f"AIRK Service {version} {TARGET} ({'signed' if receipt['signed'] else 'UNSIGNED'}), commit {commit}"
          f"{' (dirty)' if dirty else ''}: {receipt['installer']}")
    print(f"Receipt: {run / 'receipt.json'}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
