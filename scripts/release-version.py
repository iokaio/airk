# SPDX-License-Identifier: Apache-2.0
"""Plan publication without reusing versions or changing tested binaries."""
import argparse
import gzip
import hashlib
from http.client import HTTPException, IncompleteRead
import importlib.util
import json
import os
from pathlib import Path
import re
import socket
import ssl
import subprocess
import tempfile
import time
import tomllib
import zipfile
from urllib.error import HTTPError, URLError
from urllib.request import Request, urlopen

ROOT = Path(__file__).resolve().parent.parent
REPOSITORY = "iokaio/airk"
VERSION = r"(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)"
TAG = re.compile(rf"v({VERSION})(?:-build\.[1-9][0-9]*)?")


_spec = importlib.util.spec_from_file_location("github_read", ROOT / "scripts/github-read.py")
reads = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(reads)
_spec = importlib.util.spec_from_file_location("airk_split_receipts", ROOT / "scripts/split_receipts.py")
receipts = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(receipts)
_spec = importlib.util.spec_from_file_location("airk_release_authority", ROOT / "scripts/release-authority.py")
authority = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(authority)


# Marketplace platform name -> release target. A version is complete only with all four.
PLATFORMS = {receipts.standalone.platform(target): target for target in receipts.TARGETS}


def numeric(version):
    if not re.fullmatch(VERSION, version):
        raise ValueError("Expected a numeric package version")
    return tuple(map(int, version.split(".")))


# Workspace crates carry the shared version: every airk-* crate and airkctl.
LOCAL_CRATE = re.compile(r"airk(?:-[a-z0-9-]+|ctl)")
PRODUCT_NPM_PACKAGES = ("packages/admin", "packages/vscode")


def source_version(root=ROOT):
    version = tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))["workspace"]["package"]["version"]
    numeric(version)
    for directory in PRODUCT_NPM_PACKAGES:
        package = json.loads((root / directory / "package.json").read_text(encoding="utf-8"))
        lock = json.loads((root / directory / "package-lock.json").read_text(encoding="utf-8"))
        if (package["version"], lock["version"], lock["packages"][""]["version"]) != (version,) * 3:
            raise ValueError(f"{directory} manifest or lockfile version differs from the workspace")
    crates = [p for p in tomllib.loads((root / "Cargo.lock").read_text(encoding="utf-8"))["package"]
              if LOCAL_CRATE.fullmatch(p["name"]) and "source" not in p]
    if not crates or any(p["version"] != version for p in crates):
        raise ValueError("Native manifest and lockfile versions differ")
    return version


def api(path, payload=None, paginate=False, missing=False):
    if payload is None:
        return reads.get(f"repos/{REPOSITORY}/{path}", paginate=paginate, missing=missing)
    command = ["gh", "api", f"repos/{REPOSITORY}/{path}"]
    if paginate:
        command += ["--paginate", "--slurp"]
    if payload is not None:
        command += ["--method", "POST", "--input", "-"]
    result = subprocess.run(command, input=json.dumps(payload) if payload is not None else None,
                            text=True, encoding="utf-8", capture_output=True, check=False)
    if result.returncode:
        if missing and "(HTTP 404)" in result.stderr:
            return None
        raise RuntimeError("GitHub API failed: " + result.stderr)
    return json.loads(result.stdout)


def marketplace(*, timeout=60):
    body = {"filters": [{"criteria": [{"filterType": 7, "value": "iokaio.airk"}],
                         "pageNumber": 1, "pageSize": 10}], "assetTypes": [], "flags": 147}
    request = Request("https://marketplace.visualstudio.com/_apis/public/gallery/extensionquery",
                      data=json.dumps(body).encode(), headers={"Content-Type": "application/json",
                      "Accept": "application/json;api-version=7.2-preview.1"})
    with urlopen(request, timeout=timeout) as response:
        catalog = json.load(response)
    extensions = [e for result in catalog["results"] for e in result["extensions"]
                  if e["publisher"]["publisherName"] == "iokaio" and e["extensionName"] == "airk"]
    # AIRK already exists. An empty/malformed response is not proof of an unused version.
    if len(extensions) != 1 or not isinstance(extensions[0].get("versions"), list) or not extensions[0]["versions"]:
        raise ValueError("Cannot read the complete AIRK Marketplace version catalog")
    return extensions[0]["versions"]


