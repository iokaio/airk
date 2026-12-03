# SPDX-License-Identifier: Apache-2.0
"""Sign a fresh artifact copy using an explicit existing OS signing identity.

No certificate import/export, keychain modification or publication. Apple uploads
require --notarize explicitly and use an existing notarytool keychain profile.
"""
import argparse
import hashlib
import json
from pathlib import Path
import platform
import re
import shutil
import subprocess
import tempfile
import urllib.parse
import zipfile

ROOT = Path(__file__).resolve().parent.parent
IDENTITY_FILE = ROOT / "scripts/signing-identity.json"
IDENTITY_SCHEMA = "airk-signing-identity/1"
IDENTITY_KEYS = {
    (): {"schema", "note", "windows", "macos"},
    ("windows",): {"publisher", "identity_eku", "artifact_signing", "local_client"},
    ("windows", "artifact_signing"): {"endpoint", "account", "certificate_profile", "file_digest",
                                      "timestamp_url", "timestamp_digest", "credential",
                                      "excluded_credentials"},
    ("windows", "local_client"): {"package", "version", "nupkg_sha256", "dlib", "dlib_sha256",
                                  "dlib_publisher"},
    ("macos",): {"team_id", "identity", "certificate_sha256", "local"},
    ("macos", "local"): {"keychain", "notary_profile", "unlock_item"},
}


def load_identity(path=IDENTITY_FILE):
    """Load the checked-in public signing identities; refuse missing or unknown fields."""
    identity = json.loads(Path(path).read_text(encoding="utf-8"))
    if identity.get("schema") != IDENTITY_SCHEMA:
        raise ValueError("Expected " + IDENTITY_SCHEMA)
    for location, expected in IDENTITY_KEYS.items():
        node = identity
        for key in location:
            node = node[key]
        if not isinstance(node, dict) or set(node) != expected:
            raise ValueError("Signing identity fields differ at " + ("/".join(location) or "root"))
    for value in (identity["windows"]["local_client"]["nupkg_sha256"],
                  identity["windows"]["local_client"]["dlib_sha256"],
                  identity["macos"]["certificate_sha256"]):
        if not re.fullmatch(r"[0-9a-f]{64}", value):
            raise ValueError("Signing identity digests must be lowercase SHA-256")
    if not re.fullmatch(r"[A-Z0-9]{10}", identity["macos"]["team_id"]):
        raise ValueError("Unexpected Apple team identifier")
    return identity


SIGNING_IDENTITY = load_identity()
# Hosted signing receipts compare this mapping exactly; its keys and order are fixed.
AZURE_SIGNING = {
    "endpoint": SIGNING_IDENTITY["windows"]["artifact_signing"]["endpoint"],
    "account": SIGNING_IDENTITY["windows"]["artifact_signing"]["account"],
    "profile": SIGNING_IDENTITY["windows"]["artifact_signing"]["certificate_profile"],
    "publisher": SIGNING_IDENTITY["windows"]["publisher"],
    "identity_eku": SIGNING_IDENTITY["windows"]["identity_eku"],
}


def digest(path):
    with path.open("rb") as source:
        return hashlib.file_digest(source, "sha256").hexdigest()


def run(args, timeout=180):
    result = subprocess.run(list(map(str, args)), cwd=ROOT, capture_output=True,
                            text=True, encoding="utf-8", errors="replace", timeout=timeout)
    if result.returncode:
        raise RuntimeError(f"{Path(str(args[0])).name} failed ({result.returncode}): " + result.stderr[-4096:])
    return result.stdout


