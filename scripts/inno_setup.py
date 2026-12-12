# SPDX-License-Identifier: Apache-2.0
"""Authenticate and reproduce the reviewed Inno Setup 6.7.1 compiler as data."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import urllib.request
import zipfile

POLICY = Path(__file__).with_name("inno-setup")
VERSION = "6.7.1"
# First source version whose Windows packages bind the reviewed compiler closure.
PIN_REQUIRED_FROM = (1, 8, 213)
ASSET = "innosetup-6.7.1.exe"
SIGNATURE = ASSET + ".issig"
EXTRACTOR = "innounp-267.zip"
RELEASE = "https://github.com/jrsoftware/issrc/releases/download/is-6_7_1/"
EXTRACTOR_SOURCE = (
    "https://raw.githubusercontent.com/jrathlev/InnoUnpacker-Windows-GUI/"
    "418937d9913c67b9abbe93a2e9e725a06f0f2be7/innounp-2/bin/"
)
ASSETS = {
    ASSET: (RELEASE, 10619024, "4d11e8050b6185e0d49bd9e8cc661a7a59f44959a621d31d11033124c4e8a7b0"),
    SIGNATURE: (RELEASE, 376, "09ea9b9931a562cae199fecd76583cab22d0a50506912d211a5cfb2fe4ebf2c5"),
    EXTRACTOR: (EXTRACTOR_SOURCE, 572593, "ac1d98bba6588072ade06163781938df274f444bec7318069668608d1e5faae8"),
}
EXTRACTOR_BYTES = 1742336
EXTRACTOR_SHA256 = "1c8453c198dd3fe7947f3705e59d2294ddce3dfa9f96a737e94449b119f44181"
PUBLISHER = "CN=Pyrsys B.V., O=Pyrsys B.V., S=Noord-Holland, C=NL"
THUMBPRINT = "E0AB19C8D38CBF9C44709925122A7A02F8C70CB7"
KEYS = {
    "def01.ispublickey": "c20222d4e2db174eb4fdb0581727774ff06a75bf7f69052dba8c6015fd757dd6",
    "def02.ispublickey": "e604a5e50c5fd25a0e0ed74ac467830de7e56e32697b92fde81bcc316fcdc8d3",
}
ROSTER = POLICY / "6.7.1.json"
REPARSE = 0x400


def digest(raw):
    return hashlib.sha256(raw).hexdigest()


def read_exact(path, size, sha256):
    mode = path.lstat()
    if (not stat.S_ISREG(mode.st_mode) or mode.st_nlink != 1
            or getattr(mode, "st_file_attributes", 0) & REPARSE or mode.st_size != size):
        raise ValueError(f"Unexpected Inno Setup input type or size: {path.name}")
    with path.open("rb") as stream:
        raw = stream.read(size + 1)
    if len(raw) != size or digest(raw) != sha256:
        raise ValueError(f"Inno Setup input digest differs: {path.name}")
    return raw


def directory(path):
    info = path.lstat()
    if not stat.S_ISDIR(info.st_mode) or getattr(info, "st_file_attributes", 0) & REPARSE:
        raise ValueError(f"Linked or redirected Inno Setup directory: {path}")


def roster():
    raw = ROSTER.read_bytes().replace(b"\r\n", b"\n")
    return json.loads(raw), digest(raw)


def verify_tree(root, files):
    directory(root)
    observed = set()
    pending = [root]
    while pending:
        parent = pending.pop()
        for path in parent.iterdir():
            relative = path.relative_to(root).as_posix()
            mode = path.lstat()
            if stat.S_ISDIR(mode.st_mode):
                directory(path)
                if not any(name.startswith(relative + "/") for name in files):
                    raise ValueError(f"Unexpected directory in Inno Setup roster: {relative}")
                pending.append(path)
                continue
            if relative not in files:
                raise ValueError(f"Unexpected file in Inno Setup roster: {relative}")
            claim = files[relative]
            read_exact(path, claim["bytes"], claim["sha256"])
            observed.add(relative)
    if observed != set(files):
        raise ValueError("Missing files in Inno Setup roster: " + ", ".join(sorted(set(files) - observed)))


def authenticode(path):
    if os.name != "nt":
        raise ValueError("Inno Setup Authenticode verification requires Windows")
    # Use the same PowerShell edition as AIRK's installer signing checks.
    command = (
        "$ErrorActionPreference='Stop'; "
        "$s=Get-AuthenticodeSignature -LiteralPath $env:AIRK_INNO_AUTH_INPUT; "
        "$v=(Get-Item -LiteralPath $env:AIRK_INNO_AUTH_INPUT).VersionInfo; "
        "[pscustomobject]@{status=[string]$s.Status;subject=$s.SignerCertificate.Subject;"
        "thumbprint=$s.SignerCertificate.Thumbprint;file_version=$v.FileVersion;"
        "product_version=$v.ProductVersion}|ConvertTo-Json -Compress"
    )
    run = subprocess.run(
        ["pwsh", "-NoProfile", "-NonInteractive", "-Command", command],
        env=dict(os.environ, AIRK_INNO_AUTH_INPUT=str(path)), stdin=subprocess.DEVNULL,
        capture_output=True, text=True, check=True, timeout=45,
    )
    result = json.loads(run.stdout)
    if (result["status"], result["subject"], result["thumbprint"]) != ("Valid", PUBLISHER, THUMBPRINT):
        raise ValueError(f"Inno Setup Authenticode signer differs: {path.name}")
    return result


def asset(root, name):
    _, size, sha256 = ASSETS[name]
    return read_exact(root / name, size, sha256)


def verify_detached(tool, key, paths):
    with (POLICY / key).open("rb") as stream:
        raw = stream.read(250)
    if len(raw) >= 250 or digest(raw.replace(b"\r\n", b"\n")) != KEYS[key]:
        raise ValueError(f"Reviewed Inno Setup public key differs: {key}")
    result = subprocess.run(
        [tool, "--key-file=" + str(POLICY / key), "verify", *paths],
        stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
        text=True, timeout=60,
    )
    if result.returncode:
        raise ValueError(f"Inno Setup detached signature verification failed for {key}: {result.stdout.strip()}")


def pinned_receipt(policy, roster_sha256):
    return {
        "schema": "airk-inno-compiler/1",
        "version": VERSION,
        "sha256": policy["files"]["ISCC.exe"]["sha256"],
        "asset_sha256": ASSETS[ASSET][2],
        "asset_signature_sha256": ASSETS[SIGNATURE][2],
        "roster_sha256": roster_sha256,
        "authenticode_thumbprint": THUMBPRINT,
    }


def compiler_identity(iscc):
    iscc = Path(os.path.abspath(iscc))
    if iscc.name != "ISCC.exe" or iscc.parent.name != "toolchain":
        raise ValueError("Use the explicit toolchain/ISCC.exe path from inno_setup.py")
    root = iscc.parent.parent
    for parent in (root, *root.parents):
        directory(parent)
    policy, roster_sha256 = roster()
    asset(root, ASSET)
    asset(root, SIGNATURE)
    verify_tree(iscc.parent, policy["files"])
    authenticode(root / ASSET)
    observed = authenticode(iscc)
    tool = iscc.with_name("ISSigTool.exe")
    authenticode(tool)
    for key in KEYS:
        components = [iscc.parent / name for name, signer in policy["signed_files"].items() if signer == key]
        if key == "def02.ispublickey":
            components.append(root / ASSET)
        verify_detached(tool, key, components)
    return {
        **pinned_receipt(policy, roster_sha256),
        "file_version": observed["file_version"],
        "product_version": observed["product_version"],
    }


def pin_required(release_version):
    return tuple(map(int, release_version.split("."))) >= PIN_REQUIRED_FROM


def verify_receipt(receipt, release_version):
    # Historical receipts establish the previous provenance level only.
    if (not pin_required(release_version)
            and isinstance(receipt, dict) and set(receipt) == {"version", "sha256"}
            and isinstance(receipt["version"], str) and isinstance(receipt["sha256"], str)
            and re.fullmatch(r"6\.7\.1(?:\.\d+)?", receipt["version"])
            and re.fullmatch(r"[0-9a-f]{64}", receipt["sha256"])):
        return
    pinned = pinned_receipt(*roster())
    if (not isinstance(receipt, dict) or set(receipt) != set(pinned) | {"file_version", "product_version"}
            or any(receipt[name] != value for name, value in pinned.items())
            or any(not isinstance(receipt[name], str) or len(receipt[name]) > 64
                   for name in ("file_version", "product_version"))):
        raise ValueError("Windows installer does not bind the reviewed Inno Setup compiler closure")


def materialize(output, name, inputs):
    url, size, sha256 = ASSETS[name]
    if inputs is not None:
        raw = asset(inputs, name)
    else:
        request = urllib.request.Request(url + name, headers={"User-Agent": "AIRK-Inno-Setup-Provisioner"})
        with urllib.request.urlopen(request, timeout=60) as response:
            raw = response.read(size + 1)
        if len(raw) != size or digest(raw) != sha256:
            raise ValueError(f"Downloaded Inno Setup input differs: {name}")
    with (output / name).open("xb") as stream:
        stream.write(raw)


def provision(output, inputs):
    if os.name != "nt":
        raise ValueError("Inno Setup compiler provisioning requires Windows")
    output = Path(os.path.abspath(output))
    for parent in output.parents:
        directory(parent)
    output.mkdir()
    for name in ASSETS:
        materialize(output, name, inputs)
    authenticode(output / ASSET)
    asset(output, EXTRACTOR)
    with zipfile.ZipFile(output / EXTRACTOR) as archive:
        info = archive.getinfo("innounp.exe")
        if info.file_size != EXTRACTOR_BYTES:
            raise ValueError("Reviewed extractor size differs")
        raw = archive.read(info)
        if digest(raw) != EXTRACTOR_SHA256:
            raise ValueError("Reviewed extractor digest differs")
    extractor = output / "innounp.exe"
    with extractor.open("xb") as stream:
        stream.write(raw)
    read_exact(extractor, EXTRACTOR_BYTES, EXTRACTOR_SHA256)
    extracted = output / "extracted"
    result = subprocess.run(
        [extractor, "-x", "-b", "-q", "-o", f"-d{extracted}", output / ASSET],
        cwd=output, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
        timeout=120,
    )
    (output / "extraction.log").write_bytes(result.stdout)
    result.check_returncode()
    directory(extracted)
    application = extracted / "{app}"
    verify_tree(application, roster()[0]["files"])
    application.rename(output / "toolchain")
    iscc = output / "toolchain/ISCC.exe"
    receipt = compiler_identity(iscc)
    with (output / "provision.json").open("x", encoding="utf-8") as stream:
        json.dump({"compiler": receipt, "extractor_sha256": EXTRACTOR_SHA256}, stream, indent=2)
        stream.write("\n")
    return iscc


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    extract = sub.add_parser("provision")
    extract.add_argument("--output", type=Path, required=True)
    extract.add_argument("--inputs", type=Path, help="Directory containing the exact pinned archives")
    verify = sub.add_parser("verify")
    verify.add_argument("--iscc", type=Path, required=True)
    args = parser.parse_args()
    if args.command == "provision":
        print(provision(args.output, args.inputs))
    else:
        print(json.dumps(compiler_identity(args.iscc), indent=2))


if __name__ == "__main__":
    main()
