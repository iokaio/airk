# SPDX-License-Identifier: Apache-2.0
"""The downloads page offers the verified AIRK 1.9 release files and nothing older.

Expected names, sizes, digests and labels are written out here rather than derived
from the builder or the publication contract it reads.
"""
import copy
import hashlib
import importlib.util
import json
from pathlib import Path
import shutil
import tempfile
import unittest
from unittest import mock

SPEC = importlib.util.spec_from_file_location(
    "downloads_site", Path(__file__).resolve().parents[1] / "build-downloads.py")
site = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(site)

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


def png(width, height, extra=b""):
    """A minimal PNG signature and IHDR header; the builder never decodes pixels."""
    return (b"\x89PNG\r\n\x1a\n" + (13).to_bytes(4, "big") + b"IHDR" + width.to_bytes(4, "big")
            + height.to_bytes(4, "big") + b"\x08\x02\x00\x00\x00" + b"\x00" * 4 + extra)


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


def legacy_preview():
    """A published 1.8.24 preview: a valid older split release the page must not mention."""
    tag = "v1.8.24"
    names = {"airk-1.8.24.vsix", "airk-1.8.24.vsix-manifest.json",
             *(f"airk-1.8.24-{target}{suffix}" for target in TARGETS for suffix in (".zip", ".native-manifest.json"))}
    digests = {name: hashlib.sha256(name.encode()).hexdigest() for name in names}
    record = json.dumps({"schema": "airk-github-release/1", "tag": tag, "package_version": "1.8.24",
                         "channel": "preview", "assets": digests}).encode()
    digests["release.json"] = hashlib.sha256(record).hexdigest()
    digests.update({name: "e" * 64 for name in ("release-notes.md", "SHA256SUMS")})
    assets = [{"id": 900 + index, "name": name, "state": "uploaded", "size": 1234, "digest": "sha256:" + value,
               "browser_download_url": f"{GITHUB}/releases/download/{tag}/{name}"}
              for index, (name, value) in enumerate(sorted(digests.items()))]
    return {"tag_name": tag, "draft": False, "prerelease": True, "published_at": "2026-12-11T10:00:00Z",
            "assets": assets}, record


class PageRoot:
    """A private copy of the page sources, so screenshot cases never touch the checkout."""

    def __init__(self, screenshots=None):
        self.screenshots = screenshots

    def __enter__(self):
        self.temporary = tempfile.TemporaryDirectory()
        root = Path(self.temporary.name)
        shutil.copytree(site.ROOT / "site", root / "site", ignore=shutil.ignore_patterns("screenshots"))
        if self.screenshots is not None:
            (root / "site" / "screenshots").mkdir()
            for name, data in self.screenshots.items():
                (root / "site" / "screenshots" / name).write_bytes(data)
        self.patch = mock.patch.object(site, "ROOT", root)
        self.patch.start()
        return root

    def __exit__(self, *_):
        self.patch.stop()
        self.temporary.cleanup()