def verify(binary, receipt, signtool="signtool"):
    if receipt["platform"] != platform.system() or digest(binary) != receipt["binary_sha256"]:
        raise ValueError("Signing receipt platform or executable digest differs")
    if platform.system() == "Windows":
        if not re.fullmatch(r"[0-9a-fA-F]{40}", receipt["identity"]):
            raise ValueError("Expected exact certificate SHA-1 thumbprint")
        run([signtool, "verify", "/pa", "/all", "/v", binary])
        azure = receipt.get("azure")
        if azure is not None and azure != AZURE_SIGNING:
            raise ValueError("Unexpected Azure signing policy")
        policy = (["-Publisher", azure["publisher"], "-IdentityEku", azure["identity_eku"]]
                  if azure is not None else [])
        identity = json.loads(run(["pwsh", "-NoProfile", "-NonInteractive", "-File",
                                   ROOT / "scripts/verify-authenticode.ps1", "-Binary", binary,
                                   "-Thumbprint", receipt["identity"], *policy]))
        return {"trust":"authenticode_valid", "timestamp_present":True,
                "signer_thumbprint":identity["thumbprint"]}
    if platform.system() == "Darwin":
        team = receipt["team_id"]
        if not re.fullmatch(r"[A-Z0-9]{10}", team):
            raise ValueError("Expected exact Apple team identifier")
        requirement = f'=anchor apple generic and certificate leaf[subject.OU] = "{team}" and certificate leaf[field.1.2.840.113635.100.6.1.13] exists'
        identity = receipt.get("identity", "")
        if isinstance(identity, str) and re.fullmatch(r"[0-9a-fA-F]{40}", identity):
            requirement += f' and certificate leaf = H"{identity}"'
        run(["/usr/bin/codesign", "--verify", "--strict", "--verbose=2", "-R", requirement, binary])
        result = subprocess.run(["/usr/bin/codesign", "--display", "--verbose=4", str(binary)],
                                capture_output=True, text=True, encoding="utf-8", timeout=30, check=True)
        details = result.stderr
        if ("Authority=Developer ID Application:" not in details or not re.search(r"flags=0x[0-9a-f]+\([^\n)]*\bruntime\b",details)
                or f"TeamIdentifier={team}" not in details or "Timestamp=" not in details):
            raise ValueError("Developer ID, hardened runtime or trusted timestamp is absent")
        return {"trust":"apple_developer_id", "team_id":team, "hardened_runtime":True,
                "timestamp_present":True}
    raise ValueError("This signer supports Windows and macOS native executables")


def read_verified(directory, source, target, commit, lock_digest, signtool="signtool"):
    receipt_path = directory / "signing.json"
    if receipt_path.is_symlink() or receipt_path.stat().st_size > 16_384:
        raise ValueError("Linked or oversized signing receipt")
    receipt = json.loads(receipt_path.read_text(encoding="utf-8"))
    if (receipt.get("schema") != "airk-native-signing/1" or receipt["commit"] != commit
            or receipt["target"] != target or receipt["cargo_lock_sha256"] != lock_digest
            or receipt["source_sha256"] != digest(source)):
        raise ValueError("Signing receipt differs from the selected build")
    binary = directory / source.name
    if binary.is_symlink():
        raise ValueError("Linked signed executable rejected")
    receipt["verification"] = verify(binary, receipt, signtool)
    return binary, receipt


def signing_receipts():
    import importlib.util
    specification = importlib.util.spec_from_file_location("airk_signing_receipts", ROOT / "scripts/split_receipts.py")
    owner = importlib.util.module_from_spec(specification)
    specification.loader.exec_module(owner)
    return owner


def local_component(receipt):
    """The existing local receipt contract plus the exact pinned client/publisher policy."""
    signing_receipts().validate_native_signing_local(receipt)
    policy = SIGNING_IDENTITY["windows"]["local_client"]
    if (receipt["platform"] != "Windows" or receipt.get("azure") != AZURE_SIGNING
            or receipt["local_signing"]["client"] != {key: policy[key] for key in ("package", "version", "dlib_sha256")}):
        raise ValueError("Local signing component differs from the pinned Windows policy")


