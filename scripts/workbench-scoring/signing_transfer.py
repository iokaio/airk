# SPDX-License-Identifier: Apache-2.0
"""Project only AIRK images and receipts into staging workflow artifacts."""

import argparse
import json
import os
from pathlib import Path, PurePosixPath
import shutil
import struct
import subprocess
import sys
import tomllib

from windows_candidate import ROOT, checkout, script
from windows_payload import (MANIFEST, TARGET, checked, file_pin, manifest, parse, read_pin, setting,
                             sha, staging_context, static_receipt)


OWN_NOTICES = ("LICENSE", "NOTICE")
PAIR_RECEIPTS = ("airk-runtime.json", "airk-build.json", "airk-install.json", MANIFEST)
EVIDENCE = ("admission.json", "catalog.json", "windows-evidence.json", "export-cuda.json",
            "export-d3d12.json", "release-lock.json")
PROOF = ("scoring-qualification.json", "scoring-qualification.sigstore.json")


def exact_files(root, names):
    expected = {PurePosixPath(name) for name in names}
    dirs = {parent for name in expected for parent in name.parents if parent != PurePosixPath(".")}
    actual = set()
    pending = [checked(root, is_file=False)]
    while pending:
        for path in pending.pop().iterdir():
            relative = PurePosixPath(path.relative_to(root).as_posix())
            if relative in dirs:
                pending.append(checked(path, is_file=False))
            elif relative in expected:
                checked(path)
                actual.add(relative)
            else:
                raise ValueError(f"File or directory outside the AIRK artifact allowlist: {relative}")
    if actual != expected:
        raise ValueError("AIRK artifact is missing required files")


def pe_pin(path):
    pin = file_pin(path, 256 << 20)
    with path.open("rb") as source:
        dos = source.read(64)
        if len(dos) != 64 or dos[:2] != b"MZ":
            raise ValueError("Signing projection requires a Windows executable")
        offset, = struct.unpack_from("<I", dos, 60)
        if not 64 <= offset <= pin["bytes"] - 24:
            raise ValueError("Windows executable header is outside the image")
        source.seek(offset)
        header = source.read(24)
        if (len(header) != 24 or header[:6] != b"PE\x00\x00\x64\x86"
                or struct.unpack_from("<H", header, 22)[0] & 0x2000):
            raise ValueError("Only the two Windows x64 AIRK executables may be transferred")
    return pin


def document(path, expected=None, limit=2 << 20):
    raw, pin = read_pin(path, expected, limit)
    obj = parse(raw)
    if not isinstance(obj, dict):
        raise ValueError(f"Artifact receipt must be a JSON object: {path.name}")
    return obj, pin


def write_document(path, obj):
    with path.open("x", encoding="utf-8") as output:
        json.dump(obj, output, indent=2)
        output.write("\n")


