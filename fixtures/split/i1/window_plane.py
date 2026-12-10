# SPDX-License-Identifier: Apache-2.0
"""Generate the I1 window-plane sequences W1-W4 (split C3b).

Each case is a timed transcript over two channels. `session` carries the
editor's I2 frames and `pipe` carries I1 service requests and responses.
`at_ms` is the injected manual clock. Expectations are reviewed statements of
docs/split/contracts.md §2.5 (U10, U77; ledger P0.6: window grants are
in-memory and session-bound), written independently of any implementation.

The lease is a secret: it may appear only on `pipe` frames between the owning
session and the service, never on session frames, stdout or logs.

    python fixtures/split/i1/window_plane.py          # rewrite the JSON
    python fixtures/split/i1/window_plane.py --check  # exit 1 on drift
"""
import argparse
import json
from pathlib import Path
import sys

OUTPUT = Path(__file__).with_name("window_plane.json")
SCHEMA = "airk.split-fixture.i1-window-plane/1"
INSTANCE = "e1" * 16
RESTARTED = "e2" * 16
WINDOW_A, WINDOW_B, WINDOW_A2 = "a0" * 16, "b0" * 16, "a2" * 16
LEASE_A, LEASE_B, LEASE_A2 = "1a" * 32, "1b" * 32, "2a" * 32
NAMESPACE = "0a" * 16
INDEX = "idx_" + "01" * 16
MISSING_INDEX = "idx_" + "0f" * 16
PROJECT = "prj_" + "02" * 16
SCOPE_1, SCOPE_2 = "5c" * 32, "5d" * 32
TTL = 30_000
WINDOWS = {WINDOW_A: LEASE_A, WINDOW_B: LEASE_B, WINDOW_A2: LEASE_A2}


def pipe(at, method, instance=INSTANCE):
    return {"at_ms": at, "channel": "pipe", "send": {"protocol": 1, "expected_instance": instance, "method": method}}


def answer(at, response, channel="pipe"):
    return {"at_ms": at, "channel": channel, "reply": response}


def session(at, number, request):
    return {"at_ms": at, "channel": "session", "send": {"id": f"{number:02x}" * 16, "request": request}}


def session_reply(at, number, outcome):
    return {"at_ms": at, "channel": "session", "reply": {"id": f"{number:02x}" * 16, "outcome": outcome}}


def event(at, value):
    return {"at_ms": at, "channel": "session", "event": value}


def harness(at, what, **fields):
    return {"at_ms": at, "harness": what, **fields}


def failure(code):
    return {"status": "failure", "code": code}


def refused(code, retryable=False):
    return {"status": "failed", "code": code, "retryable": retryable}


def lease_of(window):
    return {"window_id": window, "lease": WINDOWS[window]}


def opened(window=WINDOW_A, instance=INSTANCE):
    return {"status": "window_opened", "window_id": window, "lease": WINDOWS[window], "ttl_ms": TTL,
            "service_instance": instance}


def open_window(at=0, window=WINDOW_A, label="workspace A"):
    return [pipe(at, {"window_open": {"label": label, "owner_pid": 4242}}), answer(at, opened(window))]


def selection(index=INDEX, revision=12):
    return {"namespace": NAMESPACE, "expected_catalog_revision": revision, "index_ids": [index],
            "project_ids": [PROJECT]}


def grant(at, window=WINDOW_A, scope=SCOPE_1, index=INDEX):
    return [pipe(at, {"window_scope_grant": {**lease_of(window), "selection": selection(index)}}),
            answer(at, {"status": "window_scope_granted", "scope_identity": scope, "catalog_revision": 12,
                        "expires_at_ms": at + TTL})]


def read(at, window=WINDOW_A, instance=INSTANCE):
    return pipe(at, {"tools_call": {"tool": "search", "arguments": {"query": "fixture"},
                                    "selection": {"window": lease_of(window)}, "read_budget": "elided",
                                    "usage_client": "elided"}}, instance)


SEARCH = {"invoke": {"argv": ["search", "--query", "fixture"], "deadline_ms": 60000}}


def invoked_refusal(code):
    return {"status": "invoked", "exit_code": 1, "class": "refused", "stdout": "", "stderr": "elided",
            "error": {"airkctl_error": 1, "class": "refused", "code": code, "retryable": False, "message": "elided"}}


