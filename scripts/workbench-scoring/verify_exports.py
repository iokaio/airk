# SPDX-License-Identifier: Apache-2.0
"""Check the frozen export identities, graph ABI, packing and external ranges."""

import argparse
from collections import Counter, defaultdict
import hashlib
import json
from pathlib import Path
import time

import onnx
from onnx import TensorProto as T


HERE = Path(__file__).resolve().parent
PACKED_PARAMETERS = 3_633_315_840
LINEAR_LAYERS = 252


def require(condition, message):
    if not condition:
        raise ValueError(message)


def sha256(path):
    with path.open("rb") as source:
        return hashlib.file_digest(source, "sha256").hexdigest()


def tensor_shape(value):
    tensor = value.type.tensor_type
    return tensor.elem_type, [dim.dim_param or dim.dim_value for dim in tensor.shape.dim]


def verify(directory, profile):
    started = time.monotonic()
    files = {row["file"]: row for row in profile["outputs"]}
    for name, row in files.items():
        require(Path(name).name == name, f"Invalid artifact name: {name}")
        path = directory / name
        require(path.stat().st_size == row["bytes"] and sha256(path) == row["sha256"],
                f"Artifact differs: {name}")
    graph_path = directory / "model.onnx"
    onnx.checker.check_model(str(graph_path))
    model = onnx.load(graph_path, load_external_data=False)
    graph = model.graph
    require([(value.name, tensor_shape(value)) for value in graph.input] ==
            [(name, (T.INT64, ["batch", 1024])) for name in
             ("input_ids", "attention_mask", "position_ids")], "Input ABI differs")
    require([(value.name, tensor_shape(value)) for value in graph.output] ==
            [("scores", (T.FLOAT, ["batch", 2]))], "Score ABI differs")
    operators = Counter(node.op_type for node in graph.node)
    bits = profile["bits"]
    require(operators["MatMulNBits"] == (LINEAR_LAYERS if bits == 4 else 0),
            "MatMulNBits layer census differs")
    for node in graph.node:
        if node.op_type == "MatMulNBits":
            attrs = {value.name: onnx.helper.get_attribute_value(value) for value in node.attribute}
            require(node.domain == "com.microsoft" and attrs["bits"] == 4
                    and attrs["block_size"] == 32 and len(node.input) == 3,
                    "Int4 block or implicit zero point differs")
    tensors = {tensor.name: tensor for tensor in graph.initializer}
    codes = [tensor for name, tensor in tensors.items() if name.endswith(".codes")]
    require(len(codes) == LINEAR_LAYERS and all(tensor.data_type == T.UINT8 for tensor in codes),
            "Packed code census differs")
    packed_bytes = sum(tensor.dims[0] * tensor.dims[1] * tensor.dims[2] for tensor in codes)
    require(packed_bytes == PACKED_PARAMETERS * bits // 8, "Packed weight byte count differs")
    require(tensors["model.embed_tokens.weight"].data_type == T.FLOAT16
            and [node.op_type for node in graph.node
                 if node.input and node.input[0] == "model.embed_tokens.weight"] == ["Gather", "Gather"],
            "The paired output is not tied to the original embedding")

    ranges = defaultdict(list)
    for tensor in graph.initializer:
        if tensor.data_location != T.EXTERNAL:
            continue
        item = {value.key: value.value for value in tensor.external_data}
        require(set(item) == {"location", "offset", "length"}, "External tensor metadata differs")
        name, offset, length = item["location"], int(item["offset"]), int(item["length"])
        require(name in files and name.startswith("weights-") and 0 < length <= files[name]["bytes"]
                and offset >= 0 and offset % 64 == 0 and offset + length <= files[name]["bytes"],
                f"Invalid external tensor range: {tensor.name}")
        ranges[name].append((offset, offset + length))
    require(set(ranges) == {name for name in files if name.startswith("weights-")},
            "External weight roster differs")
    for name, locations in ranges.items():
        positions = sorted(locations)
        require(positions[0][0] == 0 and positions[-1][1] == files[name]["bytes"]
                and all(0 <= start - end < 64 for (_, end), (start, _) in zip(positions, positions[1:])),
                f"External tensor gap or overlap: {name}")
    return {"backend": profile["backend"], "graph_sha256": files["model.onnx"]["sha256"],
            "elapsed_seconds": time.monotonic() - started, "operators": dict(sorted(operators.items())),
            "packed_weight_bytes": packed_bytes, "parts": len(ranges), "files": len(files)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cuda", type=Path, required=True)
    parser.add_argument("--webgpu", type=Path, required=True)
    args = parser.parse_args()
    manifest = HERE / "smoke-profile-inputs.json"
    rows = json.loads(manifest.read_text(encoding="utf-8"))["profiles"]
    report = [verify(getattr(args, row["backend"]), row) for row in rows]
    print(json.dumps({"inputs_sha256": sha256(manifest), "checked": report}, indent=2))


if __name__ == "__main__":
    main()
