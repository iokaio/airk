# SPDX-License-Identifier: Apache-2.0
"""Synthetic GitHub listing and build record for the AIRK 1.9 publication contract."""
import hashlib
import json

GITHUB = "https://github.com/iokaio/airk"
VERSION = "1.9.0"
TARGETS = ("x86_64-pc-windows-msvc", "aarch64-apple-darwin", "x86_64-apple-darwin", "x86_64-unknown-linux-gnu")
INSTALLERS = {
    "x86_64-pc-windows-msvc": "airk-1.9.0-x86_64-pc-windows-msvc-installer.exe",
    "aarch64-apple-darwin": "airk-1.9.0-aarch64-apple-darwin-installer.dmg",
    "x86_64-apple-darwin": "airk-1.9.0-x86_64-apple-darwin-installer.dmg",
    "x86_64-unknown-linux-gnu": "airk-1.9.0-x86_64-unknown-linux-gnu-installer.tar.gz",
}
PORTABLES = {
    "x86_64-pc-windows-msvc": "airk-1.9.0-x86_64-pc-windows-msvc-portable.zip",
    "aarch64-apple-darwin": "airk-1.9.0-aarch64-apple-darwin-portable.zip",
    "x86_64-apple-darwin": "airk-1.9.0-x86_64-apple-darwin-portable.zip",
    "x86_64-unknown-linux-gnu": "airk-1.9.0-x86_64-unknown-linux-gnu-portable.tar.gz",
}
SCREENSHOTS = ("airk-admin-web.png", "airk-workbench-web.png", "airk-workbench-vscode.png", "airk-workbench-console.png")
PREVIEW_PACKAGES = {
    "airk-1.9.0.vsix", "airk-1.9.0.vsix-manifest.json",
    *(f"airk-1.9.0-{target}{suffix}" for target in TARGETS for suffix in (".zip", ".native-manifest.json")),
    *PORTABLES.values(), *(f"airk-1.9.0-{target}-portable.manifest.json" for target in TARGETS),
}
STABLE_PACKAGES = PREVIEW_PACKAGES | set(INSTALLERS.values()) | {
    f"airk-1.9.0-{target}-installer.manifest.json" for target in TARGETS}
HEADLESS = {"arguments": ["--silent"], "stdin": "closed", "prompts": False, "certificate_trust": "skip",
            "requires_reset_acknowledgement": True, "success_requires": "native_setup_and_readiness"}
# Distinct sizes give literal, checkable human-readable values.
SIZES = {INSTALLERS["x86_64-pc-windows-msvc"]: 123_456_789, "airk-1.9.0.vsix": 2_345_678,
         PORTABLES["x86_64-unknown-linux-gnu"]: 1_500_000_000}


def release(*, preview=False, build=None, published="2026-12-10T10:00:00Z", names=None, record_names=None):
    """A published 1.9.0 release and its own release.json bytes."""
    tag = "v" + VERSION + (f"-build.{build}" if build else "")
    packages = set(names if names is not None else (PREVIEW_PACKAGES if preview else STABLE_PACKAGES))
    digests = {name: hashlib.sha256(name.encode()).hexdigest() for name in packages}
    installers = {} if preview else {target: {"artifact": INSTALLERS[target],
                                              "manifest": f"airk-1.9.0-{target}-installer.manifest.json",
                                              "headless": HEADLESS} for target in TARGETS}
    record = json.dumps({"schema": "airk-github-release/2", "tag": tag, "package_version": VERSION,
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
