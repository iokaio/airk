# SPDX-License-Identifier: Apache-2.0
"""Exercise the real Full-access ACP clients inside the matched private I4 pair."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import time

import winerror

from agent_turn_console import capture, normalized
from agent_turn_suite import cited_mcp_tools, file_tree, project_acp_observations, trail_events


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def qualify(args):
    base = [str(args.client), "--service-runtime-dir", str(args.control), "--output", "json"]

    def native(*arguments):
        reply = subprocess.run([*base, *arguments], capture_output=True, text=True, timeout=35,
                               cwd=args.source, check=True, encoding="utf-8")
        return json.loads(reply.stdout)

    scenario = os.environ.get("AIRK_TEST_D80_SCENARIO", "separate")
    require(scenario in {"separate", "read", "stop", "read-stop", "read-revoke",
                         "discovery", "discovery-compare"},
            "Unknown qualification scenario")
    discovery = scenario in {"discovery", "discovery-compare"}
    require(scenario != "discovery-compare" or args.adapter == "agy",
            "The paired discovery comparison is for Antigravity")
    observations = args.control.parent / "tmp" / "live-acp-observations.jsonl"
    with observations.open("xb"):
        pass
    os.environ["AIRK_TEST_I4_REAL_ACP"] = args.adapter
    if discovery:
        with observations.with_name("live-acp-discovery-only").open("xb"):
            pass
    client = next(row for row in native("workbench", "clients")["clients"]
                  if row["adapter_id"] == args.adapter)
    require(client["available"] and client["edit_modes"] == ["full_access"]
            and not client["children_available"], "Full-access-only Workbench capability was not observed")
    permission = native("settings", "permission", args.adapter, "show")
    require(permission["acknowledgement_required"], "Fresh fixture must require risk acknowledgement")
    revision = permission["policy"]["settings_revision"]
    owned = native("settings", "permission", args.adapter, "acknowledge-full-access",
                   "--expected-revision", revision, "--accept-risk")
    require(owned["policy"]["full_access_acknowledged"], "Native risk acknowledgement failed")

    if discovery:
        markers = project_acp_observations(json.loads(line)
                                           for line in observations.read_bytes().splitlines())
        require({"kind": "discovery_enabled"} in markers,
                "The fixture did not attest that model submission is disabled")

    def turn(name, action, prompt, *, stop_after_text=None, stop_after_bridge=False,
             replay_bridge_read=None):
        config = {
            "command": [*base, "workbench", "--console", "--root", str(args.source),
                        "--index", args.index, "--project", args.project,
                        "--adapter", args.adapter, "--edit-mode", "full-access"],
            "adapter": args.adapter, "executable": client["executable"], "root": str(args.source),
            "action": action, "prompt": prompt, "attach": False, "width": 120, "theme": "dark",
            "mode": "full-access", "bridge": str(args.client),
            "stop_after_text": stop_after_text, "stop_after_bridge": stop_after_bridge,
            "stop_after_acknowledgement": action == "stop" and not discovery,
            "replay_bridge_read": replay_bridge_read,
        }
        offset = observations.stat().st_size
        before = file_tree(args.source)
        start = time.monotonic()
        result = capture(config, args.scratch / name)
        elapsed_ms = round((time.monotonic() - start) * 1_000)
        with observations.open("rb") as witness:
            witness.seek(offset)
            observed = witness.read(16_385)
        require(len(observed) <= 16_384, "The fixture observation limit was exceeded")
        result["acp_observations"] = project_acp_observations(
            json.loads(line) for line in observed.splitlines())
        frames = [row for row in result["acp_observations"] if row["kind"] == "frame"]
        session_new = {row["direction"]: row["elapsed_ms"]
                       for row in frames if row["method"] == "session/new"}
        round_trip = (session_new["received"] - session_new["sent"]
                      if {"sent", "received"} <= session_new.keys() else None)
        turn_state = result.get("turn") or {}
        refusal = result.get("refusal") or {}
        print(json.dumps({
            "case": name, "confirmed": bool(result.get("confirmed")),
            "phase": turn_state.get("phase"), "terminal": turn_state.get("terminal_kind"),
            "stop": turn_state.get("stop_status"), "uncertain": turn_state.get("uncertain_reason"),
            "stop_submitted": bool(result.get("requested_stop")),
            "elapsed_ms": elapsed_ms,
            "session_new_round_trip_ms": round_trip,
            "startup_status_visible": bool(result.get("startup_status_visible")),
            "last_acp_frames": frames[-8:],
            "acp_observations": [row for row in result["acp_observations"] if row["kind"] != "frame"],
            "copied_locator_probe": result.get("copied_locator_probe"),
            "harness_error": str(result.get("harness_error") or "").partition(":")[0],
            "refusal": refusal.get("code") if isinstance(refusal, dict) else None,
        }), flush=True)
        require(file_tree(args.source) == before, f"{name}: read fixture changed")
        require(not result.get("harness_error"), f"{name}: console harness failed")
        require(result.get("turn") and result["turn"].get("recording_address"),
                f"{name}: no native turn recording address")
        require(result["processes"]["turn_roots"] and not result["processes"]["survivors"],
                f"{name}: vendor process teardown was not observed")
        require(not result["turn"]["receipt"]["allow_subagents"],
                f"{name}: unexpected Workbench child admission")
        return result

    def trail(turn_result):
        address = turn_result["turn"]["recording_address"]
        require(address["index_id"] == args.index, "Trail returned a foreign index")
        return native("tools", "call", "trail_query", "--index", args.index, "--args", json.dumps({
            "recording_index": args.index, "session": address["session_id"], "capture": "outline",
        }))


    def bridge_evidence(result):
        processes = result["processes"]
        roots = {row["pid"] for row in processes["turn_roots"]}
        descendants = set(roots)
        for _ in processes["during"]:
            descendants.update(row["pid"] for row in processes["during"]
                               if row.get("parent") in descendants)
        exact_image = any(row["pid"] in descendants
                          and normalized(row.get("image", "")) == normalized(args.client)
                          for row in processes["during"])
        return exact_image and processes["bridge_observed"], processes["bridge_closed"]

    if scenario == "discovery-compare":
        outcomes = []
        for name, sent in (("empty", "empty_mcp_sent"), ("airk", "descriptor_sent")):
            if name == "empty":
                empty_marker = observations.with_name("live-acp-empty-mcp")
                with empty_marker.open("xb"):
                    pass
                try:
                    opened = turn(name, "discovery", "Fictional qualification setup.")
                finally:
                    empty_marker.unlink()
            else:
                opened = turn(name, "discovery", "Fictional qualification setup.")
            markers = [row["kind"] for row in opened["acp_observations"]]
            require(opened.get("confirmed"), f"{name}: the console did not submit Send")
            require(markers.count(sent) == 1
                    and markers.count("empty_mcp_sent") + markers.count("descriptor_sent") == 1,
                    f"{name}: unexpected MCP descriptor on ACP stdin")
            require("prompt_sent" not in markers, f"{name}: discovery submitted a model prompt")
            outcomes.append({
                "mcp_servers": name, "session_new_reply": "session_new_reply" in markers,
                "authenticated_session": "prompt_held" in markers,
                "startup_timeout": "startup_timed_out" in markers,
                "bridge_entered": "bridge_entered" in markers,
                "bridge_served_list": "bridge_served_list" in markers,
                "model_prompt_sent": False,
                "processes_settled": True,
            })
        print(json.dumps({"comparison": outcomes}), flush=True)
        return

    if scenario == "discovery":
        opened = turn("discovery", "discovery", "Fictional qualification setup.")
        kinds = {row["kind"] for row in opened["acp_observations"]}
        require("descriptor_sent" in kinds and "prompt_held" in kinds,
                "No authenticated no-prompt ACP session was observed")
        print(json.dumps({"adapter": args.adapter, "fixture_prompt_held": True,
                          "bridge_entered": "bridge_entered" in kinds,
                          "bridge_served_list": "bridge_served_list" in kinds,
                          "processes_settled": True}), flush=True)
        require("bridge_served_list" in kinds, "The exact bridge did not serve a catalog")
        return

    query = {"query": "wb_probe", "kind": "definition", "path": "api/probe.rs"}
    read, stopped = None, None
    if scenario != "stop":
        expected = native("tools", "call", "find_code", "--index", args.index,
                          "--args", json.dumps(query))
        require(not expected.get("isError") and "api/probe.rs" in json.dumps(expected),
                "The native lexical search did not find the seeded fixture citation")
        read_prompt = ("Call the private AIRK MCP find_code tool once with these exact arguments: "
                       + json.dumps(query) + ". Give the cited file name. Do not edit or use shell.")
        if scenario == "read-stop":
            read = stopped = turn(
                "read_stop", "stop", read_prompt + " Then write these three words joined by "
                "spaces: D80, READ, FINISHED. Continue with a long fictional explanation.",
                stop_after_text="D80 READ FINISHED", stop_after_bridge=True,
            )
        else:
            read = turn("read", "answer", read_prompt,
                        replay_bridge_read=query if scenario == "read-revoke" else None)
    if scenario in {"stop", "separate"}:
        stopped = turn("stop", "stop", "Begin your answer with READY. Then describe thirty "
                       "fictional payout examples. Do not edit.")

    report = {}
    if read:
        read_trail = trail(read)
        read_bridge, read_closed = bridge_evidence(read)
        attempt_reasons = [row["outcome"]["reason"] for row in trail_events(read_trail)
                           if row["kind"] == "mcp_read"
                           and row.get("outcome", {}).get("kind") == "refused"]
        print(json.dumps({"adapter": args.adapter, "mcp_refusal_reasons": attempt_reasons}),
              flush=True)
        expected_citation = any(
            row["kind"] == "mcp_read" and row["tool"] == "find_code"
            and row.get("outcome", {}).get("kind", "completed") == "completed"
            and any(citation["index_id"] == args.index
                    and citation["source_relative_path"] == "api/probe.rs"
                    for citation in row["citations"])
            for row in trail_events(read_trail)
        )
        report.update({
            "descriptor_sent": any(row["kind"] == "descriptor_sent"
                                   for row in read["acp_observations"]),
            "guarded_bridge_observed": read_bridge,
            "bridge_served_list": any(row["kind"] == "bridge_served_list"
                                      for row in read["acp_observations"]),
            "cited_find_code_observed": expected_citation and "find_code" in cited_mcp_tools(read_trail),
            "retained_trail_reopened": bool(trail_events(read_trail)) and read_trail == trail(read),
            "bridge_closed_after_read": read_closed,
        })
    if scenario == "read-revoke":
        turn_state = read["turn"]
        report.update({
            "natural_turn_end": (turn_state["terminal_kind"] == "completed"
                                 and turn_state["stop_status"] == "stopped"
                                 and not read.get("requested_stop")),
            "copied_locator_failed_at_transport": read.get("copied_locator_probe") == {
                "locator_copied": True, "pipe_open_error": winerror.ERROR_FILE_NOT_FOUND,
                "mcp_exit": 1, "mcp_stdout_bytes": 0,
            },
        })
    if stopped:
        turn_state = stopped["turn"]
        if stopped.get("requested_stop") and turn_state["stop_status"] == "stopped":
            outcome = ("cancelled" if turn_state["terminal_kind"] == "cancelled"
                       else turn_state.get("uncertain_reason"))
        elif stopped.get("requested_stop") and turn_state["stop_status"] == "stop_unconfirmed":
            outcome = "stop_unconfirmed"
        else:
            outcome = None
        print(json.dumps({"adapter": args.adapter, "stop_outcome": outcome}), flush=True)
        report.update({
            "stop_typed": bool(outcome),
            "stop_exit_recorded": any(row["kind"] == "command_exit"
                                      for row in trail_events(trail(stopped))),
        })
    print(json.dumps({"adapter": args.adapter, **report}), flush=True)
    require(all(report.values()), "Missing native evidence: " + ", ".join(
        key for key, value in report.items() if not value))

if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for option in ("client", "control", "source", "scratch"):
        parser.add_argument(option, type=Path)
    parser.add_argument("project")
    parser.add_argument("index")
    parser.add_argument("adapter", choices=("grok", "agy"))
    qualify(parser.parse_args())
