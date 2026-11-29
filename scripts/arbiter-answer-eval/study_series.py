# SPDX-License-Identifier: Apache-2.0
"""Run a series of study sessions one after another, grade each, and stop at a spending ceiling.

Evaluation tooling for the agent study (``docs/arbiter/agent-needs-sessions.md``).
For every task file given and every repeat it prepares the task's starting
copy if that is not done yet (``study_session.py prepare``), runs one session
with ordinary tools (``agent_cost_run.py``, arm ``plain``), grades it
(``study_session.py grade``) and appends one line to ``<series>/series.jsonl``.
A session that already has a line there is skipped, so an interrupted series
resumes where it stopped.

Sessions run one at a time: a Cargo build belongs to one session, and a
shared test database serves one run at a time.

Spending is the sum of ``cost_usd`` over every session receipt in the folders
named by ``--count-spend`` (the campaign's study series) plus this series.
Before each session the script stops if that sum has reached ``--ceiling``,
and it never starts a session when the sum plus ``--reserve-per-session``
would pass it.

    python -B study_series.py --series <new or existing folder> --snapshots <folder> --repos <folder of repositories>
        --tasks <task.json> [<task.json> ...] --repeats 2 --ceiling 40 [--count-spend <folder> ...]
"""

from __future__ import annotations

import argparse
from contextlib import contextmanager, nullcontext
import json
import hashlib
import re
from decimal import Decimal
import pathlib
import subprocess
import sys

HERE = pathlib.Path(__file__).resolve().parent
REPOSITORY_FOLDER = {"servicewire": "ServiceWire"}


HERON = {"cover-only": (False, 1.0), "small-map": (True, 0.5), "default-map": (True, 1.0)}


def guard_receipt(path: pathlib.Path, after=False):
    subprocess.run(["pwsh", "-NoProfile", "-File", str(HERE / "checked_cost_fixture.ps1"),
                    "-Mode", "AfterReceipt" if after else "BeforeReceipt", "-Session", str(path)], check=True)


def publish(path: pathlib.Path, value: dict, checked: bool):
    """Publish complete JSON. The fixture only enumerates names ending in .json."""
    if path.exists():
        if checked:
            guard_receipt(path, after=True)
        if json.loads(path.read_text(encoding="utf-8")) != value:
            raise ValueError(f"existing receipt differs: {path}")
        return
    pending = path.with_suffix(path.suffix + ".pending")
    if checked:
        guard_receipt(pending)
        guard_receipt(path)
    with pending.open("x", encoding="utf-8") as output:
        json.dump(value, output)
    if checked:
        guard_receipt(pending, after=True)
    pending.rename(path)
    if checked:
        guard_receipt(path, after=True)


def checked_publication(answer, root, arm):
    enabled, scale = HERON[arm]
    if not (answer.get("ok") is True and answer.get("profile") == arm
            and pathlib.Path(answer.get("root") or "").resolve() == root.resolve()
            and answer.get("binding") and isinstance(answer.get("publication"), str)
            and answer["publication"].startswith("airk-r1:") and answer.get("revision") == answer["publication"]
            and answer.get("settings_digest") and answer.get("trace_level") == "summary" and answer.get("map_enabled") is enabled
            and answer.get("map_budget_scale") == scale and answer.get("covering_enabled") is True
            and answer.get("related_enabled") is False):
        raise ValueError(f"index publication or resolved settings do not match {arm}")


def actor_arguments(arguments, profiles, task):
    result = list(arguments)
    if "--checked-windows" not in result:
        result.append("--checked-windows")
    if task["repository"].lower() == "servicewire" and "check" in task and not profiles:
        raise ValueError("ServiceWire requires a fixed actor verification profile")
    if profiles:
        path = profiles / (task["id"] + ".json")
        if path.is_file():
            if "--verification" not in result:
                raise ValueError("actor profile supplied for task without visible verification")
            result[result.index("--verification") + 1] = str(path.resolve(strict=True))
        elif task["repository"].lower() == "servicewire" and "check" in task:
            raise ValueError("missing fixed ServiceWire actor verification profile")
    return result


