# SPDX-License-Identifier: Apache-2.0
"""Exercise a packaged scorer on macOS using a disposable managed runtime.

With --expect-route metal, the journey also proves the Core ML route and its
settings-driven CPU fallback with the typed reason.
"""

import argparse
import hashlib
import importlib.util
import json
import math
import os
from pathlib import Path
import sys
import time


def load_clients(source):
    scripts = source / "scripts"
    # Match direct execution of the client fixture, whose siblings import one another.
    sys.path.insert(0, str(scripts))
    script = scripts / "check-service-clients.py"
    spec = importlib.util.spec_from_file_location("airk_mac_private_clients", script)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def retain(out, name, value):
    with (out / name).open("x", encoding="utf-8") as output:
        json.dump(value, output, indent=2)
        output.write("\n")


def private_parent(path, uid):
    resolved = path.resolve(strict=True)
    if (path != resolved or not path.is_dir() or path.stat().st_uid != uid
            or path.stat().st_mode & 0o077):
        raise ValueError("Use an unaliased, private, same-user evidence parent")
    return resolved


def run(clients, runtime, out, expect_route="cpu"):
    with clients.owned_client_fixture() as temporary:
        root = Path(temporary)
        source = root / "source"
        source.mkdir()
        data = root / "data"
        data.mkdir()
        sources = {
            source / "air.md": "Polar station sensors capture daily air temperature above the ice.\n",
            source / "ocean.md": "Polar ocean researchers measure water temperature below the ice.\n",
            source / "radio.md": "A polar radio station uses spare temperature probes for maintenance.\n",
        }
        for path, contents in sources.items():
            path.write_text(contents, encoding="utf-8")
        sentinel = root / "preserve.txt"
        sentinel.write_bytes(b"Preserve fixture data through native runtime uninstall.\n")
        preserved = {path: hashlib.sha256(path.read_bytes()).hexdigest() for path in [*sources, sentinel]}
        fixture = clients.Fixture(runtime, root, preserve_pair_metadata=True)
        name = "polar-source"
        try:
            with fixture:
                retain(out, "start.json", json.loads((root / "managed-start.json").read_bytes()))
                fixture.register(name, source, data)
                retain(out, "index.json", fixture.job(name, "index"))
                started = time.monotonic()
                raw = fixture.run(*fixture.open_service(), "--output", "json", "search", *fixture.open_selector(name),
                                  "--mode", "lexical", "--limit", "3", "polar temperature", check=False)
                retain(out, "search.json", {"seconds": time.monotonic() - started, "exit": raw.returncode,
                                            "stdout": raw.stdout, "stderr": raw.stderr})
                if raw.returncode:
                    raise RuntimeError("Native search failed. See search.json.")
                result = json.loads(raw.stdout)
                scoring = result["_meta"]["airk.workbench.search-scoring/1"]
                ranked = scoring.get("scored", [])
                if (scoring["state"] != "scored" or scoring["availability"] != "verified"
                        or scoring["ordinary_count"] != 3 or len(ranked) != 3
                        or sorted(row["ordinary_rank"] for row in ranked) != [1, 2, 3]
                        or not all(math.isfinite(row["score"]) for row in ranked)):
                    raise ValueError("Native search did not return three verified scored positions")
                def scoring_status(name):
                    status = json.loads(fixture.run(*fixture.open_service(), "--output", "json",
                                                    "scoring", "status").stdout)
                    retain(out, name, status)
                    return status

                status = scoring_status("scoring-status.json")
                route = (status["active_route"] or {}).get("backend")
                if (status["verification"] != "verified" or status["search_enabled"] is not True
                        or route != expect_route):
                    raise ValueError(f"The active service reported {route}, not verified {expect_route} scoring")
                if expect_route == "metal":
                    if status.get("fallback_reason") is not None or status["active_route"]["vendor"] != "apple":
                        raise ValueError("The Core ML route reported a fallback reason or another vendor")
                    # Turn the GPU route off through the owner settings channel.
                    change = {"expected_revision": status["configuration_revision"], "section": "",
                              "changes": [{"key": "workbench.scoring.gpu", "value": False}],
                              "restore_all": False, "remove_section": False}
                    applied = fixture.run(*fixture.open_service(), "--output", "json", "settings", "apply",
                                          input=json.dumps(change))
                    retain(out, "gpu-off-apply.json", json.loads(applied.stdout))
                    raw = fixture.run(*fixture.open_service(), "--output", "json", "search",
                                      *fixture.open_selector(name), "--mode", "lexical", "--limit", "3",
                                      "polar temperature", check=False)
                    retain(out, "gpu-off-search.json", {"exit": raw.returncode, "stdout": raw.stdout,
                                                        "stderr": raw.stderr})
                    scored = json.loads(raw.stdout)["_meta"]["airk.workbench.search-scoring/1"]
                    off = scoring_status("gpu-off-status.json")
                    if (raw.returncode or scored["state"] != "scored"
                            or (off["active_route"] or {}).get("backend") != "cpu"
                            or off.get("fallback_reason") != "disabled_by_setting"):
                        raise ValueError("GPU off did not score on CPU with disabled_by_setting")
        finally:
            if fixture.managed_stop is not None:
                retain(out, "stop.json", fixture.managed_stop)
                # Uninstall uses the original tested service, which remains outside
                # the installed runtime it removes.
                service, _ = clients.paired_images(runtime)
                removal = fixture.execute([str(service), *clients.INTERIM_SELECTOR, "runtime", "uninstall",
                                           "--install-dir", str(fixture.install)])
                receipt = json.loads(removal.stdout)
                retain(out, "uninstall.json", receipt)
                if receipt.get("uninstalled") is not True or fixture.binary.exists():
                    raise RuntimeError("Native uninstall did not remove the managed fixture runtime")
                if any(hashlib.sha256(path.read_bytes()).hexdigest() != digest for path, digest in preserved.items()):
                    raise ValueError("The journey changed original source or fixture data")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source-root", type=Path, required=True)
    parser.add_argument("--runtime-dir", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--expect-route", choices=("cpu", "metal"), default="cpu")
    args = parser.parse_args()
    if sys.platform != "darwin" or os.geteuid() < 500 or Path("/dev/console").stat().st_uid != os.geteuid():
        raise ValueError("Run as the logged-in Mac user")
    import pwd

    os.umask(0o077)
    sys.dont_write_bytecode = True
    uid = os.geteuid()
    home = Path(pwd.getpwuid(uid).pw_dir).resolve(strict=True)
    pointer = home / "Library/Application Support/AIRK/install-pointer/current.json"
    if os.path.lexists(pointer):
        raise ValueError("Run the fixture on a Mac with no per-user AIRK install pointer")
    out = args.out.absolute()
    private_parent(out.parent, uid)
    if not out.is_relative_to(home):
        raise ValueError("The evidence must be inside the logged-in user's home")
    out.mkdir(mode=0o700)
    os.environ["AIRK_PRIVATE_CENSUS_BASE"] = str(out)
    clients = load_clients(args.source_root.resolve(strict=True))
    runtime = args.runtime_dir.resolve(strict=True)
    started = time.monotonic()
    try:
        run(clients, runtime, out, args.expect_route)
    finally:
        if os.path.lexists(pointer):
            raise RuntimeError("An unexpected per-user AIRK install pointer appeared")
    retain(out, "result.json", {"passed": True, "seconds": time.monotonic() - started,
                                 "uid": uid, "runtime": str(runtime), "install_pointer_absent": True})


if __name__ == "__main__":
    main()