class ReleaseFiles(unittest.TestCase):
    def test_stable_release_lists_every_installer_and_installer_free_archive_with_size_and_digest(self):
        item, record = release()
        html = site.render_downloads(site.select_releases([item], lambda _: record))
        self.assertLess(html.index("Step 1 · Install AIRK Service"), html.index("Step 2 · Install VS Code Extension"))
        self.assertEqual(html.count(">Download installer "), 4)
        self.assertEqual(html.count(">Download VSIX "), 1)
        self.assertEqual(html.count(">Portable AIRK Service ZIP (manual included)</a>"), 3)
        self.assertEqual(html.count(">Portable AIRK Service tar.gz (manual included)</a>"), 1)
        self.assertEqual(html.count(">Developer native payload</a>"), 4)
        downloads = [*INSTALLERS.values(), *PORTABLES.values(), *(f"airk-1.9.0-{target}.zip" for target in TARGETS),
                     "airk-1.9.0.vsix"]
        for name in downloads:
            self.assertIn(f'href="{GITHUB}/releases/download/v1.9.0/{name}"', html)
            self.assertIn(f'<code class="sha256">{hashlib.sha256(name.encode()).hexdigest()}</code>', html)
        self.assertIn('<data value="123456789">123.5 MB</data>', html)
        self.assertIn('<data value="2345678">2.3 MB</data>', html)
        self.assertIn('<data value="1500000000">1.5 GB</data>', html)
        self.assertIn('<data value="1234">1.2 KB</data>', html)
        self.assertIn(f'href="{GITHUB}/releases/download/v1.9.0/SHA256SUMS"', html)
        self.assertNotIn("not verified", html)
        self.assertNotIn("win32-x64.vsix", html)

    def test_preview_release_has_no_installers_but_keeps_portable_archives(self):
        item, record = release(preview=True, build=2)
        html = site.render_downloads(site.select_releases([item], lambda _: record))
        self.assertEqual(html.count('aria-disabled="true">Installer not published'), 4)
        self.assertEqual(html.count(">Developer native payload</a>"), 4)
        self.assertIn(f"/releases/download/v1.9.0-build.2/{PORTABLES['aarch64-apple-darwin']}", html)

    def test_assets_without_their_verified_build_record_are_not_advertised(self):
        item, _ = release()
        html = site.render_downloads(site.select_releases([item]))
        self.assertEqual(html.count('aria-disabled="true">Installer not verified'), 4)
        self.assertIn('aria-disabled="true">Extension not verified', html)
        self.assertNotIn("/releases/download/v1.9.0/airk-1.9.0", html)
        self.assertNotIn("SHA-256 <code", html)

    def test_digest_or_record_disagreement_fails(self):
        item, record = release()
        changed = copy.deepcopy(item)
        next(asset for asset in changed["assets"] if asset["name"].endswith("-installer.exe"))["digest"] = "sha256:" + "0" * 64
        with self.assertRaisesRegex(ValueError, "differ from the release build record"):
            site.select_releases([changed], lambda _: record)
        with self.assertRaisesRegex(ValueError, "release.json differs"):
            site.select_releases([item], lambda _: record + b" ")

    def test_release_asset_set_is_exact_including_the_four_screenshots(self):
        complete = STABLE_PACKAGES | {"release.json", "release-notes.md", "SHA256SUMS", *SCREENSHOTS}
        for names, reason in ((complete - {"airk-workbench-console.png"}, "incomplete"),
                              (complete - {PORTABLES["x86_64-apple-darwin"]}, "incomplete"),
                              (complete | {"airk-1.9.0-win32-x64.vsix"}, "unexpected")):
            item, record = release(record_names=names - {"airk-1.9.0-win32-x64.vsix"})
            if "airk-1.9.0-win32-x64.vsix" in names:
                item["assets"].append({**item["assets"][0], "id": 999, "name": "airk-1.9.0-win32-x64.vsix",
                                       "browser_download_url": f"{GITHUB}/releases/download/v1.9.0/airk-1.9.0-win32-x64.vsix"})
            with self.subTest(reason=reason, missing=sorted(complete - names)), self.assertRaisesRegex(ValueError, reason):
                site.select_releases([item], lambda _: record)

    def test_external_or_non_uploaded_assets_fail(self):
        for field, value in (("browser_download_url", "https://example.com/fake.vsix"),
                             ("state", "starter"), ("digest", None), ("digest", "sha256:bad"), ("size", 0)):
            with self.subTest(field=field, value=value):
                item, _ = release()
                item["assets"][0][field] = value
                with self.assertRaisesRegex(ValueError, "invalid asset"):
                    site.select_releases([item])

    def test_newest_per_channel_independent_of_api_order(self):
        cases = [release(preview=True, build=3, published="2026-12-12T12:00:00Z"),
                 release(preview=True, build=1), release()]
        catalog = [item for item, _ in cases] + [{**release(preview=True, build=4)[0], "draft": True},
                                                 {"tag_name": "unrelated-tag", "draft": False}]
        records = {item["tag_name"]: record for item, record in cases}
        selected = site.select_releases(catalog, lambda item: records[item["tag_name"]])
        self.assertEqual([row["tag"] for row in selected], ["v1.9.0", "v1.9.0-build.3"])

    def test_human_sizes_use_decimal_units(self):
        for size, text in ((999, "999 bytes"), (1000, "1.0 KB"), (1_250_000, "1.2 MB"), (7_000_000_000, "7.0 GB")):
            self.assertEqual(site.human_size(size), text)


