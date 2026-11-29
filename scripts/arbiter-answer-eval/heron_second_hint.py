# SPDX-License-Identifier: Apache-2.0
"""Independently evaluate the preregistered optional second recommendation on an actual native response."""
import math

from heron_g1_hook_replay import require, sha

CRITERION_SHA256 = "3f26f09158563bd781a756f3b3b821d734954511b75a7997242d4c589b1d4e9d"


def decision(model, literal):
    require(len(model) == len(literal) and all(type(v) in (int, float) and math.isfinite(v) for v in model)
            and all(type(v) is int and v >= 0 for v in literal), "invalid candidate-aligned scores")
    if len(model) < 2:
        return None, []
    order = sorted(range(len(model)), key=lambda i: -model[i])
    a, b = order[:2]
    rest = order[2:]
    if any(model[i] >= model[b] for i in rest):
        return None, []
    if model[a] == model[b]:
        return "exact_model_tie", [a, b]
    if literal[b] > literal[a] and literal[b] > 0 and all(literal[a] > literal[i] for i in rest):
        return "strict_top_two_reversal", [a, b]
    return None, []


def assess_ambiguity(baseline, observed, score, witnesses):
    require(baseline["source"] == observed["source"] == "study-4b" and baseline["reason"] == observed["reason"] == "applied"
            and not baseline.get("selected_second") and baseline["selected"] == observed["selected"] == score["ordered"][0]
            and baseline["ordered"] == observed["ordered"] == score["ordered"]
            and baseline["candidates"] == observed["candidates"] == score["original"]
            and baseline["settings_digest"] == observed["settings_digest"]
            and baseline["model"]["receipt_sha256"] == observed["model"]["receipt_sha256"]
            and observed["session"] != baseline["session"], "second-hint comparison changed frozen first recommendation")
    reason, indices = decision(score["scores"], observed["literal_scores"])
    ids = [score["original"][i] for i in indices]
    actual = observed.get("selected_second")
    require(observed.get("ambiguity") == reason and (observed.get("ambiguous_pair") or []) == ids,
            "native ambiguity decision differs from independent preregistered rule")
    require(actual == (ids[1] if ids else None), "source-eligible recommendation was added or omitted incorrectly")
    first = baseline["addition"]
    second = ""
    if actual:
        w = witnesses[actual]
        second = f"\n- {w['path']}:{w['line']}: {w['test']} uses {w['symbol']}"
    require(observed["addition"] == first + second and observed["bytes"] == len((first + second).encode())
            and observed["repeat_read"] and all(r["bytes"] == 0 for r in observed["repeat_read"]["outputs"]),
            "first recommendation changed, second did not fit exactly, or repeat added bytes")
    return {"criterion_sha256": CRITERION_SHA256, "reason": reason, "first": observed["selected"],
            "second": actual, "first_sha256": sha(first.encode()), "second_suffix_sha256": sha(second.encode()),
            "extra_bytes": len(second.encode()), "repeat_bytes": 0,
            "source_witnesses": [witnesses[key] for key in [observed["selected"], actual] if key]}
