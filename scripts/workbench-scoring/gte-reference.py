# SPDX-License-Identifier: Apache-2.0
"""Freeze independent token, mask and CPU logit witnesses for the gte scorer."""

import argparse
import hashlib
import json
from pathlib import Path

import numpy as np
import onnxruntime as ort
import tokenizers
from tokenizers import Tokenizer


PAIRS = (
    ("What controls timeouts?", "The deadline limits how long the read may wait."),
    ("What controls timeouts?", "fn deadline(now: Instant) -> Instant { now + delay }"),
    ("Does café preserve Unicode?", "Un café à côté de 東京. [SEP] <|padding|>"),
    ("What controls timeouts?", "The deadline limits how long the read may wait."),
)


def authenticate(directory, row):
    path = directory / row["path"]
    with path.open("rb") as stream:
        sha256 = hashlib.file_digest(stream, "sha256").hexdigest()
    if path.stat().st_size != row["bytes"] or sha256 != row["sha256"]:
        raise ValueError(f"unexpected model bytes in {path}")
    return path


def session_for(graph, level):
    options = ort.SessionOptions()
    options.graph_optimization_level = level
    options.enable_cpu_mem_arena = False
    options.enable_mem_pattern = False
    options.intra_op_num_threads = 4
    options.inter_op_num_threads = 1
    return ort.InferenceSession(str(graph), sess_options=options, providers=["CPUExecutionProvider"])


def panel_logits(graph, frozen):
    encoded = json.loads(frozen.read_text(encoding="utf-8"))
    session = session_for(graph, ort.GraphOptimizationLevel.ORT_ENABLE_ALL)
    scores = [None] * 30
    for row in encoded:
        (index,) = row["indices"]
        width = row["width"]
        ids = np.asarray(row["input_ids"], dtype=np.int64)
        mask = np.asarray(row["attention_mask"], dtype=np.int64)
        if not (4 <= width <= 512 and len(ids) == width and len(mask) == width and mask.all()):
            raise ValueError("expected one bounded, unpadded pair")
        if not (0 <= index < len(scores)) or scores[index] is not None:
            raise ValueError("invalid frozen panel row index")
        (output,) = session.run(["logits"], {
            "input_ids": ids.reshape(1, width),
            "attention_mask": mask.reshape(1, width),
        })
        if output.dtype != np.float32 or output.shape != (1, 1) or not np.isfinite(output).all():
            raise ValueError("invalid INT8 reference logit")
        scores[index] = float(output[0, 0])
    if any(score is None for score in scores):
        raise ValueError("missing frozen panel row")
    return {
        "schema": "airk.workbench.gte-panel-reference/1",
        "ort_version": ort.__version__,
        "graph_sha256": hashlib.sha256(graph.read_bytes()).hexdigest(),
        "tensors_sha256": hashlib.sha256(frozen.read_bytes()).hexdigest(),
        "scores_in_panel_order": scores,
    }


def write_receipt(path, receipt):
    with path.open("x", encoding="utf-8", newline="\n") as stream:
        json.dump(receipt, stream, ensure_ascii=False, indent=2)
        stream.write("\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("model_dir", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--frozen-panel", type=Path)
    args = parser.parse_args()
    catalog = json.loads(Path(__file__).with_name("gte-catalog.json").read_text(encoding="utf-8"))
    rows = {row["path"]: row for row in catalog["files"]}
    graph = authenticate(args.model_dir, rows["model_int8.onnx"])
    if args.frozen_panel:
        write_receipt(args.output, panel_logits(graph, args.frozen_panel))
        return
    tokenizer_path = authenticate(args.model_dir, rows["tokenizer.json"])

    tokenizer = Tokenizer.from_file(str(tokenizer_path))
    tokenizer.no_truncation()
    tokenizer.enable_padding(direction="right", pad_id=50283, pad_token="[PAD]")
    encodings = tokenizer.encode_batch(PAIRS, add_special_tokens=True)
    ids = np.array([row.ids for row in encodings], dtype=np.int64)
    masks = np.array([row.attention_mask for row in encodings], dtype=np.int64)

    session = session_for(graph, ort.GraphOptimizationLevel.ORT_ENABLE_EXTENDED)
    (logits,) = session.run(["logits"], {"input_ids": ids, "attention_mask": masks})
    if logits.dtype != np.float32 or logits.shape != (len(PAIRS), 1) or not np.isfinite(logits).all():
        raise ValueError(f"unexpected CPU logit tensor {logits.dtype} {logits.shape}")

    receipt = {
        "schema": "airk.workbench.gte-reference/1",
        "ort_version": ort.__version__,
        "tokenizers_version": tokenizers.__version__,
        "graph_sha256": rows["model_int8.onnx"]["sha256"],
        "tokenizer_sha256": rows["tokenizer.json"]["sha256"],
        "rows": [
            {"query": query, "passage": passage, "input_ids": ids[row].tolist(),
             "attention_mask": masks[row].tolist(), "logit": float(logits[row, 0])}
            for row, (query, passage) in enumerate(PAIRS)
        ],
    }
    write_receipt(args.output, receipt)


if __name__ == "__main__":
    main()
