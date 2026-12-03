# SPDX-License-Identifier: Apache-2.0
"""Export the two Windows Workbench scoring graphs from authenticated local files."""

import argparse
from contextlib import ExitStack
import ctypes
from ctypes import wintypes
import hashlib
import json
import os
from pathlib import Path
import shutil
import stat
import sys
import time

import numpy as np
import onnx
from safetensors import safe_open
import torch

from qwen_graph import Graph, render


HERE = Path(__file__).resolve().parent
ROSTER = HERE / "qwen-source-lock.json"
CHECKPOINT_METADATA = {
    ".cache", "1_LogitScore", ".gitattributes", "config_sentence_transformers.json",
    "modules.json", "README.md", "sentence_bert_config.json",
}
PROMPT_PINS = {
    "prefix": "b09144c543bfe3e0dcde88b2bf54986c50060c9f31d9fe98916e1b7f1ad3b80b",
    "suffix": "5ca215121bd0820099042d7d3949d5b77533e17ad13bb8e6104d37029e7ea54d",
}


def hold(path):
    """Hold a read handle that denies replacement or writes during export."""
    if path.is_symlink() or not stat.S_ISREG(path.lstat().st_mode):
        raise ValueError(f"Not a regular checkpoint input: {path}")
    if os.name != "nt":
        return path.open("rb")

    import msvcrt

    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    create = kernel.CreateFileW
    create.argtypes = [wintypes.LPCWSTR, wintypes.DWORD, wintypes.DWORD, wintypes.LPVOID,
                       wintypes.DWORD, wintypes.DWORD, wintypes.HANDLE]
    create.restype = wintypes.HANDLE
    handle = create(str(path), 0x80000000, 1, None, 3, 0x00200000, None)
    if handle == ctypes.c_void_p(-1).value:
        raise ctypes.WinError(ctypes.get_last_error())
    try:
        fd = msvcrt.open_osfhandle(handle, os.O_RDONLY | os.O_BINARY)
    except BaseException:
        kernel.CloseHandle.argtypes = [wintypes.HANDLE]
        kernel.CloseHandle(handle)
        raise
    return os.fdopen(fd, "rb")


def sha(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def authenticate(model, license_path, stack):
    roster = json.loads(ROSTER.read_text(encoding="utf-8"))
    expected = {entry["file"] for entry in roster["files"]} - {"LICENSE"}
    observed = {entry.name for entry in model.iterdir()}
    if not expected <= observed <= (expected | CHECKPOINT_METADATA):
        raise ValueError(f"Checkpoint roster differs: {sorted(observed ^ expected)}")

    for pin in roster["files"]:
        name = pin["file"]
        path = license_path if name == "LICENSE" else model / name
        stream = stack.enter_context(hold(path))
        if os.fstat(stream.fileno()).st_size != pin["bytes"]:
            raise ValueError(f"Unexpected size: {name}")
        if hashlib.file_digest(stream, "sha256").hexdigest() != pin["sha256"]:
            raise ValueError(f"Unexpected SHA-256: {name}")
        if "git_blob" in pin:
            stream.seek(0)
            git_blob = hashlib.sha1(f"blob {pin['bytes']}\0".encode("ascii"), usedforsecurity=False)
            git_blob.update(stream.read())
            if git_blob.hexdigest() != pin["git_blob"]:
                raise ValueError(f"Unexpected publisher blob: {name}")
        stream.seek(0)

    config = json.loads((model / "config.json").read_text(encoding="utf-8"))
    if (config["model_type"], config["tie_word_embeddings"], config["use_sliding_window"],
        config["attention_bias"], config["hidden_act"], config["rope_scaling"]) != (
            "qwen3", True, False, False, "silu", None
        ):
        raise ValueError("Checkpoint architecture differs from the exporter")
    index = json.loads((model / "model.safetensors.index.json").read_text(encoding="utf-8"))["weight_map"]
    shards = {name: stack.enter_context(safe_open(model / name, framework="pt", device="cpu"))
              for name in set(index.values())}
    if set(shards) != {name for name in expected if name.endswith(".safetensors")}:
        raise ValueError("Unexpected checkpoint shards")
    if any({key for key, src in index.items() if src == name} != set(shard.keys())
           for name, shard in shards.items()):
        raise ValueError("Inconsistent checkpoint tensor index")
    return roster, config, index, shards


def output_record(path):
    return {"file": path.name, "bytes": path.stat().st_size, "sha256": sha(path)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("backend", choices=("cuda", "webgpu"))
    parser.add_argument("--checkpoint", type=Path, required=True)
    parser.add_argument("--license", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    if not args.output.is_dir() or any(args.output.iterdir()):
        parser.error("Output must be an empty directory preflighted with the Windows guard.")
    model = args.checkpoint.absolute()
    torch.set_num_threads(2)
    elapsed = time.monotonic()
    with ExitStack() as stack:
        roster, config, index, shards = authenticate(model, args.license, stack)
        unused = set(index)

        def tensor(name, *, fp32):
            unused.remove(name)
            source = shards[index[name]].get_tensor(name)
            return source.to(torch.float32 if fp32 else torch.float16).numpy()

        graph = Graph(args.output, stack, 8 if args.backend == "cuda" else 4)
        outputs = render(graph, tensor, config)
        if unused or graph.quantized != 3_633_315_840:
            raise ValueError(f"Unexpected tensor census: {len(unused)} unused, {graph.quantized} quantized")
        for filename, source in (("tokenizer.json", model / "tokenizer.json"), ("LICENSE", args.license)):
            target = args.output / filename
            with source.open("rb") as read, target.open("xb") as write:
                shutil.copyfileobj(read, write)
            outputs.append(target)

    receipt = {
        "publisher": roster["publisher"], "revision": roster["revision"], "source_pins": roster["files"],
        "source_roster_sha256": sha(ROSTER), "prompt_sha256": PROMPT_PINS, "backend": args.backend,
        "command": sys.argv, "bits": graph.bits, "block": 32, "quantized_parameters": graph.quantized,
        "opset": 21, "nodes": len(graph.nodes), "graph_initializers": len(graph.tensors),
        "tools": {"onnx": onnx.__version__, "numpy": np.__version__, "torch": torch.__version__},
        "exporter": [output_record(path) for path in (Path(__file__), HERE / "qwen_graph.py")],
        "outputs": [output_record(path) for path in outputs],
    }
    receipt["elapsed_seconds"] = time.monotonic() - elapsed
    with (args.output / "export-receipt.json").open("x", encoding="utf-8", newline="\n") as stream:
        json.dump(receipt, stream, indent=2)
        stream.write("\n")
    print(json.dumps({"backend": args.backend, "graph": receipt["outputs"][0],
                      "elapsed_seconds": receipt["elapsed_seconds"]}))


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError) as error:
        print(f"Export refused: {error}", file=sys.stderr)
        raise SystemExit(1)
