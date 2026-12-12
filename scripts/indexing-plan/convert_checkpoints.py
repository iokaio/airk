# SPDX-License-Identifier: Apache-2.0
"""Convert one authenticated publisher checkpoint to deterministic little-endian binary16."""
import argparse
import hashlib
import json
import math
from pathlib import Path
import re
import struct
import sys

import numpy as np

ROOT = Path(__file__).resolve().parents[2]
WEIGHTS = "model.fp16.safetensors"
MODELS = {
    "minilm": (
        "sentence-transformers/all-MiniLM-L6-v2", "10dbd2f06a8baf40ad285b037edda610c1b9a57c",
        90_868_376, "53aa51172d142c89d9012cce15ae4d6cc0ca6895895114379cacb4fab128d9db",
        "be50c3628f2bf5bb5e3a7f17b1f74611b2561a3a27eeab05e5aa30f411572037",
        "953f9c0d463486b10a6871cc2fd59f223b2c70184f49815e7efbcab5d8908b41",
        "third_party/models/minilm-LICENSE.txt", "LICENSE",
        "cfc7749b96f63bd31c3c42b5c471bf756814053e847c10f3eb003417bc523d30",
    ),
    "gte": (
        "Alibaba-NLP/gte-reranker-modernbert-base", "f7481e6055501a30fb19d090657df9ec1f79ab2c",
        598_436_708, "13c533d902d6a48fa97375c6856c3e60854f9228ea760e3fc18ebde057e0cf31",
        "2aea6ff4701d063e7e029b6be695a1659f2caaa2ae4fb0e8b18285818271becd",
        "c9316ff715158502dad782f35454eee18de984160618dc30afe7508feb46b7ce",
        "scripts/workbench-scoring/LICENSE-Apache-2.0.txt", "LICENSE-Apache-2.0.txt",
        "c71d239df91726fc519c6eb72d318ec65820627232b2f796219e87dcf35d0ab4",
    ),
}


def require(ok, message):
    if not ok:
        raise ValueError(message)


def unique_keys(pairs):
    values = dict(pairs)
    require(len(values) == len(pairs), "Duplicate JSON key")
    return values


def digest(data):
    return hashlib.sha256(data).hexdigest()


def index(data):
    """Validate tight coverage, then lay out integer buffers first to keep them aligned."""
    header_size, = struct.unpack_from("<Q", data)
    require(0 < header_size <= 1_048_576 and header_size <= len(data) - 8, "Invalid header size")
    start = 8 + header_size
    original = json.loads(data[8:start], object_pairs_hook=unique_keys)
    original.pop("__metadata__", None)
    require(bool(original), "Empty checkpoint")
    spans = []
    for name, row in original.items():
        require(re.fullmatch(r"[A-Za-z0-9_.]+", name), "Invalid tensor name")
        require(set(row) == {"shape", "dtype", "data_offsets"}, "Invalid tensor fields")
        shape, dtype = row["shape"], row["dtype"]
        require(isinstance(shape, list) and all(type(x) is int and x > 0 for x in shape), "Invalid shape")
        require(dtype == "F32" or (name == "embeddings.position_ids" and dtype == "I64"), "Unexpected dtype")
        lo, hi = row["data_offsets"]
        require(type(lo) is int and type(hi) is int and 0 <= lo < hi <= len(data) - start, "Invalid offsets")
        require(hi - lo == math.prod(shape) * (4 if dtype == "F32" else 8), "Tensor length mismatch")
        spans.append((lo, hi))
    end = 0
    for lo, hi in sorted(spans):
        require(lo == end, "Overlapping or missing tensor data")
        end = hi
    require(end == len(data) - start, "Trailing data")
    return original, start


def write_weights(data, destination):
    original, start = index(data)
    names = sorted(original, key=lambda name: (original[name]["dtype"] == "F32", name))
    target = {}
    offset = 0
    for name in names:
        row = original[name]
        dtype = "F16" if row["dtype"] == "F32" else "I64"
        end = offset + math.prod(row["shape"]) * (2 if dtype == "F16" else 8)
        target[name] = {"dtype": dtype, "shape": row["shape"], "data_offsets": [offset, end]}
        offset = end
    header = json.dumps(target, ensure_ascii=True, separators=(",", ":")).encode("ascii")
    header += b" " * (-len(header) % 8)
    with destination.open("xb") as out:
        out.write(struct.pack("<Q", len(header)))
        out.write(header)
        for name in names:
            row = original[name]
            lo, hi = row["data_offsets"]
            view = memoryview(data)[start + lo:start + hi]
            if row["dtype"] == "I64":
                out.write(view)
            else:
                values = np.frombuffer(view, dtype="<f4")
                require(np.isfinite(values).all(), f"Nonfinite source weights in {name}")
                with np.errstate(over="raise", invalid="raise"):
                    out.write(values.astype("<f2").tobytes())
    return target


def convert(model, source, output):
    require(sys.version_info[:3] == (3, 13, 7) and np.__version__ == "2.3.2",
            "Use CPython 3.13.7 and NumPy 2.3.2 for this conversion")
    repo, revision, size, sha, tokenizer, config, license_path, license_name, license_sha = MODELS[model]
    require(output.is_dir() and not any(output.iterdir()), "Use an existing empty output directory")
    data = (source / "model.safetensors").read_bytes()
    require(len(data) == size and digest(data) == sha, "Publisher checkpoint identity differs")
    files = {}
    for name, path, pin in [
        ("tokenizer.json", source / "tokenizer.json", tokenizer),
        ("config.json", source / "config.json", config),
        (license_name, ROOT / license_path, license_sha),
    ]:
        payload = path.read_bytes()
        require(digest(payload) == pin, f"Unexpected {name} bytes")
        files[name] = payload
    if model == "gte":
        files["NOTICE.md"] = (ROOT / "scripts/workbench-scoring/NOTICE.md").read_bytes()
    rows = write_weights(data, output / WEIGHTS)
    for name, payload in files.items():
        (output / name).write_bytes(payload)
    with (output / WEIGHTS).open("rb") as stream:
        weight_sha = hashlib.file_digest(stream, "sha256").hexdigest()
    return {
        "model": repo, "revision": revision, "input_sha256": sha, "input_bytes": size,
        "converter_sha256": digest(Path(__file__).read_bytes()), "python": "3.13.7", "numpy": np.__version__,
        "conversion": "F32 to little-endian IEEE binary16, nearest ties to even; I64 unchanged",
        "weights_sha256": weight_sha, "weights_bytes": (output / WEIGHTS).stat().st_size,
        "assets": {name: {"bytes": len(x), "sha256": digest(x)} for name, x in files.items()},
        "tensors": rows,
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("model", choices=MODELS)
    parser.add_argument("source", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--receipt", required=True, type=Path)
    args = parser.parse_args()
    result = convert(args.model, args.source, args.output)
    with args.receipt.open("x", encoding="utf-8", newline="\n") as receipt:
        json.dump(result, receipt, indent=2)
        receipt.write("\n")
    print(result["weights_bytes"], result["weights_sha256"])
