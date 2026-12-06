# SPDX-License-Identifier: Apache-2.0
"""Package the signed native runtime as a per-user Inno Setup installer.

The signed AIRK Service pair is staged under bin/airk.exe, service/airksvc.exe and
notices/. The installer uses payload-inventory.json (`airk-service-payload/1`,
setup_role CONTRACT.md) and installers/windows/airk-service.iss.

prepare emits an explicitly unsigned uninstaller for the existing Azure action;
build embeds its verified signed bytes; record publishes metadata only after the
outer EXE has also passed AIRK's existing Authenticode/publisher/EKU checks.
This script neither signs through a cloud service nor publishes a release.
"""
import argparse
import importlib.util
import json
from pathlib import Path
import shutil
import stat
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parent.parent
TARGET = "x86_64-pc-windows-msvc"
SERVICE_SCRIPT = ROOT / "installers/windows/airk-service.iss"
SERVICE_EXECUTABLES = {"airkctl": "bin/airk.exe", "airk": "service/airksvc.exe"}
INNO_NOTICE = "notices/inno-setup/LICENSE.txt"
spec = importlib.util.spec_from_file_location("standalone_windows_signer", ROOT / "scripts/sign-native.py")
signer = importlib.util.module_from_spec(spec)
spec.loader.exec_module(signer)
package = signer.pair_package()
spec = importlib.util.spec_from_file_location("standalone_windows_layout", ROOT / "scripts/package-standalone-linux.py")
layouts = importlib.util.module_from_spec(spec)
spec.loader.exec_module(layouts)
spec = importlib.util.spec_from_file_location("standalone_inno_setup", ROOT / "scripts/inno_setup.py")
inno = importlib.util.module_from_spec(spec)
spec.loader.exec_module(inno)
INNO_VERSION = inno.VERSION
compiler_identity = inno.compiler_identity


def windows_signing():
    """The install record's signing claim (I4 `Signing::Windows`), from the checked-in identity."""
    identity = signer.SIGNING_IDENTITY["windows"]
    return {"platform": "windows", "publisher": identity["publisher"], "identity_eku": identity["identity_eku"]}


def plain(path, maximum=4_294_967_296):
    value = path.lstat()
    if (not stat.S_ISREG(value.st_mode) or value.st_nlink != 1
            or getattr(value, "st_file_attributes", 0) & 0x400 or value.st_size > maximum):
        raise ValueError("Linked, redirected or oversized installer input")
    return path


def save(path, value):
    if path.exists():
        raise ValueError("Existing installer receipt must not be overwritten")
    path.write_text(json.dumps(value, indent=2) + "\n", encoding="utf-8")


def native_inputs(runtime_dir, signed_dir, *, cuda=None):
    commit = signer.run(["git", "rev-parse", "HEAD"]).strip()
    lock = signer.digest(ROOT / "Cargo.lock")
    options = {"cuda": cuda} if cuda is not None else {}
    runtime, signing = signer.read_verified_pair(signed_dir, runtime_dir, TARGET, commit, lock, **options)
    install = package.bounded_json(runtime / "airk-install.json")
    build = package.bounded_json(runtime / "airk-build.json", 65_536)
    receipts = layouts.split_receipts()
    if (not receipts.split_version(install["version"]) or build.get("schema") != receipts.BUILD_RECEIPT):
        raise ValueError("Standalone installer requires a current AIRK Service pair")
    if cuda is not None and cuda["static_ort"]["target"] != TARGET:
        raise ValueError("Windows CUDA requires the pinned AIRK Service pair")
    payload, _executables = package.validate_runtime(runtime, install["version"], TARGET, build["source"], **options)
    if any(name.lower().endswith(".vsix") or "vscode" in name.lower() for name in payload):
        raise ValueError("Standalone installer must contain native CLI/MCP payload only")
    native = {"version": install["version"], "target": TARGET, "commit": commit,
              "cargo_lock_sha256": lock, "runtime_install_sha256": signer.digest(runtime / "airk-install.json"),
              "runtime_source": build["source"], "payload": payload,
              "native_signing_sha256": signer.digest(signed_dir / "signing.json"),
              "admin_assets": {key: build["admin_assets"][key] for key in ("inventory_sha256", "bundle_sha256")}}
    return runtime, native


