# SPDX-License-Identifier: Apache-2.0
"""Emit the fixed-width Qwen3 passage-relevance graph from pinned tensors."""

from contextlib import ExitStack
from pathlib import Path

import numpy as np
import onnx
from onnx import TensorProto as T, helper, numpy_helper
from onnx.external_data_helper import set_external_data


WIDTH = 1024
BLOCK = 32
LABELS = (2152, 9693)
PART_LIMIT = 1024**3
DOM = "com.microsoft"


def pack(weight, bits):
    rows, columns = weight.shape
    padding = (-columns) % BLOCK
    blocks = np.pad(weight.astype(np.float32), ((0, 0), (0, padding))).reshape(
        rows, -1, BLOCK
    )
    low = blocks.min(axis=-1, keepdims=True)
    high = blocks.max(axis=-1, keepdims=True)
    if bits == 8:
        scale = np.maximum((high - low) / np.float32(255), np.float32(1e-12))
        codes = np.clip(np.rint((blocks - low) / scale), 0, 255).astype(np.uint8)
        return codes, scale.astype(np.float16), low.astype(np.float16)

    # ORT MLAS BlockwiseQuantizer<MLAS_FP16, 32, 4, true>. The unsigned
    # representation has an implicit midpoint of 8. Ties in magnitude
    # choose the negative extreme and roundf rounds positive halves up.
    extreme = np.where(np.abs(high) > np.abs(low), high, low)
    scale = (-extreme / np.float32(8)).astype(np.float16).astype(np.float32)
    reciprocal = np.divide(np.float32(1), scale, out=np.zeros_like(scale), where=scale != 0)
    values = blocks * reciprocal + np.float32(8)
    truncated = np.trunc(values)
    rounded = truncated + ((values - truncated) >= np.float32(0.5))
    codes = np.clip(rounded, 0, 15).astype(np.uint8)
    packed = codes[..., 0::2] | (codes[..., 1::2] << np.uint8(4))
    return packed, scale.astype(np.float16).reshape(-1), None