def read_verified_pair(directory, source, target, commit, lock_digest, signtool="signtool", *, allow_local=False, cuda=None):
    package = pair_package()
    receipt_path = directory / "signing.json"
    receipt = package.bounded_json(receipt_path, 65_536)
    local = allow_local and target == "x86_64-pc-windows-msvc" and receipt.get("schema") == "airk-service-pair-signing-local/1"
    expected_schema = "airk-service-pair-signing-local/1" if local else "airk-service-pair-signing/1"
    if (receipt.get("schema") != expected_schema or receipt.get("target") != target
            or receipt.get("commit") != commit or receipt.get("cargo_lock_sha256") != lock_digest
            or receipt.get("source_install_sha256") != digest(source / "airk-install.json")):
        raise ValueError("Pair signing receipt differs from tested source")
    if local:
        signing_receipts().validate_service_pair_signing_local(receipt)
    runtime = directory / "runtime"
    original = package.bounded_json(source / "airk-install.json")
    signed = package.bounded_json(runtime / "airk-install.json")
    if not isinstance(original.get("version"), str) or original.get("version") != signed.get("version"):
        raise ValueError("Signed runtime installer versions differ or are missing")
    main = package.runtime_builder().runtime_executables("windows" if "windows" in target else "macos", original["version"])[0]
    signing_names = package.runtime_builder().signing_names("windows" if "windows" in target else "macos", original.get("version", "1.6.0"))
    components = receipt.get("components", {})
    ticket = {"AIRK.app/Contents/CodeResources"} if "apple" in target else set()
    if set(components) != set(signing_names) or set(original["files"]) - ticket != set(signed["files"]) - ticket:
        raise ValueError("Pair signing component inventory differs")
    mutable = {*signing_names, "airk-runtime.json", "airk-build.json"}
    if "apple" in target:
        mutable.add("AIRK.app/Contents/_CodeSignature/CodeResources")
        mutable.add("AIRK.app/Contents/CodeResources")
        if "AIRK.app/Contents/CodeResources" in signed["files"] and "AIRK.app/Contents/CodeResources" not in original["files"] and not stapled_app_ticket(components):
            raise ValueError("New app ticket lacks matching stapled notarization receipts")
    for name, expected in original["files"].items():
        if name not in mutable and signed["files"].get(name) != expected:
            raise ValueError("Signing changed unrelated runtime payload")
    for name in signing_names:
        component = components[name]
        if local:
            local_component(component)
        if (component.get("schema") != ("airk-native-signing-local/1" if local else "airk-native-signing/1") or component.get("target") != target
                or component.get("commit") != commit or component.get("cargo_lock_sha256") != lock_digest
                or component.get("source_sha256") != original["files"][name]
                or component.get("binary_sha256") != signed["files"][name]):
            raise ValueError("Signed component differs from tested executable")
        component["verification"] = verify(runtime / name, component, signtool)
    if "apple" in target:
        verify_app_bundle(runtime, components[main]["team_id"])
        if stapled_app_ticket(components):
            run(["/usr/bin/xcrun", "stapler", "validate", runtime / "AIRK.app"])
    if receipt.get("install_manifest_sha256") != digest(runtime / "airk-install.json"):
        raise ValueError("Signed pair installer digest differs")
    if "apple" in target and package.runtime_builder().standalone_launcher_version(signed.get("version", "0")):
        launcher = package.runtime_builder().launcher_name("macos", signed["version"])
        observed = verify_copied_launcher(runtime, signed["version"], components[launcher], signtool)
        if receipt.get("copied_launcher") != observed:
            raise ValueError("Signed pair lacks matching standalone launcher evidence")
    if cuda is not None:
        original_build = package.bounded_json(source / "airk-build.json", 65_536)
        package.validate_runtime(source, original["version"], target, original_build["source"], cuda=cuda)
        package.validate_runtime(runtime, signed["version"], target, original_build["source"], cuda=cuda)
    return runtime, receipt


def pair_package():
    import importlib.util
    specification = importlib.util.spec_from_file_location("airk_native_package", ROOT / "scripts/package-native.py")
    package = importlib.util.module_from_spec(specification)
    specification.loader.exec_module(package)
    return package


