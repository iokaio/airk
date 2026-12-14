# SPDX-License-Identifier: Apache-2.0
"""Build AIRK's static downloads page from published GitHub release metadata.

The page offers only releases from PAGE_VERSION on, the newest in each channel. Each release
presents two steps: Install AIRK Service (per platform: the installer, the installer-free portable
archive and the developer native payload ZIP) and Install VS Code Extension (one universal VSIX).
Assets are advertised only after each one's GitHub-computed digest agrees with the release's own
published build record (release.json), whose bytes are fetched and checked too. Every listed size
and SHA-256 value comes from that verified release data at build time.

A Pages deployment requires verified release screenshots from GitHub. A release-triggered
deployment uses its nominated tag for those images. Source previews can use checkout images
or placeholders. Published Help comes from a verified VSIX.
"""
import argparse
import hashlib
import importlib.util
from datetime import datetime
from html import escape
import json
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import zipfile
import stat

ROOT = Path(__file__).resolve().parent.parent
REPOSITORY = "iokaio/airk"
GITHUB = f"https://github.com/{REPOSITORY}"
PLATFORMS = (
    ("win32-x64", "x86_64-pc-windows-msvc", "Windows", "x64", "WIN"),
    ("darwin-arm64", "aarch64-apple-darwin", "macOS", "Apple silicon", "MAC / ARM"),
    ("darwin-x64", "x86_64-apple-darwin", "macOS", "Intel x64", "MAC / X64"),
    ("linux-x64", "x86_64-unknown-linux-gnu", "Linux", "x64", "LINUX"),
)
PAGE_VERSION = (1, 9, 0)
NUMBER = r"(?:0|[1-9][0-9]*)"
TAG = re.compile(rf"v({NUMBER}\.{NUMBER}\.{NUMBER})(?:-build\.([1-9][0-9]*))?")
_spec = importlib.util.spec_from_file_location("standalone_contract", ROOT / "scripts/standalone-installer-contract.py")
standalone = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(standalone)
_spec = importlib.util.spec_from_file_location("split_receipts", ROOT / "scripts/split_receipts.py")
receipts = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(receipts)
_spec = importlib.util.spec_from_file_location("airk_help_site", ROOT / "scripts/help-site.py")
help_site = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(help_site)
_spec = importlib.util.spec_from_file_location("publication_contract", ROOT / "scripts/publication-contract.py")
publication = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(publication)
_spec = importlib.util.spec_from_file_location("release_media", ROOT / "scripts/release-media.py")
media = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(media)
RECORD_BYTES = 1 << 20
PLACEHOLDER = "screenshot-placeholder.svg"
# Published name -> (heading, description, alt text). Names are the release-asset names too.
SCREENSHOTS = {
    "airk-admin-web.png": ("Admin in the browser",
                           "Index library, activity, scoring and service status, opened with airk open.",
                           "AIRK Management in the browser showing a fictional fixture index"),
    "airk-workbench-web.png": ("Workbench in the browser",
                               "Search indexed evidence, preview exactly what an agent will receive, then Send.",
                               "AIRK Workbench in the browser with cited search results from a fictional fixture"),
    "airk-workbench-vscode.png": ("Workbench in VS Code",
                                  "The same Workbench, built for the editor, beside your code.",
                                  "AIRK Workbench in VS Code with cited search results from a fictional fixture"),
    "airk-workbench-console.png": ("Workbench console",
                                   "airk workbench opens the same flow in the terminal.",
                                   "AIRK Workbench console in a terminal with search results from a fictional fixture"),
}


def release_metadata(release, *, record=None):
    """Accept only complete versioned releases with direct AIRK asset URLs.

    `record` is the release's own published release.json bytes; split releases advertise their
    assets only when it is given and agrees with every asset's GitHub digest."""
    tag = release["tag_name"]
    match = TAG.fullmatch(tag)
    version = match[1]
    published = datetime.fromisoformat(release["published_at"].replace("Z", "+00:00"))
    if published.tzinfo is None or not isinstance(release["prerelease"], bool):
        raise ValueError(f"{tag}: invalid publication metadata")
    if not receipts.split_version(version):
        raise ValueError(f"{tag}: expected the current native and universal VSIX catalog")
    return split_metadata(release, tag, version, published, record)


def checked_assets(tag, assets):
    for asset in assets:
        expected_url = f"{GITHUB}/releases/download/{tag}/{asset['name']}"
        if (asset.get("state") != "uploaded"
                or asset.get("browser_download_url") != expected_url
                or not re.fullmatch(r"sha256:[0-9a-f]{64}", asset.get("digest") or "")
                or not isinstance(asset.get("size"), int) or asset["size"] <= 0):
            raise ValueError(f"{tag}: invalid asset URL, state, size or digest")
    return {asset["name"]: asset for asset in assets}


