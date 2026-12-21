# SPDX-License-Identifier: Apache-2.0
"""Build AIRK's static downloads page from published GitHub release metadata.

The page offers only releases with the twelve-package set (standalone.FIRST_VERSION), the newest in
each channel. Each platform has three independent choices: the VS Code package, the standalone
installer and the portable ZIP. The developer native payload is listed apart from them.
Assets are advertised only after each one's GitHub-computed digest agrees with the release's own
published build record (release.json), whose bytes are fetched and checked too. Every listed size
and SHA-256 value comes from that verified release data at build time.

A Pages deployment requires verified release screenshots from GitHub. A release-triggered
deployment uses its nominated tag for those images. Source previews can use checkout images
or placeholders. Published Help comes from a verified VS Code package.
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
NUMBER = r"(?:0|[1-9][0-9]*)"
TAG = re.compile(rf"v({NUMBER}\.{NUMBER}\.{NUMBER})(?:-build\.([1-9][0-9]*))?")
_spec = importlib.util.spec_from_file_location("standalone_contract", ROOT / "scripts/standalone-installer-contract.py")
standalone = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(standalone)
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
# Every target package holds the same Help. This one is the smallest.
HELP_TARGET = "x86_64-pc-windows-msvc"
VSIX_BYTES = 1 << 30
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
                                   "The same flow in the terminal.",
                                   "AIRK Workbench console in a terminal with search results from a fictional fixture"),
}


def release_metadata(release, *, record=None):
    """Accept only complete versioned releases with direct AIRK asset URLs.

    `record` is the release's own published release.json bytes. Assets are advertised only when it
    is given and agrees with every asset's GitHub digest."""
    tag = release["tag_name"]
    match = TAG.fullmatch(tag)
    version = match[1]
    published = datetime.fromisoformat(release["published_at"].replace("Z", "+00:00"))
    if published.tzinfo is None or not isinstance(release["prerelease"], bool):
        raise ValueError(f"{tag}: invalid publication metadata")
    if not standalone.required(version, "stable"):
        raise ValueError(f"{tag}: expected the current package set")
    return package_metadata(release, tag, version, published, record)


def checked_assets(tag, assets):
    for asset in assets:
        expected_url = f"{GITHUB}/releases/download/{tag}/{asset['name']}"
        if (asset.get("state") != "uploaded"
                or asset.get("browser_download_url") != expected_url
                or not re.fullmatch(r"sha256:[0-9a-f]{64}", asset.get("digest") or "")
                or not isinstance(asset.get("size"), int) or asset["size"] <= 0):
            raise ValueError(f"{tag}: invalid asset URL, state, size or digest")
    return {asset["name"]: asset for asset in assets}


