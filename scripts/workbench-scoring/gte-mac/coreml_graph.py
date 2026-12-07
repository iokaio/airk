# SPDX-License-Identifier: Apache-2.0
"""Rewrite the publisher gte FP16 graph for Core ML placement and prove equivalence.

``rewrite`` replaces each ``Neg`` with ``Mul`` by an FP16 ``-1``, removes the
attention-mask ``Expand``, whose broadcast every consumer already performs, and
replaces the boolean sliding-window chain with a slice of a constant table. All
three changes are exact. ``verify`` scores the frozen panel with ORT CPU through the
original and rewritten graphs and requires bitwise-identical logits. ``fold``
applies fixed batch and sequence dimensions with ORT basic optimization and lists
the operators that remain, so a static bucket can be checked for leftovers.
"""

import argparse
import hashlib
import json
import sys
from collections import Counter
from pathlib import Path

import numpy as np
import onnx
from onnx import TensorProto, helper, numpy_helper

SOURCE_SHA256 = "18acede2913b05211687cfd627d8b3d85bbb91ad36b44252263322760eb68d7b"
NEG_ONE = "airk_coreml_neg_one_fp16"
MASK_EXPAND = "/model/Expand"
MASK_EXPAND_CAST = "/model/Cast_1"
WINDOW_RANGE = "/model/Range_1"
WINDOW_SHAPE = "/model/Shape_4"
WINDOW_GATHER = "/model/Gather_3"
SEQUENCE_LENGTH = "/model/Gather_2_output_0"
WINDOW_TABLE = "airk_window_outside_table"
MAX_SEQUENCE = 512  # GteRoute::max_pair_tokens
THREADS = 4


def sha256(path):
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1 << 20), b""):
            digest.update(block)
    return digest.hexdigest()


def check_source(path):
    observed = sha256(path)
    if observed != SOURCE_SHA256:
        raise SystemExit(f"{path} has SHA-256 {observed}, expected the catalog FP16 graph {SOURCE_SHA256}")


def node_named(graph, name):
    matches = [node for node in graph.node if node.name == name]
    if len(matches) != 1:
        raise SystemExit(f"Expected one node named {name}, found {len(matches)}")
    return matches[0]


def consumers(graph, tensor):
    return [node for node in graph.node if tensor in node.input]


def replace_neg(graph):
    elem = {value.name: value.type.tensor_type.elem_type for value in graph.value_info}
    count = 0
    for node in graph.node:
        if node.op_type != "Neg":
            continue
        if elem.get(node.input[0]) != TensorProto.FLOAT16:
            raise SystemExit(f"{node.name} input is not FP16")
        node.op_type = "Mul"
        node.input.append(NEG_ONE)
        count += 1
    graph.initializer.append(numpy_helper.from_array(np.array(-1.0, dtype=np.float16), NEG_ONE))
    return count


def remove_mask_expand(graph):
    expand = node_named(graph, MASK_EXPAND)
    cast = node_named(graph, MASK_EXPAND_CAST)
    if [node.name for node in consumers(graph, expand.output[0])] != [MASK_EXPAND_CAST]:
        raise SystemExit("The mask Expand has unexpected consumers")
    # The Expand broadcast [batch, 1, 1, seq] to [batch, 1, seq, seq]. Every downstream
    # Cast, Sub, Where and attention Add is elementwise with broadcasting, so the values are
    # unchanged. The sliding-window Range read seq from the expanded shape; read it from the
    # attention mask instead.
    cast.input[0] = expand.input[0]
    window_range = node_named(graph, WINDOW_RANGE)
    gather = node_named(graph, WINDOW_GATHER)
    if window_range.input[1] != gather.output[0]:
        raise SystemExit("The sliding-window Range limit is not the expected Gather")
    window_range.input[1] = SEQUENCE_LENGTH
    shape = node_named(graph, WINDOW_SHAPE)
    for node in (gather, shape):
        if consumers(graph, node.output[0]) not in ([], [gather]):
            raise SystemExit(f"{node.name} has unexpected consumers")
    for node in (expand, gather, shape):
        graph.node.remove(node)
    used = {name for node in graph.node for name in node.input}
    for initializer in list(graph.initializer):
        if initializer.name not in used:
            graph.initializer.remove(initializer)