class BuiltPage(unittest.TestCase):
    def captured(self):
        return {name: png(1440 + number, 900 + number) for number, name in enumerate(SCREENSHOTS)}

    def test_output_holds_only_page_assets_and_the_captured_screenshots(self):
        item, record = release()
        with PageRoot(self.captured()) as root, tempfile.TemporaryDirectory() as temporary:
            output = Path(temporary) / "site"
            site.build([item], output, lambda _: record)
            self.assertEqual({path.name for path in output.iterdir()},
                             {"index.html", "style.css", "favicon.svg", "screenshots", "help"})
            self.assertEqual({path.name for path in (output / "screenshots").iterdir()}, set(SCREENSHOTS))
            html = (output / "index.html").read_text(encoding="utf-8")
            for number, name in enumerate(SCREENSHOTS):
                self.assertEqual((output / "screenshots" / name).read_bytes(), (root / "site/screenshots" / name).read_bytes())
                self.assertIn(f'<img src="./screenshots/{name}" width="{1440 + number}" height="{900 + number}" alt="', html)
            for heading in ("Admin in the browser", "Workbench in the browser", "Workbench in VS Code", "Workbench console"):
                self.assertIn(f"<strong>{heading}</strong>", html)
            self.assertNotIn("<!-- RELEASE_DOWNLOADS -->", html)
            self.assertNotIn("<!-- PRODUCT_SCREENSHOTS -->", html)
            self.assertNotIn("placeholder", html.lower())
            self.assertIn("https://airk.ioka.io/", html)
            self.assertIn("marketplace.visualstudio.com/items?itemName=iokaio.airk", html)
            with self.assertRaises(FileExistsError):
                site.build([], output)

    def test_page_never_mentions_an_older_release(self):
        current, current_record = release()
        older, older_record = legacy_preview()
        records = {current["tag_name"]: current_record, older["tag_name"]: older_record}
        selected = site.select_releases([current, older], lambda item: records[item["tag_name"]])
        self.assertEqual([row["tag"] for row in selected], ["v1.9.0", "v1.8.24"])
        with PageRoot(self.captured()), tempfile.TemporaryDirectory() as temporary:
            output = Path(temporary) / "site"
            site.build([current, older], output, lambda item: records[item["tag_name"]])
            html = (output / "index.html").read_text(encoding="utf-8")
        self.assertIn(f"{GITHUB}/releases/download/v1.9.0/", html)
        self.assertNotIn("1.8.", html)
        self.assertNotIn("1.7.", html)
        self.assertNotIn("Explorer", html)

    def test_pending_release_and_placeholders_before_capture(self):
        with PageRoot(), tempfile.TemporaryDirectory() as temporary:
            output = Path(temporary) / "site"
            site.build([{**release()[0], "draft": True}], output)
            html = (output / "index.html").read_text(encoding="utf-8")
            self.assertEqual({path.name for path in (output / "screenshots").iterdir()}, {"screenshot-placeholder.svg"})
        self.assertIn("AIRK 1.9.0 is on its way", html)
        self.assertNotIn("/releases/download/", html)
        self.assertEqual(html.count('src="./screenshots/screenshot-placeholder.svg"'), 4)
        self.assertIn('alt="Placeholder for the Workbench console screenshot"', html)

    def test_verified_release_refuses_missing_or_invalid_screenshots(self):
        item, record = release()
        for screenshots, reason in ((None, "requires captured product screenshots"),
                                    ({**self.captured(), "airk-admin-web.png": b"GIF89a fictional"}, "not a PNG"),
                                    ({**self.captured(), "airk-workbench-web.png": png(10, 10, b"\0" * 2_097_152)}, "oversized")):
            with self.subTest(reason=reason), PageRoot(screenshots), tempfile.TemporaryDirectory() as temporary:
                with self.assertRaisesRegex(ValueError, reason):
                    site.build([item], Path(temporary) / "site", lambda _: record)

    def test_unverified_local_preview_still_builds_with_placeholders(self):
        item, _ = release()
        with PageRoot(), tempfile.TemporaryDirectory() as temporary:
            output = Path(temporary) / "site"
            site.build([item], output)
            html = (output / "index.html").read_text(encoding="utf-8")
        self.assertEqual(html.count('aria-disabled="true">Installer not verified'), 4)
        self.assertEqual(html.count("screenshot-placeholder.svg"), 8)


if __name__ == "__main__":
    unittest.main()