def verify_app_bundle(runtime, team):
    if not re.fullmatch(r"[A-Z0-9]{10}", team):
        raise ValueError("Expected exact Apple bundle team identifier")
    run(["/usr/bin/codesign", "--verify", "--strict", "--verbose=2", "-R",
         f'=anchor apple generic and certificate leaf[subject.OU] = "{team}" and certificate leaf[field.1.2.840.113635.100.6.1.13] exists', runtime / "AIRK.app"])


def verify_copied_launcher(runtime, version, component, signtool="signtool"):
    """Exercise the exact post-seal bytes at the installer's standalone location.

    No signing, aliases, installed defaults or native storage are modified. The
    admitted binary is first signature-checked, then only --version is executed.
    This is a necessary signed-copy gate, not installed-editor qualification.
    """
    main = runtime / pair_package().runtime_builder().launcher_name("macos", version)
    expected = component["binary_sha256"]
    if main.is_symlink() or not main.is_file() or digest(main) != expected:
        raise ValueError("Copied launcher source differs from the signed component")
    with tempfile.TemporaryDirectory(prefix="airk-signed-launcher-") as temporary:
        launcher = Path(temporary) / "airk-launcher"
        shutil.copyfile(main, launcher)
        launcher.chmod(0o700)
        if digest(launcher) != expected:
            raise ValueError("Copied launcher bytes differ from the signed component")
        verify(launcher, component, signtool)
        if run([launcher, "--version"], timeout=30).strip() != f"airk {version}":
            raise ValueError("Copied launcher version differs from the signed pair")
        if digest(launcher) != expected or digest(main) != expected:
            raise ValueError("Signed launcher changed during standalone verification")
    return {"schema": 1, "binary_sha256": expected, "version": version,
            "strict_signature": True, "standalone_version_probe": True}


def stapled_app_ticket(components):
    receipts = [component.get("notarization") for component in components.values()]
    supported = len(receipts) in (2, 3, 4) or set(components) == {"AIRK.app/Contents/MacOS/airk"}
    return (supported and all(isinstance(value, dict) and value.get("status") == "Accepted"
            and value.get("stapled") is True and value.get("scope") == "AIRK.app" and isinstance(value.get("id"), str) and value["id"] for value in receipts)
            and len({value["id"] for value in receipts}) == 1)


def prepare_pair(source, output, target, *, cuda=None):
    package = pair_package()
    source = source.resolve(strict=True)
    original_build = json.loads((source / "airk-build.json").read_text(encoding="utf-8"))
    original_install = json.loads((source / "airk-install.json").read_text(encoding="utf-8"))
    files, executables = package.validate_runtime(source, original_install["version"], target, original_build["source"], **({"cuda": cuda} if cuda is not None else {}))
    output = output.resolve()
    if not output.is_relative_to((ROOT / "artifacts").resolve()) or output == (ROOT / "artifacts").resolve():
        raise ValueError("Signing output must be a fresh directory inside artifacts/")
    output.mkdir(parents=True, exist_ok=False)
    runtime = output / "runtime"
    runtime.mkdir()
    for name in files:
        destination = runtime / name
        destination.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source / name, destination)
    if package.inventory(runtime) != files:
        raise ValueError("Runtime source changed while staging signing copies")
    (output / "pair-signing.pending.json").write_text(json.dumps({"schema": 1, "source": str(source), "target": target,
        "source_install_sha256": files["airk-install.json"]}, indent=2) + "\n", encoding="utf-8")
    return source, runtime, executables, files