def billing_receipts(folder):
    for stream in folder.glob("*/stream.jsonl"):
        if not (stream.parent / "session.json").is_file():
            raise ValueError(f"unsettled model spend: {stream.parent}")
    journal = folder / "series.jsonl"
    if journal.is_file():
        for line in journal.read_text(encoding="utf-8").splitlines():
            name = json.loads(line)["session"]
            if not re.fullmatch(r"[a-zA-Z0-9_.-]+", name) or not (folder / name / "session.json").is_file():
                raise ValueError(f"logged model session missing its billing receipt: {name}")
    for receipt in sorted(folder.glob("*/session.json")):
        raw = receipt.read_bytes()
        amount = json.loads(raw, parse_float=Decimal).get("cost_usd")
        if type(amount) not in (int, Decimal) or not Decimal(amount).is_finite() or amount < 0:
            raise ValueError(f"invalid or unsettled spend: {receipt}")
        yield receipt.parent.name, hashlib.sha256(raw).hexdigest(), Decimal(amount)


def spent(folders: list[pathlib.Path]) -> Decimal:
    roots = set(path.resolve(strict=True) for path in folders)
    return sum((amount for folder in roots for _, _, amount in billing_receipts(folder)), Decimal(0))


@contextmanager
def budget_lock(series):
    """Keep concurrent pairs from admitting against the same available balance. Windows releases the lock on exit."""
    import msvcrt
    path = series / "budget.lock"
    guard_receipt(path)
    with path.open("a+b") as handle:
        guard_receipt(path, after=True)
        handle.seek(0)
        try:
            msvcrt.locking(handle.fileno(), msvcrt.LK_NBLCK, 1)
        except OSError as error:
            raise ValueError("another pair owns this Heron series budget") from error
        try:
            yield
        finally:
            handle.seek(0)
            msvcrt.locking(handle.fileno(), msvcrt.LK_UNLCK, 1)


def phase_spend(args):
    """Freeze the candidate and the identity and complete billing evidence of its closed predecessors."""
    if not args.heron_part:
        return spent([args.series, *args.count_spend])
    seal = args.heron_fixture.parent / "native-receipt.json"
    scope = {"phase": args.heron_part, "ceiling_usd": str(args.ceiling), "fixture": str(args.heron_fixture),
             "native_receipt_sha256": hashlib.sha256(seal.read_bytes()).hexdigest(), "predecessors": []}
    prior = Decimal(0)
    predecessors = sorted(set(path.resolve(strict=True) for path in args.frozen_predecessor))
    for root in predecessors:
        guard_receipt(root, after=True)
        if root == args.series or not (root / "stop-after-pair").is_file():
            raise ValueError(f"predecessor must be a separate frozen series: {root}")
        prior_scope = root / "budget-scope.json"
        if prior_scope.is_file():
            frozen = json.loads(prior_scope.read_text(encoding="utf-8"))
            if frozen["phase"] != args.heron_part or any(pathlib.Path(item["series"]) not in predecessors
                                                        for item in frozen["predecessors"]):
                raise ValueError("predecessor belongs to another phase or its earlier spend was omitted")
        rows = list(billing_receipts(root))
        prior += sum((amount for _, _, amount in rows), Decimal(0))
        scope["predecessors"].append({"series": str(root), "sessions": [
            {"session": name, "sha256": digest, "usd": str(amount)} for name, digest, amount in rows]})
    scope_file = args.series / "budget-scope.json"
    if not scope_file.exists() and any(args.series.glob("*/stream.jsonl")):
        raise ValueError("use a fresh candidate series for the frozen budget scope")
    publish(scope_file, scope, True)
    return prior + spent([args.series])


def run(command: list[str]) -> subprocess.CompletedProcess:
    return subprocess.run([sys.executable, "-B", *command], cwd=HERE, capture_output=True, text=True, encoding="utf-8",
                          errors="replace")


def collection_label(name):
    """Keep a readable prefix and hash the original case-sensitive session name."""
    slug = re.sub(r"[^a-z0-9_-]+", "-", name.lower()).strip("-") or "session"
    suffix = hashlib.sha256(name.encode("utf-8")).hexdigest()[:20]
    return f"{slug[:43]}-{suffix}"


