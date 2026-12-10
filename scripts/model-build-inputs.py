# SPDX-License-Identifier: Apache-2.0
"""Fetch the six revision-pinned publisher inputs for offline model conversion."""
import argparse
import hashlib
import http.client
import json
from pathlib import Path
import re
import socket
import ssl
import tempfile
import time
from typing import NamedTuple
import urllib.error
import urllib.parse
import urllib.request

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


def download(opener, source, stage):
    for attempt in range(3):
        try:
            with network_call(open_source, opener, source) as response:
                length = response.headers.get("Content-Length")
                if response.status != 200 or (length is not None and int(length) != source.size):
                    raise ValueError(f"Unexpected response status or length for {source.model}/{source.name}")
                digest = hashlib.sha256()
                received = 0
                with stage.open("wb") as output:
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
            return
        except TransientNetworkError as error:
            if attempt == 2:
                raise ValueError(f"Failed to fetch {source.model}/{source.name} after 3 attempts: {error}") from None
            time.sleep(2**attempt)


def fetch(destination, opener=None):
    sources = inventory()
    opener = opener or urllib.request.build_opener(NoRedirect())
    if destination.is_symlink():
        raise ValueError("Linked publisher input directory")
    destination.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=destination, prefix=".fetch-") as temporary:
        pending = []
        for source in sources:
            path = destination / source.model / source.name
            if path.parent.is_symlink() or path.is_symlink():
                raise ValueError(f"Linked publisher input at {path}")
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
            path.parent.mkdir(exist_ok=True)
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
