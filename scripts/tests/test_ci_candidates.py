# SPDX-License-Identifier: Apache-2.0
import copy
import hashlib
import importlib.util
import io
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
import zipfile

spec = importlib.util.spec_from_file_location("ci_candidates", Path(__file__).parents[1] / "ci-candidates.py")
candidates = importlib.util.module_from_spec(spec)
spec.loader.exec_module(candidates)
COMMIT = "a" * 40


def run_fixture():
    return dict(id=123, run_attempt=1, head_sha=COMMIT, head_branch="main", event="push",
                path=".github/workflows/ci.yml", workflow_id=42, status="completed", conclusion="success",
                repository=dict(full_name="iokaio/airk"), head_repository=dict(full_name="iokaio/airk"))


def artifacts_fixture():
    return split_artifacts(SPLIT_PRODUCER)


class CandidateTests(unittest.TestCase):
    def test_called_downloads_verifies_the_published_tag_against_the_checkout_sha(self):
        with patch.dict("os.environ", {"GITHUB_REF_NAME": "main", "GITHUB_SHA": COMMIT}, clear=True), \
                patch("sys.argv", ["ci-candidates.py", "tag", "--tag", "v1.9.0"]), \
                patch.object(candidates, "checkout_version", return_value="1.9.0"), \
                patch.object(candidates, "verify_tag") as verify:
            candidates.main()
        verify.assert_called_once_with("v1.9.0", COMMIT)

    def signed_release_fixture(self):
        run = {**run_fixture(), "event": "workflow_dispatch", "path": ".github/workflows/github-release.yml"}
        job = dict(name="assemble", conclusion="success", started_at="2026-11-03T01:00:00Z",
                   completed_at="2026-11-03T01:02:00Z")
        artifact = dict(id=9, name=f"airk-release-{COMMIT}-123-1", expired=False,
                        digest="sha256:" + "a" * 64, created_at="2026-11-03T01:01:00Z",
                        workflow_run=dict(id=123, head_sha=COMMIT, head_branch="main"))
        def respond(path, paginate=False):
            if path == "actions/runs/123":
                return run
            if path == "actions/workflows/github-release.yml":
                return dict(id=42)
            if path == "actions/runs/123/attempts/1/jobs?per_page=100":
                return [dict(jobs=[job])]
            if path == "actions/runs/123/artifacts?per_page=100":
                return [dict(artifacts=[artifact])]
            raise AssertionError(path)
        return run, job, artifact, respond

    def test_signed_release_pins_successful_exact_attempt_and_upload_interval(self):
        for mutation in (None, "unsigned_workflow", "workflow_id", "failed", "not_complete", "job_failed",
                         "branch", "fork", "expired", "wrong_attempt", "digest", "origin", "old_upload"):
            run, job, artifact, respond = self.signed_release_fixture()
            if mutation == "unsigned_workflow": run["path"] = ".github/workflows/extension-release.yml"
            elif mutation == "workflow_id": run["workflow_id"] = 99
            elif mutation == "failed": run["conclusion"] = "failure"
            elif mutation == "not_complete": run["status"] = "in_progress"
            elif mutation == "job_failed": job["conclusion"] = "failure"
            elif mutation == "branch": run["head_branch"] = "feature"
            elif mutation == "fork": run["head_repository"]["full_name"] = "foreign/airk"
            elif mutation == "expired": artifact["expired"] = True
            elif mutation == "wrong_attempt": artifact["name"] = f"airk-release-{COMMIT}-123-2"
            elif mutation == "digest": artifact["digest"] = "sha256:bad"
            elif mutation == "origin": artifact["workflow_run"]["head_sha"] = "b" * 40
            elif mutation == "old_upload": artifact["created_at"] = "2026-11-02T01:01:00Z"
            with self.subTest(mutation=mutation), patch.object(candidates, "api", side_effect=respond):
                if mutation:
                    with self.assertRaises(ValueError): candidates.attest_signed_release(123, COMMIT)
                else:
                    record = candidates.attest_signed_release(123, COMMIT)
                    self.assertEqual(record["artifact"], dict(id=9, digest="sha256:" + "a" * 64))
                    self.assertEqual(record["attempt"], "1")

    def test_signed_release_rechecks_identity_before_emitting_packages(self):
        _, _, _, respond = self.signed_release_fixture()
        with patch.object(candidates, "api", side_effect=respond):
            record = candidates.attest_signed_release(123, COMMIT)
        with tempfile.TemporaryDirectory() as temporary:
            destination = Path(temporary) / "out"
            with patch.object(candidates, "attest_signed_release", side_effect=[record, {**record, "attempt": "2"}]), \
                    patch.object(candidates, "download") as download:
                with self.assertRaisesRegex(ValueError, "changed during download"):
                    candidates.download_signed_release(record, COMMIT, destination, RELEASE, "stable")
                download.assert_called_once()
                self.assertFalse(destination.exists())
            for bad in ({**record, "commit": "b" * 40}, {**record, "repository": "foreign/airk"}):
                with self.assertRaisesRegex(ValueError, "another commit/schema"):
                    candidates.download_signed_release(bad, COMMIT, destination, RELEASE, "stable")

    def test_failed_publish_only_retry_retains_original_signed_assembly_identity(self):
        run, _, artifact, respond = self.signed_release_fixture()
        with patch.object(candidates, "api", side_effect=respond):
            original = candidates.attest_signed_release(123, COMMIT)
            # Only publish/downloads reran; attempt two has no new assembly.
            run["run_attempt"] = 2
            self.assertEqual(candidates.attest_signed_release(123, COMMIT), original)
            with patch.object(candidates, "download") as download:
                candidates.release_bundle(COMMIT, "123", "2", Path("unused"))
                download.assert_called_once_with(artifact, Path("unused"))

    def test_new_assembly_invalidates_old_preflight_instead_of_reusing_original_bytes(self):
        run, job, artifact, respond = self.signed_release_fixture()
        with patch.object(candidates, "api", side_effect=respond):
            original = candidates.attest_signed_release(123, COMMIT)
        run["run_attempt"] = 2
        replacement = {**artifact, "id": 10, "name": f"airk-release-{COMMIT}-123-2", "digest": "sha256:" + "b" * 64}
        def updated(path, paginate=False):
            if path == "actions/runs/123/artifacts?per_page=100":
                return [dict(artifacts=[artifact, replacement])]
            if path == "actions/runs/123/attempts/2/jobs?per_page=100":
                return [dict(jobs=[job])]
            return respond(path, paginate)
        with tempfile.TemporaryDirectory() as temporary, patch.object(candidates, "api", side_effect=updated):
            current = candidates.attest_signed_release(123, COMMIT)
            self.assertEqual(current["attempt"], "2")
            self.assertEqual(current["artifact"]["id"], 10)
            with patch.object(candidates, "download") as download:
                with self.assertRaisesRegex(ValueError, "changed after preflight"):
                    candidates.download_signed_release(original, COMMIT, Path(temporary) / "out", RELEASE, "stable")
                download.assert_not_called()
            # A damaged superseding upload is not permission to choose old bytes.
            replacement["expired"] = True
            with self.assertRaisesRegex(ValueError, "expired"):
                candidates.attest_signed_release(123, COMMIT)

    def test_producer_must_be_exact_successful_main_origin(self):
        valid = run_fixture()
        candidates.verify_run(valid, COMMIT, "ci.yml", ("push",))
        for key, value in (("head_sha", "b" * 40), ("head_branch", "fork"), ("event", "pull_request"),
                           ("status", "in_progress"), ("conclusion", "failure"), ("path", ".github/workflows/other.yml"),
                           ("head_repository", {"full_name": "fork/airk"}), ("repository", {"full_name": "fork/airk"})):
            with self.subTest(key=key), self.assertRaises(ValueError):
                candidates.verify_run({**valid, key: value}, COMMIT, "ci.yml", ("push",))

    def test_complete_digest_bound_single_attempt_artifacts(self):
        valid = artifacts_fixture()
        self.assertEqual(len(candidates.select_artifacts(valid, COMMIT, 123, 1)), 5)
        for corruption in ("missing", "duplicate", "expired", "digest", "attempt", "commit", "run"):
            bad = copy.deepcopy(valid)
            if corruption == "missing":
                bad.pop()
            elif corruption == "duplicate":
                bad.append(bad[0])
            elif corruption == "attempt":
                bad[0]["name"] = bad[0]["name"][:-1] + "2"
            elif corruption in ("commit", "run"):
                bad[0]["workflow_run"]["head_sha" if corruption == "commit" else "id"] = "bad"
            else:
                bad[0][corruption] = True if corruption == "expired" else None
            with self.subTest(corruption=corruption), self.assertRaises((ValueError, TypeError)):
                candidates.select_artifacts(bad, COMMIT, 123, 1)

    def test_missing_failed_or_duplicate_required_job_rejects_promotion(self):
        names = ["Required checks", "container", "quick", "plan", "extension"]
        names += [f"Native / {target}" for target in candidates.TARGETS]
        names += [f"Contracts / {os_name}" for os_name in ("ubuntu-24.04", "windows-2025", "macos-15", "macos-15-intel")]
        for corruption in (None, "missing", "failed", "duplicate", "workflow"):
            jobs = [dict(name=name, conclusion="success") for name in names]
            if corruption == "missing":
                jobs.pop()
            elif corruption == "failed":
                jobs[0]["conclusion"] = "failure"
            elif corruption == "duplicate":
                jobs.append(jobs[0])
            def api(path, paginate=False):
                if path == "actions/runs/123":
                    return run_fixture()
                if path == "actions/workflows/ci.yml":
                    return dict(id=43 if corruption == "workflow" else 42)
                if "/jobs?" in path:
                    return [dict(jobs=jobs)]
                return [dict(artifacts=artifacts_fixture())]
            with self.subTest(corruption=corruption), patch.object(candidates, "api", side_effect=api):
                if corruption:
                    with self.assertRaises(ValueError):
                        candidates.attest(123, COMMIT)
                else:
                    self.assertEqual(candidates.attest(123, COMMIT)["attempt"], "1")

    def test_preflight_record_cannot_change_during_signing(self):
        record = dict(schema="airk-ci-producer/1", commit=COMMIT, run_id="123", attempt="1", event="push")
        with patch.object(candidates, "attest", return_value={**record, "attempt": "2"}):
            with self.assertRaisesRegex(ValueError, "changed after preflight"):
                candidates.verify_record(record, COMMIT)

    def test_outer_artifact_cannot_escape_or_replace_files(self):
        for name in ("../outside", "/absolute", "dir/file", "back\\slash", ".."):
            with self.subTest(name=name), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                with zipfile.ZipFile(root / "in.zip", "w") as archive:
                    archive.writestr(name, b"fixture")
                with self.assertRaises(ValueError):
                    candidates.unpack_artifact(root / "in.zip", root / "out")
                self.assertFalse((root / "out").exists())

    def test_download_authenticates_bytes_before_extracting(self):
        buffer = io.BytesIO()
        with zipfile.ZipFile(buffer, "w") as archive:
            archive.writestr("manifest.json", b"original fixture")
        payload = buffer.getvalue()
        def transfer(command, stdout, **kwargs):
            self.assertEqual(command[2], "repos/iokaio/airk/actions/artifacts/7/zip")
            stdout.write(payload)
            return candidates.subprocess.CompletedProcess(command, 0, None, b"")
        for corrupt in (False, True):
            with self.subTest(corrupt=corrupt), tempfile.TemporaryDirectory() as temporary:
                destination = Path(temporary) / "out"
                digest = "0" * 64 if corrupt else hashlib.sha256(payload).hexdigest()
                with patch.object(candidates.subprocess, "run", side_effect=transfer):
                    if corrupt:
                        with self.assertRaisesRegex(ValueError, "digest differs"):
                            candidates.download(dict(id=7, digest="sha256:" + digest), destination)
                        self.assertFalse(destination.exists())
                    else:
                        candidates.download(dict(id=7, digest="sha256:" + digest), destination)
                        self.assertEqual((destination / "manifest.json").read_bytes(), b"original fixture")

    def test_publish_retry_requires_a_successful_assembly_from_same_run(self):
        artifact = dict(id=9, name=f"airk-release-{COMMIT}-123-1", expired=False, digest="sha256:" + "a" * 64,
                        created_at="2026-11-03T01:01:00Z",
                        workflow_run=dict(id=123, head_sha=COMMIT, head_branch="main"))
        for conclusion in ("success", "failure", "cancelled"):
            def api(path, paginate=False):
                if path == "actions/runs/123":
                    return {**run_fixture(), "path": ".github/workflows/github-release.yml",
                            "event": "workflow_dispatch", "status": "in_progress", "run_attempt": 2}
                if "/jobs?" in path:
                    self.assertIn("/attempts/1/", path)
                    return [dict(jobs=[dict(name="assemble", conclusion=conclusion,
                                           started_at="2026-11-03T01:00:00Z", completed_at="2026-11-03T01:02:00Z")])]
                return [dict(artifacts=[artifact])]
            with self.subTest(conclusion=conclusion), patch.object(candidates, "api", side_effect=api), \
                    patch.object(candidates, "download") as download:
                if conclusion == "success":
                    candidates.release_bundle(COMMIT, "123", "2", Path("unused"))
                    download.assert_called_once_with(artifact, Path("unused"))
                else:
                    with self.assertRaisesRegex(ValueError, "assembly did not succeed"):
                        candidates.release_bundle(COMMIT, "123", "2", Path("unused"))
                    download.assert_not_called()


