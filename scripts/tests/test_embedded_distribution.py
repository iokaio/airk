# SPDX-License-Identifier: Apache-2.0
"""Check that signing preserves executable contents across a distribution."""
from pathlib import Path
import runpy
import struct
from types import SimpleNamespace
import unittest


class EmbeddedDistribution(unittest.TestCase):
    def test_macho_identity_allows_only_signature_bytes_and_size_fields(self):
        macho = SimpleNamespace(**runpy.run_path(str(Path(__file__).parents[1] / "macho-identity.py")))
        data = bytearray(256)
    