def split_metadata(release, tag, version, published, record):
    """The exact split catalog (split_receipts.release_assets), verified against release.json."""
    channel = "preview" if release["prerelease"] else "stable"
    expected = publication.release_assets(version, channel)
    assets = release["assets"]
    names = {asset["name"] for asset in assets}
    expected |= publication.record_files(version)
    if names != expected or len(names) != len(assets):
        raise ValueError(f"{tag}: incomplete or unexpected release assets")
    by_name = checked_assets(tag, assets)
    verified = False
    if record is not None:
        if len(record) > RECORD_BYTES or by_name["release.json"]["digest"] != "sha256:" + hashlib.sha256(record).hexdigest():
            raise ValueError(f"{tag}: release.json differs from its published digest")
        document = json.loads(record)
        published_assets = document.get("assets") if isinstance(document, dict) else None
        if (not isinstance(document, dict) or document.get("schema") != (publication.RELEASE if publication.current(version, channel) else "airk-github-release/1") or document.get("tag") != tag
                or document.get("package_version") != version or document.get("channel") != channel
                or not isinstance(published_assets, dict) or set(published_assets) != expected - publication.record_files(version)
                or any(by_name[name]["digest"] != "sha256:" + str(value) for name, value in published_assets.items())):
            raise ValueError(f"{tag}: published assets differ from the release build record")
        if publication.current(version, channel):
            publication.validate_release(document)
        verified = True
    installers = {}
    files = {}
    if verified:
        files = {name: {"url": by_name[name]["browser_download_url"], "size": by_name[name]["size"],
                        "sha256": published_assets[name]} for name in published_assets}
        for platform, target, *_ in PLATFORMS:
            name = standalone.artifact(version, target)
            if name in by_name:
                installers[platform] = {"url": by_name[name]["browser_download_url"],
                                        "manifest": by_name[standalone.manifest(version, target)]["browser_download_url"]}
    vsix = f"airk-{version}.vsix"
    extension = {"url": by_name[vsix]["browser_download_url"],
                 "manifest": by_name[vsix + "-manifest.json"]["browser_download_url"]} if verified else None
    return {"tag": tag, "version": version, "published": published, "installers": installers,
            "channel": channel, "verified": verified, "extension": extension, "files": files}


def published_record(release):
    """The release's own release.json bytes, downloaded through the authenticated GitHub CLI."""
    asset = next(asset for asset in release["assets"] if asset["name"] == "release.json")
    if not isinstance(asset.get("id"), int) or not 0 < asset.get("size", 0) <= RECORD_BYTES:
        raise ValueError(f"{release['tag_name']}: invalid release.json asset")
    return subprocess.run(["gh", "api", "-H", "Accept: application/octet-stream",
                           f"repos/{REPOSITORY}/releases/assets/{asset['id']}"],
                          check=True, capture_output=True, timeout=120).stdout


def select_releases(catalog, fetch_record=None):
    """Use the most recently published versioned release in each channel."""
    selected = {}
    for release in catalog:
        tag = TAG.fullmatch(release.get("tag_name", ""))
        if release.get("draft") is not False or not tag or not receipts.split_version(tag[1]):
            continue
        # An incomplete current publication is an error.
        record = release_metadata(release, record=fetch_record(release) if fetch_record else None)
        channel = record["channel"]
        if channel not in selected or record["published"] > selected[channel]["published"]:
            selected[channel] = record
    return [selected[channel] for channel in ("stable", "preview") if channel in selected]


def page_release(record):
    """Only releases from PAGE_VERSION on appear on the page; older ones are never mentioned."""
    return tuple(map(int, record["version"].split("."))) >= PAGE_VERSION


def human_size(size):
    """Decimal units, as file managers on the three supported systems show them."""
    for unit, scale in (("GB", 10**9), ("MB", 10**6), ("KB", 10**3)):
        if size >= scale:
            return f"{size / scale:.1f} {unit}"
    return f"{size} bytes"


def file_meta(item):
    size = item["size"]
    return (f'<span class="file-meta"><data value="{size}">{human_size(size)}</data> · SHA-256 '
            f'<code class="sha256">{escape(item["sha256"])}</code></span>')


def file_link(item, label, aria):
    return (f'<li><a class="native-link" aria-label="{escape(aria, quote=True)}" '
            f'href="{escape(item["url"], quote=True)}">{escape(label)}</a>{file_meta(item)}</li>')


