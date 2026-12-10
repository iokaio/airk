# SPDX-License-Identifier: Apache-2.0
"""Regrade a retained MiniLM pilot receipt against its pinned Git bytes.

This is a CPU embedding/retrieval component experiment, not canonical AIRK,
Workbench, MCP, sufficiency or downstream-agent qualification.
"""
import argparse
import hashlib
import json
import math
from pathlib import Path
import re
import subprocess

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def git_bytes(revision, path):
    if not re.fullmatch(r"[0-9a-f]{40}", revision) or path.startswith(("/", "\\")) or ".." in Path(path).parts:
        raise ValueError("invalid fixed source identity")
    return subprocess.check_output(["git", "-c", f"safe.directory={ROOT.as_posix()}",
                                    "show", f"{revision}:{path}"], cwd=ROOT)


def documents(corpus):
    result = []
    for source in corpus["sources"]:
        data = git_bytes(corpus["revision"], source["path"])
        if sha256(data) != source["sha256"]:
            raise ValueError(f"frozen corpus source differs: {source['path']}")
        lines = data.decode("utf-8").splitlines(keepends=True)
        # This fixed developer recipe does not reproduce native extraction.
        for start in range(0, len(lines), 20):
            text = "".join(lines[start:start + 24])
            result.append({"id": f"{source['path']}:{start + 1}", "path": source["path"],
                           "start_line": start + 1, "end_line": min(start + 24, len(lines)),
                           "source_sha256": source["sha256"], "text": text})
    if not result:
        raise ValueError("empty corpus")
    return result


def gold_sets(tasks, docs):
    ids = set()
    result = {}
    for task in tasks:
        if task["id"] in ids or task["split"] not in {"train", "development", "calibration"}:
            raise ValueError("duplicate task or invalid pilot split")
        ids.add(task["id"])
        groups = []
        for role in task["required_evidence"]:
            matched = {index for index, doc in enumerate(docs)
                       if doc["path"] == role["path"] and role["anchor"] in doc["text"]}
            if not matched:
                raise ValueError(f"missing independent gold anchor: {task['id']}/{role['role']}")
            groups.append(matched)
        if not groups:
            raise ValueError("task has no independent evidence roles")
        result[task["id"]] = groups
    if not result:
        raise ValueError("empty task selection")
    return result


def assess(ranked, groups, top_k):
    selected = set(ranked[:top_k])
    hit = [bool(selected & group) for group in groups]
    relevant = set().union(*groups)
    gains = [int(index in relevant) / math.log2(rank + 2) for rank, index in enumerate(ranked[:top_k])]
    ideal = sum(1 / math.log2(rank + 2) for rank in range(min(top_k, len(relevant))))
    return {"role_recall": sum(hit) / len(hit), "all_roles": all(hit),
            "ndcg": sum(gains) / ideal, "roles_hit": hit}



def regrade(corpus, receipt):
    """Recompute both cutoffs from the retained hits and original source bytes."""
    docs = documents(corpus)
    by_id = {doc["id"]: index for index, doc in enumerate(docs)}
    gold = gold_sets(corpus["tasks"], docs)
    if receipt["source_revision"] != corpus["revision"] or receipt["sources"] != corpus["sources"]:
        raise ValueError("Pilot source identity differs")
    if len(receipt["tasks"]) != len(corpus["tasks"]) or receipt["documents"] != len(docs):
        raise ValueError("Pilot population differs")
    for task, ranked in zip(corpus["tasks"], receipt["tasks"], strict=True):
        if any(task[name] != ranked[name] for name in ("id", "question", "required_evidence", "split")):
            raise ValueError("Pilot task identity differs")
        order = []
        for hit in ranked["hits"]:
            doc = docs[by_id[hit["id"]]]
            if any(hit[name] != value for name, value in doc.items() if name != "text"):
                raise ValueError("Pilot hit source location differs")
            if hit["text_sha256"] != sha256(doc["text"].encode()):
                raise ValueError("Pilot hit source bytes differ")
            order.append(by_id[hit["id"]])
        if len(order) != min(10, len(docs)) or len(set(order)) != len(order):
            raise ValueError("Pilot ranking is incomplete or duplicated")
        for cutoff in (5, 10):
            if assess(order, gold[task["id"]], cutoff) != ranked[f"at_{cutoff}"]:
                raise ValueError(f"Pilot grade differs for {task['id']} at {cutoff}")
    return len(gold)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--corpus", type=Path, default=HERE / "pilot.json")
    parser.add_argument("--receipt", type=Path, required=True)
    parser.add_argument("--receipt-sha256", required=True)
    args = parser.parse_args()
    raw = args.receipt.read_bytes()
    if sha256(raw) != args.receipt_sha256:
        parser.error("Retained pilot receipt hash differs")
    receipt = json.loads(raw)
    corpus = args.corpus.read_bytes()
    if receipt["schema"] != "airk.development-retrieval-baseline/1" or receipt["corpus_sha256"] != sha256(corpus):
        parser.error("Pilot corpus or receipt schema differs")
    count = regrade(json.loads(corpus), receipt)
    print(f"Reproduced both retrieval cutoffs for {count} retained pilot tasks")


if __name__ == "__main__":
    main()