def request_identity(fixture, name, spec):
    """Find the same immutable request, or name a fresh request from its full content."""
    identity = hashlib.sha256(json.dumps(spec, sort_keys=True, separators=(",", ":")).encode()).hexdigest()
    requests = fixture / "requests"
    original = dict(spec, label=name.replace(".", "-"))
    corrected = dict(spec, label=original["label"].lower())
    matches, corrected_matches = [], []
    rejected_draft = False
    for path in requests.glob("*.json"):
        previous = json.loads(path.read_text(encoding="utf-8"))
        # Neither the same working root nor the same data directory may be registered twice.
        if (pathlib.Path(previous["root"]) != pathlib.Path(spec["root"])
                and pathlib.Path(previous["data"]) != pathlib.Path(spec["data"])):
            continue
        if previous == spec:
            matches.append(path)
        elif previous == original and not re.fullmatch(r"[a-z0-9_-]{1,64}", original["label"]):
            response = fixture / "responses" / path.name
            if response.is_file():
                answer = json.loads(response.read_text(encoding="utf-8"))
                if (answer.get("ok") is False and "IndexSetup draft refused" in answer.get("error", "")
                        and '"code":"invalid_registry_request"' in answer["error"]):
                    rejected_draft = True
                    continue
            raise ValueError("existing request has an uncertain outcome; refusing another registration")
        elif previous == corrected and re.fullmatch(r"[a-z0-9_-]{1,64}", corrected["label"]):
            corrected_matches.append(path)
        else:
            raise ValueError("existing fixture request conflicts with this root or data directory")
    if len(matches) + len(corrected_matches) > 1:
        raise ValueError("multiple fixture requests could own this registration")
    if matches:
        return matches[0], spec
    if corrected_matches:
        # A pre-fix free replay can be adopted only after its exact predecessor's draft refusal.
        if not rejected_draft and corrected != original:
            raise ValueError("existing lowercase request has no matching rejected predecessor")
        return corrected_matches[0], corrected
    return requests / f"index-{identity}.json", spec


def prepare_indexed(args: argparse.Namespace, home: pathlib.Path, output: pathlib.Path, name: str, arm: str) -> dict:
    """Return the fixture publication for this checked working directory and requested profile."""
    import time
    guard = HERE / "checked_cost_fixture.ps1"
    if not (output / "work").is_dir():
        made = subprocess.run(["pwsh", "-NoProfile", "-File", str(guard), "-Mode", "Prepare", "-Session", str(output),
                               "-Snapshot", str(home / "tree")], capture_output=True, text=True)
        if made.returncode:
            raise ValueError(f"prepare failed: {made.stderr.strip()[-300:]}")
    root = (output / "work").resolve(strict=True)
    spec = {"root": str(root), "data": str((args.series / f"{name}.index-data").resolve()), "label": collection_label(name)}
    if arm in HERON:
        spec["profile"] = arm
    request, spec = request_identity(args.heron_fixture, name, spec)
    response = args.heron_fixture / "responses" / request.name
    if response.exists() and not request.exists():
        raise ValueError("fixture response has no matching request")
    if arm in HERON:
        guard_receipt(pathlib.Path(spec["data"]))
    publish(request, spec, arm in HERON)
    deadline = time.monotonic() + 1500
    while not response.is_file():
        if time.monotonic() > deadline:
            raise ValueError("index request timed out")
        time.sleep(2)
    if arm in HERON:
        guard_receipt(response, after=True)
    answer = json.loads(response.read_text(encoding="utf-8"))
    if not answer.get("ok"):
        raise ValueError(f"index failed: {answer.get('error', '')[:300]}")
    if arm in HERON:
        checked_publication(answer, root, arm)
    return answer


def checked_delivery(data, arm):
    evidence = data.get("hook_delivery") or {}
    publication = (data.get("product_hooks") or {}).get("fixture_publication") or {}
    if (evidence.get("valid") is not True or evidence.get("profile") != arm
            or evidence.get("settings_digest") != publication.get("settings_digest")
            or not evidence.get("session_id") or not evidence.get("events", {}).get("session_start")):
        raise ValueError(f"no valid service-observed {arm} treatment for the paid actor session")
    return evidence["events"]


def check_verification(data, arguments):
    if "--verification" in arguments:
        verification = data.get("verification") or {}
        profile_path = pathlib.Path(arguments[arguments.index("--verification") + 1])
        if (not verification.get("surface_valid") or verification.get("incomplete_calls")
                or verification.get("source_sha256") != hashlib.sha256(profile_path.read_bytes()).hexdigest()):
            raise ValueError("visible verification incomplete or profile changed")


