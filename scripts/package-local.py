# SPDX-License-Identifier: Apache-2.0
"""Build one target's VS Code package and portable ZIP from local, already checked inputs.

The release workflow uses package-vsix.py and package-portable.py with hosted signing receipts.
This script uses the same package writers and content checks for a local build before CI:

1. The complete tested pair directory. On Windows and macOS use the signed copy.
2. The standalone installer built from that pair, with the receipt its builder wrote:
   receipt.json (build-local-service-installer.py), installer.json (package-standalone-*.py) or
   unsigned-candidate.json (package-unsigned-macos.py).
3. The base VSIX directory from package-extension.py or build-local-vsix.py.

It stops when the installer does not hold exactly the files of the pair, or when any input comes from
another version or commit. It signs, installs and publishes nothing. An unsigned installer stays
unsigned: AIRK setup in the VS Code package refuses it on Windows and macOS.
"""
import argparse
import importlib.util
import json
from pathlib import Path
import shutil
import subprocess
import tomllib

ROOT = Path(__file__).resolve().parent.parent


def load(name, filename):
    spec = importlib.util.spec_from_file_location(name, ROOT / "scripts" / filename)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


portable = load("local_portable", "package-portable.py")
vsix = load("local_vsix_package", "package-vsix.py")
native, standalone = portable.native, vsix.standalone


def installer_record(document, target, version):
    """(sha256, signed, payload digests) from any of the three installer receipts."""
    if document.get("target") != target or document.get("version") != version:
        raise ValueError("Installer receipt names another target or version")
    if document.get("schema") == "airk-local-service-installer/1":
        if document.get("result") != "built":
            raise ValueError("The local installer build did not finish")
        return (document["installer_sha256"], document["signed"] is True,
                {"payload/" + name: row["sha256"] for name, row in document["files"].items()})
    if document.get("schema") == "airk-standalone-installer/1":
        return document["artifact_sha256"], document["signing"].get("trust") != "unsigned", document["payload"]
    if document.get("signed_distribution") is False and "native_manifest_sha256" in document:
        return document["sha256"], False, document["payload"]
    raise ValueError("Unknown installer receipt")


def package(output, *, target, version, commit, tree, source, channel, runtime, installer, installer_receipt,
            base_receipt, base_archive):
    """Write <output>/{installer,vsix,portable} and packages.json. Every input is checked first."""
    if not standalone.required(version, channel):
        raise ValueError("This version does not use target packages")
    files, _ = native.validate_runtime(runtime, version, target, source)
    sha256, signed, payload = installer_record(installer_receipt, target, version)
    if installer.is_symlink() or not installer.is_file() or native.sha256(installer) != sha256:
        raise ValueError("Installer differs from its receipt")
    if installer_receipt.get("commit", installer_receipt.get("source_commit")) != commit:
        raise ValueError("Installer comes from another commit")
    facts = {"target": target, "version": version, "commit": commit, "artifact": standalone.artifact(version, target),
             "artifact_sha256": sha256, "installer_kind": standalone.TARGETS[target][2], "payload": payload}
    images = dict(zip(("airk", "airkctl"), portable.images_for(target)))
    portable.layouts.service_roster(payload, files, vsix.receipts.platform_of(target)[0])
    if (not vsix.extension.same_source(base_receipt, commit, tree) or base_receipt["version"] != version
            or native.sha256(base_archive) != base_receipt["archive_sha256"]):
        raise ValueError("Base VSIX comes from another source or differs from its receipt")
    output = Path(output).resolve()
    output.relative_to(ROOT / "artifacts")
    output.mkdir(parents=True, exist_ok=False)
    (output / "installer").mkdir()
    shutil.copyfile(installer, output / "installer" / facts["artifact"])
    extension = vsix.package(output / "installer", output / "vsix", target=target, commit=commit, version=version,
                             channel=channel, tree=tree, base_receipt=base_receipt, base_archive=base_archive,
                             installer=facts)
    build = native.bounded_json(runtime / "airk-build.json", 65_536)
    pair = {"schema": "airk-local-pair/1", "version": version, "target": target, "commit": commit, "tree": tree,
            "source": source, "payload": files,
            "admin_assets": {key: build["admin_assets"][key] for key in ("inventory_sha256", "bundle_sha256")}}
    pair_file = output / "pair.json"
    pair_file.write_text(json.dumps(pair, indent=2) + "\n", encoding="utf-8", newline="\n")
    executables = set(images.values())

    def copy_runtime(destination):
        for name in files:
            (destination / name).parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(runtime / name, destination / name)
            (destination / name).chmod(0o755 if name in executables else 0o644)
    archive = portable.assemble(pair, native.sha256(pair_file), output / "portable", channel,
                                output / "vsix" / extension["archive"], extension["archive_sha256"], copy_runtime)
    packages = [output / "installer" / facts["artifact"], output / "vsix" / extension["archive"],
                output / "portable/publish" / archive["archive"]]
    if {path.name for path in packages} != {name(version, target) for name in (
            standalone.artifact, standalone.vsix_artifact, standalone.portable_artifact)}:
        raise ValueError("The local package set is not complete")
    result = {"schema": "airk-local-packages/1", "version": version, "target": target, "commit": commit, "tree": tree,
              "channel": channel, "installer_signed": signed,
              "packages": [{"file": path.relative_to(output).as_posix(), "bytes": path.stat().st_size,
                            "sha256": native.sha256(path)} for path in packages]}
    (output / "packages.json").write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8", newline="\n")
    return result


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--target", choices=tuple(standalone.TARGETS), required=True)
    parser.add_argument("--runtime-dir", type=Path, required=True, help="Complete tested pair (signed copy where signed)")
    parser.add_argument("--installer", type=Path, required=True)
    parser.add_argument("--installer-receipt", type=Path, required=True)
    parser.add_argument("--base-vsix", type=Path, required=True, help="package-extension.py publish directory")
    parser.add_argument("--output", type=Path, required=True, help="Fresh directory under artifacts/")
    parser.add_argument("--channel", choices=("stable", "preview"), default="stable")
    args = parser.parse_args(argv)
    version = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["workspace"]["package"]["version"]
    commit, tree = (subprocess.check_output(["git", "rev-parse", name], cwd=ROOT, text=True).strip()
                    for name in ("HEAD", "HEAD^{tree}"))
    base_receipt, base_archive = load("local_promoter", "promote-vsix.py").verified_universal(
        args.base_vsix, commit, version, tree)
    result = package(args.output, target=args.target, version=version, commit=commit, tree=tree,
                     source=native.runtime_builder().source_identity(), channel=args.channel,
                     runtime=args.runtime_dir.resolve(strict=True), installer=args.installer.absolute(),
                     installer_receipt=native.bounded_json(args.installer_receipt, 4 << 20),
                     base_receipt=base_receipt, base_archive=base_archive)
    for row in result["packages"]:
        print(f"{row['bytes']:>12} bytes  {row['sha256']}  {row['file']}")
    if not result["installer_signed"]:
        print("The installer is UNSIGNED.")


if __name__ == "__main__":
    main()
