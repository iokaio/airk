# SPDX-License-Identifier: Apache-2.0
"""Generate the managed Trim I4 cases: the current storage generation, and the
replacement of the two generations before it (Decision 179).

The retained I4 fixture shapes and golden fresh ID are independent inputs.
Canonical order, saved-path values, stage expectations and SHA-256 frame
inputs come from the existing I4 fixtures and the approved state proposal.
Run with --check to compare the committed fixture bytes.
"""
import argparse
import copy
import hashlib
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parent
ROLES = {"data": "indexes", "state": "service", "cache": "service", "logs": "service"}
STATE = "airk-state/3"
GENERATION = "state-3"


def fixture(name):
    return json.loads((ROOT / name).read_bytes())


def canonical(value):
    return json.dumps(value, ensure_ascii=False, separators=(",", ":")) + "\n"


def digest(value):
    return hashlib.sha256(canonical(value).encode("utf-8")).hexdigest()


def named(rows, name):
    return next(row for row in rows if row["name"] == name)


def trim_paths(program, *namespace):
    prefix = "\\".join((r"C:\Users\fixture\AppData\Local\AIRK Service\trim", *namespace))
    return {"program": program, **{
        role: "\\".join((prefix, role, leaf)) for role, leaf in ROLES.items()
    }}


def revise_image(template, *, version, state, protocol, locations, operation_id):
    image = copy.deepcopy(template)
    record = image["record"]
    record["version"] = version
    record["contracts"].update(state=state, i1_protocol=protocol)
    record["locations"] = locations
    record["installed_by"]["operation_id"] = operation_id
    image["pointer"].update(version=version, program=locations["program"], record_sha256=digest(record))
    return image


def prepare_publication(template, *, prior, candidate, operation):
    publication = copy.deepcopy(template)
    publication.update(
        operation_id=operation["operation_id"], operation_sha256=digest(operation),
        prior=prior, candidate=candidate,
    )
    return publication


def outputs():
    recovery = fixture("setup_recovery_2.json")
    owners = fixture("setup_active_2.json")["decode_cases"]
    upgrade = named(recovery["publication_cases"], "upgrade")
    fresh = named(recovery["publication_cases"], "fresh")
    prior_template = json.loads(upgrade["text"])["prior"]
    prior = revise_image(
        prior_template, version="1.9.15", state="airk-state/1", protocol=1,
        locations=prior_template["record"]["locations"], operation_id="2a" * 16,
    )
    fresh_template = json.loads(fresh["text"])
    upgrade_template = json.loads(upgrade["text"])
    fresh_id = fresh_template["candidate"]["record"]["install_id"]
    retained_id = prior["record"]["install_id"]
    program = prior["record"]["locations"]["program"]
    # AIRK 1.9.201 kept its folders directly below the installation ID.
    generation_2 = revise_image(
        prior_template, version="1.9.201", state="airk-state/2", protocol=2,
        locations=trim_paths(program, retained_id), operation_id="2d" * 16,
    )

    record_cases, operation_cases, publication_cases, active_cases, transitions = [], [], [], [], []
    record_cases.append({"name": "generation_2", "text": canonical(generation_2["record"]),
                         "pointer": canonical(generation_2["pointer"]), "expect": "ok"})
    replacement = None
    for label, template, kind, install_id, previous, operation_id, version in [
        ("fresh", fresh_template, "install", fresh_id, None, "0e" * 16, "1.9.202"),
        ("predecessor", upgrade_template, "upgrade", retained_id, prior, "2b" * 16, "1.9.202"),
        ("previous_generation", upgrade_template, "upgrade", retained_id, generation_2, "2e" * 16, "1.9.202"),
        ("retain", upgrade_template, "upgrade", retained_id, None, "2c" * 16, "1.9.203"),
    ]:
        operation = json.loads(fresh["operation"] if previous is None and label == "fresh" else upgrade["operation"])
        operation.update(
            operation_id=operation_id, kind=kind, locations=trim_paths(program, install_id, GENERATION),
        )
        candidate = revise_image(
            template["candidate"], version=version, state=STATE, protocol=2,
            locations=operation["locations"], operation_id=operation_id,
        )
        if label == "predecessor":
            replacement = candidate
        if label == "retain":
            previous = replacement
        publication = prepare_publication(template, prior=previous, candidate=candidate, operation=operation)

        record_cases.append({"name": label, "text": canonical(candidate["record"]),
                             "pointer": canonical(candidate["pointer"]), "expect": "ok"})
        operation_cases.append({"name": label, "text": canonical(operation),
                                "now_unix_ms": operation["created_unix_ms"], "expect": "ok"})
        publication_cases.append({"name": label, "text": canonical(publication),
                                  "operation": canonical(operation), "expect": "ok"})

        template_name = "fresh_absent" if label == "fresh" else "admitted"
        active = json.loads(named(owners, template_name)["text"])
        active.update(operation=operation, operation_sha256=digest(operation))
        active["target"]["publication"] = publication
        if label in ("predecessor", "previous_generation"):
            for role in ROLES:
                active["selected_roots"][role] = {"initial": {"state": "absent"}, "created": None}
        staged = json.loads(named(owners, "fresh_staged")["text"])["selected_roots"]
        stages = ["admitted"]
        if label != "retain":
            stages += ["one_root_created", "all_roots_created"]
        stages += ["prepared", "pair_published", "settled"]
        for index, step in enumerate(stages, 1):
            active.update(sequence=index, stage="admitted" if step.endswith("_created") else step)
            if step == "one_root_created":
                active["selected_roots"]["data"] = staged["data"]
            if step == "all_roots_created":
                for role in (("program", *ROLES) if label == "fresh" else ROLES):
                    active["selected_roots"][role] = staged[role]
            name = label + "_" + step
            active_cases.append({"name": name, "text": canonical(active),
                                 "operation": canonical(operation), "expect": "ok"})
            if index > 1:
                transitions.append({"before": label + "_" + stages[index - 2], "after": name, "expect": "ok"})

    mismatched = {**operation, "operation_id": "44" * 16}
    operation_cases.append({"name": "expired", "text": canonical(operation),
                            "now_unix_ms": operation["expires_unix_ms"] + 1, "expect": "setup_operation_expired"})
    publication_cases.append({**publication_cases[-1], "name": "foreign publication request",
                              "operation": canonical(mismatched), "expect": "install_file_malformed"})
    active_cases.append({**active_cases[-1], "name": "foreign active request",
                         "operation": canonical(mismatched), "expect": "install_file_malformed"})
    transitions.append({"before": "predecessor_one_root_created", "after": "predecessor_pair_published",
                        "expect": "refused"})

    return {
        "i4_trim_cases.json": {"schema": "airk.split-fixture.i4-trim-cases/1", "records": record_cases,
                               "operations": operation_cases},
        "setup_recovery_trim_2.json": {"schema": "airk.split-fixture.setup-recovery-trim/1",
                                       "publication_cases": publication_cases},
        "setup_active_trim_2.json": {"schema": "airk.split-fixture.setup-active-trim/1", "decode_cases": active_cases,
                                     "transitions": transitions},
    }


if __name__ == "__main__":
    arguments = argparse.ArgumentParser()
    arguments.add_argument("--check", action="store_true")
    check = arguments.parse_args().check
    for filename, value in outputs().items():
        path = ROOT / filename
        expected = (json.dumps(value, ensure_ascii=False, indent=2) + "\n").encode("utf-8")
        if check:
            if path.read_bytes() != expected:
                raise SystemExit(f"fixture drift: {path}")
        else:
            path.write_bytes(expected)
