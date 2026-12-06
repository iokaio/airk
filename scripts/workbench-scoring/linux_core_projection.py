# SPDX-License-Identifier: Apache-2.0
"""Project AIRK's protected-loader exports into the pinned Linux ORT 1.30.0 core source.

The Linux CUDA loader (crates/airk-retrieval/src/cuda/linux.rs) requires four
symbols in the service's static ORT core. This owner applies the reviewed
final-placement, initialized-public-API and final-graph collector patches,
switches their export guards from Windows to Linux x86-64, scopes provider
lookup in the POSIX Env to already-mapped images and adds the sealed-memfd
bootstrap from ``ort_bootstrap_linux.inc``. Every edit is anchored and the
original and projected digests are pinned, so a different source refuses.
"""
import hashlib
from pathlib import Path
import subprocess

HERE = Path(__file__).resolve().parent
RUNTIME = HERE.parent / "cuda-static-runtime"
PATCHES = (
    ("final-placement", RUNTIME / "build/r8/final-placement.patch"),
    ("initialized-public-api", RUNTIME / "build/r12/initialized-public-api.patch"),
    ("final-graph", RUNTIME / "final-graph-metadata/collector.patch"),
)
BOOTSTRAP = HERE / "ort_bootstrap_linux.inc"
C_API = "onnxruntime/core/session/onnxruntime_c_api.cc"
ENV = "onnxruntime/core/platform/posix/env.cc"
# ORT f2c39fe2f838cf35ce7da92824f5a5e3ee6e88a7 originals and the reviewed patched collector.
ORIGINAL = {
    C_API: "5ba4ae260bafb56a32bf697c970ae0fb19cc311da9dbb7ab2630d759b475d425",
    ENV: "d6d14ff3252f2a53916e3ec0b1deeacaa2399dc43ec2ff1fce4e718438556039",
}
PATCHED_COLLECTOR = "db00479a06d0a1e8fadf4cc834ffe5a6da0b745ee2820b06a0821fb1dbeca97b"
BOOTSTRAP_SHA256 = "51d30d5fd4ccfdaf68d91dee0edec4e6694d248337239589750b30e18c91999c"
SYMBOLS = ("OrtGetApiBase", "airk_ort_bootstrap_linux_cuda_v1", "airk_ort_collect_final_placement_v1",
           "airk_ort_collect_final_graph_metadata_v1")
DLOPEN = b"*handle = dlopen(library_filename.c_str(), RTLD_NOW | (global_symbols ? RTLD_GLOBAL : RTLD_LOCAL));"
SCOPED = (b'const auto name = std::filesystem::path(library_filename).filename().string();\n'
          b'    const bool provider = name == "libonnxruntime_providers_cuda.so" || '
          b'name == "libonnxruntime_providers_shared.so";\n'
          b'    *handle = dlopen(provider ? name.c_str() : library_filename.c_str(), RTLD_NOW | '
          b'(provider ? RTLD_NOLOAD : 0) | (global_symbols ? RTLD_GLOBAL : RTLD_LOCAL));')
SCOPED_DLOPEN = (b"    *handle = dlopen(provider ? name.c_str() : library_filename.c_str(), RTLD_NOW | "
                 b"(provider ? RTLD_NOLOAD : 0) | (global_symbols ? RTLD_GLOBAL : RTLD_LOCAL));")
BOOTSTRAP_DLOPEN = b"""    auto* window = airk_cuda_bootstrap;
    const bool first_cuda = name == "libonnxruntime_providers_cuda.so" && window && !window->mapped;
    const char* path = first_cuda ? window->path : (provider ? name.c_str() : library_filename.c_str());
    const int mode = RTLD_NOW | ((provider && !first_cuda) ? RTLD_NOLOAD : 0) | (global_symbols ? RTLD_GLOBAL : RTLD_LOCAL);
    *handle = dlopen(path, mode);
    if (first_cuda && *handle) window->mapped = true;"""