def require_current_catalog(version):
    if not receipts.standalone.required(version, "stable"):
        raise ValueError("Release requires the current package set")


def market_platforms(entries, version, channel):
    require_current_catalog(version)
    matches = [e for e in entries if e["version"] == version]
    platforms = set()
    for entry in matches:
        platform = entry.get("targetPlatform")
        preview = any(p["key"] == "Microsoft.VisualStudio.Code.PreRelease" and p["value"] == "true"
                      for p in entry["properties"])
        if platform not in PLATFORMS or platform in platforms or preview != (channel == "preview"):
            raise ValueError("Marketplace version has conflicting platforms or channel")
        platforms.add(platform)
    return platforms


def plan(version, channel, destination, entries, releases, tags, *, publish, attempt=1):
    require_current_catalog(version)
    if destination not in ("marketplace", "github") or channel not in ("stable", "preview"):
        raise ValueError("Invalid release destination/channel")
    result = {"version": version, "action": "publish", "next_version": "", "destination": destination}
    if not publish:
        return {**result, "action": "rehearse"}
    platforms = market_platforms(entries, version, channel)
    matching = [r for r in releases if TAG.fullmatch(r["tag_name"]) and TAG.fullmatch(r["tag_name"])[1] == version]
    published = [r for r in matching if r["draft"] is False]
    if len(published) > 1 or any(r["prerelease"] != (channel == "preview") for r in matching):
        raise ValueError("GitHub version has conflicting releases or channel")
    if published:
        # Completeness, asset names and server digests are required, not merely a tag.
        spec = importlib.util.spec_from_file_location("downloads", ROOT / "scripts/build-downloads.py")
        downloads = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(downloads)
        downloads.release_metadata(published[0])
    if platforms == set(PLATFORMS) and published:
        # A rerun is a retry, never an instruction to prepare another release.
        if attempt > 1:
            return {**result, "action": "skip"}
        used = {e["version"] for e in entries}
        used.update(m[1] for tag in tags for m in [TAG.fullmatch(tag)] if m)
        used.update(m[1] for r in releases for m in [TAG.fullmatch(r["tag_name"])] if m)
        major, minor, patch = numeric(version)
        while f"{major}.{minor}.{patch}" in used:
            patch += 1
        return {**result, "action": "bump", "next_version": f"{major}.{minor}.{patch}"}
    if (destination == "marketplace" and platforms == set(PLATFORMS)) or (destination == "github" and published):
        return {**result, "action": "skip"}
    if destination == "github" and (matching or f"v{version}" in tags):
        raise ValueError("Existing draft/tag: rerun only the failed publish job of its original run; never overwrite assets")
    return result


def changes(version, next_version, root=ROOT):
    if source_version(root) != version or numeric(next_version) <= numeric(version):
        raise ValueError("Version bump no longer matches the checkout")
    result = {}
    npm_files = (f"{directory}/{name}" for directory in PRODUCT_NPM_PACKAGES
                 for name in ("package.json", "package-lock.json"))
    for name in ("Cargo.toml", "Cargo.lock", *npm_files):
        value = (root / name).read_text(encoding="utf-8")
        if name == "Cargo.toml":
            value = value.replace(f'version = "{version}"', f'version = "{next_version}"', 1)
        elif name == "Cargo.lock":
            value = re.sub(r'(name = "' + LOCAL_CRATE.pattern + r'"\nversion = ")' + re.escape(version) + '"',
                           lambda m: m[1] + next_version + '"', value)
        else:
            # Only package/root lock entries, never dependency versions.
            data = json.loads(value)
            data["version"] = next_version
            if name.endswith("package-lock.json"):
                data["packages"][""]["version"] = next_version
            value = json.dumps(data, ensure_ascii=False, indent=2) + "\n"
        result[name] = value
    return result


def verify_published_payload(archive, receipt):
    """The store may add signing metadata; shipped extension bytes must still match."""
    with zipfile.ZipFile(archive) as zipped:
        items = zipped.infolist()
        if len(items) > 15_000 or sum(i.file_size for i in items) > 1_073_741_824:
            raise ValueError("Published VSIX exceeds verification budget")
        if len({i.filename for i in items}) != len(items):
            raise ValueError("Published VSIX has duplicate entries")
        expected = {"extension/" + ("readme.md" if name == "README.md" else "LICENSE.txt" if name == "LICENSE" else name): value
                    for name, value in receipt["payload"].items()}
        actual = {i.filename: hashlib.sha256(zipped.read(i)).hexdigest() for i in items
                  if not i.is_dir() and i.filename.startswith("extension/")}
        if actual != expected:
            raise ValueError("Already-published extension differs from this candidate; use the original candidate")


