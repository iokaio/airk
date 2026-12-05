# SPDX-License-Identifier: Apache-2.0
"""Verify held Linux CUDA provider package receipts and file pins."""
from contextlib import ExitStack
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import stat

BUILD = Path("/home/tyler/airk-builds/arbiter-final-linux-r1")
UID = 1000
HOST = 8 << 30
NS = 1_000_000_000
PREFIX = "inference_engine::pool::arbiter::qualification::software_v2::cuda_qualification::"
REQUEST = PREFIX + "emit_cuda_component_probe_request"
PROJECT = PREFIX + "emit_cuda_runtime_package_projection_from_held_native_closure"
MANIFEST = "airk-cuda-runtime.json"
PRODUCER_SHA256 = "9eac7c176da5bd0bd60c0f665e9b91be0297b073619302ff4eabf6bfe2da0211"
PROCESS_GUARD_SHA256 = "38f85f8d07a3c1331f290e3ac883eae865b5ef80d3c3974261d512bdf24a3a23"


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def identity():
    require(platform.system() == "Linux" and platform.machine() == "x86_64"
            and os.getresuid() == (UID, UID, UID) and os.getresgid() == (UID, UID, UID),
            "verified Ubuntu human identity required")


def checked_path(path, directory=False):
    path = Path(path)
    require(path.is_absolute() and path == path.resolve(strict=True) and path.is_relative_to(BUILD),
            "canonical private Linux build path required")
    for item in [path, *path.parents]:
        if item == Path("/home"):
            break
        meta = item.lstat()
        is_dir = item != path or directory
        require(meta.st_uid == UID and not meta.st_mode & 0o022
                and (stat.S_ISDIR(meta.st_mode) if is_dir else stat.S_ISREG(meta.st_mode) and meta.st_nlink == 1),
                "incorrect private source owner, mode, or link")
    return path


def stamp(meta):
    return [meta.st_dev, meta.st_ino, meta.st_size, meta.st_ctime_ns, meta.st_mtime_ns]


def held(stack, path):
    path = checked_path(path)
    file = stack.enter_context(os.fdopen(os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_CLOEXEC), "rb"))
    initial = stamp(os.fstat(file.fileno()))
    require(initial == stamp(path.stat()), "held native path differs")
    return file, initial


def byte_pin(path, file, initial, deadline=None):
    file.seek(0)
    hasher = hashlib.sha256()
    while data := file.read(1 << 20):
        hasher.update(data)
        if deadline is not None:
            require(time.monotonic_ns() < deadline, "original projection deadline expired")
    require(initial == stamp(os.fstat(file.fileno())) == stamp(path.lstat()), "held native bytes changed")
    file.seek(0)
    return {"path": str(path), "bytes": initial[2], "sha256": hasher.hexdigest()}


def pin(path, deadline=None):
    path = checked_path(path)
    with ExitStack() as stack:
        file, initial = held(stack, path)
        return byte_pin(path, file, initial, deadline)


def document(path, expected, limit=1 << 20):
    path = checked_path(path)
    with ExitStack() as stack:
        file, initial = held(stack, path)
        require(0 < initial[2] <= limit, "metadata outside bound")
        data = file.read()
        require(hashlib.sha256(data).hexdigest() == expected and stamp(path.stat()) == initial
                and stamp(os.fstat(file.fileno())) == initial, "metadata identity differs")
        return json.loads(data)


def verify_pin(row, limit=None):
    require(isinstance(row, dict) and set(row) == {"path", "bytes", "sha256"}
            and type(row["bytes"]) is int and (limit is None or row["bytes"] <= limit),
            "expected original bounded byte pin")
    require(pin(row["path"]) == row, "original retained bytes differ")
    return Path(row["path"])


def image_proof(path, expected, image):
    proof = document(path, expected)
    require(proof["success"] is True and proof["target"] == "x86_64-unknown-linux-gnu"
            and proof["command"] and all(re.fullmatch("[0-9a-f]{64}", proof[k])
                                        for k in ("static_core_build", "aggregate_static_sha256", "manifest_sha256")),
            "checked native Linux image build proof required")
    verify_pin(proof["image"])
    require((proof["image"]["bytes"], proof["image"]["sha256"]) == (image["bytes"], image["sha256"]),
            "staged image differs from actual native build")
    return proof


def resource_pin(row):
    return {"path": row["path"], "sha256": row["sha256"]}