class Graph:
    def __init__(self, output, stack: ExitStack, bits, *, name="qwen3-reranker-4b", cpu=False):
        self.output = output
        self.name = name
        self.cpu = cpu
        self.compute_type = T.FLOAT if cpu else T.FLOAT16
        self.compute_dtype = np.float32 if cpu else np.float16
        self.stack = stack
        self.bits = bits
        self.nodes = []
        self.tensors = []
        self.files = []
        self.stream = None
        self.constants = {}
        self.quantized = 0

    def initializer(self, name, array):
        array = np.asarray(array)
        if array.nbytes < 65536:
            tensor = numpy_helper.from_array(array, name)
        else:
            array = np.ascontiguousarray(array)
            if array.nbytes > PART_LIMIT:
                raise ValueError(f"Tensor exceeds the part limit: {name}")
            if self.stream is None or self.stream.tell() + array.nbytes + 63 > PART_LIMIT:
                if self.stream is not None:
                    self.stream.close()
                path = self.output / f"weights-{len(self.files):02d}.bin"
                self.files.append(path)
                self.stream = self.stack.enter_context(path.open("xb"))
            padding = (-self.stream.tell()) % 64
            self.stream.write(bytes(padding))
            offset = self.stream.tell()
            self.stream.write(memoryview(array).cast("B"))
            tensor = onnx.TensorProto(
                name=name, dims=array.shape, data_type=helper.np_dtype_to_tensor_dtype(array.dtype)
            )
            tensor.raw_data = b"x"
            set_external_data(tensor, self.files[-1].name, offset=offset, length=array.nbytes)
            tensor.ClearField("raw_data")
        self.tensors.append(tensor)
        return name

    def constant(self, values, dtype=np.int64):
        array = np.asarray(values, dtype=dtype)
        key = (array.dtype.str, array.shape, array.tobytes())
        if key not in self.constants:
            name = f"constant.{len(self.constants)}"
            self.constants[key] = self.initializer(name, array)
        return self.constants[key]

    def node(self, op, *inputs, name=None, domain="", **attrs):
        output = name or f"value.{len(self.nodes)}"
        self.nodes.append(helper.make_node(op, inputs, [output], name=output, domain=domain, **attrs))
        return output

    def reshape(self, value, dims):
        return self.node("Reshape", value, self.constant(dims))

    def rms(self, value, weight, epsilon):
        fp32 = self.node("Cast", value, to=T.FLOAT)
        squared = self.node("Mul", fp32, fp32)
        mean = self.node("ReduceMean", squared, self.constant([-1]), keepdims=1)
        stable = self.node("Add", mean, self.constant(epsilon, np.float32))
        rms = self.node("Sqrt", stable)
        norm = self.node("Div", fp32, rms)
        return self.node("Mul", self.node("Cast", norm, to=self.compute_type), weight)

    def linear(self, value, name, weight):
        n, k = weight.shape
        codes, scale, low = pack(weight, self.bits)
        self.quantized += weight.size
        packed = self.initializer(name + ".codes", codes)
        scales = self.initializer(name + ".scales", scale)
        if self.bits == 4:
            if self.cpu:
                # Keep scales on disk as FP16. MLAS consumes FP32 activations and scales.
                scales = self.node("Cast", scales, to=T.FLOAT)
            return self.node("MatMulNBits", value, packed, scales, name=name, domain=DOM,
                             K=k, N=n, bits=4, block_size=BLOCK, accuracy_level=0)

        # CUDA W8 stores an independent real offset, which MatMulNBits'
        # quantized zero point cannot encode exactly. Do the contract's
        # arithmetic explicitly before the existing FP16 CUDA MatMul.
        offset = self.initializer(name + ".offsets", low)
        fp32_codes, fp32_scales, fp32_offset = (
            self.node("Cast", tensor, to=T.FLOAT) for tensor in (packed, scales, offset)
        )
        unscaled = self.node("Mul", fp32_codes, fp32_scales)
        decoded = self.node("Cast", self.node("Add", unscaled, fp32_offset), to=T.FLOAT16)
        matrix = self.reshape(decoded, [n, -1])
        if k % BLOCK:
            matrix = self.node("Slice", matrix, self.constant([0]), self.constant([k]), self.constant([1]))
        return self.node("MatMul", value, self.node("Transpose", matrix, perm=[1, 0]), name=name)

    def save(self):
        if self.stream is not None:
            self.stream.close()
        inputs = [helper.make_tensor_value_info(name, T.INT64, ["batch", WIDTH])
                  for name in ("input_ids", "attention_mask", "position_ids")]
        outputs = [helper.make_tensor_value_info("scores", T.FLOAT, ["batch", 2])]
        graph = helper.make_graph(self.nodes, self.name, inputs, outputs, self.tensors)
        model = helper.make_model(graph, ir_version=10, producer_name="AIRK",
                                  opset_imports=[helper.make_opsetid("", 21), helper.make_opsetid(DOM, 1)])
        path = self.output / "model.onnx"
        with path.open("xb") as stream:
            stream.write(model.SerializeToString(deterministic=True))
        onnx.checker.check_model(str(path))
        return [path, *self.files]