TREE, MERGE, HEAD = "c" * 40, "d" * 40, "e" * 40


def pr_run_fixture():
    return {**run_fixture(), "id": 777, "head_sha": HEAD, "head_branch": "feature", "event": "pull_request"}


def pr_jobs_fixture():
    names = ["Required checks", "container", "quick", "plan", "extension"]
    names += [f"Native / {target}" for target in candidates.PR_TARGETS]
    names += [f"Contracts / {os_name}" for os_name in candidates.CONTRACT_HOSTS]
    return [dict(name=name, conclusion="success") for name in names]


def pr_artifacts_fixture():
    return split_artifacts(SPLIT_PROMOTED - {f"airk-native-{INTEL}-{COMMIT}-123-1"}, 777, HEAD, "feature", 100)


def main_artifacts_fixture():
    intel = candidates.MAIN_TARGETS[0]
    return [dict(id=200 + i, name=f"airk-{kind}-{intel}-{COMMIT}-123-1", expired=False, digest="sha256:" + "f" * 64,
                 workflow_run=dict(id=123, head_sha=COMMIT, head_branch="main"))
            for i, kind in enumerate(("native",))] + [
        dict(id=300, name=f"airk-promotion-{COMMIT}-123-1", expired=False, digest="sha256:" + "9" * 64,
             workflow_run=dict(id=123, head_sha=COMMIT, head_branch="main"))]


