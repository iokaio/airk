# SPDX-License-Identifier: Apache-2.0
"""Configure and build pinned native Windows scoring providers with the static ORT owner."""

import argparse
import importlib.util
import json
import os
from pathlib import Path
import re
import sys
import time


ROOT = Path(__file__).resolve().parents[2]
TARGET = "x86_64-pc-windows-msvc"
LOCK = Path(__file__).with_name("windows-provider-lock.json")
# SASS for compute 8.6 plus compute_86 PTX, so 8.6 and newer GPUs can run the provider.
CUDA_ARCHITECTURES = "86-real;86-virtual"
# Decision 76 static-core patches, applied in order to a private copy of the base source.
SOURCE_PATCHES = (
    ROOT / "scripts/cuda-static-runtime/build/ort-windows-loader-proposal-r2.patch",
    ROOT / "scripts/cuda-static-runtime/build/r8/final-placement.patch",
    # R12 correction: the placement export checks initialization through a public API.
    ROOT / "scripts/cuda-static-runtime/build/r12/initialized-public-api.patch",
)


def load_script(name):
    spec = importlib.util.spec_from_file_location(name, ROOT / "scripts" / (name + ".py"))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def cmake_command(owner, destination, toolchain, source, backend, cuda, cudnn, frontend):
    argv = owner.configure_argv(destination, TARGET, toolchain)
    argv[2] = str(source / "cmake")
    argv.extend(("-DCMAKE_OBJECT_PATH_MAX=240", "-DFETCHCONTENT_UPDATES_DISCONNECTED=ON",
                 "-Donnxruntime_USE_EP_API_ADAPTERS=OFF",
                 "-Donnxruntime_ENABLE_DAWN_BACKEND_D3D12=ON",
                 "-Donnxruntime_ENABLE_DAWN_BACKEND_VULKAN=OFF",
                 "-Donnxruntime_USE_EXTERNAL_DAWN=OFF", "-Donnxruntime_BUILD_DAWN_SHARED_LIBRARY=OFF",
                 "-DDAWN_USE_AGILITY_SDK=OFF"))
    webgpu = backend in ("webgpu", "dual")
    argv.append("-Donnxruntime_USE_WEBGPU=" + ("ON" if webgpu else "OFF"))
    if webgpu:
        argv.remove("-DCMAKE_MSVC_DEBUG_INFORMATION_FORMAT=")
        argv.extend(("-C", str(Path(__file__).with_name("webgpu-release-cache.cmake"))))
    if backend in ("cuda", "dual"):
        argv[argv.index("-Donnxruntime_USE_CUDA=OFF")] = "-Donnxruntime_USE_CUDA=ON"
        argv.extend(("-Donnxruntime_BUILD_CUDA_EP_AS_PLUGIN=OFF", "-DCMAKE_CUDA_ARCHITECTURES=" + CUDA_ARCHITECTURES,
                     f"-DCMAKE_CUDA_COMPILER={cuda / 'bin/nvcc.exe'}",
                     f"-Donnxruntime_CUDA_HOME={cuda}", f"-DCUDAToolkit_ROOT={cuda}",
                     f"-Donnxruntime_CUDNN_HOME={cudnn}", f"-DCUDNN_PATH={cudnn}",
                     f"-DFETCHCONTENT_SOURCE_DIR_CUDNN_FRONTEND={frontend.as_posix()}",
                     "-Donnxruntime_NVCC_THREADS=2", "-Donnxruntime_USE_FLASH_ATTENTION=OFF",
                     "-Donnxruntime_USE_MEMORY_EFFICIENT_ATTENTION=ON",
                     "-Donnxruntime_USE_FP4_QMOE=OFF", "-Donnxruntime_USE_FP8_QMOE=OFF",
                     "-Donnxruntime_USE_FPA_INTB_GEMM=OFF", "-Donnxruntime_USE_CUDA_NHWC_OPS=OFF"))
    return argv


def prepare_source(owner, base_source, output):
    """Copy the authenticated base source and apply the Decision 76 patches once."""
    import shutil
    import subprocess
    source = output / "source"
    if source.exists():
        raise ValueError("Patched source already exists; use a fresh output directory.")
    shutil.copytree(base_source, source, symlinks=False)
    applied = []
    for patch in SOURCE_PATCHES:
        # Stop repository discovery so git apply treats the copy as a plain tree.
        env = {**os.environ, "GIT_CEILING_DIRECTORIES": str(output)}
        subprocess.run(["git", "-c", "core.autocrlf=false", "apply", "-p1", str(patch)], cwd=source, env=env, check=True)
        applied.append({"patch": patch.relative_to(ROOT).as_posix(), "sha256": owner.digest(patch)})
    patched = {name: owner.digest(source / name) for name in (
                "onnxruntime/core/platform/windows/env.cc",
                "onnxruntime/core/providers/cuda/cudnn_loader.cc",
                "onnxruntime/core/providers/cuda/cufft_loader.cc",
                "onnxruntime/core/session/onnxruntime_c_api.cc")}
    if any(digest == owner.digest(base_source / name) for name, digest in patched.items()):
        raise ValueError("A Decision 76 patch did not change its target file.")
    return {"base_source": str(base_source), "patches": applied, "patched_files": patched}