def render_downloads(records):
    if not records:
        return f"""<div class="pending-release">
        <h3>AIRK 1.9.0 is on its way.</h3>
        <p>Downloads will appear here when the AIRK 1.9.0 GitHub release is published. You can explore the source and build instructions now.</p>
        <a class="text-link" href="{GITHUB}">Explore AIRK on GitHub <span aria-hidden="true">↗</span></a>
      </div>"""
    return "\n".join(render_split(record) for record in records)


def render_split(record):
    """Two steps: Install AIRK Service (per platform), then Install VS Code Extension (universal)."""
    tag, version, channel = (record[key] for key in ("tag", "version", "channel"))
    base = f"{GITHUB}/releases/download/{tag}"
    files = record.get("files", {})
    cards = []
    for platform, target, system, architecture, mark in PLATFORMS:
        installer = record["installers"].get(platform)
        name = standalone.artifact(version, target)
        if installer and name in files:
            label = f"Download {channel} AIRK Service installer for {system} {architecture}"
            download = (f'<a class="button primary" aria-label="{escape(label, quote=True)}" '
                        f'href="{escape(installer["url"], quote=True)}">Download installer <span aria-hidden="true">↓</span></a>'
                        f'<p class="installer-meta">{file_meta(files[name])}</p>'
                        f'<a class="native-link" href="{escape(installer["manifest"], quote=True)}">Installer build and signing record</a>')
        else:
            state = "Installer not published" if record["verified"] else "Installer not verified"
            download = f'<span class="button unavailable-download" aria-disabled="true">{state}</span>'
        others = []
        if record["verified"]:
            portable = standalone.portable_artifact(version, target)
            if portable in files:
                kind = "ZIP" if portable.endswith(".zip") else "tar.gz"
                others.append(file_link(files[portable], f"Portable AIRK Service {kind} (manual included)",
                                        f"Download {channel} installer-free AIRK Service {kind} for {system} {architecture}"))
                others.append(f'<li><a class="native-link" href="{base}/{standalone.portable_manifest(version, target)}">Portable build record</a></li>')
            payload = f"airk-{version}-{target}.zip"
            others.append(file_link(files[payload], "Developer native payload",
                                    f"Download {channel} AIRK Service and airk ZIP for {system} {architecture}"))
            others.append(file_link(files[f"airk-{version}-{target}.native-manifest.json"],
                                    "Native payload build and signing record",
                                    f"Download {channel} native payload record for {system} {architecture}"))
        listing = f'<ul class="file-list">{"".join(others)}</ul>' if others else ""
        cards.append(f"""<article class="download-card">
            <span class="os-mark" aria-hidden="true">{mark}</span>
            <h4>{system}</h4><p>{architecture}</p>
            {download}
            {listing}
          </article>""")
    extension = record["extension"]
    vsix_name = f"airk-{version}.vsix"
    if extension and vsix_name in files:
        vsix = (f'<a class="button primary" aria-label="Download {channel} VS Code extension (universal VSIX)" '
                f'href="{escape(extension["url"], quote=True)}">Download VSIX <span aria-hidden="true">↓</span></a>'
                f'<p class="installer-meta">{file_meta(files[vsix_name])}</p>'
                f'<a class="native-link" href="{escape(extension["manifest"], quote=True)}">Extension build record</a>')
    else:
        vsix = '<span class="button unavailable-download" aria-disabled="true">Extension not verified</span>'
    date = record["published"].date().isoformat()
    note = ("Preview builds are for early testing. " if channel == "preview" else "")
    return f"""<section class="release-block" aria-labelledby="{channel}-title">
        <div class="release-heading">
          <h3 id="{channel}-title"><span class="badge {channel}">{channel.capitalize()}</span> AIRK {escape(version)}</h3>
          <p>Release {escape(tag)} · Published <time datetime="{date}">{date}</time></p>
        </div>
        <h4 class="step-label">Step 1 · Install AIRK Service</h4>
        <div class="download-grid">{''.join(cards)}</div>
        <h4 class="step-label">Step 2 · Install VS Code Extension (optional)</h4>
        <article class="download-card extension-card">
          <h4>VS Code</h4><p>All platforms</p>
          <p class="installer-signing">One universal VSIX connects to the AIRK Service from step 1.</p>
          {vsix}
          <p class="manual-vsix">In VS Code, open <strong>Extensions</strong>, then <strong>…</strong> and <strong>Install from VSIX…</strong>. You can also run <code>code --install-extension {escape(vsix_name)}</code>.</p>
        </article>

        <div class="release-links">
          <a href="{GITHUB}/releases/tag/{tag}">Release notes ↗</a>
          <a href="{base}/release-notes.md">Release notes file ↓</a>
          <a href="{base}/SHA256SUMS">SHA-256 checksums ↓</a>
          <a href="{base}/release.json">Build record ↓</a>
        </div>
        <p class="release-note">{note}Downloads appear only after their published digests match this release's build record. Sizes and SHA-256 values come from that record. “Installer not published” means this release has no AIRK Service installer for that platform.</p>
      </section>"""