def promotion_api(pr_run=None, pr_jobs=None, pr_artifacts=None, main_jobs=None, main_artifacts=None, main_run=None):
    def respond(path, paginate=False):
        if path == "actions/workflows/ci.yml":
            return dict(id=42)
        if path == "actions/runs/777":
            return pr_run or pr_run_fixture()
        if path == "actions/runs/777/attempts/1/jobs?per_page=100":
            return [dict(jobs=pr_jobs_fixture() if pr_jobs is None else pr_jobs)]
        if path == "actions/runs/777/artifacts?per_page=100":
            return [dict(artifacts=pr_artifacts_fixture() if pr_artifacts is None else pr_artifacts)]
        if path == "actions/runs/123":
            return main_run or run_fixture()
        if path == "actions/runs/123/attempts/1/jobs?per_page=100":
            names = ["Required checks", "quick", "plan", f"Native / {candidates.MAIN_TARGETS[0]}"]
            return [dict(jobs=[dict(name=name, conclusion="success") for name in names] if main_jobs is None else main_jobs)]
        if path == "actions/runs/123/artifacts?per_page=100":
            return [dict(artifacts=main_artifacts_fixture() if main_artifacts is None else main_artifacts)]
        raise AssertionError(f"Unexpected API call: {path}")
    return respond