def replace_window(graph):
    # The local-attention layers mask keys more than 64 positions away:
    # Range -> Unsqueeze -> Transpose -> Sub -> Abs -> LessOrEqual(64) -> Unsqueeze -> Not.
    # ORT does not fold LessOrEqual or the boolean Unsqueeze even with fixed
    # dimensions, and Core ML refuses both. A constant [1, 1, 512, 512] boolean
    # table sliced to [seq, seq] gives the same condition. Under fixed dimensions
    # ORT folds the Slice into a constant.
    chain = {name: node_named(graph, name) for name in (
        "/model/Range_1", "/model/Unsqueeze_6", "/model/Transpose", "/model/Sub_1", "/model/Abs",
        "/model/LessOrEqual", "/model/Unsqueeze_7", "/model/Not")}
    window = int(numpy_helper.to_array(next(
        i for i in graph.initializer if i.name == chain["/model/LessOrEqual"].input[1])))
    if window != 64:
        raise SystemExit(f"Unexpected local-attention half window {window}")
    not_node = chain["/model/Not"]
    where = [node for node in consumers(graph, not_node.output[0])]
    if [node.name for node in where] != ["/model/Where_2"] or where[0].input[0] != not_node.output[0]:
        raise SystemExit("The window condition has unexpected consumers")
    internal = {output for node in chain.values() for output in node.output}
    for node in graph.node:
        if node.name not in chain and internal.intersection(node.input) - {not_node.output[0]}:
            raise SystemExit(f"{node.name} reads the window chain")
    positions = np.arange(MAX_SEQUENCE, dtype=np.int64)
    outside = np.abs(positions[None, :] - positions[:, None]) > window
    graph.initializer.extend([
        numpy_helper.from_array(outside.reshape(1, 1, MAX_SEQUENCE, MAX_SEQUENCE), WINDOW_TABLE),
        numpy_helper.from_array(np.array([0, 0], dtype=np.int64), "airk_window_starts"),
        numpy_helper.from_array(np.array([2, 3], dtype=np.int64), "airk_window_axes"),
    ])
    sequence = node_named(graph, "/model/Unsqueeze_4").output[0]  # [seq] from attention_mask
    replacement = [
        helper.make_node("Concat", [sequence, sequence], ["airk_window_ends"], name="/airk/window/Concat", axis=0),
        helper.make_node("Slice", [WINDOW_TABLE, "airk_window_starts", "airk_window_ends", "airk_window_axes"],
                         ["airk_window_outside"], name="/airk/window/Slice"),
    ]
    where[0].input[0] = "airk_window_outside"
    for node in chain.values():
        graph.node.remove(node)
    graph.node.extend(replacement)  # rewrite() restores topological order


def topological(graph):
    known = {i.name for i in graph.input} | {i.name for i in graph.initializer} | {""}
    pending, ordered = list(graph.node), []
    while pending:
        ready = [node for node in pending if all(name in known for name in node.input)]
        if not ready:
            raise SystemExit("The rewritten graph has a cycle or missing input")
        for node in ready:
            ordered.append(node)
            known.update(node.output)
            pending.remove(node)
    del graph.node[:]
    graph.node.extend(ordered)