def stage_service(runtime, native, license_file, layout, *, cuda=None):
    """The section 9.5 layout from the verified signed pair, the Inno Setup license notice and
    payload-inventory.json over every placed file; returns the layout inventory."""
    layout.mkdir(parents=True, exist_ok=False)
    cuda_files = cuda["projection"]["files"] if cuda is not None else None
    for placed, name in sorted(layouts.layout_names(native["payload"], "windows", cuda_files=cuda_files).items()):
        path = layout / placed
        path.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(plain(runtime / name), path)
        if signer.digest(path) != native["payload"][name]:
            raise ValueError("Signed runtime changed while staging the service layout")
    (layout / INNO_NOTICE).parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(license_file, layout / INNO_NOTICE)
    inventory = layouts.payload_inventory(layout, native["version"], native["admin_assets"], target=TARGET,
                                          executables=SERVICE_EXECUTABLES, signing=windows_signing())
    (layout / "payload-inventory.json").write_text(json.dumps(inventory, indent=1) + "\n", encoding="utf-8",
                                                   newline="\n")
    return package.inventory(layout)


def verify_compiled_model(artifact, iscc, version, *, expected=None):
    """Verify the catalog and run the extracted service's read-only build observation."""
    model = package.runtime_builder().load_script("package-workbench-model")
    masks = []
    if model.required(version):
        masks.append("{app}\\" + model.payload_directory("windows").replace("/", "\\") + "\\*.*")
    health_files = {"payload-inventory.json", *layouts.PAIR_METADATA, *SERVICE_EXECUTABLES.values()}
    if expected is not None:
        health_files.update(name for name in expected if name.startswith("service/"))
        if not health_files <= expected.keys():
            raise ValueError("Installer inputs omit native build health files")
        masks.extend("{app}\\" + name.replace("/", "\\") for name in sorted(health_files))
    if not masks:
        return
    extractor = Path(iscc).resolve(strict=True).parent.parent / "innounp.exe"
    inno.read_exact(extractor, inno.EXTRACTOR_BYTES, inno.EXTRACTOR_SHA256)
    before = signer.digest(plain(artifact))
    with tempfile.TemporaryDirectory(prefix="inno-model-", dir=artifact.parent) as temporary:
        extracted = Path(temporary)
        subprocess.run([extractor, "-x", "-a", "-b", "-q", f"-d{extracted}", artifact.resolve(strict=True), *masks],
                       cwd=extracted, stdin=subprocess.DEVNULL, capture_output=True, check=True, timeout=120)
        program = extracted / "{app}"
        if signer.digest(plain(artifact)) != before:
            raise ValueError("Compiled installer changed during its model audit")
        if model.required(version):
            model.verify_payload(program, "windows")
        if expected is not None:
            for name in sorted(health_files):
                if signer.digest(plain(program / name)) != expected[name]:
                    raise ValueError("Compiled native build health file differs: " + name)
            verify_compiled_build(program, version, expected)


def verify_compiled_build(program, version, expected):
    """Use the running-image observer shared with service health, without setup or a control root."""
    service = SERVICE_EXECUTABLES["airk"]
    receipt = package.bounded_json(program / "airk-build.json", 16_384)
    observed = json.loads(subprocess.run(
        [program / service, "__airk_role", "observe-runtime-build"], cwd=program,
        stdin=subprocess.DEVNULL, capture_output=True, check=True, timeout=60,
    ).stdout)
    build = {"source_sha256": receipt["source"]["sha256"], "source_files": receipt["source"]["files"],
             "profile": receipt["profile"], "rustc": receipt["rustc"]}
    if (observed.get("version") != version or observed.get("executable_sha256") != expected[service]
            or observed.get("payload_sha256") != expected["airk-install.json"]
            or observed.get("metadata_error", "missing") is not None or observed.get("build") != build):
        raise ValueError("Compiled installer service build health differs from the staged C7 receipt")


def compile_installer(context, work, *, first):
    version = context["native"]["version"]
    common = {"AirkVersion": version, "AirkOutput": str(work / "compiled"),
              "AirkArtifact": context["artifact"][:-4], "AirkUninstallers": str(work / "uninstallers")}
    if not package.runtime_builder().load_script("package-workbench-model").required(version):
        common["AirkLegacyLayout"] = "1"
    files = context["layout_files"]
    definitions = {**common, "AirkPayload": context["layout"], "AirkBuildMetadata": "1",
                   "AirkInventorySHA": files["payload-inventory.json"],
                   "AirkBinarySHA": files["service/airksvc.exe"], "AirkCtlBinarySHA": files["bin/airk.exe"]}
    if any(any(char in str(value) for char in ('\r', '\n', '"')) for value in definitions.values()):
        raise ValueError("Unsafe Inno Setup definition")
    command = [context["iscc"], "/Qp", *[f"/D{name}={value}" for name, value in definitions.items()],
               str(SERVICE_SCRIPT)]
    result = subprocess.run(command, stdin=subprocess.DEVNULL, capture_output=True, text=True,
                            encoding="utf-8", errors="replace", timeout=600)
    (work / ("prepare.log" if first else "build.log")).write_text(result.stdout + result.stderr, encoding="utf-8")
    return result.returncode