def historical_promotion():
    """A retained /1 promotion as written before CI stopped building on PRs."""
    return dict(schema="airk-ci-promotion/1", repository="iokaio/airk", commit=COMMIT, tree=TREE, pull_request=5,
                producer=dict(run_id="777", attempt="1", workflow_id=42, event="pull_request",
                              head_sha=HEAD, head_ref="feature", source_commit=MERGE,
                              artifacts={a["name"]: {"id": a["id"], "digest": a["digest"]}
                                         for a in pr_artifacts_fixture()}))


class HistoricalPromotionTests(unittest.TestCase):
    def attest_promoted(self, api=None, promotion=None):
        record = promotion or historical_promotion()
        def fetch(artifact, destination):
            self.assertEqual(artifact, dict(id=300, digest="sha256:" + "9" * 64))
            destination.mkdir(parents=True)
            (destination / "promotion.json").write_text(json.dumps(record), encoding="utf-8")
        with patch.object(candidates, "api", side_effect=api or promotion_api()), patch.object(candidates, "download", side_effect=fetch):
            return candidates.attest(123, COMMIT)

    def test_promoted_main_run_combines_pr_targets_with_its_own_intel_build(self):
        record = self.attest_promoted()
        self.assertEqual(record["schema"], "airk-ci-producer/2")
        candidates.validate_record(record, COMMIT)
        self.assertEqual((record["commit"], record["tree"], record["run_id"], record["attempt"]), (COMMIT, TREE, "123", "1"))
        self.assertEqual(len(record["artifacts"]), 5)
        self.assertEqual(record["promotion"]["producer"]["source_commit"], MERGE)
        for target in candidates.PR_TARGETS:
            self.assertEqual(candidates.native_artifact(record, target), f"airk-native-{target}-{MERGE}-777-1")
        intel = candidates.MAIN_TARGETS[0]
        self.assertEqual(candidates.native_artifact(record, intel), f"airk-native-{intel}-{COMMIT}-123-1")
        with patch.object(candidates, "attest", return_value=record):
            candidates.verify_record(record, COMMIT)

    def test_promoted_main_run_rejects_changed_producers_and_missing_intel(self):
        intel_failed = [dict(name=name, conclusion="failure" if "apple" in name else "success")
                        for name in ("Required checks", "quick", "plan", f"Native / {candidates.MAIN_TARGETS[0]}")]
        promotion = historical_promotion()
        for name, api, record in (
                ("intel failed", promotion_api(main_jobs=intel_failed), None),
                ("intel artifact missing", promotion_api(main_artifacts=main_artifacts_fixture()[1:]), None),
                ("duplicate promotion", promotion_api(main_artifacts=main_artifacts_fixture() + main_artifacts_fixture()[-1:]), None),
                ("manual run", promotion_api(main_run={**run_fixture(), "event": "workflow_dispatch"}), None),
                ("PR artifacts replaced", promotion_api(pr_artifacts=[{**a, "digest": "sha256:" + "8" * 64} for a in pr_artifacts_fixture()]), None),
                ("other commit", None, {**promotion, "commit": "b" * 40}),
                ("other schema", None, {**promotion, "schema": "airk-ci-promotion/0"})):
            with self.subTest(name=name), self.assertRaises(ValueError):
                if name == "manual run":
                    with patch.object(candidates, "api", side_effect=api), patch.object(candidates, "download"):
                        candidates.attest(123, COMMIT, allow_manual=True)
                else:
                    self.attest_promoted(api, record or promotion)

    def test_partial_rerun_cannot_reuse_an_earlier_attempts_promotion(self):
        base = promotion_api()
        def api(path, paginate=False):
            if path == "actions/runs/123":
                return {**run_fixture(), "run_attempt": 2}
            return base(path, paginate)
        with patch.object(candidates, "api", side_effect=api), patch.object(candidates, "download") as download, \
                self.assertRaisesRegex(ValueError, "rerun all CI jobs"):
            candidates.attest(123, COMMIT)
        download.assert_not_called()

    def test_unpromoted_records_keep_the_exact_single_run_contract(self):
        record = dict(schema="airk-ci-producer/1", commit=COMMIT, run_id="123", attempt="1",
                      artifacts={f"airk-native-{t}-{COMMIT}-123-1": {} for t in candidates.TARGETS})
        self.assertEqual(candidates.native_artifact(record, candidates.TARGETS[0]), f"airk-native-{candidates.TARGETS[0]}-{COMMIT}-123-1")
        with self.assertRaises(ValueError):
            candidates.native_artifact({"artifacts": {}}, candidates.TARGETS[0])
        with self.assertRaisesRegex(ValueError, "another commit/schema"):
            candidates.verify_record({**record, "schema": "airk-ci-producer/3"}, COMMIT)


