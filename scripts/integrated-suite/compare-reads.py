# SPDX-License-Identifier: Apache-2.0
"""Compare retained CLI and I3 bodies and sample the installed MCP transport."""

from copy import deepcopy
import json
import math
from pathlib import Path
import re
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from combined_evidence import HEADER_REFERENCE, HEADER_SCHEMA, header_templates, member_result  # noqa: E402
from http_fixture import (  # noqa: E402
    McpClient,
    is_read_refusal,
    parity_envelope,
    parity_value,
    read_endpoint,
    scope_value,
    validate_native_identity,
)


def load(path):
    return json.loads(Path(path).read_text(encoding="utf-8"))


def body(reply):
    content = reply.get("content")
    structured = reply.get("structuredContent")
    if isinstance(content, list) and content and content[0].get("type") == "text":
        decoded = json.loads(content[0]["text"])
        if structured is not None and structured != decoded:
            raise ValueError("The envelope's text and structured copies disagree.")
        return decoded
    return structured if structured is not None else reply


def owner_digest(value, key):
    """Retain the field and validate its shape before neutralizing its owner binding."""
    if key not in value or value[key] is None:
        return
    if not re.fullmatch(r"[a-f0-9]{64}", value[key]):
        raise ValueError(f"Invalid read-owner digest in {key}.")
    value[key] = "<read-owner-digest>"


def normalize_cli_member(value, allocation=None):
    """Project the owner-bound fields used by the native read parity checks."""
    scope = value.get("scope_observation")
    if not isinstance(scope, dict) or scope.get("schema") != 1 or not scope.get("members"):
        return
    owner_digest(scope, "fingerprint")
    verification = value.get("source_verification", {})
    if verification.get("schema") == "airk.saved-source-verification/1":
        owner_digest(verification, "scope_digest")
        owner_digest(verification, "selection_digest")
        if allocation:
            limits = verification["limits"]
            deadline = limits["deadline_ms"]
            effective = limits["effective_deadline_ms"]
            if not (0 <= effective <= deadline <= allocation["verification_deadline_ms"]
                    and limits["max_sources"] <= allocation["verification_max_sources"]
                    and limits["max_bytes"] <= allocation["verification_max_bytes"]):
                raise ValueError("Member verification observations exceed their admitted allocation.")
            limits["deadline_ms"] = limits["effective_deadline_ms"] = "<observed-window>"
    cursor = value.get("cursor")
    if isinstance(cursor, str) and cursor.startswith("airk-d1:"):
        decoded = json.loads(cursor.removeprefix("airk-d1:"))
        if not {"binding", "checksum", "after"} <= decoded.keys():
            raise ValueError("Discovery cursor is missing its owner binding or position.")
        owner_digest(decoded, "binding")
        owner_digest(decoded, "checksum")
        value["cursor"] = {"kind": "airk-d1", **decoded}
    read = value.get("read", {})
    if read.get("basis") == "same_path_observation" and read.get("status") == "content":
        owner_digest(read, "validator")
    if value.get("schema") == "airk.agent.document/2":
        continuation = value.get("continuation")
        if continuation is not None:
            parsed = re.fullmatch(r"airk-doc2:([a-f0-9]{64}):([0-9]+):([0-9]+)", continuation)
            if not parsed:
                raise ValueError("Document continuation has an unknown shape.")
            value["continuation"] = {"kind": "airk-doc2", "row": int(parsed[2]), "offset": int(parsed[3])}
        owner_digest(value.get("delivery_observation", {}).get("receipt", {}), "scope_identity")