def write_signed_pair_metadata(runtime, build, install, executables, payload):
    """Refresh the canonical C7 metadata while keeping the full payload inventory."""
    pair = dict(build["runtime"])
    pair["airk_sha256"] = payload[executables[0]]
    if pair["schema"] == 1:
        pair["embed_sha256"] = payload[executables[1]]
    elif pair["schema"] == pair_package().runtime_builder().split_receipts().PAIR_METADATA:
        pair["airkctl_sha256"] = payload[executables[1]]
    install_files = {name: value for name, value in payload.items() if name != "airk-install.json"}
    for name, document in (("airk-runtime.json", pair), ("airk-build.json", {**build, "runtime": pair})):
        path = runtime / name
        path.write_text(json.dumps(document, indent=2) + "\n", encoding="utf-8")
        install_files[name] = digest(path)
    (runtime / "airk-install.json").write_text(json.dumps({**install, "files": install_files}, indent=2) + "\n",
                                                encoding="utf-8")


def finish_pair(source, output, target, components, commit, lock_digest, signtool="signtool", *, local=False, cuda=None):
    if local and target != "x86_64-pc-windows-msvc":
        raise ValueError("Local Artifact Signing pairs require the Windows target")
    package = pair_package()
    runtime = output / "runtime"
    original_build = json.loads((source / "airk-build.json").read_text(encoding="utf-8"))
    original_install = json.loads((source / "airk-install.json").read_text(encoding="utf-8"))
    files, executables = package.validate_runtime(source, original_install["version"], target, original_build["source"], **({"cuda": cuda} if cuda is not None else {}))
    pending = json.loads((output / "pair-signing.pending.json").read_text(encoding="utf-8"))
    if pending != {"schema": 1, "source": str(source), "target": target, "source_install_sha256": files["airk-install.json"]}:
        raise ValueError("Signing source differs from prepared pair")
    staged = package.inventory(runtime)
    signing_names = package.runtime_builder().signing_names("windows" if "windows" in target else "macos", original_install["version"])
    mutable = set(signing_names)
    if "apple" in target:
        mutable.add("AIRK.app/Contents/_CodeSignature/CodeResources")
    ticket = {"AIRK.app/Contents/CodeResources"} if "apple" in target else set()
    if set(staged) - set(files) and not stapled_app_ticket(components):
        raise ValueError("New app ticket lacks matching stapled notarization receipts")
    if set(staged) - ticket != set(files) - ticket or any(staged[name] != files[name] for name in files if name not in mutable and name not in ticket):
        raise ValueError("Signing changed unrelated runtime payload")
    if set(components) != set(signing_names):
        raise ValueError("Both signed service components are required")
    for name, component in components.items():
        if local:
            local_component(component)
        if (component.get("schema") != ("airk-native-signing-local/1" if local else "airk-native-signing/1") or component.get("target") != target
                or component.get("commit") != commit or component.get("cargo_lock_sha256") != lock_digest
                or component["source_sha256"] != files[name] or component["binary_sha256"] != digest(runtime / name)):
            raise ValueError("Signed service component differs from tested build")
        component["verification"] = verify(runtime / name, component, signtool)
    if "apple" in target:
        verify_app_bundle(runtime, components[executables[0]]["team_id"])
        if stapled_app_ticket(components):
            run(["/usr/bin/xcrun", "stapler", "validate", runtime / "AIRK.app"])
    write_signed_pair_metadata(runtime, original_build, original_install, executables, package.inventory(runtime))
    receipt = {"schema": "airk-service-pair-signing-local/1" if local else "airk-service-pair-signing/1", "target": target, "commit": commit,
               "cargo_lock_sha256": lock_digest, "source_install_sha256": digest(source / "airk-install.json"),
               "install_manifest_sha256": digest(runtime / "airk-install.json"), "components": components}
    if local:
        receipt["provenance"] = "local"
        signing_receipts().validate_service_pair_signing_local(receipt)
    if "apple" in target and package.runtime_builder().standalone_launcher_version(original_install["version"]):
        launcher = package.runtime_builder().launcher_name("macos", original_install["version"])
        receipt["copied_launcher"] = verify_copied_launcher(runtime, original_install["version"], components[launcher], signtool)
    package.validate_runtime(runtime, original_install["version"], target, original_build["source"], **({"cuda": cuda} if cuda is not None else {}))
    if package.inventory(source) != files:
        raise ValueError("Tested source changed during signing")
    (output / "signing.json").write_text(json.dumps(receipt, indent=2) + "\n", encoding="utf-8")
    print(f"Verified signed native service pair: {runtime}")