SPLIT = "1.8.24"
LINUX, WINDOWS, ARM, INTEL = ("x86_64-unknown-linux-gnu", "x86_64-pc-windows-msvc",
                              "aarch64-apple-darwin", "x86_64-apple-darwin")
# Reviewed, checked-in split catalog names (split plan §10.5.4, docs/split/inventory/build.md A.7):
# four native pair candidates and one base VSIX per producer run; five same-run release inputs per target.
SPLIT_PRODUCER = {f"airk-native-{LINUX}-{COMMIT}-123-1", f"airk-native-{WINDOWS}-{COMMIT}-123-1",
                  f"airk-native-{ARM}-{COMMIT}-123-1", f"airk-native-{INTEL}-{COMMIT}-123-1",
                  f"airk-vsix-universal-{COMMIT}-123-1"}
SPLIT_PROMOTED = {f"airk-native-{LINUX}-{MERGE}-777-1", f"airk-native-{WINDOWS}-{MERGE}-777-1",
                  f"airk-native-{ARM}-{MERGE}-777-1", f"airk-vsix-universal-{MERGE}-777-1",
                  f"airk-native-{INTEL}-{COMMIT}-123-1"}
RELEASE = "1.10.0"
RELEASE_INPUTS = {f"airk-native-{LINUX}-{COMMIT}-456", f"airk-signed-native-{WINDOWS}-{COMMIT}-456",
                  f"airk-signed-native-{ARM}-{COMMIT}-456", f"airk-signed-native-{INTEL}-{COMMIT}-456",
                  *(f"airk-{kind}-{target}-{COMMIT}-456" for kind in ("source", "installer", "vsix", "portable")
                    for target in (LINUX, WINDOWS, ARM, INTEL))}
RELEASE_ASSETS = {*(f"airk-1.10.0-{platform}.vsix{suffix}" for suffix in ("", "-manifest.json")
                    for platform in ("linux-x64", "win32-x64", "darwin-arm64", "darwin-x64")),
                  *(f"airk-1.10.0-{target}{suffix}" for target in (LINUX, WINDOWS, ARM, INTEL)
                    for suffix in (".zip", ".native-manifest.json", "-installer.manifest.json", "-portable.zip",
                                   "-portable.manifest.json")),
                  f"airk-1.10.0-{LINUX}-installer.tar.gz", f"airk-1.10.0-{WINDOWS}-installer.exe",
                  f"airk-1.10.0-{ARM}-installer.dmg", f"airk-1.10.0-{INTEL}-installer.dmg"}


def split_artifacts(names, run_id=123, head_sha=COMMIT, head_branch="main", first=1):
    return [dict(id=first + index, name=name, expired=False, digest="sha256:" + f"{index:02x}" * 32,
                 workflow_run=dict(id=run_id, head_sha=head_sha, head_branch=head_branch))
            for index, name in enumerate(sorted(names))]


def split_ci_api(artifacts):
    names = ["Required checks", "container", "quick", "plan", "extension"]
    names += [f"Native / {target}" for target in (LINUX, WINDOWS, ARM, INTEL)]
    names += [f"Contracts / {host}" for host in ("ubuntu-24.04", "windows-2025", "macos-15", "macos-15-intel")]
    def respond(path, paginate=False):
        if path == "actions/runs/123":
            return run_fixture()
        if path == "actions/workflows/ci.yml":
            return dict(id=42)
        if path == "actions/runs/123/attempts/1/jobs?per_page=100":
            return [dict(jobs=[dict(name=name, conclusion="success") for name in names])]
        if path == "actions/runs/123/artifacts?per_page=100":
            return [dict(artifacts=artifacts)]
        raise AssertionError(f"Unexpected API call: {path}")
    return respond