def normalize_combined_cursor(value):
    cursor = value.get("cursor")
    if not isinstance(cursor, str) or not cursor.startswith("airk-cq1:"):
        return
    decoded = json.loads(cursor.removeprefix("airk-cq1:"))
    vector = decoded["vector"]
    if (decoded["schema"] != 1 or vector["authority"] != decoded["scope_identity"]
            or vector["authority"] != value["publication_vector"]["authority"]
            or vector["members"] != value["publication_vector"]["members"]
            or not set(decoded["children"]) <= {row["index_id"] for row in value["members"]}):
        raise ValueError("Combined continuation does not identify its source selection.")
    owner_digest(decoded, "scope_identity")
    owner_digest(vector, "authority")
    owner_digest(decoded, "checksum")
    for index, child in decoded["children"].items():
        if not isinstance(child, str) or not child.startswith("airk-d1:"):
            continue
        native_cursor = json.loads(child.removeprefix("airk-d1:"))
        owner_digest(native_cursor, "binding")
        owner_digest(native_cursor, "checksum")
        decoded["children"][index] = {"kind": "airk-d1", **native_cursor}
    value["cursor"] = {"kind": "airk-cq1", **decoded}


def materialize_headers(value):
    table = value.get("shared_values")
    if not isinstance(table, dict) or table.get("schema") != HEADER_SCHEMA:
        return
    templates = header_templates(table)
    used = {member["result"][HEADER_REFERENCE]["id"] for member in value["members"]
            if isinstance(member.get("result"), dict) and HEADER_REFERENCE in member["result"]}
    if used != set(templates):
        raise ValueError("The combined reply contains unused native headers.")
    for member in value["members"]:
        member["result"] = member_result(value, member["index_id"])
    del value["shared_values"]


def cli_comparison_copy(raw):
    # mirrors the documented owner-bound exceptions in the native management
    # parity check. The existing HTTP normalizer handles timing and delivery.
    value = deepcopy(raw)
    if value.get("schema") == "airk.combined-read/1":
        materialize_headers(value)
        normalize_combined_cursor(value)
        owner_digest(value["publication_vector"], "authority")
        owner_digest(value.get("delivery_observation", {}).get("receipt", {}), "scope_identity")
        for member in value["members"]:
            allocation = member.get("allocation")
            if allocation and allocation["index_id"] != member["index_id"]:
                raise ValueError("Combined allocation belongs to a different index.")
            result = member.get("result")
            if isinstance(result, dict):
                normalize_cli_member(result.get("structuredContent", result), allocation)
    else:
        normalize_cli_member(value)
    return parity_value(value)


SCORING_META = "airk.workbench.search-scoring/1"


def normalize_upgrade_scoring(envelope):
    scoring = (envelope.get("_meta") or {}).get(SCORING_META)
    if not isinstance(scoring, dict) or scoring.get("state") != "scored":
        return
    if not isinstance(scoring.get("profile_sha256"), str):
        raise ValueError("Scored Search did not advertise a profile digest.")
    owner_digest(scoring, "profile_sha256")
    count = scoring["ordinary_count"]
    ranks = [row["ordinary_rank"] for row in scoring["scored"]]
    if (type(count) is not int or not all(type(rank) is int and 1 <= rank <= count for rank in ranks)
            or len(set(ranks)) != len(ranks)):
        raise ValueError("Search scoring does not refer to distinct retained ordinary ranks.")
    for row in scoring["scored"]:
        score = row.get("score")
        if type(score) not in (int, float) or not math.isfinite(score):
            raise ValueError("Search scoring omitted a finite score for a retained rank.")
        row["score"] = "<score-for-profile>"


def upgrade_comparison_copy(envelope):
    """Compare one read before and after an upgrade or service restart.

    The scope fingerprint and the saved-source verification digests hash the
    in-memory grant, which carries the service instance and grant nonce
    (`SelectionScopeRef`), so a new service draws new values for an unchanged
    scope. They keep their digest-shape check and become the same owner
    placeholder as in text mode. Selection identity, catalog revision,
    members, publication and results stay exact.
    """
    value = parity_envelope(envelope)
    if isinstance(value, dict):
        normalize_upgrade_scoring(value)
    for block in value.get("content", []) if isinstance(value, dict) else []:
        if isinstance(block, dict) and isinstance(block.get("text"), dict):
            normalize_cli_member(block["text"])
    if isinstance(value, dict) and isinstance(value.get("structuredContent"), dict):
        normalize_cli_member(value["structuredContent"])
    return value


