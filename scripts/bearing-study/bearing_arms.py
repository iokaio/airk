# SPDX-License-Identifier: Apache-2.0
"""Arm profiles for the Bearing actor comparison: write them, probe their digests, pin and verify them.

Evaluation tooling for ``docs/history/campaigns/bearing/actor-study-design.md`` (Arms). Both arms use the same
installed candidate. Each uses its own settings file and hook profile
(``AIRK_ASSIST_PROFILE``; contract decision A14):

- ``bearing-s0`` (S0, ordinary AIRK) sets only ``trace.label``;
- ``bearing-s1`` (S1, integrated Bearing) sets ``trace.label`` and turns on every frozen Bearing
  switch.

The global part sets ``trace.level`` to ``summary`` so every hook event records its profile and
settings digest in ``agent-trace.jsonl``. Trace settings enter the digest, so S0's digest cannot
equal the compiled-default digest while tracing is on. ``write`` instead guarantees that S0 differs
from the defaults only in ``trace.level`` and ``trace.label``: it refuses an input file with any
other global value, any repository section or an active profile. Global-only
fact switches belong only in the global part of the dedicated S1 file.

Subcommands (no model, no network; ``probe`` runs the local ``airkctl hook claude-code``):

    list-switches --settings-source crates/airk-core/src/agent_assist/settings.rs
    write  --arm S0|S1 --current <agent-settings.json> --output <new file>
    probe  --airkctl <exe> --control <dir> --root <indexed folder> --arm S0|S1 --output <probe.json>
    pin    --probe S0=<probe.json> --probe S1=<probe.json> --airkctl <exe> --control <dir> --output <dir>
    verify --arms <dir>/arms.json --arm S0|S1 --session <session folder>

``write`` never edits the current file; the coordinator installs the written file. ``pin`` writes
``arms.json`` and one ``--product-hooks`` file per arm for ``agent_cost_run.py``.
"""
from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
import uuid
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))  # python -I leaves the script folder off sys.path
import _paths  # noqa: E402,F401
import common

PROFILES = {"S0": "bearing-s0", "S1": "bearing-s1"}
TRACE_KEYS = {"trace.level", "trace.label"}
SWITCH_ROW = re.compile(
    r'^[ \t]*\w+:\s*bool\s*=\s*false,\s*"(hooks\.facts\.[A-Za-z0-9]+)"'
    r'\s*,\s*"[^"]+"\s*,\s*Limit::Flag\s*,\s*(true|false)\s*,',
    re.M,
)
SETTINGS_SOURCE = Path(__file__).resolve().parents[2] / "crates/airk-core/src/agent_assist/settings.rs"
S1_SWITCHES = Path(__file__).with_name("s1-switches.json")
SWITCH_KEY = re.compile(r"^hooks\.facts\.[A-Za-z0-9]+$")


def switch_scopes(source: str) -> dict[str, bool]:
    """Return the global-only flag of each default-off hook fact in the catalog."""
    return {key: flag == "true" for key, flag in SWITCH_ROW.findall(source)}


def list_switches(source: str) -> list[str]:
    """List the default-off hook facts for review before freezing the S1 list."""
    return sorted(switch_scopes(source))


def write_settings(
    current: dict, switches: list[str], *, arm: str | None = None, global_only: frozenset[str] = frozenset(),
) -> dict:
    """Prepare one arm's settings, or both profiles when every switch supports profile scope."""
    if not switches or len(set(switches)) != len(switches) or not all(SWITCH_KEY.match(k) for k in switches):
        raise ValueError("the switch list must be distinct hooks.facts.* keys")
    if arm is None and global_only:
        raise ValueError("global-only facts require separate S0 and S1 files with --arm")
    sections = {k for k in current if k.startswith("[")}
    stray = sorted(k for k in sections if not k.startswith("[profile:"))
    if stray:
        raise ValueError(f"repository sections would change an arm's effective settings: {stray}")
    global_keys = sorted(k for k in current if not k.startswith("[") and k not in TRACE_KEYS)
    if global_keys:
        raise ValueError(f"global values other than trace settings make S0 non-default: {global_keys}")
    for name in PROFILES.values():
        if f"[profile:{name}]" in current:
            raise ValueError(f"profile {name} already exists; write from a file without it")
    if current.get("trace.label"):
        raise ValueError("a global trace.label would hide the arm label")
    out = dict(current)
    out["trace.level"] = "summary"
    if arm != "S1":
        out[f"[profile:{PROFILES['S0']}]"] = {"trace.label": PROFILES["S0"]}
    if arm != "S0":
        out.update({key: True for key in sorted(switches) if key in global_only})
        out[f"[profile:{PROFILES['S1']}]"] = {
            "trace.label": PROFILES["S1"],
            **{key: True for key in sorted(switches) if key not in global_only},
        }
    return out


