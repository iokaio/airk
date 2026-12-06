# SPDX-License-Identifier: Apache-2.0
"""Prepare the two Linux ORT CUDA provider images from authenticated inputs."""

import argparse
import importlib.util
import json
import os
from pathlib import Path, PurePosixPath
import re
import shlex
import shutil
import stat
import subprocess
import tarfile
import time

HERE = Path(__file__).resolve().parent
SCRIPTS = HERE.parent
LOCK = HERE / "linux-provider-lock.json"
STATIC_LOCK = SCRIPTS / "static-onnx-runtime-lock.json"
TARGET = "x86_64-unknown-linux-gnu"
CUDA_PROVIDER = "libonnxruntime_providers_cuda.so"
SHARED_PROVIDER = "libonnxruntime_providers_shared.so"
TARGETS = (SHARED_PROVIDER, CUDA_PROVIDER)


def load_projection():
    spec = importlib.util.spec_from_file_location("airk_linux_core_projection", HERE / "linux_core_projection.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def owner():
    path = SCRIPTS / "provision-static-onnx-runtime.py"
    spec = importlib.util.spec_from_file_location("airk_static_ort", path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def owned(path):
    mode = path.lstat()
    if mode.st_uid != os.getuid() or mode.st_mode & 0o022 or path.resolve(strict=True) != path:
        raise ValueError(f"path is linked or has an unexpected owner or access mode: {path}")
    if any(name.startswith("system.posix_acl_") for name in os.listxattr(path)):
        raise ValueError(f"path has an unexpected access policy: {path}")
    return path


def audit(directory):
    for path in directory.rglob("*"):
        entry = path.lstat()
        if entry.st_uid != os.getuid():
            raise ValueError(f"output owner differs: {path}")
        if stat.S_ISLNK(entry.st_mode):
            if not path.resolve(strict=True).is_relative_to(directory):
                raise ValueError(f"link leaves the build tree: {path}")
        else:
            owned(path)


def artifact(core, path):
    owned(path)
    return {"file": path.name, "bytes": path.stat().st_size, "sha256": core.digest(path)}


def verify_locked_file(core, directory, row):
    path = owned(directory / row["file"])
    pin = artifact(core, path)
    if not path.is_file() or pin["bytes"] != row["bytes"] or pin["sha256"] != row["sha256"]:
        raise ValueError(f"unexpected archive identity: {path}")
    return path


def stage_vendor(core, lock, archives, output):
    output.mkdir()
    pending_links = []
    for row in lock["cuda"]["archives"]:
        archive = verify_locked_file(core, archives, row)
        prefix = archive.name.removesuffix(".tar.xz")
        component = prefix.split("-linux-x86_64-", 1)[0]
        root = output / ("cudnn" if component == "cudnn" else "cuda")
        root.mkdir(exist_ok=True)
        with tarfile.open(archive, mode="r:xz") as package:
            for item in package:
                name = PurePosixPath(item.name)
                if not name.parts or name.parts[0] != prefix or ".." in name.parts:
                    raise ValueError(f"unexpected NVIDIA archive member: {item.name}")
                relative = Path(*name.parts[1:])
                if relative == Path("."):
                    if not item.isdir():
                        raise ValueError("NVIDIA archive root is not a directory")
                    continue
                if len(relative.parts) == 1 and not item.isdir():
                    target = output / "notices" / component / relative
                else:
                    target = root / relative
                if item.isdir():
                    target.mkdir(parents=True, exist_ok=True)
                    continue
                target.parent.mkdir(parents=True, exist_ok=True)
                if item.issym():
                    link = PurePosixPath(item.linkname)
                    if link.is_absolute() or not (target.parent / link).resolve().is_relative_to(root):
                        raise ValueError(f"invalid archive link: {item.name}")
                    pending_links.append((target, link))
                elif item.isfile():
                    with package.extractfile(item) as data, target.open("xb") as stream:
                        shutil.copyfileobj(data, stream, 1 << 20)
                    target.chmod(0o700 if item.mode & 0o111 else 0o600)
                else:
                    raise ValueError(f"unexpected NVIDIA archive member type: {item.name}")
    for target, link in pending_links:
        target.symlink_to(link)
    for name in ("cuda", "cudnn"):
        root = output / name
        lib64 = root / "lib64"
        if not lib64.exists():
            lib64.symlink_to("lib")
    audit(output)


def stage_source(core, lock, baseline, archives, output):
    core.verify_source(baseline, TARGET)
    original = baseline / "downloads/source.tar.gz"
    core.verify_file(original, core.LOCK["source"])
    core.extract_source(original, output, core.LOCK["source"])
    mirror = output / "source/mirror"
    shutil.copytree(baseline / "source/mirror", mirror)
    for row in lock["dependencies"]:
        path = verify_locked_file(core, archives, row)
        destination = mirror / core.mirror_relative(row)
        destination.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(path, destination, follow_symlinks=False)
        owned(destination)
    return output / "source"


def toolchain(core, lock, args, vendor):
    sysroot = owned(args.sysroot)
    tools = {
        "cmake": args.cmake,
        "ninja": args.ninja,
        "gcc": sysroot / "usr/bin/x86_64-linux-gnu-gcc-13",
        "gxx": sysroot / "usr/bin/x86_64-linux-gnu-g++-13",
        "compiler": args.wrappers / "cc",
        "cxx": args.wrappers / "c++",
        "nvcc": vendor / "cuda/bin/nvcc",
    }
    pins = lock["toolchain"]
    for name, binary in tools.items():
        observed = artifact(core, binary)
        key = "wrapper" if name in {"compiler", "cxx"} else name
        if key in pins and observed["sha256"] != pins[key]["sha256"]:
            raise ValueError(f"{name} differs from the provider lock")
    records = {name: core.tool_record(binary) for name, binary in tools.items()}
    records["patch"] = core.tool_record(Path("/usr/bin/patch"))
    records["python"] = core.tool_record(Path("/usr/bin/python3.12"))
    return records


def environment(args, vendor, output):
    usr = args.sysroot / "usr"
    return {
        "PATH": ":".join(map(str, (vendor / "cuda/bin", args.wrappers, usr / "bin", "/usr/bin", "/bin"))),
        "LD_LIBRARY_PATH": str(usr / "lib/x86_64-linux-gnu"),
        "TMPDIR": str(output / "tmp"),
        "AIRK_LINUX_SYSROOT": str(args.sysroot),
        "LC_ALL": "C",
        "LANG": "C",
        "PYTHONDONTWRITEBYTECODE": "1",
        "CUDA_CACHE_DISABLE": "1",
    }


def configure_argv(core, lock, tools, output, vendor):
    argv = core.configure_argv(output, TARGET, tools)
    argv.remove("-Donnxruntime_USE_CUDA=OFF")
    cuda = vendor / "cuda"
    cudnn = vendor / "cudnn"
    flags = lock["cmake_flags"] | {
        "CMAKE_CUDA_COMPILER": str(cuda / "bin/nvcc"),
        "CMAKE_CUDA_HOST_COMPILER": tools["cxx"]["path"],
        "onnxruntime_CUDA_HOME": str(cuda),
        "CUDAToolkit_ROOT": str(cuda),
        "onnxruntime_CUDNN_HOME": str(cudnn),
        "CUDNN_PATH": str(cudnn),
    }
    argv.extend(f"-D{name}={value}" for name, value in flags.items())
    return argv


def run(core, output, name, command, env, seconds, *, cwd=None):
    receipt = core.run_owned(command, cwd or output, output / f"{name}.log", seconds, env)
    core.write_json(output / f"{name}.json", receipt)
    if not core.successful(receipt):
        raise ValueError(f"{name} failed, see its private receipt and log")
    return receipt


def dynamic_symbols(path, *, undefined):
    symbols = subprocess.check_output(
        ["/usr/bin/readelf", "--dyn-syms", "--wide", str(path)], text=True, timeout=10,
    )
    table = (line.split() for line in symbols.splitlines())
    return {row[7] for row in table if len(row) >= 8 and (row[6] == "UND") == undefined}


def elf(core, path, symbol_name):
    header = subprocess.check_output(["/usr/bin/readelf", "-h", str(path)], text=True, timeout=10)
    if "ELF64" not in header or "Advanced Micro Devices X86-64" not in header:
        raise ValueError(f"wrong ELF architecture: {path}")
    dynamic = subprocess.check_output(["/usr/bin/readelf", "-d", str(path)], text=True, timeout=10)
    tags = re.findall(r"\(([^)]+)\).*?\[([^]]+)\]", dynamic)
    sonames = [value for tag, value in tags if tag == "SONAME"]
    needed = [value for tag, value in tags if tag == "NEEDED"]
    if (sonames != [path.name] or re.search(r"\((?:RPATH|RUNPATH)\)", dynamic)
            or any("/" in library or library.startswith("libonnxruntime.so") for library in needed)):
        raise ValueError(f"invalid provider ELF dynamic metadata: {path}")
    exports = {name.split("@", 1)[0] for name in dynamic_symbols(path, undefined=False)}
    if symbol_name not in exports:
        raise ValueError(f"provider API symbol missing: {path} {symbol_name}")
    return artifact(core, path) | {"soname": sonames[0], "needed": sorted(needed), "export": symbol_name}


def seal(core, lock, output, build, tools, env):
    raw = core.read_json(output / "providers.json")
    raw_outputs = [
        elf(core, build / SHARED_PROVIDER, "Provider_SetHost"),
        elf(core, build / CUDA_PROVIDER, "GetProvider"),
    ]
    if raw["tools"] != tools or raw["outputs"] != raw_outputs:
        raise ValueError("raw provider build receipt differs")

    generated = subprocess.check_output(
        [tools["ninja"]["path"], "-C", str(build), "-t", "commands", CUDA_PROVIDER],
        text=True, env=env, timeout=30,
    )
    words = shlex.split(generated.splitlines()[-1])
    if words[:3] != [":", "&&", tools["cxx"]["path"]] or words[-2:] != ["&&", ":"]:
        raise ValueError("unexpected CMake CUDA provider link command")
    original = words[2:-2]
    output_index = original.index("-o") + 1
    if original[output_index] != CUDA_PROVIDER or original.count("-o") != 1:
        raise ValueError("CUDA provider link output differs")
    omitted = [str(output / "vendor/cuda/lib/libculibos.a"), "-lcudadevrt"]
    if lock["excluded_vendor_static_libraries"] != ["libculibos.a", "libcudadevrt.a"]:
        raise ValueError("unexpected static vendor exclusion")
    if any(original.count(argument) != 1 for argument in omitted):
        raise ValueError("CUDA support archive linker arguments differ")
    excluded = set(omitted)
    command = [
        argument for argument in original
        if argument not in excluded and not argument.startswith("-Wl,--dependency-file=")
    ]
    if any(
        ("/vendor/" in argument and argument.endswith(".a"))
        or (argument.startswith("-l") and ("_static" in argument or "culibos" in argument or argument.endswith(".a")))
        for argument in command
    ):
        raise ValueError("unexpected NVIDIA static link input")

    pairs = output / "provider-pair"
    pairs.mkdir()
    owned(pairs)
    shutil.copyfile(build / SHARED_PROVIDER, pairs / SHARED_PROVIDER)
    command[command.index("-o") + 1] = str(pairs / CUDA_PROVIDER)
    result = run(core, output, "seal", command, env, 300, cwd=build)
    outputs = [
        elf(core, pairs / SHARED_PROVIDER, "Provider_SetHost"),
        elf(core, pairs / CUDA_PROVIDER, "GetProvider"),
    ]
    if dynamic_symbols(build / CUDA_PROVIDER, undefined=True) != dynamic_symbols(pairs / CUDA_PROVIDER, undefined=True):
        raise ValueError("excluding static archives changed undefined dynamic symbols")
    if lock["outputs"] and lock["outputs"] != outputs:
        raise ValueError("sealed provider output differs from the committed identity")
    core.write_json(output / "sealed-providers.json", {
        "ort": lock["ort"], "tools": tools, "raw_outputs": raw_outputs,
        "excluded_vendor_static_libraries": lock["excluded_vendor_static_libraries"],
        "outputs": outputs, "link": command, "result": result,
    })


def widen(core, lock, output, config, env, tools, cache, ninja):
    """Reconfigure a projected core graph for the lock's provider architectures and patch provider loaders.

    CUDA architectures do not enter the C++ core objects, so the core and the
    providers then finish in one graph.
    """
    previous = output / "frozen.json"
    kept = output / "frozen-core.json"
    if not (output / "core-projection.json").is_file() or kept.exists():
        raise ValueError("widen needs a projected core source and runs once")
    if core.read_json(previous)["command"] == config:
        raise ValueError("lock recipe did not change; nothing to widen")
    previous.rename(kept)
    result = run(core, output, "reconfigure", config, env, 600)
    core.verify_cmake_cache(cache, config)
    core.write_json(output / "provider-projection.json", load_projection().project_provider(output / "source"))
    audit(output)
    core.write_json(previous, {
        "command": config, "result": result, "tools": tools, "recipe": lock["cmake_flags"],
        "ninja": core.digest(ninja), "cache": core.digest(cache),
    })


def static_core(core, lock, output, build, tools, env, command):
    """Build and aggregate the same ORT configuration that made the provider."""
    ag = core.load_script("static-onnx-aggregate.py")
    projection = load_projection()
    receipt = output / "core-projection.json"
    if receipt.exists():
        # Resume an interrupted core stage only over the exact projected source.
        projected = core.read_json(receipt)
        observed = {name: core.digest(output / "source" / name) for name in projected["projected"]}
        if observed != projected["projected"]:
            raise ValueError("projected core source changed since its receipt")
    else:
        projected = projection.project_core(output / "source")
        core.write_json(receipt, projected)
    ninja = build / "build.ninja"
    graph_sha256 = core.digest(ninja)
    targets = ag.runtime_closure(ninja.read_text(), core.STATIC_COMPONENTS, False, core.relative_name)
    vendor_prefixes = ("libcuda", "libcublas", "libcufft", "libcurand", "libnvrtc", "libnvJitLink", "libculibos")
    if any(Path(target).name.startswith(vendor_prefixes) for target in targets):
        raise ValueError("a NVIDIA archive entered the static ORT core closure")
    result = run(core, output, "core-components", command + targets, env, 10800)
    if core.digest(ninja) != graph_sha256:
        raise ValueError("static core build regenerated the frozen graph")

    archives = []
    for name in targets:
        path = core.child(build, name)
        row = artifact(core, path)
        with path.open("rb") as file:
            if file.read(8) != b"!<arch>\n":
                raise ValueError(f"static ORT input is not an archive: {path}")
        archives.append(row | {"path": path.relative_to(output).as_posix()})
    aggregate = output / "aggregate"
    if aggregate.exists() and any(aggregate.iterdir()):
        raise ValueError("static core aggregate output is not empty")
    aggregate.mkdir(exist_ok=True)
    owned(aggregate)
    request = ag.invocation(output, TARGET, {}, {"inputs": archives}, core)
    argv, response = request["argv"], request["response"]
    with response.open("x") as file:
        file.write(request["text"])
    archive_result = run(core, output, "core-aggregate", argv, env, 300)
    library = aggregate / "libonnxruntime.a"
    native = ag.output_row(output, TARGET, core)
    symbols = subprocess.check_output(["/usr/bin/nm", "-g", "--defined-only", str(library)], text=True, timeout=45)
    if not re.search(r"(?m)^[0-9a-f]+ T OrtGetApiBase$", symbols):
        raise ValueError("aggregated static core lacks OrtGetApiBase")
    exported = projection.exported(library)
    if exported != sorted(projection.SYMBOLS):
        raise ValueError(f"aggregated static core lacks protected-loader exports: {exported}")
    core.write_json(output / "static-core.json", {
        "ort": lock["ort"], "target": TARGET, "tools": tools, "ninja_sha256": graph_sha256,
        "inputs": archives, "build": result, "aggregate": archive_result, "library": native,
        "projection": projected, "symbols": exported,
        "environment": {
            "LIBONNXRUNTIME_NO_PKG_CONFIG": "1",
            "ORT_SKIP_DOWNLOAD": "1",
            "ORT_PREFER_DYNAMIC_LINK": "0",
            "ORT_LIB_PROFILE": "Release",
            "ORT_LIB_LOCATION": str(aggregate),
        },
    })


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("stage", choices=("configure", "sample", "build", "seal", "core", "widen"))
    for arg in ("baseline", "archives", "output", "cmake", "ninja", "sysroot", "wrappers"):
        parser.add_argument(f"--{arg}", required=True, type=Path)
    parser.add_argument("--attempt", default="")
    parser.add_argument("--jobs", type=int, default=2, choices=range(1, 17),
                        help="Ninja workers; the shared-workstation limit is 16")
    args = parser.parse_args()
    if args.attempt and (args.stage != "sample" or not re.fullmatch(r"[a-z0-9][a-z0-9-]{0,31}", args.attempt)):
        parser.error("sample attempt must be a short lowercase label")
    os.umask(0o077)
    if os.getuid() == 0 or os.getuid() != os.geteuid():
        raise ValueError("same non-root build owner required")
    core = owner()
    lock = core.read_json(LOCK)
    if (lock["schema"] != 1 or core.host_target() != TARGET or lock["target"] != TARGET
            or lock["ort"]["version"] != core.VERSION
            or lock["ort"]["commit"] != core.COMMIT or lock["ort"]["archive"] != core.LOCK["source"]["sha256"]
            or lock["ort"]["static_lock_sha256"] != core.digest(STATIC_LOCK)):
        raise ValueError("static ORT source identity differs")
    output = args.output
    if args.stage == "configure":
        owned(output.parent)
        output.mkdir()
        owned(output)
        (output / "tmp").mkdir()
        stage_vendor(core, lock, owned(args.archives), output / "vendor")
        stage_source(core, lock, owned(args.baseline), args.archives, output)
    else:
        owned(output)
    vendor = owned(output / "vendor")
    tools = toolchain(core, lock, args, vendor)
    env = environment(args, vendor, output)
    config = configure_argv(core, lock, tools, output, vendor)
    build = output / "b/Release"
    ninja = build / "build.ninja"
    cache = build / "CMakeCache.txt"
    if args.stage == "configure":
        result = run(core, output, "configure", config, env, 180)
        core.verify_cmake_cache(cache, config)
        audit(output)
        core.write_json(output / "frozen.json", {
            "command": config, "result": result, "tools": tools, "recipe": lock["cmake_flags"],
            "ninja": core.digest(ninja), "cache": core.digest(cache),
        })
        return
    if args.stage == "widen":
        widen(core, lock, output, config, env, tools, cache, ninja)
        return
    proof = core.read_json(output / "frozen.json")
    if (proof["command"] != config or proof["tools"] != tools or proof["recipe"] != lock["cmake_flags"]
            or proof["ninja"] != core.digest(ninja) or proof["cache"] != core.digest(cache)):
        raise ValueError("configured provider inputs changed")
    if args.stage == "seal":
        seal(core, lock, output, build, tools, env)
        return
    command = [tools["ninja"]["path"], "-C", str(build), f"-j{args.jobs}"]
    if args.stage == "core":
        static_core(core, lock, output, build, tools, env, command)
        return
    if args.stage == "sample":
        candidates = re.findall(r"^build (\S+/math/binary_elementwise_ops_impl\.cu\.o):", ninja.read_text(), re.MULTILINE)
        if len(candidates) != 1:
            raise ValueError("expected one representative CUDA kernel object")
        label = "sample-" + args.attempt if args.attempt else "sample"
        run(core, output, label, command + [SHARED_PROVIDER, candidates[0]], env, 600)
        return
    start = time.monotonic()
    result = run(core, output, "build", command + list(TARGETS), env, 10800)
    if core.digest(ninja) != proof["ninja"] or core.digest(cache) != proof["cache"]:
        raise ValueError("provider build regenerated its frozen graph")
    audit(output)
    outputs = [elf(core, build / SHARED_PROVIDER, "Provider_SetHost"),
               elf(core, build / CUDA_PROVIDER, "GetProvider")]
    core.write_json(output / "providers.json", {
        "ort": lock["ort"], "configure": config, "tools": tools, "command": command + list(TARGETS),
        "outputs": outputs, "elapsed_seconds": time.monotonic() - start, "result": result,
    })


if __name__ == "__main__":
    main()
