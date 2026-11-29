# SPDX-License-Identifier: Apache-2.0
import json
import subprocess
import unittest
from unittest.mock import patch

from heron_4b_publication import bind_publication, bind_settled_publication
from heron_g1_hook_replay import sha


class ServingPublicationTests(unittest.TestCase):
    def test_settled_observation_waits_only_for_progress_on_same_index(self):
        prior = "airk-r1:" + "a" * 32 + ":6:" + "b" * 64
        live = prior.replace(":6:", ":11:").replace("b" * 64, "c" * 64)
        args = ("signed.exe", "control", {"publication": prior}, "case", "src/Target.cs", "digest")
        def status(token, state, index="idx_a"):
            row = {"publication": {"token": token}, "cached": False, "index_state": "available",
                   "discovery_readiness": {"state": "ready"}, "read_scope": {"source": "named", "index_ids": [index]},
                   "semantic_readiness": {"state": state, "completed_artifacts": 1 if state == "ready" else 0,
                                          "selected_artifacts": 1}}
            return subprocess.CompletedProcess([], 0, json.dumps({"structuredContent": row}).encode(), b"")
        covering = {"publication": live, "publication_observation": {"links": [], "stdout_sha256": "digest"}}
        with patch("heron_4b_publication.bind_publication", return_value=covering), \
                patch("heron_4b_publication.subprocess.run") as run, patch("heron_4b_publication.time.sleep"):
            run.side_effect = [status(prior, "partial"), status(live, "ready")]
            self.assertEqual(bind_settled_publication(*args, wait_seconds=2)["index"], "idx_a")
            for remaining in [status(live, "failed"), status(live, "ready", "idx_other"),
                              status(live.replace("a" * 32, "d" * 32), "ready")]:
                run.side_effect = [status(prior, "pending"), remaining]
                with self.assertRaises(ValueError):
                    bind_settled_publication(*args, wait_seconds=2)

    def test_signed_read_binds_current_generation_and_rejects_foreign_or_stale_content(self):
        identity = "a" * 32
        prior = f"airk-r1:{identity}:6:" + "b" * 64
        live = f"airk-r1:{identity}:8:" + "c" * 64
        registration = dict(publication=prior, revision=prior, root="test-scope", profile="study-no4b")
        hashed = sha(b"target")
        args = ("signed.exe", "control", registration, "four-case-literal-r2", "src/Target.cs", hashed)
        def response(token, target_hash=hashed):
            reply = dict(schema="airk.agent.tests/1", target={"path": "src/Target.cs"},
                         hook_publication=token, target_hash=target_hash)
            return subprocess.CompletedProcess([], 0, json.dumps({"content": [
                {"type": "text", "text": json.dumps(reply)}]}).encode(), b"")
        with patch("heron_4b_publication.Path.read_bytes", return_value=b"target"), \
                patch("heron_4b_publication.subprocess.run") as run:
            run.return_value = response(live)
            observed = bind_publication(*args)
            self.assertEqual(observed["publication"], live)
            self.assertEqual(observed["registration_publication"], prior)
            self.assertEqual(registration["publication"], prior)
            command = run.call_args.args[0]
            self.assertIn("--index", command)
            self.assertEqual(json.loads(command[-1])["assist_hook"], False)
            for token, digest in [(live.replace(identity, "d"*32), hashed),
                                  (live.replace(":8:", ":5:"), hashed),
                                  (live.replace(":8:", ":6:"), hashed), (live, "f"*64)]:
                run.return_value = response(token, digest)
                with self.assertRaises(ValueError):
                    bind_publication(*args)