def probe_event(session: str, root: Path) -> dict:
    """A SessionStart event as Claude Code sends it to a command hook."""
    return {"session_id": session, "hook_event_name": "SessionStart", "source": "startup",
            "cwd": str(root), "transcript_path": str(root / f"{session}.jsonl")}


def probe(airkctl: Path, control: Path, root: Path, arm: str, timeout: float = 30.0) -> dict:
    """Run one local SessionStart hook under the arm's profile and read back its trace row."""
    profile = PROFILES[arm]
    session = f"bearing-probe-{arm.lower()}-{uuid.uuid4().hex}"
    env = dict(os.environ, AIRK_ASSIST_PROFILE=profile)
    command = [str(airkctl), "--service-runtime-dir", str(control), "hook", "claude-code"]
    done = subprocess.run(command, input=json.dumps(probe_event(session, root)).encode("utf-8"), env=env,
                          capture_output=True, timeout=timeout, check=False)
    rows = [row for name in ("agent-trace.1.jsonl", "agent-trace.jsonl")
            for row in common.read_jsonl(control / name) if row.get("session") == session]
    if done.returncode != 0:
        raise RuntimeError(f"hook exited {done.returncode}: {done.stderr.decode('utf-8', 'replace')[:400]}")
    if len(rows) != 1:
        raise RuntimeError(f"expected one trace row for the probe session, found {len(rows)}; is trace.level summary?")
    row = rows[0]
    if row.get("profile") != profile or row.get("label") != profile or "text" in row:
        raise RuntimeError("the probe ran under another profile or label, or the trace stores text")
    digest = row.get("digest")
    if not (isinstance(digest, str) and re.fullmatch(r"[0-9a-f]{16}", digest)):
        raise RuntimeError("the trace row carries no settings digest")
    return {"arm": arm, "profile": profile, "settings_digest": digest, "session": session,
            "event": row.get("event"), "reason": row.get("reason")}


def pin(probes: dict[str, dict], airkctl: Path, control: Path, map_enabled: bool = True) -> dict:
    """Both arms' pinned identities and the product-hook files agent_cost_run.py takes."""
    if set(probes) != set(PROFILES):
        raise ValueError("pin needs one probe for each of S0 and S1")
    for arm, found in probes.items():
        if found.get("arm") != arm or found.get("profile") != PROFILES[arm]:
            raise ValueError(f"probe for {arm} names another arm or profile")
    if probes["S0"]["settings_digest"] == probes["S1"]["settings_digest"]:
        raise ValueError("S0 and S1 have the same digest; the Bearing switches did not apply")
    arms = {}
    for arm, found in probes.items():
        arms[arm] = {"profile": found["profile"], "settings_digest": found["settings_digest"],
                     "product_hooks": {"airkctl": str(airkctl), "control": str(control), "profile": found["profile"],
                                       "fixture_publication": {"settings_digest": found["settings_digest"],
                                                               "map_enabled": map_enabled}}}
    return {"schema": "airk.bearing.study-arms/1", "arms": arms}


def verify_session(arms: dict, arm: str, session: dict) -> dict:
    """Whether a finished session ran under the pinned arm, from its own receipt."""
    expected = arms["arms"][arm]
    product = session.get("product_hooks") or {}
    delivery = session.get("hook_delivery") or {}
    problems = []
    if product.get("profile") != expected["profile"]:
        problems.append("the session's product hooks name another profile")
    if (product.get("fixture_publication") or {}).get("settings_digest") != expected["settings_digest"]:
        problems.append("the session's pinned digest differs from the arm's")
    if delivery.get("valid") is not True:
        problems.append(f"hook delivery was not verified: {delivery.get('error', 'missing')}")
    elif delivery.get("profile") != expected["profile"] or delivery.get("settings_digest") != expected["settings_digest"]:
        problems.append("the observed trace profile or digest differs from the arm's")
    return {"arm": arm, "valid": not problems, "problems": problems}