def check_same(paths):
    before, after = (upgrade_comparison_copy(load(path)) for path in paths)
    if before != after:
        differences = ", ".join(difference_paths(before, after))
        raise ValueError(f"Complete result changed across upgrade at: {differences}")
    print("Complete results match across upgrade after timing and read-owner normalization.")


def difference_paths(left, right, path=""):
    if isinstance(left, dict) and isinstance(right, dict):
        for key in sorted(left.keys() | right.keys()):
            if key not in left or key not in right:
                yield f"{path}/{key}"
            else:
                yield from difference_paths(left[key], right[key], f"{path}/{key}")
    elif isinstance(left, list) and isinstance(right, list) and len(left) == len(right):
        for index, (a, b) in enumerate(zip(left, right)):
            yield from difference_paths(a, b, f"{path}/{index}")
    elif left != right or type(left) is not type(right):
        yield path or "/"


def check_text(argv):
    from itertools import islice

    text, machine = (cli_comparison_copy(body(load(path))) for path in argv)
    differences = list(islice(difference_paths(text, machine), 12))
    if differences:
        raise ValueError("Native bodies differ at: " + ", ".join(differences))
    print("Complete native bodies match after read-owner and timing normalization.")


def search_citations(envelope):
    """Return the ordered citation identity visible in a scored CLI or browser read."""
    payload = body(envelope)
    if envelope.get("isError") or payload.get("error"):
        raise ValueError("Search did not complete successfully.")
    if payload.get("schema") == "airk.combined-read/1":
        hits = []
        for ranked in payload["ranking"]:
            value = payload
            pointer = ranked["result_pointer"]
            if not pointer.startswith("/"):
                raise ValueError("Search rank has an invalid result pointer.")
            for part in pointer[1:].split("/"):
                key = part.replace("~1", "/").replace("~0", "~")
                value = value[int(key)] if isinstance(value, list) else value[key]
            origin = ranked.get("origin") or {}
            reference = origin.get("publication_ref", {}).get("member")
            publication = origin.get("publication") or ranked.get("publication")
            if reference is not None:
                publication = payload["publication_vector"]["members"][reference]["publication"]
            hits.append((value, publication or {}))
    else:
        hits = [(row, payload.get("publication") or {}) for row in payload["hits"]]
    scoring = (envelope.get("_meta") or {}).get(SCORING_META, {})
    if scoring.get("state") == "scored":
        positions = [row["ordinary_rank"] - 1 for row in scoring["scored"]]
        if len(set(positions)) != len(positions) or not all(0 <= pos < len(hits) for pos in positions):
            raise ValueError("Search scoring does not refer to the retained ordinary ranks.")
        positions += [pos for pos in range(len(hits)) if pos not in positions]
        hits = [hits[pos] for pos in positions]
    return [
        (citation["path"], citation["start_line"], citation["end_line"],
         citation.get("content_hash"), citation.get("source_revision") or
         (publication.get("token") if isinstance(publication, dict) else publication))
        for hit, publication in hits
        for citation in [hit["citation"]]
    ]


def check_health(paths):
    before, after = (parity_envelope(load(path)) for path in paths)
    uptimes = [reply.pop("uptime_ms") for reply in (before, after)]
    if not all(type(value) is int and value >= 0 for value in uptimes) or uptimes[0] > uptimes[1]:
        raise ValueError("Health observations have invalid or decreasing uptime.")
    if before != after:
        raise ValueError("Health observations differ after normalizing timing.")
    print("Complete health observations match after timing normalization.")


def check_citations(paths):
    left, right = (search_citations(load(path)) for path in paths)
    if left != right:
        raise ValueError(f"Ordered citation path, lines, hash or revision differ ({len(left)} CLI, {len(right)} browser).")
    print(f"Ordered citation path, lines, hash and revision match ({len(left)} citations).")