class Pair:
    def __init__(self, pins):
        self.package = script("package-native")
        self.native = self.package.runtime_builder()
        self.version = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["workspace"]["package"]["version"]
        self.names = self.native.signing_names("windows", self.version)
        if len(self.names) != 2 or not self.native.split_pair_version(self.version):
            raise ValueError("Scoring transfer requires the canonical Windows split pair")
        self.pins = pins
        self.source = self.native.source_identity(scoring=True)
        self.commit = self.package.capture("git", "rev-parse", "HEAD")
        self.tree = self.package.capture("git", "rev-parse", "HEAD^{tree}")
        self.lock = self.native.digest(ROOT / "Cargo.lock")

    def check_invocation(self):
        if self.commit != os.environ.get("GITHUB_SHA"):
            raise ValueError("Signing transfer checkout differs from the workflow SHA")
        return {"commit": self.commit, "tree": self.tree, "run": os.environ["GITHUB_RUN_ID"],
                "attempt": os.environ["GITHUB_RUN_ATTEMPT"], "target": TARGET}

    def full(self, runtime):
        files, names = self.package.validate_runtime(runtime, self.version, TARGET, self.source,
                                                      scoring_pins=self.pins)
        if names != self.names:
            raise ValueError("Unexpected executable inventory in the Windows scoring payload")
        return files

    def projection(self, root, envelope, build_sha256=None):
        names = (*self.names, *OWN_NOTICES, *PAIR_RECEIPTS)
        exact_files(root, (*("runtime/" + name for name in names), envelope))
        runtime = root / "runtime"
        build, build_pin = document(runtime / "airk-build.json", build_sha256, 65_536)
        install, install_pin = document(runtime / "airk-install.json")
        metadata, meta_pin = document(runtime / "airk-runtime.json", limit=4096)
        data, runtime_pin = read_pin(runtime / MANIFEST, self.pins[0])
        scoring = manifest(data)
        self.native.split_receipts().validate_build_receipt(build)
        self.package.validate_install_manifest(install)
        self.native.split_receipts().validate_pair_metadata(metadata)
        if (build["profile"] != "release" or build["source"] != self.source or build["runtime"] != metadata
                or "host: " + TARGET not in build["rustc"].splitlines()
                or build["static_ort"] != static_receipt(scoring, runtime_pin["sha256"])
                or scoring["catalog_sha256"] != self.pins[1]
                or (install["version"], install["os"], install["arch"]) != (self.version, "windows", "x86_64")):
            raise ValueError("Projected receipts differ from the reviewed Windows product")

        pins = {name: pe_pin(runtime / name) for name in self.names}
        for name in OWN_NOTICES:
            _, pins[name] = read_pin(runtime / name, self.native.digest(ROOT / name))
        pins.update({"airk-build.json": build_pin, "airk-install.json": install_pin,
                     "airk-runtime.json": meta_pin, MANIFEST: runtime_pin})
        claims = {name: pin["sha256"] for name, pin in (scoring["files"] | pins).items()
                  if name != "airk-install.json"}
        if (any(install["files"].get(name) != sha256 for name, sha256 in claims.items())
                or not self.native.runtime_metadata_matches(metadata, self.version, "windows", "x86_64", claims)):
            raise ValueError("Projected AIRK images or provider digests differ from the install inventory")
        return build, install, pins

    def unsigned(self, root, expected=None):
        doc, transfer_pin = document(root / "transfer.json", expected)
        build, install, files = self.projection(root, "transfer.json")
        expected_doc = {"schema": "airk.workbench.windows-signing-transfer/1",
                        **self.check_invocation(), "files": files}
        if doc != expected_doc:
            raise ValueError("AIRK-only transfer differs from this workflow attempt")
        return build, install, files, transfer_pin


def stage_unsigned(pair, runtime, output):
    full = pair.full(runtime)
    names = (*pair.names, *OWN_NOTICES, *PAIR_RECEIPTS)
    with pair.native.runtime_staging(output) as stage:
        airk = stage / "runtime"
        airk.mkdir()
        references = {}
        for name in names:
            shutil.copyfile(runtime / name, airk / name)
            length = (airk / name).stat().st_size
            pin = file_pin(airk / name, 256 << 20 if name in pair.names else 2 << 20)
            if pin != {"bytes": length, "sha256": full[name]}:
                raise ValueError(f"Validated AIRK transfer input changed: {name}")
            references[name] = pin
        write_document(stage / "transfer.json", {"schema": "airk.workbench.windows-signing-transfer/1",
                                                 **pair.check_invocation(), "files": references})
        _, _, _, transfer_pin = pair.unsigned(stage)
        pair.native.publish_staging(stage, output)
    write_output("transfer_sha256", transfer_pin["sha256"])


def write_output(name, value):
    with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
        output.write(f"{name}={value}\n")


