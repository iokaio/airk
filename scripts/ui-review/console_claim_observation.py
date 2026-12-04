# SPDX-License-Identifier: Apache-2.0
"""Delay a real post-claim observation in the test-owned I4 service until the broker releases the read."""
import json
import os
from pathlib import Path
import time

import psutil


def wait_for_event(path, matches, deadline):
    while time.monotonic() < deadline:
        if path.exists():
            rows = path.read_bytes().split(b"\n")[:-1]
            for row in reversed(rows):
                event = json.loads(row)
                if matches(event):
                    return event
        time.sleep(0.01)
    raise TimeoutError("The expected diagnostic observation did not arrive")


def hold_observation(child, installed, rendezvous, service_pid):
    client = psutil.Process(child.pid)
    image = Path(installed).resolve(strict=True)
    directory = rendezvous.resolve(strict=True)
    if (image.parent.name != "program" or image.parent.parent.name != "i4"
            or directory != image.parent.parent / "passage-observations"
            or client.ppid() != os.getpid() or not Path(client.exe()).samefile(image)):
        raise ValueError("Expected this driver's disposable foreground child")
    service = psutil.Process(service_pid)
    state = image.parent.parent / "state"
    args = service.cmdline()[1:]
    if (not Path(service.exe()).samefile(image.parent / "airksvc.exe")
            or "--fixture-i4-root" not in args or Path(args[args.index("--fixture-i4-root") + 1]).resolve() != directory.parent
            or "--runtime-dir" not in args or Path(args[args.index("--runtime-dir") + 1]).resolve() != state):
        raise ValueError("Expected the test owner's disposable service and verified private state")
    owners = [peer for peer in client.children() if Path(peer.exe()).samefile(image)
              and peer.cmdline()[1:] == ["workbench", "owner-stdio"]]
    if len(owners) != 1:
        raise ValueError("Expected one live disposable owner")
    owner_log = directory / f"admission-{owners[0].pid}.jsonl"
    client_log = directory / f"admission-{client.pid}.jsonl"
    deadline = time.monotonic() + 15
    held = wait_for_event(owner_log, lambda row: row["phase"] == "prepared" and row["send_anyway"]
                          and row["status"] == "workbench_admission_held", deadline)
    read = wait_for_event(client_log, lambda row: row["phase"] == "publication_read_started"
                          and row["epoch_us"] >= held["returned_epoch_us"], deadline)
    service.suspend()
    try:
        if any((row := json.loads(line))["phase"] == "publication_read" and row["epoch_us"] == read["epoch_us"]
               for line in client_log.read_bytes().split(b"\n")[:-1]):
            raise ValueError("The post-claim observation had already returned")
        finished = wait_for_event(client_log, lambda row: row["phase"] == "publication_read"
                                  and row["epoch_us"] == read["epoch_us"], deadline)
    finally:
        service.resume()
    (directory / "controlled-read.json").write_text(json.dumps({
        "click": held["click"], "held_us": held["returned_epoch_us"], "read_us": read["epoch_us"],
        "duration_us": finished["duration_us"],
    }), encoding="ascii")
