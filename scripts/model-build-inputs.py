# SPDX-License-Identifier: Apache-2.0
"""Fetch the six revision-pinned publisher inputs for offline model conversion."""
import argparse
import hashlib
import http.client
import json
import os
from pathlib import Path
import re
import socket
import ssl
import stat
import tempfile
import time
from typing import NamedTuple
import urllib.error
import urllib.parse
import urllib.request

if os.name == "nt":
    import ctypes
    from ctypes import wintypes

    _file_attributes = ctypes.WinDLL("kernel32", use_last_error=True).GetFileAttributesW
    _file_attributes.argtypes = (wintypes.LPCWSTR,)
    _file_attributes.restype = wintypes.DWORD

ROOT = Path(__file__).resolve().parents[1]
# The native catalogs describe converted weights. These pins identify the FP32 originals.
FP32 = {
    "minilm": (90_868_376, "53aa51172d142c89d9012cce15ae4d6cc0ca6895895114379cacb4fab128d9db"),
    "gte": (598_436_708, "13c533d902d6a48fa97375c6856c3e60854f9228ea760e3fc18ebde057e0cf31"),
}


class Source(NamedTuple):
    model: str
    repo: str
    revision: str
    name: str
    size: int
    digest: str

    @property
    def url(self):
        return f"https://huggingface.co/{self.repo}/resolve/{self.revision}/{self.name}"


def inventory():
    mini = json.loads((ROOT / "crates/airk-retrieval/src/model_catalog.json").read_bytes())["profiles"][0]
    gte = json.loads((ROOT / "scripts/workbench-scoring/gte-catalog.json").read_bytes())
    result = []
    for model, repo, revision, assets in (
        ("minilm", mini["manifest"]["name"], mini["manifest"]["revision"], {r["name"]: r for r in mini["assets"]}),
        ("gte", gte["model"], gte["revision"], {r["path"]: r for r in gte["files"]}),
    ):
        if not re.fullmatch(r"[\w-]+/[\w-]+", repo) or not re.fullmatch(r"[a-f0-9]{40}", revision):
            raise ValueError(f"Expected an immutable publisher revision for {model}")
        result.append(Source(model, repo, revision, "model.safetensors", *FP32[model]))
        for name in ("config.json", "tokenizer.json"):
            result.append(Source(model, repo, revision, name, assets[name]["bytes"], assets[name]["sha256"]))
    return result


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None


def open_source(opener, source):
    try:
        return opener.open(source.url, timeout=60)
    except urllib.error.HTTPError as error:
        if error.code not in (301, 302, 303, 307, 308):
            raise
        with error:
            location = error.headers.get("Location")
            if not location:
                raise ValueError("Publisher redirect has no location") from None
            target = urllib.parse.urljoin(source.url, location)
    parsed = urllib.parse.urlsplit(target)
    cached = f"/api/resolve-cache/models/{source.repo}/{source.revision}/{source.name}"
    hub = parsed.netloc == "huggingface.co" and parsed.path == cached
    cdn = (source.name == "model.safetensors" and parsed.netloc == "us.aws.cdn.hf.co"
           and re.fullmatch(r"/xet-bridge-us/[0-9a-f]{24}/[0-9a-f]{64}", parsed.path))
    if parsed.scheme != "https" or parsed.fragment or not (hub or cdn):
        raise ValueError("Untrusted publisher redirect")
    return opener.open(target, timeout=60)


class TransientNetworkError(Exception):
    pass


def network_call(operation, *args):
    try:
        return operation(*args)
    except urllib.error.HTTPError as error:
        with error:
            if error.code in (408, 429, 500, 502, 503, 504):
                raise TransientNetworkError(f"HTTP {error.code}") from None
            raise ValueError(f"Publisher returned HTTP {error.code}") from None
    except urllib.error.URLError as error:
        if isinstance(error.reason, ssl.SSLError) or not isinstance(error.reason, OSError):
            raise
        raise TransientNetworkError(str(error.reason)) from None
    except (TimeoutError, ConnectionError, socket.gaierror, http.client.IncompleteRead) as error:
        raise TransientNetworkError(str(error)) from None


def download_once(opener, source, output):
    with network_call(open_source, opener, source) as response:
        length = response.headers.get("Content-Length")
        if response.status != 200 or (length is not None and int(length) != source.size):
            raise ValueError(f"Unexpected response status or length for {source.model}/{source.name}")
        digest = hashlib.sha256()
        received = 0
        while block := network_call(response.read, min(1024 * 1024, source.size - received + 1)):
            received += len(block)
            if received > source.size:
                raise ValueError(f"Oversized {source.model}/{source.name}")
            digest.update(block)
            output.write(block)
        if received < source.size and length is not None:
            raise TransientNetworkError("Connection closed before the declared length")
        if received != source.size or digest.hexdigest() != source.digest:
            raise ValueError(f"Length or SHA-256 mismatch for {source.model}/{source.name}")


def download(opener, source, stage):
    with stage.open("xb") as output:
        for attempt in range(3):
            try:
                download_once(opener, source, output)
                return
            except TransientNetworkError as error:
                if attempt == 2:
                    raise ValueError(f"Failed to fetch {source.model}/{source.name} after 3 attempts: {error}") from None
                output.seek(0)
                output.truncate()
                time.sleep(2**attempt)


def is_redirected(path):
    if os.name == "nt":
        # lstat can follow reparse tags other than name surrogates on Windows.
        attributes = _file_attributes(str(path))
        if attributes == 0xFFFFFFFF:
            raise ctypes.WinError(ctypes.get_last_error())
        return bool(attributes & stat.FILE_ATTRIBUTE_REPARSE_POINT)
    return stat.S_ISLNK(path.lstat().st_mode)


def unlinked_path(path):
    absolute = path.absolute()
    checked = Path()
    # Inspect each component before collapsing any following "..".
    for component in absolute.parts:
        checked = checked.parent if component == ".." else checked / component
        try:
            if is_redirected(checked):
                raise ValueError(f"Linked publisher input at {checked}")
        except FileNotFoundError:
            continue
    return checked.resolve()


def fetch(destination, opener=None):
    sources = inventory()
    opener = opener or urllib.request.build_opener(NoRedirect())
    destination = unlinked_path(destination)
    paths = [(source, unlinked_path(destination / source.model / source.name)) for source in sources]
    destination.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=destination, prefix=".fetch-") as temporary:
        pending = []
        for source, path in paths:
            if path.exists():
                if path.is_file() and path.stat().st_size == source.size:
                    with path.open("rb") as existing:
                        if hashlib.file_digest(existing, "sha256").hexdigest() == source.digest:
                            continue
                raise ValueError(f"Existing publisher input differs at {path}")
            staged = Path(temporary) / f"{source.model}-{source.name}"
            download(opener, source, staged)
            pending.append((staged, path))
        for staged, path in pending:
            unlinked_path(path.parent).mkdir(exist_ok=True)
            unlinked_path(path)
            staged.replace(path)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(required=True)
    command = commands.add_parser("fetch", help="verify or download both pinned FP32 checkpoints and their companions")
    command.add_argument("--destination", type=Path, required=True, help="publisher input parent for provision-local-model.py")
    args = parser.parse_args()
    try:
        fetch(args.destination)
    except (OSError, ValueError, http.client.HTTPException) as error:
        parser.exit(1, f"{error}\n")
    print(f"Verified six publisher inputs in {args.destination}")


if __name__ == "__main__":
    main()