def rewrite(args):
    check_source(args.source)
    model = onnx.load(str(args.source))
    model = onnx.shape_inference.infer_shapes(model)
    before = Counter(node.op_type for node in model.graph.node)
    negs = replace_neg(model.graph)
    remove_mask_expand(model.graph)
    replace_window(model.graph)
    topological(model.graph)
    used = {name for node in model.graph.node for name in node.input}
    for initializer in list(model.graph.initializer):
        if initializer.name not in used:
            model.graph.initializer.remove(initializer)
    del model.graph.value_info[:]
    model = onnx.shape_inference.infer_shapes(model, check_type=True, strict_mode=True)
    onnx.checker.check_model(model, full_check=True)
    after = Counter(node.op_type for node in model.graph.node)
    with args.output.open("xb") as stream:
        stream.write(model.SerializeToString())
    report = {
        "schema": "airk.workbench.gte-coreml-rewrite/1",
        "source_sha256": SOURCE_SHA256,
        "output": args.output.name,
        "output_bytes": args.output.stat().st_size,
        "output_sha256": sha256(args.output),
        "neg_replaced": negs,
        "nodes_before": sum(before.values()),
        "nodes_after": sum(after.values()),
        "op_delta": {op: after[op] - before[op] for op in sorted(set(before) | set(after))
                     if after[op] != before[op]},
        "onnx": onnx.__version__,
    }
    print(json.dumps(report, indent=2))


def frozen_panel(path):
    rows = json.loads(path.read_text(encoding="utf-8"))
    if [row["indices"] for row in rows] != [[index] for index in range(len(rows))]:
        raise SystemExit("The frozen panel must hold one pair per row in order")
    for row in rows:
        width = row["width"]
        ids = np.array(row["input_ids"], dtype=np.int64).reshape(1, width)
        mask = np.array(row["attention_mask"], dtype=np.int64).reshape(1, width)
        yield ids, mask


def padded_batches(rows, width, batch, pad):
    for offset in range(0, len(rows), batch):
        chunk = rows[offset:offset + batch]
        ids = np.full((batch, width), pad, dtype=np.int64)
        mask = np.zeros((batch, width), dtype=np.int64)
        for position, (row_ids, row_mask) in enumerate(chunk):
            ids[position, :row_ids.shape[1]] = row_ids[0]
            mask[position, :row_mask.shape[1]] = row_mask[0]
        # Unused rows repeat the first pair so every batch is full.
        for position in range(len(chunk), batch):
            ids[position], mask[position] = ids[0], mask[0]
        yield len(chunk), ids, mask


def session(ort, path, level, overrides=None):
    options = ort.SessionOptions()
    options.graph_optimization_level = level
    options.intra_op_num_threads = THREADS
    for name, value in (overrides or {}).items():
        options.add_free_dimension_override_by_name(name, value)
    return ort.InferenceSession(str(path), options, providers=["CPUExecutionProvider"])


def verify(args):
    import onnxruntime as ort

    check_source(args.source)
    rows = list(frozen_panel(args.panel))
    reference = json.loads(args.reference.read_text(encoding="utf-8"))["scores_in_panel_order"]
    pad = 50283
    levels = {"disabled": ort.GraphOptimizationLevel.ORT_DISABLE_ALL,
              "all": ort.GraphOptimizationLevel.ORT_ENABLE_ALL}
    runs = []
    plans = [("natural", None, None)] + [(f"static-b{batch}-s{width}", batch, width)
                                         for batch in args.batches for width in args.widths]
    for level_name, level in levels.items():
        for plan, batch, width in plans:
            overrides = None if batch is None else {"batch_size": batch, "sequence_length": width}
            original = session(ort, args.source, level, overrides)
            rewritten = session(ort, args.rewritten, level, overrides)
            scores = {"original": [], "rewritten": []}
            if batch is None:
                inputs = [(1, ids, mask) for ids, mask in rows]
            else:
                inputs = list(padded_batches(rows, width, batch, pad))
            for used, ids, mask in inputs:
                feed = {"input_ids": ids, "attention_mask": mask}
                scores["original"].extend(original.run(None, feed)[0][:used, 0].tolist())
                scores["rewritten"].extend(rewritten.run(None, feed)[0][:used, 0].tolist())
            identical = (np.array(scores["original"], dtype=np.float32).tobytes()
                         == np.array(scores["rewritten"], dtype=np.float32).tobytes())
            drift = float(np.max(np.abs(np.array(scores["rewritten"]) - np.array(reference))))
            order = np.argsort(-np.array(reference)).tolist()
            runs.append({"optimization": level_name, "plan": plan, "pairs": len(scores["original"]),
                         "bitwise_identical": identical,
                         "max_abs_vs_fp32_reference": drift,
                         "fp32_order_kept": np.argsort(-np.array(scores["rewritten"])).tolist() == order,
                         "rewritten_logits": scores["rewritten"]})
            print(f"{level_name:8} {plan:18} identical={identical} max|d fp32|={drift:.4f}", file=sys.stderr)
    receipt = {
        "schema": "airk.workbench.gte-coreml-equivalence/1",
        "onnxruntime": ort.__version__,
        "onnx": onnx.__version__,
        "numpy": np.__version__,
        "source_sha256": SOURCE_SHA256,
        "rewritten_sha256": sha256(args.rewritten),
        "panel_sha256": sha256(args.panel),
        "reference_sha256": sha256(args.reference),
        "provider": "CPUExecutionProvider",
        "intra_op_threads": THREADS,
        "all_bitwise_identical": all(run["bitwise_identical"] for run in runs),
        "runs": runs,
    }
    with args.out.open("x", encoding="utf-8", newline="\n") as stream:
        json.dump(receipt, stream, indent=1)
        stream.write("\n")
    print(json.dumps({key: receipt[key] for key in receipt if key != "runs"}, indent=2))
    if not receipt["all_bitwise_identical"]:
        raise SystemExit("The rewritten graph changed at least one logit")


