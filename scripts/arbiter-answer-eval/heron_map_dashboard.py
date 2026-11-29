# SPDX-License-Identifier: Apache-2.0
"""Build the private cross-series Heron map comparison from settled evidence."""
import argparse
import base64
import html
import json
import re
import subprocess
from pathlib import Path

from heron_hook_text import HERE, map_difference, scan
from heron_report import read, report

ARMS = ("small-map", "default-map")
esc = html.escape


def arm_cell(item, row, payloads, verdict=None):
    if not row:
        return "<td>No settled actor. Exposure and outcome unknown.</td>"
    grade = ("Pass" if row["passed"] else "Fail") if row["graded"] else "Awaiting grade"
    parts = [f"<td><b>{grade}</b> · {row['round_trips']} trips · ${row['billed_usd']:.7f}",
             f"<p>{esc(item['status'])}</p>"]
    if verdict and verdict.get("facts"):
        parts.append(f"<p>{verdict['essential_passed']}/{verdict['essential_total']} essential, "
                     f"{verdict['supporting_passed']}/{verdict['supporting_total']} supporting.</p>")
        missed = [fact for fact in verdict["facts"] if not fact["passed"]]
        if missed:
            parts.append("<details><summary>Missed grading criteria</summary><ul>"
                         + "".join(f"<li>{esc(f['id'])}: {esc(f['reason'])}</li>" for f in missed)
                         + "</ul></details>")
    if row["infrastructure_affected"]:
        parts.append(f"<p>Infrastructure affected: {esc(row['infrastructure_subtype'])}</p>")
    missing = item.get("events_without_client_records", [])
    if missing:
        parts.append(f"<p>No client record for {esc(', '.join(missing))}</p>")
    if item.get("service_count_differences"):
        parts.append("<p>Service/client addition counts differ.</p>")
    if not any(a["event"] == "SessionStart" for a in item["additions"]):
        parts.append("<p>No startup map observed.</p>")
    later = [a for a in item["additions"] if a["event"] != "SessionStart"]
    if later:
        parts.append(f"<p>{len(later)} later additions · {sum(a['bytes'] for a in later)} bytes.</p>")
    else:
        parts.append("<p>No later hook text observed.</p>")
    problems = {event: values for event, values in item.get("groups", {}).items()
                if values["incomplete_or_failed_lifecycle"] or set(values["counts"]) - {"empty", "addition"}}
    if problems:
        parts.append("<details open><summary>Failed or incomplete hook records</summary><pre>"
                     + esc(json.dumps(problems, indent=2)) + "</pre></details>")
    first = item.get("first_source_read")
    if first:
        parts.append(f"<p>First returned source Read: {esc(first['path'])} (stream line {first['result_line']})</p>")
    for addition in item["additions"]:
        data = payloads[addition["file"]]
        uri = "data:application/octet-stream;base64," + base64.b64encode(data).decode("ascii")
        name = esc(addition["name"])
        parts.append(f"<details><summary>{name} · {len(data):,} bytes</summary>"
                     f"<code>{addition['sha256']}</code><br><a href='{uri}' download='{esc(Path(addition['file']).name)}'>Download exact text</a>"
                     f"<pre>{esc(data.decode('utf-8'))}</pre>"
                     f"<p>Next new assistant message</p><pre>{esc(json.dumps(addition['next_decision'], indent=2, ensure_ascii=False))}</pre></details>")
    return "".join(parts) + "</td>"


