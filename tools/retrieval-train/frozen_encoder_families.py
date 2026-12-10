# SPDX-License-Identifier: Apache-2.0
"""The six observed encoder identities from the archived development study."""
import hashlib
import json
from pathlib import Path

FREEZE = Path(__file__).with_name("encoder-native-parity-freeze.json")
raw = FREEZE.read_bytes()
if hashlib.sha256(raw).hexdigest() != "8bb052da9c0f52f1936c35cc9045906dcfa818cadde43d12017c58d47a5dfc3c":
    raise ValueError("Historical encoder family freeze changed")
ordered = json.loads(raw)["families"]
FAMILIES = frozenset(ordered)
# The frozen study orders the trained pair first, then each original U8/S8 pair.
U8_CONTROLS = (ordered[2], ordered[4])