class MarketplaceReadDeadline(TimeoutError):
    """The deadline elapsed while streaming a published VSIX."""


class MarketplaceDownloadBody:
    """Count HTTP body bytes before decompression and enforce the shared deadline."""

    def __init__(self, response, deadline):
        self.response = response
        self.deadline = deadline
        self.received = 0

    def read(self, size):
        self.check_time()
        chunk = self.response.read(size)
        self.check_time()
        self.received += len(chunk)
        return chunk

    def check_time(self):
        if self.deadline is not None and time.monotonic() >= self.deadline:
            raise MarketplaceReadDeadline("Marketplace download exceeded its time limit")


def download_vsix(response, archive, *, deadline=None):
    encoding = response.headers.get("Content-Encoding", "identity").lower()
    if encoding not in ("identity", "gzip"):
        raise ValueError("Unsupported Marketplace download encoding")
    length = response.headers.get("Content-Length")
    if length is not None:
        length = int(length)
        if length < 0:
            raise ValueError("Invalid Marketplace download Content-Length")
    # Marketplace can return a gzip-encoded VSIX even for urllib's identity request.
    body = MarketplaceDownloadBody(response, deadline)
    stream = gzip.GzipFile(fileobj=body) if encoding == "gzip" else body
    total = 0
    try:
        while chunk := stream.read(1024 * 1024):
            total += len(chunk)
            if total > 536_870_912:
                raise ValueError("Published VSIX download exceeds 512 MiB")
            archive.write(chunk)
    except EOFError as error:
        if encoding != "gzip":
            raise
        raise ConnectionError("Marketplace gzip download ended early") from error
    finally:
        if stream is not body:
            stream.close()
    if length is not None and body.received != length:
        message = f"Marketplace download received {body.received} of {length} bytes in Content-Length"
        if body.received < length:
            raise ConnectionError(message)
        raise ValueError(message)
    archive.seek(0)


def package_inventory(inventory, version):
    require_current_catalog(version)
    paths = json.loads(inventory.read_text(encoding="utf-8"))
    expected = {receipts.standalone.vsix_artifact(version, target): name for name, target in PLATFORMS.items()}
    if (not isinstance(paths, list) or any(not isinstance(path, str) for path in paths)
            or sorted(Path(path).name for path in paths) != sorted(expected)):
        raise ValueError("Expected the four verified VSIX packages")
    return {expected[Path(path).name]: path for path in paths}


def verify_marketplace_package(path, version, *, timeout=60, deadline=None):
    receipt = json.loads(Path(path).with_name("manifest.json").read_text(encoding="utf-8"))
    receipts.validate_target_vsix(receipt)
    if receipt["version"] != version or Path(path).name != receipt["archive"]:
        raise ValueError("Marketplace receipt differs from the verified package")
    url = (f"https://marketplace.visualstudio.com/_apis/public/gallery/publishers/iokaio/vsextensions/airk/"
           f"{version}/vspackage?targetPlatform={receipt['vsix_platform']}")
    with urlopen(url, timeout=timeout) as response, tempfile.TemporaryFile() as archive:
        download_vsix(response, archive, deadline=deadline)
        verify_published_payload(archive, receipt)


def pending_packages(inventory, version, channel, entries):
    paths = package_inventory(inventory, version)
    existing = market_platforms(entries, version, channel)
    pending = []
    for platform, path in paths.items():
        if platform not in existing:
            pending.append(path)
            continue
        verify_marketplace_package(path, version)
    return pending


MARKETPLACE_READ_ERRORS = (OSError, HTTPException, json.JSONDecodeError, UnicodeDecodeError)


def retryable_marketplace_error(error, *, package=False):
    if isinstance(error, HTTPError):
        return error.code in (408, 429) or 500 <= error.code < 600 or (package and error.code == 404)
    closed_tls = (ssl.SSLEOFError, ssl.SSLZeroReturnError)
    if isinstance(error, URLError):
        return not isinstance(error.reason, ssl.SSLError) or isinstance(error.reason, closed_tls)
    if isinstance(error, (TimeoutError, ConnectionError, IncompleteRead, socket.gaierror, *closed_tls)):
        return True
    return not package and isinstance(error, (json.JSONDecodeError, UnicodeDecodeError))