def prepare(runtime_dir, signed_dir, output, iscc, *, cuda=None):
    if sys.platform != "win32":
        raise ValueError("Windows host required for installer compilation and trust verification")
    options = {"cuda": cuda} if cuda is not None else {}
    runtime, native = native_inputs(runtime_dir, signed_dir, **options)
    compiler = compiler_identity(iscc)
    license_file = plain(iscc.parent / "license.txt", 65_536)
    output.mkdir(parents=True, exist_ok=False)
    work = output / "work"
    (work / "uninstallers").mkdir(parents=True)
    (work / "compiled").mkdir()
    artifact = f'airk-{native["version"]}-{TARGET}-installer.exe'
    context = {"schema": 1, "runtime": str(runtime.resolve()), "original": str(runtime_dir.resolve()),
               "signed": str(signed_dir.resolve()), "iscc": str(iscc.resolve()), "compiler": compiler,
               "inno_license": str(license_file.resolve()), "inno_license_sha256": signer.digest(license_file),
               "installer_source_sha256": signer.digest(SERVICE_SCRIPT), "native": native, "artifact": artifact}
    layout = output / "layout"
    context.update(layout=str(layout.resolve()), layout_files=stage_service(runtime, native, license_file, layout, **options))
    save(output / "inputs.json", context)
    result = compile_installer(context, work, first=True)
    # ISCC's documented manual-signing first pass stops after writing the exact
    # persistent uninstaller. A different compiler failure is not a candidate.
    candidates = list((work / "uninstallers").glob("*.e32")) + list((work / "uninstallers").glob("*.e64"))
    if result == 0 or len(candidates) != 1 or (work / "compiled" / artifact).exists():
        raise ValueError("Compiler did not stop at its single unsigned-uninstaller boundary; inspect prepare.log")
    candidate = plain(candidates[0], 32 << 20)
    with candidate.open("rb") as stream:
        if stream.read(2) != b"MZ":
            raise ValueError("Expected native PE uninstaller from Inno Setup")
    shutil.copyfile(candidate, output / "uninstaller.exe")
    save(output / "prepared.json", {"schema": 1, "phase": "unsigned_uninstaller",
                                    "cache_name": candidate.name, "unsigned_sha256": signer.digest(candidate),
                                    "inputs_sha256": signer.digest(output / "inputs.json")})
    print("Prepared unsigned uninstaller; Azure signing and final EXE verification remain required")


def load_context(output, *, cuda=None):
    context = package.bounded_json(output / "inputs.json", 512 << 10)
    prepared = package.bounded_json(output / "prepared.json", 4096)
    if (context.get("schema") != 1 or prepared.get("schema") != 1
            or not isinstance(context.get("layout"), str)
            or not isinstance(context.get("layout_files"), dict)
            or prepared.get("phase") != "unsigned_uninstaller"
            or prepared.get("inputs_sha256") != signer.digest(output / "inputs.json")
            or Path(prepared.get("cache_name", "")).name != prepared.get("cache_name")
            or not prepared["cache_name"].endswith((".e32", ".e64"))):
        raise ValueError("Installer preparation ownership differs")
    if (context["installer_source_sha256"] != signer.digest(SERVICE_SCRIPT)
            or context["compiler"] != compiler_identity(Path(context["iscc"]))):
        raise ValueError("Installer source/compiler changed after preparation")
    if context["inno_license_sha256"] != signer.digest(plain(Path(context["inno_license"]), 65_536)):
        raise ValueError("Inno Setup license changed after preparation")
    options = {"cuda": cuda} if cuda is not None else {}
    runtime, native = native_inputs(Path(context["original"]), Path(context["signed"]), **options)
    if native != context["native"] or str(runtime.resolve()) != context["runtime"]:
        raise ValueError("Signed runtime changed after installer preparation")
    if package.inventory(Path(context["layout"])) != context["layout_files"]:
        raise ValueError("Staged service layout changed after installer preparation")
    return context, prepared


def verified_signature(binary):
    plain(binary)
    policy = signer.AZURE_SIGNING
    identity = json.loads(signer.run(["pwsh", "-NoProfile", "-NonInteractive", "-File",
        ROOT / "scripts/verify-authenticode.ps1", "-Binary", binary,
        "-Publisher", policy["publisher"], "-IdentityEku", policy["identity_eku"]]))
    receipt = {"platform": "Windows", "identity": identity["thumbprint"], "team_id": None,
               "azure": policy, "binary_sha256": signer.digest(binary)}
    receipt["verification"] = signer.verify(binary, receipt)
    return receipt