def case(name, rule, transcript, expected):
    return {"name": name, "rule": rule, "transcript": transcript, "expected": expected}


def cases():
    yield case("open_lease_held_by_session", "W1: the service mints the window; only the session holds the lease", [
        session(0, 1, {"hello": {"protocol": 2, "client": {"name": "airk-vscode", "version": "1.9.0"},
                                 "i2_contracts": [1]}}),
        *open_window(),
        session_reply(0, 1, {"status": "hello", "protocol": 2, "version": "1.9.0", "i2_contract": 1,
                             "capabilities": ["window-scope/1"], "executable_sha256": "33" * 32,
                             "service_instance": INSTANCE, "window_id": WINDOW_A}),
    ], {"windows_open": 1, "lease_on_channels": ["pipe"]})
    yield case("renew_and_expiry", "W2: valid while now < last renewal + ttl_ms; expiry acts as close", [
        *open_window(), pipe(10_000, {"window_renew": lease_of(WINDOW_A)}),
        answer(10_000, {"status": "window_renewed", "ttl_ms": TTL}),
        pipe(40_000, {"window_renew": lease_of(WINDOW_A)}), answer(40_000, failure("window_unknown")),
    ], {"windows_open": 0})
    yield case("foreign_lease", "W2: a known window with another lease is refused and left unchanged", [
        *open_window(), *open_window(1, WINDOW_B, "workspace B"),
        pipe(2, {"window_renew": {"window_id": WINDOW_A, "lease": LEASE_B}}), answer(2, failure("window_lease_invalid")),
        pipe(3, {"window_renew": lease_of(WINDOW_A)}), answer(3, {"status": "window_renewed", "ttl_ms": TTL}),
    ], {"windows_open": 2})
    yield case("open_limits", "W1: at most 64 windows; label at most 128 bytes", [
        pipe(0, {"window_open": {"label": "x" * 129, "owner_pid": 4242}}), answer(0, failure("window_label_invalid")),
        harness(1, "windows_opened", count=64),
        pipe(2, {"window_open": {"label": "x" * 128, "owner_pid": 4242}}), answer(2, failure("window_capacity")),
    ], {"windows_open": 64})
    yield case("scope_select_in_memory_grant", "W4 (U77): selects existing indexes only; nothing persisted", [
        *open_window(), session(1, 2, {"scope_select": {"selection": selection()}}), *grant(1),
        session_reply(1, 2, {"status": "scope", "scope_identity": SCOPE_1, "catalog_revision": 12}),
        session(2, 3, SEARCH), read(2), answer(2, {"status": "tool_result", "result": "elided"}),
        session_reply(2, 3, {"status": "invoked", "exit_code": 0, "class": "success", "stdout": "elided",
                             "stderr": ""}),
        pipe(3, {"window_scope_grant": {**lease_of(WINDOW_A), "selection": selection(MISSING_INDEX)}}),
        answer(3, failure("scoped_read_unavailable")),
    ], {"catalog_revision_after": 12, "grants_created": 0, "indexes_created": 0, "persisted": False,
        "active_scope": SCOPE_1})
    yield case("scope_reselect_replaces", "W4: a new grant atomically replaces the old one", [
        *open_window(), *grant(1), *grant(2, scope=SCOPE_2),
    ], {"active_scope": SCOPE_2, "revoked_scopes": [SCOPE_1]})
    yield case("scope_release", "W4b: release drops the grant; release is idempotent", [
        *open_window(), *grant(1), session(2, 2, {"scope_release": {}}),
        pipe(2, {"window_scope_release": lease_of(WINDOW_A)}), answer(2, {"status": "window_scope_released"}),
        session_reply(2, 2, {"status": "scope_released"}),
        pipe(3, {"window_scope_release": lease_of(WINDOW_A)}), answer(3, {"status": "window_scope_released"}),
        read(4), answer(4, failure("window_scope_not_granted")),
    ], {"active_scope": None})
    yield case("grant_revoked_on_service_restart", "All W state is per instance; no stale grant is reused", [
        *open_window(), *grant(1), session(2, 2, SEARCH),
        harness(2, "service_restarts", service_instance=RESTARTED), read(2),
        answer(2, failure("service_instance_changed")),
        session_reply(2, 2, refused("service_restarted", retryable=True)),
        event(2, {"kind": "resync", "reason": "service_restarted"}),
        pipe(3, {"window_renew": lease_of(WINDOW_A)}, RESTARTED), answer(3, failure("window_unknown")),
        pipe(3, {"window_open": {"label": "workspace A", "owner_pid": 4242}}, RESTARTED),
        answer(3, opened(WINDOW_A2, RESTARTED)), session(4, 3, SEARCH), read(4, WINDOW_A2, RESTARTED),
        answer(4, failure("window_scope_not_granted")), session_reply(4, 3, invoked_refusal("window_scope_not_granted")),
    ], {"active_scope": None, "automatic_regrant": False, "window_id_after": WINDOW_A2})
    yield case("grant_revoked_on_session_close", "Owner loss closes the window; process death expires it", [
        *open_window(), *grant(1), harness(2, "session_stdin_eof"), pipe(2, {"window_close": lease_of(WINDOW_A)}),
        answer(2, {"status": "window_closed"}), *open_window(3, WINDOW_B, "workspace B"), *grant(3, WINDOW_B, SCOPE_2),
        harness(4, "session_process_dies", window_id=WINDOW_B),
        pipe(30_003, {"window_scope_grant": {**lease_of(WINDOW_B), "selection": selection()}}),
        answer(30_003, failure("window_unknown")),
    ], {"windows_open": 0, "active_scope": None})
    yield case("close_drops_state", "W3: close releases the scope grant", [
        *open_window(), *grant(1),
        pipe(2, {"window_close": lease_of(WINDOW_A)}), answer(2, {"status": "window_closed"}),
        read(3), answer(3, failure("window_unknown")),
    ], {"windows_open": 0})
    yield case("cross_window_refused", "Another window cannot present a lease or resume a cursor", [
        *open_window(), *open_window(1, WINDOW_B, "workspace B"),
        pipe(2, {"window_scope_release": {"window_id": WINDOW_A, "lease": LEASE_B}}),
        answer(2, failure("window_lease_invalid")),
        session(4, 2, {"subscribe": {"topics": ["status"], "cursor": {
            "service_instance": INSTANCE, "window_id": WINDOW_A,
            "native": {"namespace": NAMESPACE, "project": None, "after": 0, "through": None}}}}),
        session_reply(4, 2, refused("event_cursor_scope_mismatch")),
    ], {"windows_open": 2})
    # The editor never holds a lease, so its attempt carries a guess; refusal is by method, before the pipe.
    guess = {"window_id": WINDOW_A, "lease": "ff" * 32}
    relayed = [{"window_open": {"label": "x", "owner_pid": 1}}, {"window_renew": guess}, {"window_close": guess},
               {"window_scope_grant": {**guess, "selection": selection()}}, {"window_scope_release": guess}]
    yield case("relay_refuses_lease_methods", "Lease-bearing methods never cross the session control relay", [
        *open_window(),
        *[step for n, method in enumerate(relayed, 2) for step in (
            session(1, n, {"control": {"method": method}}), session_reply(1, n, refused("session_command_refused")))],
    ], {"pipe_requests_from_relay": []})


