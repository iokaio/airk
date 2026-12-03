# SPDX-License-Identifier: Apache-2.0
"""Guard the Linux Workbench peer boundary against numeric start-tick proofs."""

from pathlib import Path
import re


ROOT = Path(__file__).resolve().parents[2]
PEER_SOURCE = "crates/airk-process/src/unix_peer.rs"
AUTHORITY_SOURCES = (
    PEER_SOURCE,
    "crates/airk-ipc/src/endpoint.rs",
    "crates/airk-ipc/src/control.rs",
    "crates/airk-ipc/src/workbench_recording/client.rs",
    "crates/airkctl/src/workbench/children/pipe.rs",
    "crates/airkctl/src/workbench/recording.rs",
    "crates/airkctl/src/workbench/host/browser.rs",
    "crates/airk-service/src/service_runtime.rs",
    "crates/airk-service/src/service_runtime/browser_workbench.rs",
    "crates/airk-service/src/service_runtime/recording.rs",
    "crates/airk-service/src/service_runtime/window_plane.rs",
    "crates/airk-service/src/workbench_records/recording_admission.rs",
)
LINUX_TICK = re.compile(
    r"\b(?:start(?:_?(?:time|ticks?))|procfs_birth)\b"
    r"|\b(?:fields\s*\[\s*19\s*\]|nth\s*\(\s*19\s*\))",
    re.IGNORECASE,
)
NUMERIC_REOPEN = re.compile(r"\b(?:SO_PEERCRED|pidfd_open)\b|/proc/[^\s]+/stat\b")


def main():
    for path in AUTHORITY_SOURCES:
        for number, line in enumerate((ROOT / path).read_text(encoding="utf-8").splitlines(), 1):
            if line.lstrip().startswith("//"):
                continue
            if LINUX_TICK.search(line):
                raise SystemExit(f"{path}:{number}: Linux start ticks are never peer evidence")
            if path != PEER_SOURCE and NUMERIC_REOPEN.search(line):
                raise SystemExit(f"{path}:{number}: perform Linux peer observation in airk-process")
    peer = (ROOT / PEER_SOURCE).read_text(encoding="utf-8")
    if not re.search(
        r'#\[cfg\(target_os = "macos"\)\]\s+pub fn birth\(', peer
    ):
        raise SystemExit(f"{PEER_SOURCE}: the creation-time accessor must be macOS-only")


if __name__ == "__main__":
    main()
