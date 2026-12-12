# SPDX-License-Identifier: Apache-2.0
"""Apply the same visible-text policy to console frames as to browser captures."""

import json
from pathlib import Path
import re

_PATTERNS = json.loads(Path(__file__).with_name("visible-text.json").read_text(encoding="utf-8"))
_FIXTURE = re.compile(_PATTERNS["fixturePath"], re.IGNORECASE)
_LOCAL = re.compile(_PATTERNS["localPath"], re.IGNORECASE | re.MULTILINE)


def assert_public_text(text, forbidden, surface):
    def normalize(value):
        return value.lower().replace("\\", "/")

    visible = normalize(text)
    without_fixture = _FIXTURE.sub("", re.sub(r"/{2,}", "//", visible))
    if any(normalize(value) in visible for value in forbidden) or _LOCAL.search(without_fixture):
        raise ValueError(f"{surface} shows another catalog entry or a local path. Capture refused.")