def dashboard(series, roster, judging, repeats):
    by_name = {path.name: path for path in series}
    data = report(series, {name: set(ARMS) for name in by_name}, judging)
    verdicts = {Path(read(judging / "mapping" / f.name)["session"]).resolve(strict=True): read(f)
                for f in (judging / "verdicts").glob("*.json")}
    groups = {}
    for row in data["sessions"]:
        key = row["series"], row["task"], row["repeat"]
        groups.setdefault(key, {})[row["arm"]] = row
    tasks = [row["id"] for row in read(roster)["tasks"]]
    if any(not re.fullmatch(r"[A-Za-z0-9_-]+", task) for task in tasks):
        raise ValueError("Invalid roster task")
    page = ['<!doctype html><meta charset="utf-8"><title>Heron Part 2 map comparison</title>',
            '<style>body{font:16px system-ui;max-width:100rem;margin:2rem auto;padding:0 1rem}table{width:100%;table-layout:fixed;border-collapse:collapse}th,td{border:1px solid #aaa;padding:.7rem;text-align:left;vertical-align:top;overflow-wrap:anywhere}pre{white-space:pre-wrap}summary{cursor:pointer}th:first-child{width:20%}</style>',
            '<h1>Heron Part 2 map comparison</h1><p>Open a hook to see the exact returned text, its SHA-256 and the first new assistant message. Each attempt retains its own series identity. Cost is billed USD.</p>',
            '<table><tr><th>Task and attempt</th><th>Small map</th><th>Default map</th></tr>']
    reservations = {}
    for path in series:
        for prev in read(path / "budget-scope.json").get("predecessors", []):
            for entry in prev.get("interrupted_reservations", []):
                key = Path(prev["series"]).name, entry["session"]
                if key in reservations and reservations[key] != entry:
                    raise ValueError("Interrupted billing reservation differs between receipts")
                reservations[key] = entry
    expected = {(task, repeat) for task in tasks for repeat in repeats}
    matched_pairs = {(task, repeat) for (_, task, repeat), group in groups.items()
                     if set(group) == set(ARMS) and all(row["matched"] for row in group.values())}
    page.insert(-1, f"<p>{len(expected & matched_pairs)} of {len(expected)} planned task/repeat pairs have matched outcomes. "
                    "Interrupted and unmatched attempts are displayed separately.</p>")
    for task, repeat in sorted(expected | {(task, repeat) for _, task, repeat in groups}):
        attempts = [(name, group) for (name, t, r), group in groups.items() if (t, r) == (task, repeat)]
        if not attempts:
            page.append(f"<tr><th>{esc(task)} r{repeat}</th><td>No settled actor</td><td>No settled actor</td></tr>")
        for name, group in attempts:
            pair, payloads = {"arms": {}}, {}
            cells = []
            for arm in ARMS:
                row = group.get(arm)
                item = scan(by_name[name] / row["session"], arm, payloads, arm) if row else {}
                pair["arms"][arm] = item
                verdict = verdicts.get(by_name[name] / row["session"]) if row else None
                cells.append(arm_cell(item, row, payloads, verdict))
            change = map_difference(pair, payloads)
            delta = "Comparison unavailable"
            if change:
                same = "Identical map digests" if change["same_bytes"] else "Different map digests"
                delta = f"{same}, default minus small {change['default_minus_small_bytes']:+d} bytes"
            matched = len(group) == 2 and all(row["matched"] for row in group.values())
            page.append(f"<tr><th>{esc(task)} r{repeat}<p>{esc(name)}</p>{delta}<p>{'Matched outcomes' if matched else 'Outside matched outcomes'}</p></th>{''.join(cells)}</tr>")
    page.extend(["</table><h2>Billing outside settled comparisons</h2>",
                 f"<p>All session receipts, including unmatched actors: ${data['billed_usd_all_receipts']:.7f}.</p>"])
    for row in data["receipt_dispositions"]:
        if not row["admitted"]:
            page.append(f"<p>{esc(row['series'])} / {esc(row['session'])}: receipt ${row['billed_usd']:.7f}, outside the admitted session journal.</p>")
    for (name, session), entry in reservations.items():
        actual = entry["actual_usd"]
        page.append(f"<p>{esc(name)} / {esc(session)}: interrupted; actual cost {esc(str(actual)) if actual is not None else 'unknown'}; reserved ${esc(str(entry['reserved_usd']))}.</p>")
    return "".join(page).encode("utf-8")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("series", nargs="+", type=Path)
    parser.add_argument("--roster", required=True, type=Path)
    parser.add_argument("--judging", required=True, type=Path)
    parser.add_argument("--repeat", action="append", type=int, required=True)
    parser.add_argument("--out", required=True, type=Path, help="private output directory containing index.html")
    args = parser.parse_args()
    data = dashboard([p.resolve(strict=True) for p in args.series], args.roster, args.judging, args.repeat)
    subprocess.run(["pwsh", "-NoProfile", "-File", str(HERE / "write_heron_hook_text.ps1"),
                    "-Destination", str(args.out.resolve()), "-RefreshDashboard"],
                   input=json.dumps({"index.html": base64.b64encode(data).decode("ascii")}).encode("ascii"), check=True)
    print(args.out.resolve() / "index.html")