def verify_source(owner, base_source, output):
    """Record the patched copy after confirming every Decision 76 patch is applied."""
    import shutil
    import subprocess
    import tempfile
    source = output / "source"
    names = ("onnxruntime/core/platform/windows/env.cc",
             "onnxruntime/core/providers/cuda/cudnn_loader.cc",
             "onnxruntime/core/providers/cuda/cufft_loader.cc",
             "onnxruntime/core/session/onnxruntime_c_api.cc")
    patched = {name: owner.digest(source / name) for name in names}
    # Unwind every patch, newest first, on a scratch copy; the result must be the base.
    with tempfile.TemporaryDirectory(dir=output / "tmp") as scratch:
        scratch = Path(scratch)
        for name in names:
            (scratch / name).parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(source / name, scratch / name)
        env = {**os.environ, "GIT_CEILING_DIRECTORIES": str(scratch.parent)}
        for patch in reversed(SOURCE_PATCHES):
            subprocess.run(["git", "-c", "core.autocrlf=false", "apply", "-p1", "-R", str(patch)], cwd=scratch, env=env, check=True)
        if any(owner.digest(scratch / name) != owner.digest(base_source / name) for name in names):
            raise ValueError("Patched source differs from the base plus the Decision 76 patches.")
    return {"base_source": str(base_source),
            "patches": [{"patch": p.relative_to(ROOT).as_posix(), "sha256": owner.digest(p)}
                        for p in SOURCE_PATCHES],
            "patched_files": patched}