def render(graph, tensors, config):
    hidden = config["hidden_size"]
    heads = config["num_attention_heads"]
    kv_heads = config["num_key_value_heads"]
    dim = config["head_dim"]
    epsilon = config["rms_norm_eps"]
    groups = heads // kv_heads

    def retained(name):
        return graph.initializer(name, tensors(name, fp32=graph.cpu))

    # Keep the large tied embedding in FP16 on disk. Convert only gathered rows.
    embedding = graph.initializer("model.embed_tokens.weight", tensors("model.embed_tokens.weight", fp32=False))
    input_ids, mask, positions = "input_ids", "attention_mask", "position_ids"
    sequence = WIDTH
    if graph.cpu:
        # Every compile left-pads to the ABI width. Keep enough tokens for the longest
        # live row in the batch and preserve the original absolute rotary positions.
        counts = graph.node("ReduceSum", mask, graph.constant([1]), keepdims=0)
        longest = graph.node("ReduceMax", counts, graph.constant([0]), keepdims=1)
        width = graph.node("Max", longest, graph.constant([1]))
        start = graph.node("Sub", graph.constant([WIDTH]), width)
        stop = graph.constant([WIDTH])
        axis = graph.constant([1])
        input_ids, mask, positions = (
            graph.node("Slice", tensor, start, stop, axis)
            for tensor in (input_ids, mask, positions)
        )
        sequence = -1
    value = graph.node("Gather", embedding, input_ids, axis=0)
    if graph.cpu:
        value = graph.node("Cast", value, to=T.FLOAT)
    keys = np.arange(WIDTH)
    causal = graph.constant(keys[None, None, None, :, None] >= keys[None, None, None, None, :], np.bool_)
    if graph.cpu:
        both_starts = graph.node("Concat", start, start, axis=0)
        causal = graph.node("Slice", causal, both_starts, graph.constant([WIDTH, WIDTH]), graph.constant([3, 4]))
    live = graph.node("Cast", mask, to=T.BOOL)
    key_live = graph.node("Unsqueeze", live, graph.constant([1, 2, 3]))
    attention_mask = graph.node("And", causal, key_live)
    # Inactive queries can be wholly masked. A finite sentinel yields
    # finite intermediates, and inactive keys cannot reach a live output.
    mask_floor = graph.constant(-65504.0, graph.compute_dtype)
    attention_scale = graph.constant(dim**-0.5, graph.compute_dtype)
    inverse_frequency = config["rope_theta"] ** (-np.arange(0, dim, 2, dtype=np.float32) / dim)
    angles = keys.astype(np.float32)[:, None] * inverse_frequency
    cosine = graph.constant(np.cos(angles), graph.compute_dtype)
    sine = graph.constant(np.sin(angles), graph.compute_dtype)

    for layer in range(config["num_hidden_layers"]):
        prefix = f"model.layers.{layer}."

        def norm(value, suffix):
            return graph.rms(value, retained(prefix + suffix + ".weight"), epsilon)

        def linear(value, suffix):
            name = prefix + suffix + ".weight"
            return graph.linear(value, name, tensors(name, fp32=graph.bits == 8))

        def rotary(value, head_count, projection):
            node = graph.reshape(value, [0, sequence, head_count, dim])
            node = norm(node, "self_attn." + projection + "_norm")
            node = graph.node("Transpose", node, perm=[0, 2, 1, 3])
            return graph.node("RotaryEmbedding", node, positions, cosine, sine, domain=DOM)

        residual = value
        normalized = norm(value, "input_layernorm")
        q = rotary(linear(normalized, "self_attn.q_proj"), heads, "q")
        k = rotary(linear(normalized, "self_attn.k_proj"), kv_heads, "k")
        v = graph.reshape(linear(normalized, "self_attn.v_proj"), [0, sequence, kv_heads, dim])
        v = graph.node("Transpose", v, perm=[0, 2, 1, 3])

        q = graph.reshape(q, [0, kv_heads, groups, sequence, dim])
        k = graph.node("Unsqueeze", graph.node("Transpose", k, perm=[0, 1, 3, 2]), graph.constant([2]))
        v = graph.node("Unsqueeze", v, graph.constant([2]))
        logits = graph.node("Mul", graph.node("MatMul", q, k), attention_scale)
        logits = graph.node("Where", attention_mask, logits, mask_floor)
        attended = graph.node("MatMul", graph.node("Softmax", logits, axis=-1), v)
        attended = graph.node("Transpose", attended, perm=[0, 3, 1, 2, 4])
        attended = graph.reshape(attended, [0, sequence, heads * dim])
        value = graph.node("Add", residual, linear(attended, "self_attn.o_proj"))

        residual = value
        normalized = norm(value, "post_attention_layernorm")
        gate = linear(normalized, "mlp.gate_proj")
        gate = graph.node("Mul", gate, graph.node("Sigmoid", gate))
        up = linear(normalized, "mlp.up_proj")
        value = graph.node("Add", residual, linear(graph.node("Mul", gate, up), "mlp.down_proj"))

    # The compiler ABI always left-pads, so the final position is live.
    decision = graph.node("Gather", value, graph.constant(-1 if graph.cpu else WIDTH - 1), axis=1)
    decision = graph.rms(decision, retained("model.norm.weight"), epsilon)
    tied = graph.node("Gather", embedding, graph.constant(LABELS), axis=0)
    if graph.cpu:
        tied = graph.node("Cast", tied, to=T.FLOAT)
    output = graph.node("MatMul", decision, graph.node("Transpose", tied, perm=[1, 0]))
    graph.node("Cast", output, to=T.FLOAT, name="scores")
    return graph.save()