class ReleaseCandidateTests(unittest.TestCase):
    jobs = ("nominate", "extension", "Candidate / x86_64-unknown-linux-gnu",
            "Candidate / x86_64-pc-windows-msvc", "Candidate / aarch64-apple-darwin",
            "Candidate / x86_64-apple-darwin")

    def setUp(self):
        self.run = {**run_fixture(), "event": "workflow_dispatch", "path": ".github/workflows/github-release.yml"}
        self.artifacts = split_artifacts(SPLIT_PRODUCER)
        self.outcomes = [dict(name=name, conclusion="success") for name in self.jobs]

    def api(self, path, paginate=False):
        return {
            "actions/runs/123": self.run,
            "actions/workflows/github-release.yml": {"id": 42},
            "actions/runs/123/artifacts?per_page=100": [{"artifacts": self.artifacts}],
            "actions/runs/123/attempts/1/jobs?per_page=100": [{"jobs": self.outcomes}],
        }[path]

    def test_signed_archive_accepts_exact_catalog_and_refuses_substitution(self):
        names = RELEASE_ASSETS | {"SHA256SUMS", "release.json", "release-notes.md",
                                  "airk-admin-web.png", "airk-workbench-vscode.png", "airk-workbench-web.png"}
        self.assertEqual(len(names), 38)
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            archive = root / "release.zip"
            with zipfile.ZipFile(archive, "x") as zipped:
                for name in sorted(names):
                    zipped.writestr(name, b"checked")
            with self.assertRaisesRegex(ValueError, "bounds"):
                candidates.unpack_artifact(archive, root / "ordinary-candidate")
            with self.assertRaisesRegex(ValueError, "catalog"):
                candidates.unpack_artifact(archive, root / "substitute", expected_names=names - {"release.json"} | {"unexpected.json"})
            candidates.unpack_artifact(archive, root / "exact", expected_names=names)
            self.assertEqual({p.name for p in (root / "exact").iterdir()}, names)
            with zipfile.ZipFile(root / "expanded.zip", "x", compression=zipfile.ZIP_DEFLATED) as zipped:
                zipped.writestr("release.json", b"x" * 65_536)
            with self.assertRaisesRegex(ValueError, "size budget"):
                candidates.unpack_artifact(root / "expanded.zip", root / "expanded", expected_names={"release.json"})

    def test_successful_same_run_candidate_is_reverified_for_publication(self):
        with patch.object(candidates, "api", side_effect=self.api):
            record = candidates.release_candidate("123", COMMIT)
            self.assertEqual(set(record["artifacts"]), SPLIT_PRODUCER)
            self.assertEqual((record["run_id"], record["attempt"], record["event"]), ("123", "1", "workflow_dispatch"))
            candidates.verify_record(record, COMMIT, version=SPLIT)
            self.artifacts[0]["digest"] = "sha256:" + "9" * 64
            with self.assertRaisesRegex(ValueError, "identities changed"):
                candidates.verify_record(record, COMMIT, version=SPLIT)

    def test_only_its_own_current_dispatch_can_use_unfinished_run(self):
        self.run.update(status="in_progress", conclusion=None)
        env = dict(GITHUB_SHA=COMMIT, GITHUB_REPOSITORY="iokaio/airk", GITHUB_RUN_ID="123",
                   GITHUB_RUN_ATTEMPT="1", GITHUB_REF="refs/heads/main", GITHUB_EVENT_NAME="workflow_dispatch",
                   GITHUB_WORKFLOW_REF="iokaio/airk/.github/workflows/github-release.yml@refs/heads/main")
        with patch.object(candidates, "api", side_effect=self.api), patch.dict("os.environ", env, clear=True):
            self.assertEqual(candidates.release_candidate(123, COMMIT)["attempt"], "1")
            for name, wrong in (("GITHUB_RUN_ID", "124"), ("GITHUB_RUN_ATTEMPT", "2"),
                                ("GITHUB_SHA", HEAD), ("GITHUB_REF", "refs/heads/feature")):
                with self.subTest(name=name), patch.dict("os.environ", {name: wrong}), self.assertRaises(ValueError):
                    candidates.release_candidate(123, COMMIT)

    def test_failed_or_wrong_run_and_each_missing_product_gate_are_rejected(self):
        with patch.object(candidates, "api", side_effect=self.api):
            for field, value in (("conclusion", "failure"), ("id", 456), ("head_sha", HEAD),
                                 ("event", "push"), ("workflow_id", 1), ("head_branch", "other"),
                                 ("head_repository", {"full_name": "other/airk"})):
                with self.subTest(field=field), patch.dict(self.run, {field: value}), self.assertRaises(ValueError):
                    candidates.release_candidate(123, COMMIT)
            for job in self.outcomes:
                with self.subTest(job=job["name"]), patch.dict(job, conclusion="skipped"), self.assertRaises(ValueError):
                    candidates.release_candidate(123, COMMIT)

    def test_signing_retry_keeps_the_complete_build_attempt(self):
        self.run["run_attempt"] = 2
        with patch.object(candidates, "api", side_effect=self.api):
            self.assertEqual(candidates.release_candidate(123, COMMIT)["attempt"], "1")
            self.artifacts.pop()
            with self.assertRaisesRegex(ValueError, "complete artifact"):
                candidates.release_candidate(123, COMMIT)