def projection_rows(projected, root, descriptor, image, static_core, deadline=None):
    require(projected["schema"] == "airk.native.cuda-package-projection/1" and projected["activation"] is False
            and projected["qualification"] is False and projected["static_core_build"] == static_core,
            "original native product metadata/static core differs")
    expected_descriptor = {"name": MANIFEST, "bytes": descriptor["bytes"], "sha256": descriptor["sha256"]}
    require(projected["descriptor"] == expected_descriptor, "native projection descriptor differs")
    files = {}
    for row in projected["files"]:
        name = row["name"]
        require(isinstance(name, str) and name and name not in (".", "..", Path(image["path"]).name)
                and "/" not in name and "\\" not in name and name not in files, "invalid product filename")
        actual = pin(root / name, deadline)
        require(row == {"name": name, "bytes": actual["bytes"], "sha256": actual["sha256"]},
                "held package file differs from genuine native projection")
        files[name] = actual["sha256"]
    require(files.get(MANIFEST) == descriptor["sha256"]
            and set(files) | {Path(image["path"]).name} == {p.name for p in root.iterdir()},
            "runtime root is incomplete or contains unobserved files")
    return files


def verify_execution(receipt_path, receipt_sha, projection_path, projection_sha):
    identity()
    receipt = pin(receipt_path)
    require(receipt["sha256"] == receipt_sha, "native process evidence differs")
    value = document(receipt_path, receipt_sha)
    require(value["schema"] == "airk.private.linux-cuda-native-product-projection-execution/1"
            and value["uid"] == UID and value["parent_pid"] > 0
            and value["script_sha256"] == PRODUCER_SHA256
            and value["process_guard_sha256"] == PROCESS_GUARD_SHA256,
            "unrecognized Linux projection producer")
    image = verify_pin(value["image"])
    proof = value["image_build_proof"]
    verify_pin(proof)
    build = image_proof(proof["path"], proof["sha256"], value["image"])
    root = checked_path(image.parent, True)
    descriptor = verify_pin(value["descriptor"], 128 << 10)
    projected = verify_pin(value["projection"], 1 << 20)
    emission = verify_pin(value["emission"], 1 << 20)
    request = verify_pin(value["request"], 1 << 20)
    require(descriptor == root / MANIFEST and projected == Path(projection_path) and
            value["projection"]["sha256"] == projection_sha and emission == projected.with_suffix(".receipt.json")
            and Path(receipt_path).parent == request.parent == projected.parent
            and not projected.parent.is_relative_to(root), "original projection paths differ")
    lo = value["start_monotonic_ns"]
    hi = value["finish_monotonic_ns"]
    require(0 < lo < hi < value["deadline_ns"] == lo + 120 * NS, "native deadline evidence differs")
    last = lo
    for key, selector in (("request_process", REQUEST), ("projection_process", PROJECT)):
        proc = value[key]
        expected_argv = [str(image), "--exact", selector, "--ignored", "--nocapture", "--test-threads=1"]
        require(proc["argv"] == expected_argv and proc["pid"] == proc["pgid"] > 0
                and proc["uid"] == [UID] * 4 and proc["parent_pid"] == value["parent_pid"]
                and proc["exit_code"] == 0 and proc["reaped_by_pidfd"] is True and proc["no_new_privs"] == 1
                and proc["pre_exec_seccomp"] == 2 and proc["address_space_limit_bytes"] == HOST
                and proc["image_stat"] == stamp(image.stat()) and last <= proc["start_monotonic_ns"]
                < proc["finish_monotonic_ns"] <= hi, "native child custody evidence differs")
        log = verify_pin(proc["log"], 1 << 20)
        expected_log = request.parent / ("request.log" if selector == REQUEST else "projection.log")
        require(log == expected_log and f"test {selector} ... ok" in log.read_text(), "native selector log differs")
        last = proc["finish_monotonic_ns"]
    req = document(request, value["request"]["sha256"])
    require(req["kind"] == "package_projection" and req["directory"] == str(root)
            and req["descriptor"] == resource_pin(value["descriptor"]) and req["deadline_ms"] == 120000,
            "original Rust-emitted request differs")
    witness = document(emission, value["emission"]["sha256"])
    require(witness["schema"] == "airk.private.cuda-runtime-package-projection-emission/1"
            and witness["input"] == resource_pin(value["request"]) and witness["descriptor"] == req["descriptor"]
            and witness["projection"] == resource_pin(value["projection"])
            and witness["pid"] == value["projection_process"]["pid"] and witness["execution_user"] == str(UID)
            and 0 < witness["elapsed_us"] < 120_000_000 and witness["forward_count_observed"] is None
            and all(witness[k] is False for k in ("model_requests_dispatched", "runtime_admission_dispatched",
                                                   "activation", "qualification")), "native projection witness differs")
    body = document(projected, projection_sha)
    files = projection_rows(body, root, value["descriptor"], value["image"], build["static_core_build"])
    require(pin(receipt_path) == receipt and pin(projected) == value["projection"], "projection evidence changed")
    return {"runtime_root": root, "descriptor": body["descriptor"], "projection": value["projection"],
            "files": files, "execution": receipt}