def dump(value, depth=0, inline_at=4):
    if depth >= inline_at or not isinstance(value, (dict, list)) or not value:
        return json.dumps(value, separators=(", ", ": "), ensure_ascii=True)
    pad = " " * (depth + 1)
    if isinstance(value, dict):
        items = [f"{pad}{json.dumps(k)}: {dump(v, depth + 1, inline_at)}" for k, v in value.items()]
        return "{\n" + ",\n".join(items) + "\n" + " " * depth + "}"
    return "[\n" + ",\n".join(pad + dump(v, depth + 1, inline_at) for v in value) + "\n" + " " * depth + "]"


def render():
    document = {
        "schema": SCHEMA,
        "contract": "docs/split/contracts.md §2.5; split plan §5.2, §6.5; U10, U77",
        "generator": "fixtures/split/i1/window_plane.py",
        "limits": {"windows": 64, "label_bytes": 128, "ttl_ms": TTL, "renew_every_ms": 10_000},
        "conventions": [
            "`elided` stands for a value pinned elsewhere (read budgets, tool results, event cursors).",
            "Session frames scope_select and scope_release follow §3.7 [P].",
        ],
        "secrets": {"lease_by_window": WINDOWS},
        "secret_channels": {"lease": ["pipe"]},
        "cases": list(cases()),
    }
    return dump(document) + "\n"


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