class SplitCatalogTests(unittest.TestCase):
    def test_split_producer_is_four_native_pairs_and_one_universal_vsix(self):
        # A retained per-target VSIX name is not part of the split catalog and is ignored.
        artifacts = split_artifacts(SPLIT_PRODUCER | {f"airk-vsix-{LINUX}-{COMMIT}-123-1"})
        with patch.object(candidates, "api", side_effect=split_ci_api(artifacts)):
            record = candidates.attest(123, COMMIT, version=SPLIT)
            with self.assertRaisesRegex(ValueError, "current native and universal VSIX catalog"):
                candidates.attest(123, COMMIT, version="1.8.23")
        self.assertEqual(set(record["artifacts"]), SPLIT_PRODUCER)
        self.assertEqual(candidates.universal_artifact(record), f"airk-vsix-universal-{COMMIT}-123-1")
        candidates.validate_record(record, COMMIT, version=SPLIT)
        with patch.object(candidates, "attest", return_value=record) as attest:
            candidates.verify_record(record, COMMIT, version=SPLIT)
            attest.assert_called_once_with("123", COMMIT, allow_manual=False, version=SPLIT)
        self.assertEqual(candidates.catalog_args(SPLIT), {"version": SPLIT})

    def test_universal_vsix_never_replaces_native_platform_evidence(self):
        for mutation in ("missing_native", "missing_universal", "universal_attempt", "duplicate_universal",
                         "expired_universal", "universal_origin"):
            names = set(SPLIT_PRODUCER)
            if mutation == "missing_native":
                names.discard(f"airk-native-{WINDOWS}-{COMMIT}-123-1")
            elif mutation == "missing_universal":
                names = (names - {f"airk-vsix-universal-{COMMIT}-123-1"}) | {f"airk-vsix-{t}-{COMMIT}-123-1" for t in (LINUX, WINDOWS, ARM, INTEL)}
            elif mutation == "universal_attempt":
                names = (names - {f"airk-vsix-universal-{COMMIT}-123-1"}) | {f"airk-vsix-universal-{COMMIT}-123-2"}
            artifacts = split_artifacts(names)
            universal = [a for a in artifacts if a["name"] == f"airk-vsix-universal-{COMMIT}-123-1"]
            if mutation == "duplicate_universal":
                artifacts.append({**universal[0], "id": 99})
            elif mutation == "expired_universal":
                universal[0]["expired"] = True
            elif mutation == "universal_origin":
                universal[0]["workflow_run"] = dict(id=123, head_sha="b" * 40, head_branch="main")
            with self.subTest(mutation=mutation), patch.object(candidates, "api", side_effect=split_ci_api(artifacts)), \
                    self.assertRaises(ValueError):
                candidates.attest(123, COMMIT, version=SPLIT)
        with patch.object(candidates, "api", side_effect=split_ci_api(split_artifacts(SPLIT_PRODUCER))):
            record = candidates.attest(123, COMMIT, version=SPLIT)
        for change in ("drop_native", "extra_universal", "shared_id"):
            bad = copy.deepcopy(record)
            if change == "drop_native":
                del bad["artifacts"][f"airk-native-{ARM}-{COMMIT}-123-1"]
            elif change == "extra_universal":
                bad["artifacts"][f"airk-vsix-universal-{COMMIT}-123-2"] = dict(id=77, digest="sha256:" + "7" * 64)
            else:
                bad["artifacts"][f"airk-vsix-universal-{COMMIT}-123-1"]["id"] = bad["artifacts"][f"airk-native-{ARM}-{COMMIT}-123-1"]["id"]
            with self.subTest(change=change), self.assertRaises(ValueError):
                candidates.validate_record(bad, COMMIT, version=SPLIT)
        with self.assertRaisesRegex(ValueError, "exactly one universal"):
            candidates.universal_artifact({"artifacts": {f"airk-native-{LINUX}-{COMMIT}-123-1": {}}})

    def test_release_inputs_are_five_artifacts_for_each_target(self):
        self.assertEqual(len(RELEASE_INPUTS), 20)
        self.assertEqual(candidates.publication.release_inputs(COMMIT, 456), RELEASE_INPUTS)
        run = {**run_fixture(), "id": 456, "event": "workflow_dispatch", "path": ".github/workflows/github-release.yml",
               "status": "in_progress"}
        for case in (None, "base_vsix", *("missing " + kind for kind in ("source", "installer", "vsix", "portable"))):
            names = set(RELEASE_INPUTS)
            if case == "base_vsix":
                names = (names - {f"airk-vsix-{LINUX}-{COMMIT}-456"}) | {f"airk-vsix-universal-{COMMIT}-456"}
            elif case:
                names.discard(f"airk-{case.split()[1]}-{ARM}-{COMMIT}-456")
            artifacts = split_artifacts(names, run_id=456)
            def api(path, paginate=False):
                if path == "actions/runs/456":
                    return run
                if path == "actions/runs/456/artifacts?per_page=100":
                    return [dict(artifacts=artifacts)]
                raise AssertionError(path)
            def download(artifact, destination):
                destination.mkdir(parents=True)
                (destination / "source.json").write_text("{}", encoding="utf-8")
            with self.subTest(case=case), tempfile.TemporaryDirectory() as temporary, \
                    patch.object(candidates, "api", side_effect=api), \
                    patch.object(candidates, "download", side_effect=download) as fetched:
                output = Path(temporary) / "inputs"
                if case:
                    with self.assertRaisesRegex(ValueError, "exactly 20 unique"):
                        candidates.release_inputs(COMMIT, 456, output, version=RELEASE)
                    fetched.assert_not_called()
                else:
                    candidates.release_inputs(COMMIT, 456, output, version=RELEASE)
                    self.assertEqual({path.name for path in output.iterdir()}, RELEASE_INPUTS)

    def test_split_downloads_select_the_universal_vsix_once_and_never_per_target(self):
        record = dict(artifacts={name: dict(id=index + 1, digest="sha256:" + "1" * 64)
                                 for index, name in enumerate(sorted(SPLIT_PRODUCER))})
        self.assertEqual(candidates.download_names(record, "vsix", version=SPLIT), [f"airk-vsix-universal-{COMMIT}-123-1"])
        self.assertEqual(candidates.download_names(record, "native", WINDOWS, version=SPLIT),
                         [f"airk-native-{WINDOWS}-{COMMIT}-123-1"])
        with self.assertRaisesRegex(ValueError, "without --target"):
            candidates.download_names(record, "vsix", WINDOWS, version=SPLIT)
        with self.assertRaisesRegex(ValueError, "current native and universal VSIX catalog"):
            candidates.download_names(record, "vsix", WINDOWS, version="1.8.23")

    def test_tag_verifies_exactly_the_twelve_package_catalog(self):
        producer = dict(schema="airk-ci-producer/1", commit=COMMIT, run_id="123", attempt="1")
        headless = {"arguments": ["--silent"], "stdin": "closed", "prompts": False, "certificate_trust": "skip",
                    "requires_reset_acknowledgement": True, "success_requires": "native_setup_and_readiness"}
        installers = {target: {"artifact": f"airk-1.10.0-{target}-installer.{extension}",
                               "manifest": f"airk-1.10.0-{target}-installer.manifest.json", "headless": headless}
                      for target, extension in ((LINUX, "tar.gz"), (WINDOWS, "exe"), (ARM, "dmg"), (INTEL, "dmg"))}
        def check(assets, record_changes=None, absent=()):
            record = {"schema": "airk-github-release/2", "tag": "v1.10.0", "package_version": RELEASE,
                      "commit": COMMIT, "tree": "b" * 40, "channel": "stable", "run_id": "456", "attempt": "1",
                      "producer": producer, "installers": installers,
                      "assets": {name: "0" * 64 for name in assets}, **(record_changes or {})}
            data = json.dumps(record).encode()
            published = [dict(id=index + 1, name=name, size=1, digest="sha256:" + "0" * 64) for index, name in enumerate(sorted(set(assets) - set(absent)))]
            published.append(dict(id=900, name="release.json", size=len(data), digest="sha256:" + hashlib.sha256(data).hexdigest()))
            published += [dict(id=901, name="release-notes.md", size=1, digest="sha256:" + "1" * 64),
                          dict(id=902, name="SHA256SUMS", size=1, digest="sha256:" + "2" * 64),
                          *(dict(id=910 + index, name=name, size=1, digest="sha256:" + "3" * 64) for index, name in enumerate(
                              name for name in ("airk-admin-web.png", "airk-workbench-vscode.png",
                                                "airk-workbench-web.png") if name not in absent))]
            def api(path, paginate=False):
                if path == "releases/tags/v1.10.0":
                    return dict(draft=False, tag_name="v1.10.0", assets=published)
                if path == "git/ref/tags/v1.10.0":
                    return dict(object=dict(sha=COMMIT))
                raise AssertionError(path)
            with patch.object(candidates, "api", side_effect=api), \
                    patch.object(candidates.subprocess, "check_output", return_value=data), \
                    patch.object(candidates, "verify_record") as verified:
                candidates.verify_tag("v1.10.0", COMMIT)
                verified.assert_called_once_with(producer, COMMIT, version=RELEASE)
        check(RELEASE_ASSETS)
        portable = f"airk-1.10.0-{INTEL}-portable.zip"
        for name, assets, changes, absent, message in (
                ("base VSIX", RELEASE_ASSETS | {"airk-1.10.0.vsix"}, None, (), "asset inventory"),
                ("missing installer", RELEASE_ASSETS - {f"airk-1.10.0-{ARM}-installer.dmg"}, None, (), "asset inventory"),
                ("missing VSIX", RELEASE_ASSETS - {"airk-1.10.0-linux-x64.vsix"}, None, (), "asset inventory"),
                ("other version", RELEASE_ASSETS, {"package_version": "1.10.1"}, (), "another package version"),
                ("unpublished portable", RELEASE_ASSETS, None, (portable,), "Published asset set differs"),
                ("missing screenshot", RELEASE_ASSETS, None, ("airk-admin-web.png",), "Published asset set differs")):
            with self.subTest(name=name), self.assertRaisesRegex(ValueError, message):
                check(assets, changes, absent)


if __name__ == "__main__":
    unittest.main()
