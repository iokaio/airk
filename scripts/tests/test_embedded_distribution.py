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
        def write_u32(offset, value):
            struct.pack_into("<I", data, offset, value)

        write_u32(0, 0xfeedfacf)
        struct.pack_into("<II", data, 16, 2, 88)
        struct.pack_into("<II", data, 32, 0x19, 72)
        data[40:56] = b"__LINKEDIT" + bytes(6)
        struct.pack_into("<QQQ", data, 64, 4096, 128, 128)
        struct.pack_into("<IIII", data, 104, 0x1D, 16, 240, 16)
        original = macho.payload_digest(data)

        data.extend(bytes([7]) * 16)
        write_u32(80, 144)
        write_u32(116, 32)
        self.assertEqual(macho.payload_digest(data), original)

        data[150] ^= 1
        self.assertNotEqual(macho.payload_digest(data), original)
        write_u32(116, 33)
        with self.assertRaises(ValueError):
            macho.payload_digest(data)
        for end in range(120):
            with self.subTest(end=end), self.assertRaises(ValueError):
                macho.payload_digest(data[:end])