# Provider-side loaders: resolve only libraries the protected loader already mapped.
PROVIDER_LOADERS = (("onnxruntime/core/providers/cuda/cudnn_loader.cc", "libcudnn.so.9"),
                    ("onnxruntime/core/providers/cuda/cufft_loader.cc", "libcufft.so.11"))


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def exact(data, before, after, count=1):
    if data.count(before) != count:
        raise ValueError("ORT source anchor differs: " + before[:60].decode(errors="replace"))
    return data.replace(before, after)


def linux_exports(data):
    for anchor in (b"using AirkOrtPlacementCallbackV1", b"struct AirkOrtGraphRecordV1"):
        start = b"#if defined(_WIN32)\n" + anchor
        if data.count(start) != 1:
            raise ValueError("collector guard differs")
        begin = data.index(start)
        finish = data.index(b"#endif  // defined(_WIN32)", begin)
        block = data[begin:finish].replace(b"#if defined(_WIN32)", b"#if defined(__linux__) && defined(__x86_64__)", 1)
        block = block.replace(b"__cdecl", b"").replace(b"__declspec(dllexport)",
                                                         b'__attribute__((visibility("default")))')
        data = data[:begin] + block + data[finish:]
    return data


def project_env(data, body):
    namespace = b"namespace onnxruntime {"
    data = exact(data, DLOPEN, SCOPED)
    if data.count(namespace) != 1 or body in data:
        raise ValueError("unexpected Linux Env bootstrap anchor")
    return exact(data.replace(namespace, body + b"\n\n" + namespace), SCOPED_DLOPEN, BOOTSTRAP_DLOPEN)


def project_core(source):
    """Patch the extracted ORT source tree in place and return the digest receipt."""
    source = Path(source)
    observed = {name: sha256((source / name).read_bytes()) for name in ORIGINAL}
    if observed != ORIGINAL:
        raise ValueError("ORT core source is not the pinned original: " + repr(observed))
    body = BOOTSTRAP.read_bytes().replace(b"\r\n", b"\n")
    if sha256(body) != BOOTSTRAP_SHA256:
        raise ValueError("Linux bootstrap source differs from its pin")
    pins = {}
    for label, patch in PATCHES:
        raw = patch.read_bytes().replace(b"\r\n", b"\n")
        pins[label] = sha256(raw)
        subprocess.run(["/usr/bin/patch", "--batch", "--fuzz=0", "--forward", "-p1"], input=raw, cwd=source,
                       stdout=subprocess.PIPE, stderr=subprocess.STDOUT, check=True, timeout=30)
    api = source / C_API
    if sha256(api.read_bytes()) != PATCHED_COLLECTOR:
        raise ValueError("reviewed static collector source did not reproduce")
    api.write_bytes(linux_exports(api.read_bytes()))
    env = source / ENV
    env.write_bytes(project_env(env.read_bytes(), body))
    return {"original": ORIGINAL, "patches": pins, "bootstrap_sha256": BOOTSTRAP_SHA256,
            "projected": {name: sha256((source / name).read_bytes()) for name in ORIGINAL}}


def project_provider(source):
    """Restrict provider-side cuDNN/cuFFT lookups to already-mapped images (provider rebuilds only)."""
    source = Path(source)
    result = {}
    for name, soname in PROVIDER_LOADERS:
        path = source / name
        path.write_bytes(exact(path.read_bytes(), b"dlopen(candidate.c_str(), RTLD_NOW | RTLD_LOCAL)",
                               f'dlopen("{soname}", RTLD_NOW | RTLD_NOLOAD | RTLD_LOCAL)'.encode()))
        result[name] = sha256(path.read_bytes())
    return result


def exported(library):
    """Return the four required symbols the aggregate defines as global functions."""
    text = subprocess.check_output(["/usr/bin/nm", "-g", "--defined-only", str(library)], text=True, timeout=120)
    found = {line.split()[-1] for line in text.splitlines() if len(line.split()) == 3 and line.split()[1] == "T"}
    return sorted(found & set(SYMBOLS))