def package_metadata(release, tag, version, published, record):
    """The exact release catalog (split_receipts.release_assets), verified against release.json."""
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
        if (not isinstance(document, dict) or document.get("schema") != publication.RELEASE or document.get("tag") != tag
                or document.get("package_version") != version or document.get("channel") != channel
                or not isinstance(published_assets, dict) or set(published_assets) != expected - publication.record_files(version)
                or any(by_name[name]["digest"] != "sha256:" + str(value) for name, value in published_assets.items())):
            raise ValueError(f"{tag}: published assets differ from the release build record")
        publication.validate_release(document)
        verified = True
    files = {name: {"url": by_name[name]["browser_download_url"], "size": by_name[name]["size"],
                    "sha256": published_assets[name]} for name in published_assets} if verified else {}
    return {"tag": tag, "version": version, "published": published, "channel": channel, "verified": verified,
            "files": files}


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
        # Older releases stay on GitHub; the page never mentions them.
        if release.get("draft") is not False or not tag or not standalone.required(tag[1], "stable"):
            continue
        # An incomplete current publication is an error.
        record = release_metadata(release, record=fetch_record(release) if fetch_record else None)
        channel = record["channel"]
        if channel not in selected or record["published"] > selected[channel]["published"]:
            selected[channel] = record
    return [selected[channel] for channel in ("stable", "preview") if channel in selected]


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
        <h3>AIRK 1.10 is on its way.</h3>
        <p>Downloads will appear here when the AIRK 1.10 GitHub release is published. You can explore the source and build instructions now.</p>
        <a class="text-link" href="{GITHUB}">Explore AIRK on GitHub <span aria-hidden="true">↗</span></a>
      </div>"""
    return "\n".join(render_release(record) for record in records)


# (name in the page, what it is, button text, noun in accessible names)
CHOICES = (("VS Code package", "The extension with AIRK setup inside it.", "Download VSIX", "VS Code package"),
           ("Installer", "The service, the airk command and the browser pages. VS Code is not needed.",
            "Download installer", "standalone installer"),
           ("Portable ZIP", "Extract it and run it. It installs nothing.", "Download ZIP", "portable ZIP"))


def render_choice(record, choice, artifact, manifest, where):
    name, about, button, noun = choice
    files, channel = record["files"], record["channel"]
    heading = f"<h5>{name}</h5><p>{about}</p>"
    if not record["verified"]:
        return f'{heading}<span class="button unavailable-download" aria-disabled="true">{name} not verified</span>'
    label = f"Download {channel} AIRK {noun} for {where}"
    return (f'{heading}<a class="button primary" aria-label="{escape(label, quote=True)}" '
            f'href="{escape(files[artifact]["url"], quote=True)}">{button} <span aria-hidden="true">↓</span></a>'
            f'<p class="installer-meta">{file_meta(files[artifact])}</p>'
            f'<a class="native-link" aria-label="{escape(f"Build record of the {channel} {noun} for {where}", quote=True)}" '
            f'href="{escape(files[manifest]["url"], quote=True)}">Build record</a>')


def render_release(record):
    """Three independent packages for each platform, then the developer payload."""
    tag, version, channel = (record[key] for key in ("tag", "version", "channel"))
    base = f"{GITHUB}/releases/download/{tag}"
    files = record["files"]
    cards = []
    for _, target, system, architecture, mark in PLATFORMS:
        where = f"{system} {architecture}"
        names = ((standalone.vsix_artifact(version, target), standalone.vsix_manifest(version, target)),
                 (standalone.artifact(version, target), standalone.manifest(version, target)),
                 (standalone.portable_artifact(version, target), standalone.portable_manifest(version, target)))
        packages = "".join(f'<div class="package-choice">{render_choice(record, choice, *pair, where)}</div>'
                           for choice, pair in zip(CHOICES, names))
        listing = ""
        if record["verified"]:
            payload = files[f"airk-{version}-{target}.zip"], files[f"airk-{version}-{target}.native-manifest.json"]
            listing = ('<ul class="file-list">'
                       + file_link(payload[0], "Developer native payload",
                                   f"Download {channel} AIRK service and airk ZIP for developers, {where}")
                       + file_link(payload[1], "Native payload build and signing record",
                                   f"Download {channel} native payload record for {where}") + "</ul>")
        cards.append(f"""<article class="download-card">
            <span class="os-mark" aria-hidden="true">{mark}</span>
            <h4>{system}</h4><p>{architecture}</p>
            {packages}
            {listing}
          </article>""")
    date = record["published"].date().isoformat()
    note = ("Preview builds are for early testing. " if channel == "preview" else "")
    return f"""<section class="release-block" aria-labelledby="{channel}-title">
        <div class="release-heading">
          <h3 id="{channel}-title"><span class="badge {channel}">{channel.capitalize()}</span> AIRK {escape(version)}</h3>
          <p>Release {escape(tag)} · Published <time datetime="{date}">{date}</time></p>
        </div>
        <p class="step-label">Choose one package for your platform. Each one is complete and works offline.</p>
        <div class="download-grid">{''.join(cards)}</div>
        <p class="manual-vsix">The VS Code package and the installer share one AIRK installation. Use either first. To install the VS Code package, open <strong>Extensions</strong> in VS Code, then <strong>…</strong> and <strong>Install from VSIX…</strong>. You can also run <code>code --install-extension airk-{escape(version)}-win32-x64.vsix</code> with the file for your platform.</p>
        <div class="release-links">
          <a href="{GITHUB}/releases/tag/{tag}">Release notes ↗</a>
          <a href="{base}/release-notes.md">Release notes file ↓</a>
          <a href="{base}/SHA256SUMS">SHA-256 checksums ↓</a>
          <a href="{base}/release.json">Build record ↓</a>
        </div>
        <p class="release-note">{note}Downloads appear only after their published digests match this release's build record. Sizes and SHA-256 values come from that record.</p>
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
    if archive.is_symlink() or not 0 < size <= VSIX_BYTES or size != asset["size"]:
        raise ValueError("Published Help VSIX differs from its immutable release asset")
    with archive.open("rb") as stream:
        if "sha256:" + hashlib.file_digest(stream, "sha256").hexdigest() != asset["digest"]:
            raise ValueError("Published Help VSIX differs from its immutable release asset")
    with zipfile.ZipFile(archive) as package:
        infos = package.infolist(); names = [info.filename for info in infos]
        if len(infos) > 4096 or len(names) != len(set(names)):
            raise ValueError("Published Help VSIX has ambiguous entries")
        if help_site.MANIFEST_ENTRY not in names:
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
    """Acquire one of the release's verified VSIX packages, never current checkout topics."""
    name = standalone.vsix_artifact(metadata["version"], HELP_TARGET)
    asset = next(asset for asset in release["assets"] if asset["name"] == name)
    if (type(asset.get("id")) is not int or asset["id"] <= 0
            or type(asset.get("size")) is not int or not 0 < asset["size"] <= VSIX_BYTES):
        raise ValueError("Published Help VSIX asset is invalid or oversized")
    with tempfile.TemporaryDirectory(prefix="airk-published-help-") as temporary:
        archive = Path(temporary) / "published.vsix"
        with archive.open("wb") as output:
            subprocess.run(["gh", "api", "-H", "Accept: application/octet-stream",
                            f"repos/{REPOSITORY}/releases/assets/{asset['id']}"],
                           check=True, stdout=output, timeout=600)
        return help_from_vsix(archive, asset, metadata['version'])


