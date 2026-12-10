# SPDX-License-Identifier: Apache-2.0
"""Freeze the two small, checkpointed publications produced by capture.rs."""
import argparse
import hashlib
import json
from pathlib import Path
import sqlite3


PIN = "3f2d6dbd814d48147d91854c80a62ad8b05a7469"
MANIFEST = "f311662cd7cc0f48dbf595b26d648537bd18e67a46d60b3f9f4e2150b2e63779"


def freeze(capture, destination):
    sample = Path(__file__).with_name("sample.md").read_bytes()
    if (capture / "source/sample.md").read_bytes() != sample:
        raise ValueError("unexpected capture source")
    outputs = {}
    provenance = {"predecessor": PIN, "source_sha256": hashlib.sha256(sample).hexdigest(),
                  "publications": {}}
    for kind in ("local", "shared"):
        collection = capture / kind / "collections-1.4" / kind
        slot = collection / "incarnations" / json.loads((collection / "active.json").read_bytes())["active"]
        db = slot / "index.sqlite3"
        wal = slot / "index.sqlite3-wal"
        if db.stat().st_size > 512 * 1024 or (wal.exists() and wal.stat().st_size):
            raise ValueError("expected a small, checkpointed database")
        connection = sqlite3.connect(db.resolve().as_uri() + "?mode=ro&immutable=1", uri=True)
        try:
            meta = dict(connection.execute("SELECT key,value FROM meta"))
            model = json.loads(meta["collection_state"])["configuration"]["model"]
            scope = json.loads(meta["scope"])
            files = connection.execute("SELECT path FROM files").fetchall()
            if (connection.execute("PRAGMA quick_check").fetchall() != [("ok",)]
                    or files != [("sample.md",)] or scope["collection"] != kind
                    or meta["format"] != "airk-index/1" or meta["vector_rows"] != 1
                    or meta["vector_dimensions"] != 384 or model["version"] != 1
                    or model["pipeline_digest"] != meta["vector_pipeline"].hex()
                    or model["assets"]["model.json"]["sha256"] != MANIFEST
                    or ("shared" in model) != (kind == "shared")):
                raise ValueError("unexpected predecessor publication")
        finally:
            connection.close()
        matrix = (slot / f"vectors-{meta['vector_generation']}.f32").read_bytes()
        if len(matrix) != 64 + 384 * 4:
            raise ValueError("unexpected captured matrix")
        outputs[kind + ".sqlite"] = db.read_bytes()
        outputs[kind + ".f32"] = matrix
        info = {"scope": scope, "sequence": meta["sequence"], "pipeline": model["pipeline_digest"],
                "model_identity": model["legacy_identity"], "vector_rows": 1}
        if kind == "shared":
            info["shared"] = model["shared"]
        else:
            manifest = (slot / "objects/models" / MANIFEST).read_bytes()
            if hashlib.sha256(manifest).hexdigest() != MANIFEST:
                raise ValueError("local manifest digest mismatch")
            outputs["local-manifest.json"] = manifest
        provenance["publications"][kind] = info
    provenance["sha256"] = {name: hashlib.sha256(data).hexdigest() for name, data in outputs.items()}
    outputs["provenance.json"] = (json.dumps(provenance, indent=2) + "\n").encode()
    if any((destination / name).exists() for name in outputs):
        raise ValueError("fixture destination already contains capture outputs")
    for name, data in outputs.items():
        with (destination / name).open("xb") as handle:
            handle.write(data)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("capture", type=Path)
    parser.add_argument("destination", type=Path)
    args = parser.parse_args()
    freeze(args.capture, args.destination)
