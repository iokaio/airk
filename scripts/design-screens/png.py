# SPDX-License-Identifier: Apache-2.0
"""Lossless compression for the static PNG formats in the reviewed gallery."""
import hashlib
import struct
import zlib

SIGNATURE = b"\x89PNG\r\n\x1a\n"
KEEP = {b"IHDR", b"PLTE", b"tRNS", b"sRGB", b"gAMA", b"cHRM", b"pHYs"}
DROP = {b"tEXt", b"zTXt", b"iTXt", b"tIME", b"eXIf"}


def chunk(kind, value):
    return struct.pack(">I", len(value)) + kind + value + struct.pack(">I", zlib.crc32(kind + value))


def unpack(data):
    if not data.startswith(SIGNATURE):
        raise ValueError("Expected a PNG")
    offset, header, compressed, ended = 8, [], [], False
    while offset < len(data):
        length, kind = struct.unpack_from(">I4s", data, offset)
        value = data[offset + 8:offset + 8 + length]
        if data[offset:offset + 12 + length] != chunk(kind, value):
            raise ValueError("Invalid PNG chunk checksum or length")
        offset += length + 12
        if kind == b"IDAT":
            compressed.append(value)
        elif kind == b"IEND":
            ended = True
            break
        elif kind in KEEP:
            header.append((kind, value))
        elif kind not in DROP:
            raise ValueError(f"Unreviewed PNG chunk type {kind!r}")
    if not ended or offset != len(data) or not compressed or header[0][0] != b"IHDR":
        raise ValueError("Incomplete PNG or trailing content")
    return header, b"".join(compressed)


def optimize(data):
    header, before = unpack(data)
    raw = zlib.decompress(before)
    after = min((before, zlib.compress(raw, level=9)), key=len)
    result = SIGNATURE + b"".join(chunk(k, v) for k, v in header) + chunk(b"IDAT", after) + chunk(b"IEND", b"")
    preserved, saved = unpack(result)
    if preserved != header or zlib.decompress(saved) != raw:
        raise ValueError("PNG samples, alpha or rendering metadata changed")
    return result


def sha(data):
    return hashlib.sha256(data).hexdigest()