def write_new(path: Path, value) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("x", encoding="utf-8", newline="\n") as file:
        file.write(json.dumps(value, indent=2, sort_keys=True) + "\n")


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    sub = parser.add_subparsers(dest="command", required=True)
    p = sub.add_parser("list-switches")
    p.add_argument("--settings-source", required=True, type=Path)
    p = sub.add_parser("write")
    p.add_argument("--current", required=True, type=Path)
    p.add_argument("--switches", type=Path, default=S1_SWITCHES, help="JSON array of hooks.facts.* keys for S1")
    p.add_argument("--settings-source", type=Path, default=SETTINGS_SOURCE, help="candidate settings catalog")
    p.add_argument("--arm", choices=sorted(PROFILES), help="one arm per file when the list has global-only facts")
    p.add_argument("--output", required=True, type=Path)
    p = sub.add_parser("probe")
    p.add_argument("--airkctl", required=True, type=Path)
    p.add_argument("--control", required=True, type=Path)
    p.add_argument("--root", required=True, type=Path)
    p.add_argument("--arm", required=True, choices=sorted(PROFILES))
    p.add_argument("--output", required=True, type=Path)
    p = sub.add_parser("pin")
    p.add_argument("--probe", required=True, action="append", help="ARM=probe.json, once per arm")
    p.add_argument("--airkctl", required=True, type=Path)
    p.add_argument("--control", required=True, type=Path)
    p.add_argument("--no-map", action="store_true", help="the candidate's session map is off in both arms")
    p.add_argument("--output", required=True, type=Path)
    p = sub.add_parser("verify")
    p.add_argument("--arms", required=True, type=Path)
    p.add_argument("--arm", required=True, choices=sorted(PROFILES))
    p.add_argument("--session", required=True, type=Path)
    args = parser.parse_args(argv)

    if args.command == "list-switches":
        print(json.dumps(list_switches(args.settings_source.read_text(encoding="utf-8")), indent=2))
        return 0
    if args.command == "write":
        current = json.loads(args.current.read_text(encoding="utf-8-sig")) if args.current.is_file() else {}
        switches = json.loads(args.switches.read_text(encoding="utf-8"))
        scopes = switch_scopes(args.settings_source.read_text(encoding="utf-8"))
        unknown = sorted(set(switches) - scopes.keys())
        if unknown:
            parser.error(f"S1 names absent or default-on switches in the candidate catalog: {unknown}")
        global_only = frozenset(key for key in switches if scopes[key])
        write_new(args.output, write_settings(current, switches, arm=args.arm, global_only=global_only))
        print(f"wrote {args.output} sha256={common.sha256_file(args.output)} switches={len(switches)}")
        return 0
    if args.command == "probe":
        found = probe(args.airkctl, args.control, args.root, args.arm)
        write_new(args.output, found)
        print(f"{args.arm} profile={found['profile']} digest={found['settings_digest']}")
        return 0
    if args.command == "pin":
        probes = {}
        for item in args.probe:
            arm, _, path = item.partition("=")
            probes[arm] = json.loads(Path(path).read_text(encoding="utf-8"))
        pinned = pin(probes, args.airkctl, args.control, map_enabled=not args.no_map)
        write_new(args.output / "arms.json", pinned)
        for arm, entry in pinned["arms"].items():
            write_new(args.output / f"product-hooks-{arm}.json", entry["product_hooks"])
        print(" ".join(f"{arm}={entry['settings_digest']}" for arm, entry in pinned["arms"].items()))
        return 0
    arms = json.loads(args.arms.read_text(encoding="utf-8"))
    session = json.loads((args.session / "session.json").read_text(encoding="utf-8"))
    result = verify_session(arms, args.arm, session)
    print(json.dumps(result))
    return 0 if result["valid"] else 1


if __name__ == "__main__":
    sys.exit(main())