def sign_pair(args):
    """Sign both staged copies, then seal their exact new installer identities."""
    output = args.output.resolve()
    source, runtime, executables, _ = prepare_pair(args.runtime_dir, output, args.target, **({"cuda": args.cuda_context} if getattr(args,"cuda_context",None) is not None else {}))
    if "apple" in args.target and (runtime / "AIRK.app/Contents/CodeResources").exists() and not args.notarize:
        raise ValueError("Re-signing a stapled app requires explicit --notarize to replace its ticket")
    commit = run(["git", "rev-parse", "HEAD"]).strip()
    lock_digest = digest(ROOT / "Cargo.lock")
    components = {}
    version = json.loads((runtime / "airk-install.json").read_text(encoding="utf-8"))["version"]
    for name in pair_package().runtime_builder().signing_names("macos" if "apple" in args.target else "windows", version):
        component_output = output / (Path(name).name + ".signature")
        command = [__import__("sys").executable, str(ROOT / "scripts/sign-native.py"), "--target", args.target,
                   "--source-file", str(source / name), "--output", str(component_output), "--identity", args.identity,
                   "--signtool", args.signtool]
        for flag in ("timestamp_url", "team_id", "keychain_profile", "keychain"):
            value = getattr(args, flag)
            if value:
                command += ["--" + flag.replace("_", "-"), str(value)]
        if args.notarize and "apple" not in args.target:
            command.append("--notarize")
        run(command, timeout=1500)
        binary, receipt = read_verified(component_output, source / name, args.target, commit, lock_digest, args.signtool)
        shutil.copyfile(binary, runtime / name)
        (runtime / name).chmod(0o755)
        components[name] = receipt
    if "apple" in args.target:
        keychain = ["--keychain", str(args.keychain)] if args.keychain else []
        # Seal the app after signing its standalone launcher, helper and library.
        # CFBundleExecutable alone becomes bundle-bound; hashes remain
        # outside the signed bundle, avoiding a signature/resource digest cycle.
        run(["/usr/bin/codesign", "--force", "--sign", args.identity, "--options", "runtime", "--timestamp", *keychain, runtime / "AIRK.app"])
        components[executables[0]]["binary_sha256"] = digest(runtime / executables[0])
        verify_app_bundle(runtime, args.team_id)
        if args.notarize:
            with tempfile.TemporaryDirectory(prefix="airk-app-notary-") as temporary:
                archive = Path(temporary) / "AIRK.zip"
                with zipfile.ZipFile(archive, "x", compression=zipfile.ZIP_DEFLATED) as zipped:
                    for file in sorted((runtime / "AIRK.app").rglob("*")):
                        if file.is_file():
                            zipped.write(file, file.relative_to(runtime).as_posix())
                result = json.loads(run(["/usr/bin/xcrun", "notarytool", "submit", archive, "--keychain-profile", args.keychain_profile,
                                         *keychain, "--wait", "--timeout", "20m", "--output-format", "json"], timeout=1250))
                if result.get("status") != "Accepted" or not result.get("id"):
                    raise RuntimeError("Apple app notarization did not return Accepted")
                run(["/usr/bin/xcrun", "stapler", "staple", runtime / "AIRK.app"])
                run(["/usr/bin/xcrun", "stapler", "validate", runtime / "AIRK.app"])
                for receipt in components.values():
                    receipt["notarization"] = {"id": result["id"], "status": "Accepted", "stapled": True, "scope": "AIRK.app"}
    finish_pair(source, output, args.target, components, commit, lock_digest, args.signtool, **({"cuda": args.cuda_context} if getattr(args,"cuda_context",None) is not None else {}))