def workbench_search_copy(envelope, owner):
    """Compare the canonical Search page before human presentation ordering."""
    payload = body(envelope)
    if envelope.get("isError") or payload.get("schema") != "airk.combined-read/1":
        raise ValueError("Search did not return a successful combined page.")
    value = json.loads(json.dumps(envelope))
    selection = payload["selection"]["selection"]
    if selection["owner"] != owner:
        raise ValueError(f"Search did not use its expected {owner} selection.")
    meta = value.get("_meta", {})
    if SCORING_META in meta:
        annotation = meta.pop(SCORING_META)
        if owner != "admin":
            raise ValueError("Ordinary agent Search returned human scoring metadata.")
        if annotation["scope"] != selection:
            raise ValueError("Browser scoring identifies a different search selection.")
        if annotation["state"] == "scored":
            if annotation["ordinary_count"] != len(payload["ranking"]):
                raise ValueError("Browser scoring counts a different set of ordinary hits.")
            search_citations(envelope)  # Verify the annotated ranks refer to the canonical page.
        elif annotation["state"] != "ordinary" or not annotation.get("reason"):
            raise ValueError("Browser scoring omitted its ordinary retrieval reason.")
        if not meta:
            value.pop("_meta")
    bodies = []
    for block in value["content"]:
        if block.get("type") == "text":
            block["text"] = json.loads(block["text"])
            bodies.append(block["text"])
    if "structuredContent" in value:
        bodies.append(value["structuredContent"])
    for raw in bodies:
        materialize_headers(raw)
        normalize_combined_cursor(raw)
        combined = raw["selection"]
        combined["selection"]["owner"] = "<read-owner-plane>"
        owner_digest(combined["selection"], "scope_identity")
        owner_digest(combined, "identity")
        for member in raw["members"]:
            member_body = member.get("result") or {}
            scope = member_body.get("structuredContent", member_body).get("scope_observation")
            if scope:
                member_selection = scope["selection"]
                if member_selection != selection:
                    raise ValueError("A Search member used a different selection.")
                member_selection["owner"] = "<read-owner-plane>"
                owner_digest(member_selection, "scope_identity")
        normalized = cli_comparison_copy(raw)
        raw.clear()
        raw.update(normalized)
    return parity_value(value)


def check_workbench_search(paths):
    from itertools import islice

    cli, browser = (workbench_search_copy(load(path), owner)
                    for path, owner in zip(paths, ("agent", "admin"), strict=True))
    differences = list(islice(difference_paths(cli, browser), 12))
    if differences:
        raise ValueError("Complete ordinary Search results differ at: " + ", ".join(differences))
    print("Complete ordinary Search results match across agent and browser selections.")


def public_data(document):
    """The `data` of one successful `airk.cli/1` document."""
    if document.get("schema") != "airk.cli/1" or document.get("ok") is not True or "error" in document:
        raise ValueError("The CLI reply is not a successful airk.cli/1 document.")
    if not isinstance(document.get("data"), dict) or not document["data"]:
        raise ValueError("The CLI reply has no data.")
    return document["data"]


def printed_read(reply):
    """What the CLI prints for one native read reply: the status, the operation's output and the page token."""
    printed = {**reply["status"], **reply["result"]["output"]}
    if len(printed) != len(reply["status"]) + len(reply["result"]["output"]) or "continuation" in printed:
        raise ValueError("The operation's output repeats a status field.")
    if reply.get("continuation") is not None:
        printed["continuation"] = reply["continuation"]
    return printed