def stage_screenshots(output, release=None, fetch=media.public_screenshot):
    """Use published image bytes when available, and checkout assets for a source preview."""
    (output / "screenshots").mkdir()
    assets = {asset["name"]: asset for asset in release["assets"]} if release else {}
    figures, pending = [], []
    for name, (heading, description, alt) in SCREENSHOTS.items():
        source = ROOT / "site" / "screenshots" / name
        data = None
        if release:
            data = fetch(release["tag_name"], assets[name])
        elif source.exists() or source.is_symlink():
            if source.is_symlink() or not source.is_file() or not 0 < source.stat().st_size <= media.SCREENSHOT_BYTES:
                raise ValueError("Invalid or oversized product screenshot: " + name)
            data = source.read_bytes()
        if data is not None:
            width, height = media.png_size(data)
            (output / "screenshots" / name).write_bytes(data)
            image = f'./screenshots/{name}'
            label = alt
        else:
            pending.append(name)
            width, height = 1440, 900
            image = f'./screenshots/{PLACEHOLDER}'
            label = f"Placeholder for the {heading} screenshot"
        figures.append(f'<figure><a href="{image}"><img src="{image}" width="{width}" height="{height}" '
                       f'alt="{escape(label, quote=True)}" loading="lazy"></a>'
                       f'<figcaption><strong>{escape(heading)}</strong><p>{escape(description)}</p></figcaption></figure>')
    if pending:
        if release is not None:
            raise ValueError("A published release requires captured product screenshots: " + ", ".join(pending))
        shutil.copyfile(ROOT / "site" / PLACEHOLDER, output / "screenshots" / PLACEHOLDER)
    return "\n        ".join(figures)


def help_from_vsix(archive, asset, version):
    """Read one fixed data entry; never extract code or arbitrary archive paths."""
    size = archive.stat().st_size
    if (archive.is_symlink() or not 0 < size <= 67_108_864 or size != asset["size"]
            or "sha256:" + hashlib.sha256(archive.read_bytes()).hexdigest() != asset["digest"]):
        raise ValueError("Published Help VSIX differs from its immutable release asset")
    with zipfile.ZipFile(archive) as package:
        infos = package.infolist(); names = [info.filename for info in infos]
        if len(infos) > 4096 or len(names) != len(set(names)):
            raise ValueError("Published Help VSIX has ambiguous entries")
        if help_site.MANIFEST_ENTRY not in names:
            if tuple(map(int, version.split('.'))) < (1, 8, 35):
                return None
            raise ValueError("Published product lacks its required shipping Help manifest")
        info = package.getinfo(help_site.MANIFEST_ENTRY)
        if (not 0 < info.file_size <= help_site.MAX_MANIFEST
                or stat.S_ISLNK(info.external_attr >> 16) or info.is_dir()):
            raise ValueError("Published Help manifest is invalid or oversized")
        with package.open(info) as stream:
            encoded = stream.read(help_site.MAX_MANIFEST + 1)
        if len(encoded) != info.file_size:
            raise ValueError("Published Help manifest length differs")
        help_site.manifest_bytes(encoded, version)
        return encoded


def published_help(release, metadata):
    """Acquire the release's verified universal VSIX, never current checkout topics."""
    if not metadata.get("verified"):
        return None
    name = f"airk-{metadata['version']}.vsix"
    asset = next(asset for asset in release["assets"] if asset["name"] == name)
    if (type(asset.get("id")) is not int or asset["id"] <= 0
            or type(asset.get("size")) is not int or not 0 < asset["size"] <= 67_108_864):
        raise ValueError("Published Help VSIX asset is invalid or oversized")
    with tempfile.TemporaryDirectory(prefix="airk-published-help-") as temporary:
        archive = Path(temporary) / "published.vsix"
        with archive.open("wb") as output:
            subprocess.run(["gh", "api", "-H", "Accept: application/octet-stream",
                            f"repos/{REPOSITORY}/releases/assets/{asset['id']}"],
                           check=True, stdout=output, timeout=120)
        return help_from_vsix(archive, asset, metadata['version'])


