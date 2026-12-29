# SPDX-License-Identifier: Apache-2.0
"""Synthetic GitHub listing and build record for the twelve AIRK packages."""
import hashlib
import json

GITHUB = "https://github.com/iokaio/airk"
VERSION = "1.10.0"
TARGETS = ("x86_64-pc-windows-msvc", "aarch64-apple-darwin", "x86_64-apple-darwin", "x86_64-unknown-linux-gnu")
VSIXES = {
    "x86_64-pc-windows-msvc": "airk-1.10.0-win32-x64.vsix",
    "aarch64-apple-darwin": "airk-1.10.0-darwin-arm64.vsix",
    "x86_64-apple-darwin": "airk-1.10.0-darwin-x64.vsix",
    "x86_64-unknown-linux-gnu": "airk-1.10.0-linux-x64.vsix",
}
INSTALLERS = {
    "x86_64-pc-windows-msvc": "airk-1.10.0-x86_64-pc-windows-msvc-installer.exe",
    "aarch64-apple-darwin": "airk-1.10.0-aarch64-apple-darwin-installer.dmg",
    "x86_64-apple-darwin": "airk-1.10.0-x86_64-apple-darwin-installer.dmg",
    "x86_64-unknown-linux-gnu": "airk-1.10.0-x86_64-unknown-linux-gnu-installer.tar.gz",
}
PORTABLES = {target: f"airk-1.10.0-{target}-portable.zip" for target in TARGETS}
SCREENSHOTS = ("airk-admin-web.png", "airk-workbench-web.png", "airk-workbench-vscode.png")
# The same 32 files in both channels.
PACKAGES = {
    *VSIXES.values(), *(name + "-manifest.json" for name in VSIXES.values()),
    *INSTALLERS.values(), *PORTABLES.values(),
    *(f"airk-1.10.0-{target}{suffix}" for target in TARGETS
      for suffix in (".zip", ".native-manifest.json", "-installer.manifest.json", "-portable.manifest.json")),
}
HEADLESS = {"arguments": ["--silent"], "stdin": "closed", "prompts": False, "certificate_trust": "skip",
            "requires_reset_acknowledgement": True, "success_requires": "native_setup_and_readiness"}
# Distinct sizes give literal, checkable human-readable values.
SIZES = {INSTALLERS["x86_64-pc-windows-msvc"]: 123_456_789, "airk-1.10.0-win32-x64.vsix": 2_345_678,
         PORTABLES["x86_64-unknown-linux-gnu"]: 1_500_000_000}


def release(*, version=VERSION, preview=False, build=None, published="2026-12-10T10:00:00Z", names=None,
            record_names=None):
    """A published release and its own release.json bytes."""
    tag = "v" + version + (f"-build.{build}" if build else "")
    packages = {name.replace(VERSION, version) for name in PACKAGES} if names is None else set(names)
    digests = {name: hashlib.sha256(name.encode()).hexdigest() for name in packages}
    installers = {target: {"artifact": INSTALLERS[target].replace(VERSION, version),
                           "manifest": f"airk-{version}-{target}-installer.manifest.json",
                           "headless": HEADLESS} for target in TARGETS}
    record = json.dumps({"schema": "airk-github-release/2", "tag": tag, "package_version": version,
                         "commit": "a" * 40, "tree": "b" * 40, "channel": "preview" if preview else "stable",
                         "run_id": "456", "attempt": "1", "assets": digests,
                         "producer": {"commit": "a" * 40, "run_id": "123"}, "installers": installers}).encode()
    published_digests = dict(digests)
    published_digests["release.json"] = hashlib.sha256(record).hexdigest()
    for name in ("release-notes.md", "SHA256SUMS", *SCREENSHOTS):
        published_digests[name] = "e" * 64
    if record_names is not None:
        published_digests = {name: value for name, value in published_digests.items() if name in record_names}
    assets = [{"id": index + 1, "name": name, "state": "uploaded", "size": SIZES.get(name, 1234),
               "digest": "sha256:" + value, "browser_download_url": f"{GITHUB}/releases/download/{tag}/{name}"}
              for index, (name, value) in enumerate(sorted(published_digests.items()))]
    return {"tag_name": tag, "draft": False, "prerelease": preview, "published_at": published, "assets": assets}, record