def check_evidence(argv):
    """One read by the CLI and the same request by the signed-in browser.

    Both read as the owner of the service, so nothing is normalized. The CLI
    leaves the read context out of its document. Its revisions are compared
    with the browser's context, and a page token holds a digest of the scope
    and of every publication, so equal tokens prove an equal context.
    """
    from itertools import islice

    name, cli, browser = argv
    observed = load(browser)["reads"][name]
    result = observed["reply"]
    if result.get("status") != "evidence_read" or result["reply"]["result"]["op"] != observed["request"]["operation"]["op"]:
        raise ValueError("The browser reply is not the requested evidence read.")
    printed, native = public_data(load(cli)), result["reply"]
    differences = list(islice(difference_paths(printed, printed_read(native)), 12))
    if differences:
        raise ValueError("The CLI and browser replies differ at: " + ", ".join(differences))
    members = sorted((member["index_id"], member["revision"]) for member in printed["members"])
    context = native["context"]
    if not members or members != [(row["index_id"], row["revision"]) for row in context["publications"]]:
        raise ValueError("The browser's read context names other publications than the CLI reply.")
    if not re.fullmatch(r"[a-f0-9]{64}", context["scope"]):
        raise ValueError("The browser's read context has no scope digest.")
    if observed.get("paged") is not ("continuation" in printed):
        raise ValueError("The reply did not have the expected page token.")
    print(f"Complete {observed['request']['operation']['op']} replies match between the CLI and the browser.")


def printed_place(location, cells=None):
    """The text form of one original place, for the locations this suite reads."""
    kind, value = next(iter(location.items()))
    if kind == "Lines":
        start, end = value["start"], value["end"]
        return f"line {start}" if start == end else f"lines {start} to {end}"
    if kind == "Block":
        return f"paragraph {value['number']}"
    if kind == "Slide":
        return f"slide {value['number']}"
    if kind == "TableRow":
        return f"table {value['table']}, row {value['row']}"
    if kind == "WorksheetRow":
        return f"sheet {value['sheet']}, " + (cells or f"row {value['row']}")
    return None  # An embedded region or notebook cell. Its text is still compared.


def printed_rows(data):
    """The lines of the text form after its header, in order. A list holds the parts of a line whose rest is not known."""
    rows = []
    if "results" in data:
        names = {member["index_id"]: member["name"] for member in data["members"]}
        for position, row in enumerate(data["results"], 1):
            path = row["path"] if len(names) == 1 else f"{names[row['at']['index_id']]}:{row['path']}"
            citation = row.get("citation")
            place = printed_place(citation["location"], citation.get("cells")) if citation else None
            parts = [f"{position}  {path}", *([place] if place else []), f"[{row['category']}, {row['hit']}]"]
            known = (place or not citation) and row.get("verification", "matched") == "matched"
            rows.append("  ".join(parts) if known else parts)
            rows += [line.strip() for line in (row.get("text") or "").splitlines() if line.strip()]
            if inside := row.get("definition"):
                rows.append(f"in {inside['name']}, lines {inside['start_line']} to {inside['end_line']}")
        if not data["results"]:
            return ["No results."]
        total = data["total"]
        rows.append({"exact": f"Total {total.get('count')}", "at_least": f"Total at least {total.get('count')}",
                     "unknown": "Total unknown"}[total["kind"]])
    elif data["kind"] == "code":
        first, last = data["lines"]["start"], data["lines"]["end"]
        rows.append([data["path"], f"lines {first} to {last} of {data['total_lines']}"])
        rows += [f"{first + offset}  {line}".strip() for offset, line in enumerate(data["text"].splitlines())]
    else:
        rows.append(data["path"])
        for excerpt in data["locations"]:
            place = printed_place(excerpt["location"], excerpt.get("cell"))
            rows.append([place or ""])
            rows += [line.strip() for line in excerpt["text"].splitlines() if line.strip()]
    if data.get("continuation"):
        rows.append(["More", data["continuation"]])
    return rows