def build(output, *, cuda=None):
    context, prepared = load_context(output, **({"cuda": cuda} if cuda is not None else {}))
    signed = verified_signature(output / "uninstaller.exe")
    if signed["binary_sha256"] == prepared["unsigned_sha256"]:
        raise ValueError("Uninstaller has not acquired a signature")
    cache = output / "work/uninstallers" / prepared["cache_name"]
    plain(cache, 32 << 20)
    if signer.digest(cache) != prepared["unsigned_sha256"]:
        raise ValueError("Unsigned uninstaller cache changed before its signed replacement")
    shutil.copyfile(output / "uninstaller.exe", cache)
    if compile_installer(context, output / "work", first=False) != 0:
        raise ValueError("Final installer compilation failed; inspect build.log")
    artifact = plain(output / "work/compiled" / context["artifact"])
    verify_compiled_model(artifact, context["iscc"], context["native"]["version"])
    if signer.digest(cache) != signed["binary_sha256"]:
        raise ValueError("Compiler changed the verified signed uninstaller")
    shutil.copyfile(artifact, output / context["artifact"])
    save(output / "built.json", {"schema": 1, "phase": "unsigned_installer",
        "inputs_sha256": signer.digest(output / "inputs.json"), "unsigned_sha256": signer.digest(artifact),
        "uninstaller": {"unsigned_sha256": prepared["unsigned_sha256"], **signed}})
    print("Prepared installer with verified signed uninstaller; outer EXE still requires Azure signing")


def record(output, *, cuda=None):
    context, prepared = load_context(output, **({"cuda": cuda} if cuda is not None else {}))
    built = package.bounded_json(output / "built.json", 65_536)
    if (built.get("schema") != 1 or built.get("phase") != "unsigned_installer"
            or built.get("inputs_sha256") != signer.digest(output / "inputs.json")):
        raise ValueError("Installer build ownership differs")
    uninstaller = verified_signature(output / "uninstaller.exe")
    if built["uninstaller"] != {"unsigned_sha256": prepared["unsigned_sha256"], **uninstaller}:
        raise ValueError("Signed uninstaller changed after final compilation")
    artifact = output / context["artifact"]
    signing = verified_signature(artifact)
    if signing["binary_sha256"] == built["unsigned_sha256"]:
        raise ValueError("Installer has not acquired its outer signature")
    verify_compiled_model(artifact, context["iscc"], context["native"]["version"], expected=context["layout_files"])
    publish = output / "publish"
    publish.mkdir(exist_ok=False)
    shutil.copyfile(artifact, publish / artifact.name)
    native = context["native"]
    receipt = {"schema": "airk-standalone-installer/1", **{name: native[name] for name in
        ("version", "target", "commit", "cargo_lock_sha256", "runtime_install_sha256", "runtime_source")},
        "artifact": artifact.name, "artifact_sha256": signer.digest(artifact), "installer_kind": "windows_inno",
        "signing": signing, "uninstaller": built["uninstaller"], "compiler": context["compiler"],
        "installer_source_sha256": context["installer_source_sha256"],
        "payload": {"payload/" + name: value for name, value in context["layout_files"].items()},
        "payload_schema": layouts.INVENTORY_SCHEMA,
        "payload_inventory_sha256": context["layout_files"]["payload-inventory.json"]}
    save(publish / "installer.json", receipt)
    (publish / "SHA256SUMS").write_text(
        f'{signer.digest(publish / artifact.name)}  {artifact.name}\n'
        f'{signer.digest(publish / "installer.json")}  installer.json\n', encoding="utf-8")
    print("Verified Windows installer and uninstaller using AIRK's existing Azure signing policy")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("stage", choices=("prepare", "build", "record"))
    parser.add_argument("--runtime-dir", type=Path)
    parser.add_argument("--signed-dir", type=Path)
    parser.add_argument("--output", type=Path, default=ROOT / "artifacts/standalone" / TARGET)
    parser.add_argument("--iscc", type=Path, help="Explicit toolchain/ISCC.exe from inno_setup.py provision")
    package.add_cuda_arguments(parser)
    args = parser.parse_args()
    cuda = package.cuda_from_args(args, package.runtime_builder())
    options = {"cuda": cuda} if cuda is not None else {}
    if args.stage == "prepare":
        if args.runtime_dir is None or args.signed_dir is None or args.iscc is None:
            parser.error("prepare requires --runtime-dir, --signed-dir and --iscc")
        prepare(args.runtime_dir, args.signed_dir, args.output, args.iscc, **options)
    elif args.stage == "build":
        build(args.output, **options)
    else:
        record(args.output, **options)


if __name__ == "__main__":
    main()
