# SPDX-License-Identifier: Apache-2.0
"""Download links must select published AIRK packages without exposing other files."""
import copy
import hashlib
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest

SPEC = importlib.util.spec_from_file_location(
    "downloads_site", Path(__file__).resolve().parents[1] / "build-downloads.py")
site = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(site)


SPLIT = "1.8.24"
# Reviewed split release catalog (split plan §9.4, §10.5.4), checked in rather than derived.
SPLIT_TARGETS = ("x86_64-pc-windows-msvc", "aarch64-apple-darwin", "x86_64-apple-darwin", "x86_64-unknown-linux-gnu")
SPLIT_PREVIEW = {"airk-1.8.24.vsix", "airk-1.8.24.vsix-manifest.json",
                 *(f"airk-1.8.24-{target}{suffix}" for target in SPLIT_TARGETS for suffix in (".zip", ".native-manifest.json"))}
SPLIT_STABLE = SPLIT_PREVIEW | {
    "airk-1.8.24-x86_64-pc-windows-msvc-installer.exe", "airk-1.8.24-aarch64-apple-darwin-installer.dmg",
    "airk-1.8.24-x86_64-apple-darwin-installer.dmg", "airk-1.8.24-x86_64-unknown-linux-gnu-installer.tar.gz",
    *(f"airk-1.8.24-{target}-installer.manifest.json" for target in SPLIT_TARGETS)}


def split_release(*, preview=False, published="2026-11-12T10:00:00Z", names=None, build=None):
    """A published split release and its own release.json bytes."""
    tag = "v" + SPLIT + (f"-build.{build}" if build else "")
    names = set(names if names is not None else (SPLIT_PREVIEW if preview else SPLIT_STABLE))
    digests = {name: hashlib.sha256(name.encode()).hexdigest() for name in names}
    record = json.dumps({"schema": "airk-github-release/1", "tag": tag, "package_version": SPLIT,
                         "channel": "preview" if preview else "stable", "assets": digests}).encode()
    digests["release.json"] = hashlib.sha256(record).hexdigest()
    digests.update({name: "e" * 64 for name in ("release-notes.md", "SHA256SUMS")})
    assets = [{"id": index + 1, "name": name, "state": "uploaded", "size": 1234, "digest": "sha256:" + value,
               "browser_download_url": f"{site.GITHUB}/releases/download/{tag}/{name}"}
              for index, (name, value) in enumerate(sorted(digests.items()))]
    return {"tag_name": tag, "draft": False, "prerelease": preview, "published_at": published, "assets": assets}, record


class SplitDownloadTests(unittest.TestCase):
    def test_split_release_presents_service_installers_then_one_universal_extension(self):
        item, record = split_release()
        fetched = []
        def fetch(release):
            fetched.append(release["tag_name"])
            return record
        records = site.select_releases([item, {"tag_name": "v1.8.23", "draft": False}], fetch)
        self.assertEqual(fetched, ["v1.8.24"])
        html = site.render_downloads(records)
        self.assertLess(html.index("Step 1 · Install AIRK Service"), html.index("Step 2 · Install VS Code Extension"))
        self.assertEqual(html.count(">Download installer "), 4)
        for name in ("airk-1.8.24-x86_64-pc-windows-msvc-installer.exe", "airk-1.8.24-aarch64-apple-darwin-installer.dmg",
                     "airk-1.8.24-x86_64-apple-darwin-installer.dmg", "airk-1.8.24-x86_64-unknown-linux-gnu-installer.tar.gz",
                     "airk-1.8.24-x86_64-unknown-linux-gnu-installer.manifest.json", "airk-1.8.24-x86_64-pc-windows-msvc.zip",
                     "airk-1.8.24.vsix", "airk-1.8.24.vsix-manifest.json"):
            self.assertIn(f"{site.GITHUB}/releases/download/v1.8.24/{name}\"", html)
        self.assertEqual(html.count(">Download VSIX "), 1)
        self.assertNotIn("win32-x64.vsix", html)
        self.assertNotIn("not verified", html)

    def test_split_assets_without_their_verified_build_record_are_not_advertised(self):
        item, _ = split_release()
        html = site.render_downloads(site.select_releases([item]))
        self.assertEqual(html.count('aria-disabled="true">Installer not verified'), 4)
        self.assertIn('aria-disabled="true">Extension not verified', html)
        self.assertNotIn("Download installer", html)
        self.assertNotIn("/v1.8.24/airk-1.8.24", html)

    def test_split_digest_or_record_disagreement_fails(self):
        item, record = split_release()
        changed = copy.deepcopy(item)
        next(asset for asset in changed["assets"] if asset["name"].endswith("-installer.exe"))["digest"] = "sha256:" + "0" * 64
        with self.assertRaisesRegex(ValueError, "differ from the release build record"):
            site.select_releases([changed], lambda release: record)
        with self.assertRaisesRegex(ValueError, "release.json differs"):
            site.select_releases([item], lambda release: record + b" ")
        other = json.loads(record)
        other["channel"] = "preview"
        forged, forged_record = copy.deepcopy(item), json.dumps(other).encode()
        next(asset for asset in forged["assets"] if asset["name"] == "release.json")["digest"] = \
            "sha256:" + hashlib.sha256(forged_record).hexdigest()
        with self.assertRaisesRegex(ValueError, "differ from the release build record"):
            site.select_releases([forged], lambda release: forged_record)

    def test_split_catalog_is_exact_per_channel(self):
        preview, record = split_release(preview=True)
        html = site.render_downloads(site.select_releases([preview], lambda release: record))
        self.assertEqual(html.count('aria-disabled="true">Installer not published'), 4)
        self.assertEqual(html.count(">Download VSIX "), 1)
        for names, reason in ((SPLIT_STABLE - {"airk-1.8.24-x86_64-apple-darwin-installer.dmg"}, "incomplete"),
                              (SPLIT_STABLE | {"airk-1.8.24-win32-x64.vsix"}, "unexpected"),
                              (SPLIT_STABLE - {"airk-1.8.24.vsix"}, "incomplete")):
            item, record = split_release(names=names)
            with self.subTest(reason=reason), self.assertRaisesRegex(ValueError, reason):
                site.select_releases([item], lambda release: record)


