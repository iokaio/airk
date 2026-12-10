# SPDX-License-Identifier: Apache-2.0
"""Convert the pinned publisher checkpoints into the offline service cache."""
import argparse
import hashlib
import importlib.util
import json
from pathlib import Path
import shutil
import uuid

ROOT = Path(__file__).resolve().parents[1]


def inventory():
    mini = json.loads((ROOT / "crates/airk-retrieval/src/model_catalog.json").read_bytes())["profiles"][0]
    gte = json.loads((ROOT / "scripts/workbench-scoring/gte-catalog.json").read_bytes())
    return [
        ("minilm", mini["id"], {r["name"]: r for r in mini["assets"]}, mini["manifest"]),
        ("gte", "gte-reranker-modernbert-base", {r["path"]: r for r in gte["files"]}, None),
    ]


def manifest_bytes(manifest):
    return json.dumps(manifest, separators=(",", ":")).encode("utf-8")


def verify(directory, rows, manifest):
    expected = set(rows)
    if manifest is not None:
        expected.add("model.json")
    if directory.is_symlink() or {p.name for p in directory.iterdir()} != expected:
        raise ValueError(f"Unexpected model cache inventory in {directory}")
    for name, row in rows.items():
        path = directory / name
        if path.is_symlink() or not path.is_file() or path.stat().st_size != row["bytes"]:
            raise ValueError(f"Invalid file type or length for {name}")
        with path.open("rb") as stream:
            if hashlib.file_digest(stream, "sha256").hexdigest() != row["sha256"]:
                raise ValueError(f"Model cache digest differs for {name}")
    if manifest is not None:
        path = directory / "model.json"
        if path.is_symlink() or path.read_bytes() != manifest_bytes(manifest):
            raise ValueError("Model manifest differs from the catalog")


def provision(destination, source_directory=None):
    destination.mkdir(parents=True, exist_ok=True)
    if destination.is_symlink():
        raise ValueError("Linked cache directory")
    for model, profile, rows, manifest in inventory():
        directory = destination / profile
        if directory.exists() or directory.is_symlink():
            verify(directory, rows, manifest)
            continue
        if source_directory is None:
            raise ValueError(f"Missing model cache entry {profile}")
        spec = importlib.util.spec_from_file_location("convert_checkpoints", ROOT / "scripts/indexing-plan/convert_checkpoints.py")
        converter = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(converter)
        # The new profile inherits the cache directory's access policy.
        stage = destination / f".convert-{uuid.uuid4().hex}"
        stage.mkdir()
        try:
            converter.convert(model, source_directory / model, stage)
            if manifest is not None:
                (stage / "model.json").write_bytes(manifest_bytes(manifest))
            verify(stage, rows, manifest)
            try:
                stage.rename(directory)
            except OSError:
                if not directory.exists():
                    raise
                verify(directory, rows, manifest)
        finally:
            if stage.exists():
                shutil.rmtree(stage)



if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source-directory", type=Path, help="pinned publisher files under minilm/ and gte/")
    parser.add_argument("--destination", type=Path, required=True, help="AIRK_BUNDLED_MODEL_DIR")
    args = parser.parse_args()
    provision(args.destination, args.source_directory)
