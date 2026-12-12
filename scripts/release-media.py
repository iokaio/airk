# SPDX-License-Identifier: Apache-2.0
"""Read bounded public GitHub release screenshots and authenticate the returned bytes."""
import hashlib
import re
from urllib.parse import urlsplit
from urllib.request import HTTPRedirectHandler, build_opener

GITHUB = "https://github.com/iokaio/airk"
PNG_SIGNATURE = b"\x89PNG\r\n\x1a\n"
SCREENSHOT_BYTES = 2_097_152


def png_size(data):
    """Read bounded PNG dimensions before embedding an image on the downloads page."""
    if data[:8] != PNG_SIGNATURE or data[12:16] != b"IHDR":
        raise ValueError("Product screenshot is not a PNG")
    width, height = int.from_bytes(data[16:20], "big"), int.from_bytes(data[20:24], "big")
    if not (0 < width <= 8192 and 0 < height <= 8192):
        raise ValueError("Product screenshot has invalid dimensions")
    return width, height


def screenshot_url(tag, name):
    return f"{GITHUB}/releases/download/{tag}/{name}"


class GitHubAssetRedirect(HTTPRedirectHandler):
    def redirect_request(self, request, file, code, message, headers, target):
        url = urlsplit(target)
        if url.scheme != "https" or url.netloc not in {
            "github.com", "release-assets.githubusercontent.com", "objects.githubusercontent.com",
        }:
            raise ValueError("Product screenshot redirect is outside GitHub release hosting")
        return super().redirect_request(request, file, code, message, headers, target)


def public_screenshot(tag, asset, *, open_url=None):
    """Read the same unauthenticated direct URL that the Marketplace reader uses."""
    name, size, digest = asset["name"], asset.get("size"), asset.get("digest")
    url = screenshot_url(tag, name)
    if (not re.fullmatch(r"v[0-9]+\.[0-9]+\.[0-9]+(?:-build\.[1-9][0-9]*)?", tag)
            or not re.fullmatch(r"[a-z0-9-]+\.png", name)
            or asset.get("state") != "uploaded" or asset.get("browser_download_url") != url
            or type(size) is not int or not 0 < size <= SCREENSHOT_BYTES
            or not isinstance(digest, str) or not re.fullmatch(r"sha256:[0-9a-f]{64}", digest)):
        raise ValueError(f"{tag}: invalid published screenshot metadata for {name}")
    if open_url is None:
        open_url = build_opener(GitHubAssetRedirect()).open
    try:
        with open_url(url, timeout=15) as response:
            data = response.read(size + 1)
    except OSError:
        raise ValueError(f"{tag}: cannot download the public screenshot {name}") from None
    if len(data) != size or "sha256:" + hashlib.sha256(data).hexdigest() != digest:
        raise ValueError(f"{tag}: public screenshot size or SHA-256 differs for {name}")
    png_size(data)
    return data
