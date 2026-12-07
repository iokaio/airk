# SPDX-License-Identifier: Apache-2.0
"""Generate the shared "service starting" status cases (decision of 6 December 2026).

The rule under test: a scoped status read whose observation deadline expired
after it was dispatched on a connection reports the typed `service_starting`
status only when that connection's service incarnation reported its own
uptime and that uptime is below the five-minute startup window. A setup
deadline has no connection of its own, so it sends no probe and keeps its
refusal. An unknown uptime, an uptime at or above the window, and every typed
native refusal keep the existing refusal. A starting status never observes an
index: readiness is unknown and publication, files and chunks are null.

Every `expected` value below is written from that rule, independently of the
Rust builder (`airk_mcp::unified::service_starting`) and the TypeScript
headline (`packages/vscode/src/explorerStatus.ts`), which both consume it.

    python fixtures/wire/service_starting_status.py          # rewrite the JSON
    python fixtures/wire/service_starting_status.py --check  # exit 1 on drift
"""
import argparse
import json
from pathlib import Path
import sys

OUTPUT = Path(__file__).with_name("service_starting_status.json")
SCHEMA = "airk.wire-fixture.service-starting-status/1"
WINDOW_MS = 5 * 60 * 1000
MESSAGE = "The AIRK service is starting, so index readiness is not observed yet. Check status again shortly."
REFUSAL = {"observation": "scoped_status_timeout", "setup": "scoped_status_prepare_timeout"}


def starting(stage, uptime_ms):
    return {
        "outcome": "starting",
        "body": {
            "health": "unknown",
            "index_state": "unknown",
            "publication": None,
            "files": None,
            "chunks": None,
            "index_error": {
                "code": "service_starting",
                "stage": stage,
                "retryable": True,
                "message": MESSAGE,
                "warm_up": {"uptime_ms": uptime_ms, "startup_window_ms": WINDOW_MS},
            },
        },
        "headline": {"word": "starting…", "severity": "info"},
    }


def refused(stage):
    return {"outcome": "refused", "code": REFUSAL[stage]}


def young(stage, uptime_ms):
    # Setup never reached a connection of its own: no probe, refusal stands.
    return refused(stage) if stage == "setup" else starting(stage, uptime_ms)


def cases():
    for stage in ("setup", "observation"):
        yield {"name": f"{stage}-just-started", "stage": stage, "uptime_ms": 0,
               "expected": young(stage, 0)}
        yield {"name": f"{stage}-model-warm-up", "stage": stage, "uptime_ms": 78_000,
               "expected": young(stage, 78_000)}
        yield {"name": f"{stage}-last-millisecond", "stage": stage, "uptime_ms": WINDOW_MS - 1,
               "expected": young(stage, WINDOW_MS - 1)}
        yield {"name": f"{stage}-window-closed", "stage": stage, "uptime_ms": WINDOW_MS,
               "expected": refused(stage)}
        yield {"name": f"{stage}-long-running", "stage": stage, "uptime_ms": 86_400_000,
               "expected": refused(stage)}
        yield {"name": f"{stage}-uptime-unknown", "stage": stage, "uptime_ms": None,
               "expected": refused(stage)}


def render():
    document = {
        "schema": SCHEMA,
        "startup_window_ms": WINDOW_MS,
        "rust": "airk_mcp::unified::service_starting::status",
        "typescript": "packages/vscode/src/explorerStatus.ts headline",
        "generator": "fixtures/wire/service_starting_status.py",
        "cases": list(cases()),
    }
    return json.dumps(document, indent=1, ensure_ascii=False) + "\n"


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args(argv)
    rendered = render()
    names = [entry["name"] for entry in json.loads(rendered)["cases"]]
    if len(names) != len(set(names)):
        raise SystemExit("duplicate case names")
    if args.check:
        current = OUTPUT.read_text(encoding="utf-8") if OUTPUT.exists() else ""
        if current != rendered:
            print(f"{OUTPUT} is stale; rerun without --check and review the diff", file=sys.stderr)
            return 1
        return 0
    OUTPUT.write_bytes(rendered.encode("utf-8"))
    print(f"{len(names)} cases -> {OUTPUT}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