def sign_local_pair(args):
    """Sign one tested Windows pair through the existing local adapter, without Cargo."""
    if platform.system() != "Windows" or args.target != "x86_64-pc-windows-msvc":
        raise ValueError("Local Artifact Signing pairs require the native Windows target")
    import importlib.util
    specification = importlib.util.spec_from_file_location("airk_local_pair_adapter", ROOT / "scripts/local_signing.py")
    adapter = importlib.util.module_from_spec(specification)
    specification.loader.exec_module(adapter)
    output = args.output.resolve()
    source, runtime, _executables, _files = prepare_pair(args.runtime_dir, output, args.target, **({"cuda": args.cuda_context} if getattr(args,"cuda_context",None) is not None else {}))
    commit = run(["git", "rev-parse", "HEAD"]).strip()
    lock_digest = digest(ROOT / "Cargo.lock")
    tool = adapter.signtool_path() if args.signtool == "signtool" else Path(args.signtool)
    dlib = adapter.provision()
    version = json.loads((runtime / "airk-install.json").read_text(encoding="utf-8"))["version"]
    components = {}
    for name in pair_package().runtime_builder().signing_names("windows", version):
        destination = output / (Path(name).name + ".signature") / Path(name).name
        component = adapter.sign(source / name, destination, args.target, commit, lock_digest, dlib=dlib, signtool=tool)
        local_component(component)
        verify(destination, component, str(tool))
        (destination.parent / "signing.json").write_text(json.dumps(component, indent=2) + "\n", encoding="utf-8")
        shutil.copyfile(destination, runtime / name)
        components[name] = component
    finish_pair(source, output, args.target, components, commit, lock_digest, str(tool), local=True, **({"cuda": args.cuda_context} if getattr(args,"cuda_context",None) is not None else {}))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", required=True, choices=("x86_64-pc-windows-msvc", "x86_64-apple-darwin", "aarch64-apple-darwin"))
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--runtime-dir", type=Path, help="Sign both executables from one tested native pair")
    parser.add_argument("--source-file", type=Path, help=argparse.SUPPRESS)
    parser.add_argument("--identity", help="Windows certificate thumbprint or Apple Developer ID Application name/exact certificate SHA-1")
    parser.add_argument("--local-artifact-signing", action="store_true", help="Sign a tested Windows pair through the existing local Artifact Signing adapter; no hosted provenance")
    parser.add_argument("--signtool", default="signtool")
    parser.add_argument("--timestamp-url")
    parser.add_argument("--team-id")
    parser.add_argument("--notarize", action="store_true")
    parser.add_argument("--keychain-profile")
    parser.add_argument("--keychain", type=Path, help="Explicit existing Apple signing/notary keychain (for isolated CI keychains)")
    pair_package().add_cuda_arguments(parser)
    args = parser.parse_args()
    args.cuda_context = pair_package().cuda_from_args(args, pair_package().runtime_builder())
    if args.cuda_context is not None and not args.runtime_dir:
        parser.error("Optional CUDA signing requires an explicit tested runtime pair")
    windows = "windows" in args.target
    if platform.system() != ("Windows" if windows else "Darwin"):
        parser.error("Sign and verify on the intended native OS")
    if args.local_artifact_signing:
        if not windows or not args.runtime_dir or args.source_file or any((args.identity, args.timestamp_url, args.team_id, args.keychain, args.keychain_profile, args.notarize)):
            parser.error("Local Artifact Signing requires only a Windows runtime pair and the pinned local policy")
        return sign_local_pair(args)
    if not args.identity:
        parser.error("An explicit OS signing identity is required")
    if windows:
        url = urllib.parse.urlsplit(args.timestamp_url or "")
        if not re.fullmatch(r"[0-9a-fA-F]{40}", args.identity) or url.scheme not in ("http", "https") or not url.hostname or url.username or url.password:
            parser.error("Windows signing requires an exact certificate thumbprint and explicit RFC3161 timestamp URL")
        if args.notarize or args.keychain_profile or args.team_id or args.keychain:
            parser.error("Apple signing options do not apply to Windows")
    elif not (args.identity.startswith("Developer ID Application:") or re.fullmatch(r"[0-9a-fA-F]{40}", args.identity)) or not re.fullmatch(r"[A-Z0-9]{10}", args.team_id or ""):
        parser.error("Apple signing requires a Developer ID Application name or exact certificate SHA-1 and exact team ID")
    if args.notarize and not args.keychain_profile:
        parser.error("Notarization requires an existing notarytool keychain profile")
    if args.runtime_dir:
        if args.source_file:
            parser.error("Pair and single-component inputs are mutually exclusive")
        return sign_pair(args)
    source = args.source_file or ROOT / "target" / args.target / "release" / ("airksvc.exe" if windows else "airksvc")
    if args.source_file:
        source = source.resolve(strict=True)
        # Split pairs (split_receipts.IMAGES) sign airksvc beside airk as nested code.
        expected = (("airksvc.exe", "airk.exe", "airk-embed.exe") if windows
                    else ("airksvc", "airk", "airk-embed", "airk-launcher-image", "libonnxruntime.dylib"))
        owner = source.parent
        if not windows and source.parent.name == "MacOS":
            owner = source.parents[3]
        if source.name not in expected or not source.is_relative_to((ROOT / "artifacts").resolve()) or not (owner / "airk-install.json").is_file():
            parser.error("Signing component must belong to a staged artifact runtime pair")
    if source.is_symlink() or not source.is_file():
        parser.error("Build the target release binary first")
    output = args.output.resolve()
    if not output.is_relative_to((ROOT / "artifacts").resolve()) or output == (ROOT / "artifacts").resolve():
        parser.error("Signing output must be a fresh directory inside artifacts/")
    output.mkdir(parents=True, exist_ok=False)
    binary = output / source.name
    shutil.copyfile(source, binary)
    binary.chmod(0o755)
    receipt = {"schema":"airk-native-signing/1", "platform":platform.system(), "target":args.target,
               "identity":args.identity, "team_id":args.team_id, "source_sha256":digest(source),
               "commit":run(["git","rev-parse","HEAD"]).strip(), "cargo_lock_sha256":digest(ROOT/"Cargo.lock"),
               "notarization":None}
    if windows:
        run([args.signtool,"sign","/sha1",args.identity,"/fd","SHA256","/tr",args.timestamp_url,"/td","SHA256",binary])
    else:
        keychain = ["--keychain", str(args.keychain)] if args.keychain else []
        # Apple Silicon linkers emit an ad-hoc signature. Replace it only on
        # this fresh copy, then require the Developer ID signature below.
        run(["/usr/bin/codesign","--force","--sign",args.identity,"--options","runtime","--timestamp",*keychain,binary])
    receipt["binary_sha256"] = digest(binary)
    receipt["verification"] = verify(binary,receipt,args.signtool)
    if args.notarize:
        # A standalone CLI cannot carry a stapled ticket. The server-side ticket
        # binds this signed binary; offline Gatekeeper qualification stays explicit.
        with tempfile.TemporaryDirectory(prefix="airk-notary-") as temporary:
            archive = Path(temporary)/"airk.zip"
            with zipfile.ZipFile(archive,"x",compression=zipfile.ZIP_DEFLATED) as zipped:
                zipped.write(binary,binary.name)
            result = json.loads(run(["/usr/bin/xcrun","notarytool","submit",archive,"--keychain-profile",
                                     args.keychain_profile,*keychain,"--wait","--timeout","20m","--output-format","json"],timeout=1250))
            if result.get("status") != "Accepted" or not result.get("id"):
                raise RuntimeError("Apple notarization did not return Accepted")
            receipt["notarization"] = {"id":result["id"],"status":"Accepted","stapled":False}
    # A failed sign/verification/notarization never produces a success receipt.
    (output/"signing.json").write_text(json.dumps(receipt,indent=2)+"\n",encoding="utf-8")
    print(f"Verified signed native copy: {binary}")


if __name__ == "__main__":
    main()