def check_evidence_text(argv):
    """The text form shows every result, place and passage of the JSON reply once, in the same order, and nothing else."""
    text = Path(argv[0]).read_text(encoding="utf-8")
    data = public_data(load(argv[1]))
    lines = text.splitlines()
    header = lines[0] if lines else ""
    if not header.startswith(data["scope"] + "   ") or f"Coverage {data['coverage']}" not in header:
        raise ValueError("The text form does not start with the reply's scope and coverage.")
    # Gaps follow the header and notes follow the results. Both explain the reply and are no result.
    shown = [line.strip() for line in lines[1:] if line.strip()]
    while shown and shown[0].startswith("Gap   "):
        shown.pop(0)
    shown = [line for position, line in enumerate(shown) if not (
        line.startswith("Note  ") and all(rest.startswith(("Note  ", "More  ")) for rest in shown[position:]))]
    rows = printed_rows(data)
    for position, wanted in enumerate(rows):
        line = shown[position] if position < len(shown) else ""
        if not (line == wanted if isinstance(wanted, str) else line and all(part in line for part in wanted)):
            raise ValueError("The text form leaves out, repeats or reorders: "
                             + (wanted if isinstance(wanted, str) else " ".join(wanted)))
    if len(shown) != len(rows):
        raise ValueError("The text form has a line that the JSON reply does not have: " + shown[len(rows)])
    print("The text form shows every result, place and passage of the JSON reply, and nothing else.")


READ_PLANES = {"agent", "admin", "window"}


def plane_neutral_body(body):
    """Neutralize the read-owner plane identity of one complete read body.

    Each transport admits a read under its own selection owner plane
    (`SelectionOwnerKind`: W4 window, A2 admin, U105 open agent; see
    crates/airk-core/src/scope_records.rs and the A2 grant in
    crates/airk-https/src/admin_plane/CONTRACT.md). The plane, the plane's
    `scope_identity` and the scope fingerprint over that grant are owner
    identities, normalized exactly as the reviewed native parity check does
    (crates/airk-cli/tests/combined_reads/management_evidence.rs
    `owner_neutral`). The open route's `read_scope` is the scope-resolution
    observation that route adds (U110, open_reads.rs `with_scope`); per
    docs/product/interfaces/read-interface-parity.md such interface-added scope observations are
    retained when present and distinguished from indexed evidence, so it must
    name exactly the read's members before it is set aside. Members,
    memberships, revisions, publication and results stay exact.
    """
    if not isinstance(body, dict):
        return
    scope = body.get("scope_observation")
    if isinstance(scope, dict) and scope.get("schema") == 1:
        selection = scope.get("selection") or {}
        if selection.get("owner") not in READ_PLANES:
            raise ValueError("Scope observation names an unknown read owner plane.")
        selection["owner"] = "<read-owner-plane>"
        owner_digest(selection, "scope_identity")
        owner_digest(scope, "fingerprint")
    if "read_scope" in body:
        read_scope = body.pop("read_scope")
        members = sorted(member["index_id"] for member in (scope or {}).get("members", []))
        if not isinstance(read_scope, dict) or sorted(read_scope.get("index_ids") or []) != members:
            raise ValueError("The open route's read_scope does not name the read's member indexes.")


def plane_neutral(envelope):
    value = parity_envelope(envelope)
    bodies = [block.get("text") for block in value.get("content", []) if isinstance(block, dict)]
    bodies.append(value.get("structuredContent"))
    selections = [dict(body["scope_observation"]["selection"]) for body in bodies
                  if isinstance(body, dict) and isinstance(body.get("scope_observation"), dict)]
    # The scoring disclosure repeats the read's selection observation; it must
    # be that same observation before both are neutralized.
    scoring = ((value.get("_meta") or {}).get(SCORING_META) or {}).get("scope")
    if isinstance(scoring, dict):
        if not selections or any(scoring != selection for selection in selections):
            raise ValueError("The scoring disclosure names a different selection than the read.")
        scoring["owner"] = "<read-owner-plane>"
        owner_digest(scoring, "scope_identity")
    for body in bodies:
        plane_neutral_body(body)
    return value


