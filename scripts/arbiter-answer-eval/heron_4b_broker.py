# SPDX-License-Identifier: Apache-2.0
"""Authenticated local scoring and bounded cache lookup for the private 4B hook study."""
from contextlib import contextmanager
import hmac
import json
import math
import os
import re
import socketserver
import threading
import time

from agent_cost_run import hook_path
from heron_g1_hook_replay import require, sha
from study_series import guard_receipt

MODEL = "Qwen3-Reranker-4B"
MODEL_SHA = "6ccaa5d2624041d796617f21437c208dfeecefd82e3ad740645935d95db571f9"
ARMS = ("study-no4b", "study-4b")
INSTRUCTION = "Rank the verified source passages by how directly each helps answer the code tracing clues supplied by the hook."


def encoded(value):
    return json.dumps(value, sort_keys=True, ensure_ascii=False, separators=(",", ":"), allow_nan=False).encode()


def matchable(data):
    # Index, publication, workspace, live session and complete request binding are checked per call.
    return {k: data[k] for k in ("target", "target_hash", "returned", "clues", "candidates")}


def scoring(capture, state_path):
    from arbiter_judge_service import stats, verified_client

    guard_receipt(state_path, after=True)
    state = json.loads(state_path.read_bytes())
    score = verified_client(state_path)
    identity = state["verified_model"]
    require(sha(encoded({k: identity[k] for k in ("model", "revision", "publisher_blobs")})) == MODEL_SHA,
            "authenticated weights manifest does not match native study pin")
    before = stats(state["address"])
    evidence = matchable(capture["input"])
    candidates = evidence["candidates"]
    query = evidence["clues"]
    require(isinstance(query, str) and 0 < len(query.encode()) <= 2048, "invalid bounded native clues")
    start = time.monotonic_ns()
    scores = score(INSTRUCTION, [(query, row["document"]) for row in candidates])
    elapsed = (time.monotonic_ns() - start) // 1000
    after = stats(state["address"])
    require(before["instance"] == after["instance"] == state["instance"]
            and before["verified_model"] == after["verified_model"] == identity
            and after["judgments"] - before["judgments"] == len(candidates)
            and len(scores) == len(candidates) and all(type(x) in (int, float) and math.isfinite(x)
            and 0 <= x <= 1 for x in scores), "missing actual per-pair 4B judgments")
    clipped = after["clipped"] - before["clipped"]
    require(clipped == 0 and elapsed > 0, "4B comparison inputs were truncated or inference was unmeasured")
    return {"schema": "airk.private.heron-4b-scores/1", "model": MODEL, "model_sha256": MODEL_SHA,
            "model_identity": identity, "instance": state["instance"], "capture_binding": capture["binding"],
            "evidence": evidence, "query": query, "instruction": INSTRUCTION, "scores": scores,
            "original": [r["id"] for r in candidates],
            "ordered": [candidates[i]["id"] for i in sorted(range(len(scores)), key=lambda i: (-scores[i], i))],
            "scoring_us": elapsed, "stats_before": before, "stats_after": after, "clipped": clipped}