def prepare_signing(pair, unsigned, output, transfer_sha256):
    _, _, files, _ = pair.unsigned(unsigned, transfer_sha256)
    output.mkdir()
    runtime = output / "runtime"
    runtime.mkdir()
    for name in files:
        shutil.copyfile(unsigned / "runtime" / name, runtime / name)
        if file_pin(runtime / name, 256 << 20 if name in pair.names else 2 << 20) != files[name]:
            raise ValueError("AIRK signing input changed during preparation")
    code_sign = script("ci-windows-sign")
    code_sign.add_signtool()
    with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as dest:
        dest.write("files<<AIRK_SIGNING_COMPONENTS\n")
        for name in pair.names:
            path = str(runtime / name)
            if "\n" in path or "\r" in path:
                raise ValueError("Invalid signing path")
            dest.write(path + "\n")
        dest.write("AIRK_SIGNING_COMPONENTS\n")


def record_signing(pair, unsigned, output, transfer_sha256):
    build, install, source, _ = pair.unsigned(unsigned, transfer_sha256)
    exact_files(output, tuple("runtime/" + name for name in source))
    runtime = output / "runtime"
    code_sign = script("ci-windows-sign")
    signer = code_sign.signer
    files = dict(install["files"])
    components = {}
    for name, pin in source.items():
        binary = runtime / name
        if name not in pair.names:
            if file_pin(binary, 2 << 20) != pin:
                raise ValueError("Authenticode changed a non-image transfer entry")
            continue
        actual = pe_pin(binary)
        if actual["sha256"] == pin["sha256"]:
            raise ValueError("Expected new Authenticode bytes")
        component = code_sign.signed_component(binary, pin["sha256"], pair.commit, pair.lock)
        component["verification"] = signer.verify(binary, component)
        components[name] = component
        files[name] = actual["sha256"]

    signer.write_signed_pair_metadata(runtime, build, install, pair.names, files)
    write_document(output / "signing.json", {
        "schema": "airk-service-pair-signing/1", "target": TARGET, "commit": pair.commit,
        "cargo_lock_sha256": pair.lock, "source_install_sha256": source["airk-install.json"]["sha256"],
        "install_manifest_sha256": signer.digest(runtime / "airk-install.json"), "components": components,
    })
    _, _, pins = pair.projection(output, "signing.json")
    write_output("signing_sha256", signer.digest(output / "signing.json"))
    write_output("build_sha256", pins["airk-build.json"]["sha256"])