def check_routes(cli_envelope, i3_envelope, mcp_envelope):
    """CLI and I3 answer alike; loopback MCP refuses evidence until T15 protects it."""
    for reply in (cli_envelope, i3_envelope):
        if reply.get("isError") or not reply.get("content"):
            raise ValueError("The CLI or I3 omitted a successful result.")
        body = reply.get("structuredContent") or json.loads(reply["content"][0]["text"])
        if body.get("schema") != "airk.agent.find/2" or not body["result"]["output"]["results"]:
            raise ValueError("The CLI or I3 returned no Find results.")
    if plane_neutral(i3_envelope) != plane_neutral(cli_envelope):
        raise ValueError("Complete result differs from CLI for I3")
    if not is_read_refusal(mcp_envelope):
        raise ValueError("Loopback MCP did not answer the evidence read with the fixed refusal alone.")


def check_parity(argv):
    control, health, cli, admin = argv
    saved = load(admin)
    endpoint = read_endpoint(control)
    validate_native_identity(endpoint, load(health)["observation"])
    scope = (scope_value(index_set_ids=[saved["project_id"]]) if saved.get("project_id")
             else scope_value(index_ids=[saved["index_id"]]))
    client = McpClient(endpoint, control, timeout=25, scope=scope)
    try:
        initialize = {
            "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": {
                "protocolVersion": "2025-11-25", "capabilities": {},
                "clientInfo": {"name": "airk-installed-suite", "version": "1"},
            },
        }
        client.send(initialize)
        client.receive(1)
        client.send({"jsonrpc": "2.0", "method": "notifications/initialized"})
        request = {
            "jsonrpc": "2.0", "id": 2, "method": "tools/call",
            "params": {"name": saved.get("mcp_tool", saved["tool"]), "arguments": saved["arguments"]},
        }
        client.send(request)
        received = client.receive(2)
    finally:
        client.close()
    cli_envelope = load(cli)
    i3_envelope = saved["i3"]["body"]["result"]["result"]
    mcp_envelope = received["result"]
    print(json.dumps({
        "request": client.with_scope(request), "reply": received,
        "normalizer": "scripts/integrated-suite/compare-reads.py:plane_neutral",
    }), flush=True)
    check_routes(cli_envelope, i3_envelope, mcp_envelope)


if __name__ == "__main__":
    mode, *paths = sys.argv[1:]
    if mode == "text" and len(paths) == 2:
        try:
            check_text(paths)
        except (KeyError, OSError, TypeError, ValueError) as error:
            raise SystemExit(str(error)) from None
    elif mode == "same" and len(paths) == 2:
        try:
            check_same(paths)
        except (KeyError, OSError, TypeError, ValueError) as error:
            raise SystemExit(str(error)) from None
    elif mode == "evidence" and len(paths) == 3:
        try:
            check_evidence(paths)
        except (KeyError, OSError, TypeError, ValueError) as error:
            raise SystemExit(str(error)) from None
    elif mode == "evidence-text" and len(paths) == 2:
        try:
            check_evidence_text(paths)
        except (KeyError, OSError, TypeError, ValueError) as error:
            raise SystemExit(str(error)) from None
    elif mode == "health" and len(paths) == 2:
        try:
            check_health(paths)
        except (KeyError, OSError, TypeError, ValueError) as error:
            raise SystemExit(str(error)) from None
    elif mode == "citations" and len(paths) == 2:
        try:
            check_citations(paths)
        except (IndexError, KeyError, OSError, TypeError, ValueError) as error:
            raise SystemExit(str(error)) from None
    elif mode == "workbench-search" and len(paths) == 2:
        try:
            check_workbench_search(paths)
        except (KeyError, OSError, TypeError, ValueError) as error:
            raise SystemExit(str(error)) from None
    elif mode == "parity" and len(paths) == 4:
        try:
            check_parity(paths)
        except (KeyError, OSError, TypeError, ValueError) as error:
            raise SystemExit(str(error)) from None
    else:
        raise SystemExit(
            "Expected text TEXT JSON, same BEFORE AFTER, "
            "evidence NAME CLI BROWSER, evidence-text TEXT JSON, "
            "health CLI BROWSER, citations CLI BROWSER, workbench-search CLI BROWSER "
            "or parity CONTROL HEALTH CLI ADMIN."
        )