class DownloadSiteTests(unittest.TestCase):
    def test_latest_per_channel_independent_of_api_order(self):
        cases = [split_release(preview=True, build=3, published="2026-11-12T12:00:00Z"),
                 split_release(preview=True, build=1), split_release(build=2)]
        catalog = [release for release, _ in cases] + [
            {**split_release(preview=True, build=4)[0], "draft": True},
            {"tag_name": "unrelated-tag", "draft": False}]
        receipts = {release["tag_name"]: receipt for release, receipt in cases}
        records = site.select_releases(catalog, lambda release: receipts[release["tag_name"]])
        self.assertEqual([r["tag"] for r in records], ["v1.8.24-build.2", "v1.8.24-build.3"])
        html = site.render_downloads(records)
        for number in (2, 3):
            for target in SPLIT_TARGETS:
                self.assertIn(f"/v1.8.24-build.{number}/airk-1.8.24-{target}.zip", html)
        self.assertNotIn("build.1", html)
        self.assertNotIn("build.4", html)

    def test_empty_or_draft_only_has_no_download_links(self):
        for catalog in ([], [{**split_release()[0], "draft": True}]):
            html = site.render_downloads(site.select_releases(catalog))
            self.assertIn("after the first GitHub release", html)
            self.assertNotIn("/releases/download/", html)

    def test_incomplete_numbered_release_fails_instead_of_hiding_failure(self):
        complete, _ = split_release()
        incomplete, _ = split_release(build=2, published="2026-11-12T11:00:00Z")
        incomplete["assets"].pop()
        with self.assertRaisesRegex(ValueError, "incomplete"):
            site.select_releases([complete, incomplete])

    def test_external_or_non_uploaded_assets_fail(self):
        for field, value in (("browser_download_url", "https://example.com/fake.vsix"),
                             ("state", "starter"), ("digest", None), ("digest", "sha256:bad"),
                             ("size", 0)):
            with self.subTest(field=field, value=value):
                item, _ = split_release()
                item["assets"][0][field] = value
                with self.assertRaisesRegex(ValueError, "invalid asset"):
                    site.select_releases([item])

    def test_unexpected_and_duplicate_assets_fail(self):
        for asset in ({"name": "private.zip"}, copy.deepcopy(split_release()[0]["assets"][0])):
            item, _ = split_release()
            item["assets"].append(asset)
            with self.assertRaisesRegex(ValueError, "unexpected release assets"):
                site.select_releases([item])

    def test_output_contains_only_the_public_page_assets(self):
        with tempfile.TemporaryDirectory() as temporary:
            output = Path(temporary) / "site"
            item, receipt = split_release(preview=True)
            site.build([item], output, lambda _: receipt)
            self.assertEqual({p.name for p in output.iterdir()}, {"index.html", "style.css", "favicon.svg", "images", "help"})
            html = (output / "index.html").read_text(encoding="utf-8")
            self.assertNotIn("<!-- RELEASE_DOWNLOADS -->", html)
            self.assertIn("https://airk.ioka.io/", html)
            self.assertEqual({p.name for p in (output / "images").iterdir()}, set(site.PRODUCT_SCREENSHOTS))
            for name, component in site.PRODUCT_SCREENSHOTS.items():
                self.assertEqual((output / "images" / name).read_bytes(), (site.ROOT / "docs" / component / "images" / name).read_bytes())
                self.assertIn(f'./images/{name}', html)

            self.assertEqual(html.count('aria-disabled="true">Installer not published'), 4)
            self.assertEqual(html.count(">Download VSIX "), 1)
            self.assertIn("marketplace.visualstudio.com/items?itemName=iokaio.airk", html)
            with self.assertRaises(FileExistsError):
                site.build([], output)


if __name__ == "__main__":
    unittest.main()
