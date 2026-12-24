# SPDX-License-Identifier: Apache-2.0
"""Compare retained read replies of the command line, the browser and the editor."""

from copy import deepcopy
import json
from pathlib import Path
import re
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from combined_evidence import HEADER_REFERENCE, HEADER_SCHEMA, header_templates, member_result  # noqa: E402
from http_fixture import parity_value  # noqa: E402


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


FRESHNESS_ORDER = ("unknown", "changes_detected", "refreshing", "current")
SAMPLED = "<at-read freshness>"


def freshness_summary(reply):
    """The word that a reply's folder states add up to, as `IndexFreshness::summary` does."""
    states = [folder.get("state") for folder in reply.get("folders", [])]
    if not states or any(state not in FRESHNESS_ORDER for state in states):
        return None
    return min(states, key=FRESHNESS_ORDER.index)


def owner_read_observations(browser, cli):
    """Both owner replies without what two moments may give differently.

    The browser reads first. Each read dates its own freshness, so
    checked_unix_ms may always differ. What a reconciliation can change (a
    folder's state, reason, last reconciliation, change count, job and failure,
    and the reply's summary of the states) may differ only when the CLI names a
    reconciliation that finished after the browser's dated read.
    """
    first, second = deepcopy(browser), deepcopy(cli)
    reconciled = False
    for earlier, later in zip(first.get("folders", []), second.get("folders", [])):
        names = ["checked_unix_ms"]
        # An undated read orders nothing, so it opens no allowance.
        if (earlier.get("index_id") == later.get("index_id")
                and earlier.get("checked_unix_ms") and later.get("checked_unix_ms")
                and later.get("last_reconciled_unix_ms", 0) > earlier["checked_unix_ms"]):
            reconciled = True
            names.append("state")
            for folder in (earlier, later):
                # A reply omits these while it has nothing to name.
                for name in ("reason", "last_reconciled_unix_ms", "changes", "job", "failure"):
                    folder.pop(name, None)
        for folder in (earlier, later):
            for name in names:
                if name in folder:
                    folder[name] = SAMPLED
    if reconciled and all(reply.get("index_freshness", "") == freshness_summary(reply) for reply in (browser, cli)):
        first["index_freshness"] = second["index_freshness"] = SAMPLED
    return first, second


def check_evidence(argv):
    """One read by the CLI and the same request by the signed-in browser.

    Both read as the owner of the service. Only freshness that two moments may give
    differently is set aside. The CLI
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
    seen, shown = owner_read_observations(printed_read(native), printed)
    differences = list(islice(difference_paths(shown, seen), 12))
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
    print(f"Complete {observed['request']['operation']['op']} replies match between the CLI and the browser apart from freshness sampling.")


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


REFS_HINT = "Refs  --json and --markdown give each citation a reference for airk read --ref and airk verify."


def printed_rows(data):
    """The lines of the text form after its header, in order. A list holds the parts of a line whose rest is not known."""
    rows = []
    if "results" in data:
        names = {member["index_id"]: member["name"] for member in data["members"]}
        checks = {(file["at"]["index_id"], file["at"]["path"]): file["check"] for file in data["verification"]}
        for position, row in enumerate(data["results"], 1):
            path = row["path"] if len(names) == 1 else f"{names[row['at']['index_id']]}:{row['path']}"
            citation = row.get("citation")
            place = printed_place(citation["location"], citation.get("cells")) if citation else None
            parts = [f"{position}  {path}", *([place] if place else []), f"[{row['category']}, {row['hit']}]"]
            known = (place or not citation) and checks.get(
                (row["at"]["index_id"], row["at"]["path"]), "matched") == "matched"
            rows.append("  ".join(parts) if known else parts)
            rows += [line.strip() for line in (row.get("text") or "").splitlines() if line.strip()]
            if inside := row.get("definition"):
                rows.append(f"in {inside['name']}, lines {inside['start_line']} to {inside['end_line']}")
        if not data["results"]:
            rows.append("No results.")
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
    has_reference = (any(row.get("ref") for row in data["results"]) if "results" in data
                     else data.get("kind") == "code" and data.get("ref"))
    if has_reference:
        rows.append(REFS_HINT)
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
        line.startswith("Note  ") and all(
            rest == REFS_HINT or rest.startswith(("Note  ", "More  ")) for rest in shown[position:]
        ))]
    rows = printed_rows(data)
    for position, wanted in enumerate(rows):
        line = shown[position] if position < len(shown) else ""
        if not (line == wanted if isinstance(wanted, str) else line and all(part in line for part in wanted)):
            raise ValueError("The text form leaves out, repeats or reorders: "
                             + (wanted if isinstance(wanted, str) else " ".join(wanted)))
    if len(shown) != len(rows):
        raise ValueError("The text form has a line that the JSON reply does not have: " + shown[len(rows)])
    print("The text form shows every result, place and passage of the JSON reply, and nothing else.")


if __name__ == "__main__":
    mode, *paths = sys.argv[1:]
    if mode == "text" and len(paths) == 2:
        try:
            check_text(paths)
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
    else:
        raise SystemExit("Expected text TEXT JSON, evidence NAME CLI BROWSER or evidence-text TEXT JSON.")