def verify_marketplace_publication(inventory, version, channel, *, timeout=30 * 60):
    """Read back each platform once, giving the Marketplace time to list missing packages."""
    paths = package_inventory(inventory, version)
    expected = set(paths)
    deadline = time.monotonic() + timeout
    verified = set()
    last_error = None

    def missing():
        return ", ".join(sorted(expected - verified))

    def at_deadline():
        if last_error is not None:
            return RuntimeError(f"Marketplace packages could not be verified within the time limit: {missing()}. "
                                f"Last error: {last_error}")
        return RuntimeError("Marketplace packages did not propagate within the time limit: " + missing())

    def remaining():
        left = deadline - time.monotonic()
        if left <= 0:
            raise at_deadline()
        return left

    def remember(where, error):
        nonlocal last_error
        last_error = f"{where}: {type(error).__name__}: {error}"
        print(f"Waiting after a Marketplace read error: {last_error}", flush=True)

    while True:
        lookup_timeout = min(20, remaining())
        # Name an error at the deadline only if it is from the latest round.
        last_error = None
        try:
            entries = marketplace(timeout=lookup_timeout)
        except MARKETPLACE_READ_ERRORS as error:
            if not retryable_marketplace_error(error):
                raise
            remember("catalog lookup", error)
            present = set()
        else:
            present = market_platforms(entries, version, channel)
        for platform in sorted(present - verified):
            try:
                verify_marketplace_package(paths[platform], version, timeout=min(20, remaining()), deadline=deadline)
            except MARKETPLACE_READ_ERRORS as error:
                if not retryable_marketplace_error(error, package=True):
                    raise
                remember(f"{platform} download", error)
            else:
                remaining()
                verified.add(platform)
        if verified == expected:
            print(f"Verified all four Marketplace packages: {version} ({channel})")
            return
        print("Waiting for Marketplace propagation: " + missing(), flush=True)
        time.sleep(min(30, remaining()))