def assemble(pair, local_runtime, signed, destination, signing_sha256, build_sha256, signtool):
    signing, _ = document(signed / "signing.json", signing_sha256, 65_536)
    build, install, projection = pair.projection(signed, "signing.json", build_sha256)
    local = pair.full(local_runtime)
    original, _ = document(local_runtime / "airk-build.json", local["airk-build.json"], 65_536)
    runtime = {**original["runtime"], "airk_sha256": projection[pair.names[0]]["sha256"],
               "airkctl_sha256": projection[pair.names[1]]["sha256"]}
    if build != {**original, "runtime": runtime}:
        raise ValueError("Hosted build metadata changed beyond the two signed image pins")
    if (signing.get("source_install_sha256") != local["airk-install.json"]
            or signing.get("install_manifest_sha256") != projection["airk-install.json"]["sha256"]
            or signing.get("commit") != pair.commit or signing.get("cargo_lock_sha256") != pair.lock
            or signing.get("schema") != "airk-service-pair-signing/1" or signing.get("target") != TARGET):
        raise ValueError("Signed AIRK projection and retained local build belong to different candidates")
    signer = script("sign-native")
    # Respect the same split-pair Azure policy while binding the bytes before copying them.
    if set(signing["components"]) != set(pair.names):
        raise ValueError("Expected both hosted signed components")
    for name in pair.names:
        component = signing["components"][name]
        if (component.get("source_sha256") != local[name] or component.get("binary_sha256") != projection[name]["sha256"]
                or component.get("binary_sha256") == local[name] or component.get("azure") != signer.AZURE_SIGNING
                or component.get("schema") != "airk-native-signing/1" or component.get("target") != TARGET
                or component.get("commit") != pair.commit or component.get("cargo_lock_sha256") != pair.lock
                or component.get("team_id") is not None or component.get("notarization") is not None):
            raise ValueError("Signed AIRK component differs from the retained local image")
        signer.verify(signed / "runtime" / name, component, signtool)

    expected = {**install["files"], "airk-install.json": projection["airk-install.json"]["sha256"]}
    if set(expected) != set(local) or any(
            expected[name] != local[name] for name in local if name not in projection):
        raise ValueError("Signed metadata changes an untransferred vendor or notice pin")
    with pair.native.runtime_staging(destination) as stage:
        full = stage / "runtime"
        for name in expected:
            origin = signed / "runtime" if name in projection else local_runtime
            path = full / name
            path.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(checked(origin / name), path)
        shutil.copyfile(checked(signed / "signing.json"), stage / "signing.json")
        document(stage / "signing.json", signing_sha256, 65_536)
        if pair.full(full) != expected:
            raise ValueError("Locally assembled signed inventory differs")
        pair.native.publish_staging(stage, destination)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    stage = commands.add_parser("seal")
    stage.add_argument("--runtime", type=Path, required=True)
    stage.add_argument("--output", type=Path, required=True)
    for name in ("prepare", "record"):
        command = commands.add_parser(name)
        command.add_argument("--unsigned", type=Path, required=True)
        command.add_argument("--output", type=Path, required=True)
        command.add_argument("--transfer-sha256", type=sha, required=True)
    reassemble = commands.add_parser("assemble")
    reassemble.add_argument("--local-runtime", type=Path, required=True)
    reassemble.add_argument("--signed", type=Path, required=True)
    reassemble.add_argument("--output", type=Path, required=True)
    reassemble.add_argument("--signing-sha256", type=sha, required=True)
    reassemble.add_argument("--build-sha256", type=sha, required=True)
    reassemble.add_argument("--runtime-sha256", type=sha)
    reassemble.add_argument("--catalog-sha256", type=sha)
    reassemble.add_argument("--signtool", type=Path, required=True)
    audit = commands.add_parser("audit-json")
    audit.add_argument("kind", choices=("evidence", "proof"))
    audit.add_argument("root", type=Path)
    args = parser.parse_args()
    if args.command == "audit-json":
        root = args.root.absolute()
        names = EVIDENCE if args.kind == "evidence" else PROOF
        exact_files(root, names)
        for name in names:
            document(root / name)
        return

    if sys.platform != "win32":
        parser.error("The native signing or reassembly entry requires Windows")
    if args.command == "seal":
        checkout("scoring-windows-build")
    elif args.command in {"prepare", "record"}:
        staging_context("github-hosted")
        if os.environ.get("GITHUB_JOB") != "scoring-windows-sign":
            raise ValueError("Expected the hosted staging signing job")
    elif not args.runtime_sha256 and not args.catalog_sha256:
        checkout("scoring-windows-qualify")
    elif not (args.runtime_sha256 and args.catalog_sha256):
        parser.error("Offline assembly requires both independently reviewed runtime and catalog pins")

    pins = ((args.runtime_sha256, args.catalog_sha256)
            if args.command == "assemble" and args.runtime_sha256 else
            (setting("AIRK_SCORING_RUNTIME_SHA256"), setting("AIRK_SCORING_CATALOG_SHA256")))
    pair = Pair(pins)
    output = args.output.absolute()
    checked(output.parent, is_file=False)
    if args.command != "record" and os.path.lexists(output):
        raise ValueError("AIRK signing or reassembly output must be fresh")
    if args.command == "seal":
        stage_unsigned(pair, checked(args.runtime, is_file=False), output)
    elif args.command == "prepare":
        prepare_signing(pair, checked(args.unsigned, is_file=False), output, args.transfer_sha256)
    elif args.command == "record":
        record_signing(pair, checked(args.unsigned, is_file=False), output, args.transfer_sha256)
    else:
        assemble(pair, checked(args.local_runtime, is_file=False), checked(args.signed, is_file=False), output,
                 args.signing_sha256, args.build_sha256, checked(args.signtool))


if __name__ == "__main__":
    try:
        main()
    except (OSError, KeyError, TypeError, ValueError, RuntimeError, subprocess.SubprocessError) as error:
        print(f"AIRK scoring transfer refused: {error}", file=sys.stderr)
        raise SystemExit(1)