def verify_pins(owner, input_root, pins):
    for name, sha256 in pins.items():
        path = owner.plain(input_root / name, regular=True)
        if owner.digest(path) != sha256:
            raise ValueError(f"Input differs from the provider lock: {path}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("backend", choices=("cuda", "webgpu", "dual"))
    parser.add_argument("stage", choices=("prepare-source", "verify-source", "configure", "sample", "sample-cuda-kernel",
                                          "sample-cuda-attention", "build"))
    parser.add_argument("--base-env", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--cuda", type=Path)
    parser.add_argument("--cudnn", type=Path)
    parser.add_argument("--frontend", type=Path)
    parser.add_argument("--workers", type=int, default=8, choices=(2, 8))
    parser.add_argument("--attempt", default="")
    args = parser.parse_args()
    if args.attempt and not re.fullmatch(r"[a-z0-9][a-z0-9-]{0,31}", args.attempt):
        parser.error("Attempt must be a short lowercase label.")
    stage_label = args.stage + ("-" + args.attempt if args.attempt else "")
    if args.stage.startswith("sample") and args.backend == "dual":
        parser.error("Use the individual lanes for disk samples.")
    if args.stage.startswith("sample-cuda-") and args.backend != "cuda":
        parser.error("The native CUDA kernel sample requires the CUDA lane.")
    if args.backend in ("cuda", "dual") and not all((args.cuda, args.cudnn, args.frontend)):
        parser.error("CUDA needs the toolkit, cuDNN and the verified extracted frontend")

    owner = load_script("provision-static-onnx-runtime")
    environment = load_script("static-runtime-environment")
    child_env = {**os.environ, **environment.load_environment_file(args.base_env, target=TARGET),
                 "PYTHONDONTWRITEBYTECODE": "1"}
    original = owner.read_json(args.base_env)["receipt"]
    lock = owner.read_json(LOCK)
    if original["upstream_commit"] != lock["ort_commit"] or original["target"] != TARGET:
        raise ValueError("Static baseline differs from the provider lock")
    base_source = Path(child_env["ORT_LIB_LOCATION"]).parent / "source"
    output = owner.plain(args.output)
    if not output.is_dir():
        raise ValueError("Create and audit the output directory with the Windows guard first.")
    if args.stage in ("prepare-source", "verify-source"):
        receipt = (prepare_source if args.stage == "prepare-source" else verify_source)(
            owner, base_source, output)
        receipt["producer_sha256"] = owner.digest(Path(__file__))
        owner.write_json(output / "source-patches.json", receipt)
        print(json.dumps(receipt))
        return 0
    # CUDA builds use the private patched copy; WebGPU keeps the original base source.
    patched = output / "source"
    source = patched if args.backend == "cuda" and patched.is_dir() else base_source
    if args.backend == "cuda" and source != patched:
        raise ValueError("Run prepare-source first; CUDA builds need the Decision 76 patched source.")
    for name in ("commands", "logs", "tmp"):
        owner.plain(output / name).mkdir(exist_ok=True)
    child_env.update(TEMP=str(output / "tmp"), TMP=str(output / "tmp"),
                     CUDA_CACHE_PATH=str(output / "tmp" / "cuda"))
    cmake = cmake_command(owner, output, original["toolchain"], source, args.backend,
                         args.cuda, args.cudnn, args.frontend)
    if args.backend in ("cuda", "dual"):
        verify_pins(owner, args.cuda, lock["cuda_toolkit_sha256"])
        verify_pins(owner, args.frontend, lock["cudnn_frontend_sha256"])
        verify_pins(owner, args.cudnn, lock["cudnn_sha256"])
    if args.backend in ("webgpu", "dual"):
        verify_pins(owner, source, lock["webgpu_ort_sha256"])
    # The baseline receipt proves the static core inputs. GPU builds get their own receipts.
    target = "onnxruntime_providers_cuda" if args.backend == "cuda" else "onnxruntime_providers_webgpu"
    command = cmake
    if args.stage != "configure":
        owner.verify_cmake_cache(output / "b/Release/CMakeCache.txt", cmake)
        if args.backend in ("webgpu", "dual"):
            ninja = (output / "b/Release/build.ninja").read_text(encoding="utf-8")
            if re.search(r"(?im)^\s+(?:FLAGS = .*\s[-/]zi|LINK_FLAGS = .*\s[-/]debug)(?:\s|$)", ninja):
                raise ValueError("WebGPU Release Ninja graph still enables MSVC debug database generation")
        command = owner.static_build_argv(output, original["toolchain"], args.workers)
        if args.stage.startswith("sample"):
            object_name = {
                "sample": "quantization/matmul_nbits.cc.obj",
                "sample-cuda-kernel": "math/binary_elementwise_ops_impl.cu.obj",
                "sample-cuda-attention": "llm/attention.cc.obj",
            }[args.stage]
            object_pattern = r"[\\/]".join(re.escape(part) for part in object_name.split("/"))
            ninja = (output / "b/Release/build.ninja").read_text(encoding="utf-8")
            candidates = [match[1] for match in re.finditer(
                r"^build (CMakeFiles[\\/]onnxruntime_providers_(?:cuda|webgpu)\.dir[\\/]\S+[\\/]"
                + object_pattern + r"):",
                ninja, re.MULTILINE,
            ) if match[1].startswith("CMakeFiles\\" + target + ".dir")]
            if len(candidates) != 1:
                raise ValueError("Expected one native quantized MatMul object in the Ninja graph")
            command[command.index("--target") + 1:command.index("--parallel")] = candidates
    started = time.monotonic()
    log = output / "logs" / (stage_label + ".log")
    runner = owner.windows_command(command, original["toolchain"], output, stage_label)
    # The two-target CUDA build (SASS plus PTX) needs more than an hour on 8 workers.
    limit = 7200 if args.stage == "build" and args.backend != "webgpu" else 3600
    result = owner.run_owned(runner, output, log, limit, child_env)
    receipt = {
        "backend": args.backend,
        "producer_sha256": owner.digest(Path(__file__)), "stage": args.stage, "ort_commit": lock["ort_commit"],
        "baseline_sha256": owner.digest(args.base_env), "provider_lock_sha256": owner.digest(LOCK),
        "toolchain": original["toolchain"], "command": command, "runner": runner,
        "elapsed_seconds": time.monotonic() - started, "result": result,
        "log_sha256": owner.digest(log),
    }
    build = output / "b/Release"
    for leaf in ("CMakeCache.txt", "build.ninja"):
        if (build / leaf).is_file():
            receipt[leaf + "_sha256"] = owner.digest(build / leaf)
    if owner.successful(result) and args.stage != "configure":
        receipt["native_outputs"] = [
            {"file": path.relative_to(build).as_posix(), "bytes": path.stat().st_size,
             "sha256": owner.digest(path)}
            for path in sorted(build.rglob("*")) if path.is_file()
            and path.suffix.casefold() in (".lib", ".dll")
        ]
    owner.write_json(output / (stage_label + ".json"), receipt)
    print(json.dumps({"log": str(log), "elapsed_seconds": receipt["elapsed_seconds"], "result": result}))
    return 0 if owner.successful(result) else 1


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (OSError, ValueError) as error:
        print(f"Provider preparation refused: {error}", file=sys.stderr)
        raise SystemExit(1)