def prepare_pr(decision, commit):
    if decision["action"] != "bump":
        raise ValueError("No completed release requiring a version bump")
    version, next_version = decision["version"], decision["next_version"]
    if api("git/ref/heads/main")["object"]["sha"] != commit:
        raise ValueError("Main changed since dispatch; dispatch again so a manual version bump wins")
    branch = f"release/version-{next_version}"
    pulls = api(f"pulls?state=open&base=main&head=iokaio:{branch}")
    if len(pulls) > 1:
        raise ValueError("Ambiguous version-bump PR")
    if pulls:
        return pulls[0]["html_url"]
    contents = changes(version, next_version)
    ref = api(f"git/ref/heads/{branch}", missing=True)
    if ref is None:
        parent = api(f"git/commits/{commit}")
        tree = api("git/trees", {"base_tree": parent["tree"]["sha"], "tree": [
            {"path": name, "mode": "100644", "type": "blob", "content": content} for name, content in contents.items()]})
        created = api("git/commits", {"message": f"Prepare AIRK {next_version}", "tree": tree["sha"], "parents": [commit]})
        # Use GitHub's actual authenticated automation identity; never invent a human DCO sign-off.
        api("git/refs", {"ref": f"refs/heads/{branch}", "sha": created["sha"]})
    else:
        # A previous attempt may have created the branch but failed to create the PR.
        import base64
        for name, content in contents.items():
            remote = api(f"contents/{name}?ref={branch}")
            if base64.b64decode(remote["content"]).decode() != content:
                raise ValueError("Existing version branch differs; inspect it instead of overwriting")
        comparison = api(f"compare/{commit}...{ref['object']['sha']}")
        if (comparison["ahead_by"] != 1 or comparison["behind_by"] != 0
                or {f["filename"] for f in comparison["files"]} != set(contents)):
            raise ValueError("Existing version branch contains unrelated changes")
    body = (f"Marketplace and GitHub already contain {version}. This prepares unused patch version {next_version}; "
            "no packages were published by this run.\n\n"
            "A maintainer must review the change, replace the automation commit with their own authorized "
            "signed-off commit, and approve/run the PR checks. DCO and protected-main requirements remain in force. "
            "After merge and successful main CI, dispatch publication for the new version. Update release notes "
            "as appropriate. This workflow does not auto-merge or manufacture a contributor certification.\n")
    return api("pulls", {"title": f"Prepare AIRK {next_version}", "head": branch, "base": "main",
                         "body": body, "draft": True})["html_url"]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=("check", "plan", "prepare-pr", "pending", "verify-published"))
    parser.add_argument("--destination", choices=("marketplace", "github"))
    parser.add_argument("--expected", help="Offline check of the exact requested source version")
    parser.add_argument("--channel", choices=("stable", "preview"), default="stable")
    parser.add_argument("--publish", action="store_true")
    parser.add_argument("--inventory", type=Path)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    if args.command == "check":
        version = source_version()
        expected = args.expected or os.environ.get("AIRK_EXPECTED_VERSION")
        if expected and expected != version:
            raise ValueError("Requested version differs from the checked-in version")
        print(f"Native, Admin, extension and lockfiles agree: {version}")
        return
    if not args.destination:
        parser.error("--destination is required for release operations")
    workflow = "extension-release.yml" if args.destination == "marketplace" else "github-release.yml"
    campaign = os.environ.get("GITHUB_REF") == "refs/heads/" + authority.CAMPAIGN_BRANCH
    if campaign:
        authority.manual_context(os.environ, workflow)
        if args.command == "prepare-pr":
            raise ValueError("Campaign version increments are local; PR creation is forbidden")
    elif (os.environ.get("GITHUB_REPOSITORY") != REPOSITORY or os.environ.get("GITHUB_REF") != "refs/heads/main"
          or os.environ.get("GITHUB_EVENT_NAME") != "workflow_dispatch"
          or os.environ.get("GITHUB_WORKFLOW_REF") != f"{REPOSITORY}/.github/workflows/{workflow}@refs/heads/main"):
        raise ValueError("Version planning requires the protected-main or qualified campaign manual release workflow")
    version = source_version()
    require_current_catalog(version)
    if os.environ.get("AIRK_VERSION", version) != version:
        raise ValueError("Requested version differs from the checked-in version")
    if args.command == "verify-published":
        if not args.publish or args.destination != "marketplace" or not args.inventory:
            raise ValueError("Published-package verification requires Marketplace publication and inventory")
        verify_marketplace_publication(args.inventory, version, args.channel)
        return
    if args.command == "pending":
        if not args.publish or args.destination != "marketplace" or not args.inventory or not args.output:
            raise ValueError("Pending-package verification requires Marketplace publication and inventory/output paths")
        paths = pending_packages(args.inventory, version, args.channel, marketplace())
        args.output.write_text(json.dumps(paths, indent=2) + "\n", encoding="utf-8")
        print(f"{len(paths)} packages remain; existing packages verified without republishing")
        return
    entries = marketplace() if args.publish else []
    releases = [r for page in api("releases?per_page=100", paginate=True) for r in page] if args.publish else []
    tags = [t["name"] for page in api("tags?per_page=100", paginate=True) for t in page] if args.publish else []
    decision = plan(version, args.channel, args.destination, entries, releases, tags,
                    publish=args.publish, attempt=1 if args.command == "prepare-pr" else int(os.environ["GITHUB_RUN_ATTEMPT"]))
    if args.command == "prepare-pr":
        if not args.publish:
            raise ValueError("Version PRs require publication dispatch")
        decision["pr"] = prepare_pr(decision, os.environ["GITHUB_SHA"])
    with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
        for key, value in decision.items():
            output.write(f"{key}={value}\n")
    with open(os.environ["GITHUB_STEP_SUMMARY"], "a", encoding="utf-8") as summary:
        summary.write(f"Release version decision: **{decision['action']}**, package **{version}**.\n\n")
        if decision["action"] == "skip":
            summary.write("Already published in this destination; no duplicate upload.\n")
        elif decision["action"] == "bump":
            if campaign:
                summary.write(f"Next unused patch: **{decision['next_version']}**. Apply the synchronized increment locally once on feat/advanced-split, qualify that commit, and dispatch again. No PR or publication is created.\n")
            else:
                summary.write(f"Next unused patch: **{decision['next_version']}**. Publication waits for a reviewed version PR and green main CI.\n")
        if "pr" in decision:
            summary.write(f"\nVersion PR: {decision['pr']}\n")
    print(json.dumps(decision))


if __name__ == "__main__":
    main()