def build_help(records, catalog, output, fetch_help):
    """Publish the Help of the newest verified release, a stable one when there is one."""
    verified = sorted((record for record in records if record.get('verified')),
                      key=lambda record: record['channel'] != 'stable')
    if fetch_help is not None and verified:
        selected = verified[0]
        release = next(release for release in catalog
                       if release.get('tag_name') == selected['tag'] and release.get('draft') is False)
        encoded = fetch_help(release, selected)
        receipt = help_site.build(encoded, output / 'help', selected['version'], selected['channel'])
        receipt['release_tag'] = selected['tag']
        name = standalone.vsix_artifact(selected['version'], HELP_TARGET)
        asset = next((asset for asset in release.get('assets', []) if asset.get('name') == name), None)
        if asset is not None:
            receipt['published_vsix'] = {key: asset[key] for key in ('id', 'name', 'digest', 'size')}
        (output / 'help/site-receipt.json').write_text(json.dumps(receipt, indent=2) + '\n', encoding='utf-8')
        return
    # A source preview has no published Help; say so instead of showing checkout topics.
    help_root = output / 'help'; (help_root / 'html.index').mkdir(parents=True)
    page = '<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>AIRK Help</title><h1>AIRK Help</h1><p>This preview has no verified release, so it has no published Help. No unreleased checkout content is shown.</p><a href="/index.html">AIRK downloads</a></html>'
    (help_root / 'index.html').write_text(page, encoding='utf-8')
    (help_root / 'html.index/index.html').write_text(page, encoding='utf-8')


def build(catalog, output, fetch_record=None, fetch_help=None, *,
          fetch_screenshot=media.public_screenshot, published_tag=None, require_published_screenshots=False):
    # Deliberate allowlist: never upload the checkout, release archives or local state.
    records = select_releases(catalog, fetch_record)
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
    # A local catalog has no downloadable release.json: its assets stay unverified.
    build(catalog, args.output, None if args.catalog else published_record, None if args.catalog else published_help,
          published_tag=args.published_tag, require_published_screenshots=args.require_published_screenshots)
    print(f"Built downloads page: {args.output}")


if __name__ == "__main__":
    main()