def build_help(records, catalog, output, fetch_help):
    selected = release = encoded = None
    for candidate in sorted((record for record in records if record.get('verified')),
                            key=lambda record: record['channel'] != 'stable'):
        if fetch_help is None:
            break
        source = next(release for release in catalog if release.get('tag_name') == candidate['tag'] and release.get('draft') is False)
        encoded = fetch_help(source, candidate)
        if encoded is not None:
            selected, release = candidate, source
            break
        if publication.current(candidate['version'], candidate['channel']):
            raise ValueError('Current published product lacks its required Help manifest')
    if encoded is not None:
        receipt = help_site.build(encoded, output / 'help', selected['version'], selected['channel'])
        receipt['release_tag'] = selected['tag']
        asset = next((asset for asset in release.get('assets', []) if asset.get('name') == f"airk-{selected['version']}.vsix"), None)
        if asset is not None:
            receipt['published_vsix'] = {key: asset[key] for key in ('id', 'name', 'digest', 'size')}
        (output / 'help/site-receipt.json').write_text(json.dumps(receipt, indent=2) + '\n', encoding='utf-8')
        return
    # Historical downloads remain available without inventing new product Help.
    help_root = output / 'help'; (help_root / 'html.index').mkdir(parents=True)
    page = '<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>AIRK Help</title><h1>AIRK Help</h1><p>The published product does not yet contain the shared Help manifest. No unreleased checkout content is shown.</p><a href="/index.html">Published AIRK downloads</a></html>'
    (help_root / 'index.html').write_text(page, encoding='utf-8')
    (help_root / 'html.index/index.html').write_text(page, encoding='utf-8')


def build(catalog, output, fetch_record=None, fetch_help=None, *,
          fetch_screenshot=media.public_screenshot, published_tag=None, require_published_screenshots=False):
    # Deliberate allowlist: never upload the checkout, release archives or local state.
    records = [record for record in select_releases(catalog, fetch_record) if page_release(record)]
    verified_tags = [record["tag"] for record in records if record["verified"]]
    if published_tag is not None and published_tag not in verified_tags:
        raise ValueError(f"{published_tag}: the published release is missing from the verified downloads")
    if require_published_screenshots and not verified_tags:
        raise ValueError("Pages requires a verified release with published product screenshots")
    # Independent refreshes use the stable release first. A publication call supplies the exact tag.
    screenshot_tag = published_tag or next(iter(verified_tags), None)
    release = None
    if screenshot_tag is not None:
        release = next(item for item in catalog
                       if item.get("draft") is False and item.get("tag_name") == screenshot_tag)
    rendered = render_downloads(records)
    template = (ROOT / "site/index.html").read_text(encoding="utf-8")
    markers = ("<!-- RELEASE_DOWNLOADS -->", "<!-- PRODUCT_SCREENSHOTS -->")
    if any(template.count(marker) != 1 for marker in markers):
        raise ValueError("Expected exactly one download and one screenshot section marker")
    output.mkdir(parents=True, exist_ok=False)
    figures = stage_screenshots(output, release, fetch_screenshot)
    page = template.replace(markers[0], rendered).replace(markers[1], figures)
    (output / "index.html").write_text(page, encoding="utf-8")
    for name in ("style.css", "favicon.svg"):
        shutil.copyfile(ROOT / "site" / name, output / name)
    build_help(records, catalog, output, fetch_help)



def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--catalog", type=Path, help="Local GitHub API release array for preview/testing")
    parser.add_argument("--published-tag", help="Use this verified release's screenshots and include its downloads")
    parser.add_argument("--require-published-screenshots", action="store_true",
                        help="Require a verified release for a Pages deployment")
    parser.add_argument("--output", type=Path, default=ROOT / "artifacts/downloads-site")
    args = parser.parse_args()
    if args.catalog:
        catalog = json.loads(args.catalog.read_text(encoding="utf-8"))
    else:
        result = subprocess.run(
            ["gh", "api", "--paginate", "--slurp", f"repos/{REPOSITORY}/releases?per_page=100"],
            check=True, text=True, capture_output=True, encoding="utf-8")
        catalog = [release for page in json.loads(result.stdout) for release in page]
    # A local catalog has no downloadable release.json: its split assets stay unverified.
    build(catalog, args.output, None if args.catalog else published_record, None if args.catalog else published_help,
          published_tag=args.published_tag, require_published_screenshots=args.require_published_screenshots)
    print(f"Built downloads page: {args.output}")


if __name__ == "__main__":
    main()