def check_grade(result, task, task_digest):
    if (result.get("task") != task["id"] or result.get("task_sha256") != task_digest
        or ("check" in task and (result.get("graded") is not True or not isinstance(result.get("passed"), bool)))
        or ("check" not in task and not (result.get("kind") == "research" and result.get("answer")))):
        raise ValueError("missing or mismatched grading evidence")


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--series", required=True, type=pathlib.Path)
    parser.add_argument("--snapshots", required=True, type=pathlib.Path)
    parser.add_argument("--repos", required=True, type=pathlib.Path)
    parser.add_argument("--tasks", required=True, nargs="+", type=pathlib.Path)
    parser.add_argument("--repeats", type=int, default=2)
    parser.add_argument("--first-repeat", type=int, default=1)
    parser.add_argument("--model", default="claude-sonnet-5-5")
    parser.add_argument("--ceiling", required=True, type=Decimal, help="USD; no session starts at or past it")
    parser.add_argument("--reserve-per-session", type=Decimal, default=Decimal("1"), help="USD assumed for the next session")
    parser.add_argument("--count-spend", nargs="*", default=[], type=pathlib.Path, help="other series folders that count")
    parser.add_argument("--heron-part", type=int, choices=(1, 2), help="pin the phase ceiling and private candidate scope")
    parser.add_argument("--frozen-predecessor", type=pathlib.Path, action="append", default=[],
                        help="closed series billed to this Heron phase; repeat for each predecessor")
    parser.add_argument("--actor-profiles", type=pathlib.Path, help="fixed visible verification overrides, <task-id>.json")
    parser.add_argument("--arms", nargs="+", default=["plain"], choices=["plain", "map", "map-tests", "airk-hooks", *HERON],
                        help="plain (control), map (session-start map) or map-tests (map plus covering tests after an edit); "
                             "arms of one task and repeat run back to back")
    parser.add_argument("--heron-fixture", type=pathlib.Path,
                        help="folder of a running heron_fixture (airk-cli/tests/agent_hooks.rs), for the airk-hooks arm")
    parser.add_argument("--airkctl", type=pathlib.Path, help="the airkctl built with the service under test, for airk-hooks")
    parser.add_argument("--maps", type=pathlib.Path, help="folder of hand-written maps, <repository>.md, for the map arms")
    args = parser.parse_args(argv)
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    for field in ("series", "snapshots", "repos", "heron_fixture", "airkctl", "maps", "actor_profiles"):
        value = getattr(args, field)
        if value:
            setattr(args, field, value.resolve())
    args.tasks = [path.resolve(strict=True) for path in args.tasks]
    checked = bool(set(args.arms) & HERON.keys()) or bool(args.heron_fixture)
    if not (args.ceiling.is_finite() and args.ceiling > 0 and args.reserve_per_session.is_finite() and args.reserve_per_session >= 0):
        parser.error("supply a positive ceiling and nonnegative reserve")
    if set(args.arms) & HERON.keys() and not (args.heron_fixture and args.airkctl and args.airkctl.is_file()):
        parser.error("Heron requires a private fixture and its matched airkctl")
    if checked:
        guard_receipt(args.series)
    args.series.mkdir(parents=not checked, exist_ok=True)
    if checked:
        guard_receipt(args.series, after=True)
    if args.frozen_predecessor and not args.heron_part:
        parser.error("frozen predecessors require --heron-part")
    if args.heron_part and (not checked or args.count_spend or args.ceiling != {1: 25, 2: 20}[args.heron_part]
            or not set(args.arms).issubset({1: {"plain", "cover-only"}, 2: {"small-map", "default-map"}}[args.heron_part])):
        parser.error("Heron part must match fixture, phase arms and ceiling; use frozen predecessors to carry spend")
    with budget_lock(args.series) if args.heron_part else nullcontext():
        return run_series(args, checked)