class Cache:
    def __init__(self, token, admission, scored=None, score_hash=None):
        self.token, self.admission = token, admission
        self.second_hint = os.environ.get("AIRK_STUDY_4B_SECOND_HINT") == "1"
        self.scored, self.score_hash = scored, score_hash
        self.requests = []
        self.rejections = []
        if scored:
            rows = scored["evidence"]["candidates"]
            ids = [r["id"] for r in rows]
            values = scored["scores"]
            require(scored["model"] == MODEL and scored["model_sha256"] == MODEL_SHA and scored["query"] == scored["evidence"]["clues"]
                    and scored["original"] == ids and len(values) == len(ids)
                    and all(math.isfinite(v) and 0 <= v <= 1 for v in values)
                    and scored["ordered"] == [ids[i] for i in sorted(range(len(ids)), key=lambda i: (-values[i], i))]
                    and scored["clipped"] == 0 and scored["scoring_us"] > 0 and re.fullmatch("[a-f0-9]{64}", score_hash),
                    "invalid cached 4B scoring receipt")

    def observed(self, expected):
        require(len(self.requests) == expected, f"expected {expected} admitted requests, got {len(self.requests)}; "
                f"authenticated scope mismatches: {self.rejections}")
        return self.requests

    def reply(self, req):
        require(isinstance(req.get("token"), str) and hmac.compare_digest(req["token"], self.token)
                and req.get("schema") == "airk.study.4b.request/1" and req.get("arm") in ARMS,
                "unrecognized or unbound study request")
        data, arm = req["input"], req["arm"]
        binding = sha(encoded(data))
        require(hmac.compare_digest(binding, req["binding"]), "invalid request binding")
        response = {"schema": "airk.study.4b.miss/1", "binding": binding, "token": self.token}
        scope = self.admission["prepared"][arm]
        def path_key(path):
            return os.path.normcase(os.path.normpath(hook_path(path)))

        actual = {"root": path_key(data["root"]), "publication": data["publication"], "target": data["target"],
                  "target_hash": data["target_hash"], "returned": data["returned"], "has_clues": bool(data["clues"]),
                  "client": data["session"]["client"], "agent": bool(data["session"].get("agent"))}
        expected = {"root": path_key(scope["root"]), "publication": scope["publication"],
                    "target": self.admission["target"], "target_hash": self.admission["target_hash"],
                    "returned": self.admission["returned"], "has_clues": True, "client": "claude-code", "agent": False}
        if "index" in scope:
            actual["index"], expected["index"] = data["index"], scope["index"]
        differences = {k: {"observed": value, "expected": expected[k]} for k, value in actual.items() if value != expected[k]}
        if differences:
            if len(self.rejections) < 8:
                self.rejections.append({"binding": binding, "arm": arm, "mismatches": differences})
            return response
        rows = data["candidates"]
        require(2 <= len(rows) <= 16 and len({r["id"] for r in rows}) == len(rows)
                and all(isinstance(r["document"], str) and r["document"] and re.fullmatch("cover-candidate:[a-f0-9]{64}", r["id"])
                        and re.fullmatch("[a-f0-9]{64}", r["test_hash"]) for r in rows), "invalid native roster")
        # Capture a bounded in-memory observation; never persist the process capability.
        observation = {"arm": arm, "binding": binding, "input": data}
        if len(self.requests) < 64:
            self.requests.append(observation)
        if (arm == "study-4b" and self.scored and matchable(data) == self.scored["evidence"]
                and data["index"] == scope["index"]):
            response.update(schema="airk.study.4b.response/1", model=MODEL, model_sha256=MODEL_SHA,
                            receipt_sha256=self.score_hash, scoring_us=self.scored["scoring_us"],
                            ordered=self.scored["ordered"])
            if self.second_hint:
                response["scores"] = self.scored["scores"]
        return response


@contextmanager
def broker(admission, scored=None, score_hash=None):
    token, addr = (os.environ["AIRK_STUDY_4B_" + k] for k in ("TOKEN", "ADDR"))
    host, port = addr.rsplit(":", 1)
    require(host == "127.0.0.1" and re.fullmatch("[a-f0-9]{64}", token)
            and os.environ["AIRK_STUDY_4B_MODEL_SHA256"] == MODEL_SHA, "invalid private broker environment")
    cache = Cache(token, admission, scored, score_hash)

    class Handler(socketserver.StreamRequestHandler):
        def handle(self):
            self.connection.settimeout(.15)
            try:
                line = self.rfile.readline(65538)
                if not line.endswith(b"\n") or len(line) > 65537:
                    return
                response = cache.reply(json.loads(line))
                self.wfile.write(encoded(response) + b"\n")
                # The native client closes after reading one line. Let it close first so the
                # private Windows port can be rebound by the next study stage.
                self.rfile.read(1)
            except (KeyError, TypeError, ValueError, OSError):
                return

    with socketserver.TCPServer((host, int(port)), Handler) as server:
        worker = threading.Thread(target=server.serve_forever, kwargs={"poll_interval": .05}, daemon=True)
        worker.start()
        try:
            yield cache
        finally:
            server.shutdown()
            worker.join()