def fold(args):
    import onnxruntime as ort

    options = ort.SessionOptions()
    options.graph_optimization_level = ort.GraphOptimizationLevel.ORT_ENABLE_BASIC
    options.optimized_model_filepath = str(args.output)
    options.add_free_dimension_override_by_name("batch_size", args.batch)
    options.add_free_dimension_override_by_name("sequence_length", args.sequence)
    if args.output.exists():
        raise SystemExit(f"{args.output} already exists")
    ort.InferenceSession(str(args.model), options, providers=["CPUExecutionProvider"])
    folded = onnx.load(str(args.output), load_external_data=False)
    ops = Counter(node.op_type for node in folded.graph.node)
    watch = {op: ops[op] for op in args.watch if ops[op]}
    print(json.dumps({"model": args.model.name, "batch": args.batch, "sequence": args.sequence,
                      "nodes": sum(ops.values()), "ops": dict(sorted(ops.items())),
                      "watched_ops_remaining": watch}, indent=2))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    command = commands.add_parser("rewrite", help="write the Core ML placement graph")
    command.add_argument("source", type=Path, help="catalog model_fp16.onnx")
    command.add_argument("output", type=Path, help="new output file")
    command.set_defaults(run=rewrite)
    command = commands.add_parser("verify", help="prove bitwise-identical panel logits on ORT CPU")
    command.add_argument("source", type=Path)
    command.add_argument("rewritten", type=Path)
    command.add_argument("--panel", type=Path, required=True, help="gte-panel-tensors.json")
    command.add_argument("--reference", type=Path, required=True, help="gte-panel-fp32.json")
    command.add_argument("--batches", type=int, nargs="*", default=[1, 4])
    command.add_argument("--widths", type=int, nargs="*", default=[128, 512])
    command.add_argument("--out", type=Path, required=True, help="new receipt file")
    command.set_defaults(run=verify)
    command = commands.add_parser("fold", help="fold a static bucket and list remaining operators")
    command.add_argument("model", type=Path)
    command.add_argument("output", type=Path, help="new folded diagnostic graph")
    command.add_argument("--batch", type=int, required=True)
    command.add_argument("--sequence", type=int, required=True)
    command.add_argument("--watch", nargs="*", default=["Neg", "Expand", "LessOrEqual", "Equal", "Not",
                                                        "Unsqueeze", "Range", "Abs", "Shape", "Where"])
    command.set_defaults(run=fold)
    args = parser.parse_args()
    args.run(args)


if __name__ == "__main__":
    main()