def run_series(args, checked):
    if args.heron_part and (args.series / "stop-after-pair").exists():
        raise ValueError("series closed to new pairs by the integration owner")
    if (args.series / "budget-scope.json").exists() and not args.heron_part:
        raise ValueError("this series requires its frozen Heron phase budget")
    phase_spend(args)
    log = args.series / "series.jsonl"
    rows = [json.loads(line) for line in log.read_text(encoding="utf-8").splitlines()] if log.is_file() else []
    done = {row["session"]: row for row in rows}
    if len(done) != len(rows):
        raise ValueError("duplicate session in series log")
    if checked and args.reserve_per_session <= 0:
        raise ValueError("checked series require a positive per-session reserve and cap")
    for repeat in range(args.first_repeat, args.first_repeat + args.repeats):
        for task_file, arm in [(t, a) for t in args.tasks for a in args.arms]:
            task = json.loads(task_file.read_text(encoding="utf-8"))
            name = f"{task['id']}.{arm}.r{repeat}"
            if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._-]*", task["id"]):
                raise ValueError("unsafe task ID")
            output = args.series / name
            receipt = output / "session.json"
            grade = output / "grade" / "grade.json"
            task_digest = hashlib.sha256(task_file.read_bytes()).hexdigest()
            if name in done:
                if not receipt.is_file() or not grade.is_file():
                    raise ValueError(f"{name}: logged session is missing its model or grading receipt")
                previous = json.loads(receipt.read_text(encoding="utf-8"))
                if not previous.get("completed") or previous.get("exit_code") != 0 or previous.get("timed_out"):
                    raise ValueError(f"{name}: logged session has a failed model receipt")
                prior_grade = json.loads(grade.read_text(encoding="utf-8"))
                check_grade(prior_grade, task, task_digest)
                row = done[name]
                if (row.get("runner_exit") != 0 or row.get("completed") is not True
                        or row.get("graded") != prior_grade["graded"] or row.get("passed") != prior_grade.get("passed")
                        or row.get("cost_usd") != previous.get("cost_usd") or previous.get("model") != args.model):
                    raise ValueError(f"{name}: incomplete or inconsistent session row")
                if checked:
                    home = args.snapshots / task["id"]
                    original = json.loads((home / "prepared.json").read_text(encoding="utf-8"))
                    if original.get("task_sha256") != task_digest:
                        raise ValueError(f"{name}: prepared task changed")
                    check_verification(previous, actor_arguments(original["runner_arguments"], args.actor_profiles, task))
                if arm in HERON:
                    product = previous.get("product_hooks") or {}
                    if product.get("profile") != arm:
                        raise ValueError(f"{name}: recorded actor profile differs")
                    checked_publication(product.get("fixture_publication") or {}, output / "work", arm)
                    if row.get("hook_events") != checked_delivery(previous, arm):
                        raise ValueError(f"{name}: logged treatment differs from the actor receipt")
                continue
            total = phase_spend(args)
            if not receipt.exists() and (total >= args.ceiling or total + args.reserve_per_session > args.ceiling):
                print(f"STOP before {name}: spent ${total:.2f}, ceiling ${args.ceiling:.2f}")
                return 2
            repo = args.repos / REPOSITORY_FOLDER.get(task["repository"].lower(), task["repository"])
            home = args.snapshots / task["id"]
            if not (home / "prepared.json").is_file():
                if checked:
                    raise ValueError(f"prepare and freeze the snapshot before the checked series: {home}")
                made = run(["study_session.py", "prepare", "--task", str(task_file), "--repo", str(repo),
                            "--snapshots", str(args.snapshots)])
                if made.returncode:
                    print(f"{name}: prepare failed: {made.stderr.strip()[-300:]}")
                    return 1
            prepared = json.loads((home / "prepared.json").read_text(encoding="utf-8"))
            if checked and prepared.get("task_sha256") != hashlib.sha256(task_file.read_bytes()).hexdigest():
                raise ValueError(f"prepared task identity changed: {name}")
            arguments = prepared["runner_arguments"]
            if checked or args.actor_profiles:
                arguments = actor_arguments(arguments, args.actor_profiles, task)
            extra = []
            if arm in HERON or arm == "airk-hooks":
                # The session folder is prepared and indexed by the product service before the agent starts.
                ready_path = args.heron_fixture / "ready.json"
                guard_receipt(ready_path, after=True)
                ready = json.loads(ready_path.read_text(encoding="utf-8"))
                treatment = "default-map" if arm == "airk-hooks" and "profiles" in ready else arm
                if treatment in HERON and treatment not in ready.get("profiles", {}):
                    raise ValueError(f"fixture did not register profile {treatment}")
                publication = prepare_indexed(args, home, output, name, treatment)
                hooks_file = args.series / f"{name}.product-hooks.json"
                hook_config = {"airkctl": str(args.airkctl), "control": ready["control"]}
                if treatment in HERON:
                    if publication["settings_digest"] != ready["profiles"][treatment]["settings_digest"]:
                        raise ValueError(f"{name}: effective settings differ from the frozen fixture configuration")
                    hook_config.update(profile=treatment, fixture_publication=publication)
                publish(hooks_file, hook_config, checked)
                extra = ["--product-hooks", str(hooks_file), "--prepared-work"]
            elif arm != "plain":
                # The hook's own files sit beside the session folder, which the runner creates itself.
                profile = home / "profile.json"
                config = {"map": str((args.maps / f"{task['repository'].lower()}.md").resolve(strict=True)),
                          "tests": arm == "map-tests", "profile": str(profile) if profile.is_file() else None,
                          "state": str((args.series / f"{name}.hook-state.json").resolve()),
                          "log": str((args.series / f"{name}.hook-log.jsonl").resolve())}
                config_file = args.series / f"{name}.hooks.json"
                config_file.write_text(json.dumps(config, indent=1), encoding="utf-8")
                extra = ["--study-hooks", str(config_file)]
            if receipt.is_file():
                # A session that ran outside this script (the pilot) is recorded and graded, not run again.
                session = subprocess.CompletedProcess([], 0, "", "")
            else:
                # Recheck immediately before launch, including time spent preparing the index.
                remaining = args.ceiling - phase_spend(args)
                if remaining <= 0 or remaining < args.reserve_per_session:
                    print(f"STOP before {name}: remaining phase balance ${remaining}")
                    return 2
                cap = min(remaining, args.reserve_per_session) if checked else remaining
                session = run(["agent_cost_run.py", *arguments, *extra, "--model", args.model, "--max-round-trips", "80",
                               "--max-budget-usd", format(cap, "f"), "--output", str(output)])
            record = {"session": name, "task": task["id"], "arm": arm, "kind": task["kind"], "width": task["width"],
                      "repository": task["repository"], "runner_exit": session.returncode}
            if receipt.is_file():
                data = json.loads(receipt.read_text(encoding="utf-8"))
                if arm in HERON:
                    record["hook_events"] = checked_delivery(data, arm)
                if session.returncode or data.get("exit_code") != 0 or not data.get("completed") or data.get("timed_out"):
                    raise ValueError(f"{name}: model run failed; retained receipt {receipt}")
                if arm in HERON and data.get("product_hooks") != hook_config:
                    raise ValueError(f"{name}: session receipt lacks the selected treatment")
                if checked:
                    check_verification(data, arguments)
                hooks = (data.get("study_hooks") or {}).get("events") or []
                record.update(hook_added_bytes=sum(e.get("added_bytes") or 0 for e in hooks),
                              hook_additions=sum(1 for e in hooks if e.get("added_bytes")))
                if arm in HERON:
                    record.update(hook_added_bytes=sum(v["bytes"] for v in record["hook_events"].values()),
                                  hook_additions=sum(v["additions"] for v in record["hook_events"].values()))
                record.update(cost_usd=data.get("cost_usd"), round_trips=data.get("round_trips"),
                              completed=data.get("completed"), tool_uses=data.get("tool_uses"),
                              wall_seconds=data.get("wall_seconds"),
                              test_runs=len((data.get("verification") or {}).get("runs") or []))
                graded = None if grade.is_file() else run(
                    ["study_session.py", "grade", "--task", str(task_file), "--repo", str(repo),
                     "--session", str(output), "--out", str(output / "grade")])
                if grade.is_file():
                    result = json.loads(grade.read_text(encoding="utf-8"))
                    if graded and graded.returncode:
                        raise ValueError(f"{name}: grading process failed")
                    check_grade(result, task, task_digest)
                    record.update(graded=result.get("graded"), passed=result.get("passed"), caught=result.get("caught"))
                else:
                    raise ValueError(f"{name}: grading failed: {graded.stderr.strip()[-300:]}")
            else:
                raise ValueError(f"{name}: missing model receipt: {session.stderr.strip()[-300:]}")
            if checked:
                guard_receipt(log)
            with log.open("a", encoding="utf-8", newline="\n") as stream:
                stream.write(json.dumps(record) + "\n")
            if checked:
                guard_receipt(log, after=True)
            print(f"{name}: cost {record.get('cost_usd')} trips {record.get('round_trips')} "
                  f"tests {record.get('test_runs')} passed {record.get('passed')}")
    print(f"series complete; spent ${phase_spend(args):.2f} counted against ${args.ceiling:.2f}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
