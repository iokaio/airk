# SPDX-License-Identifier: Apache-2.0
"""Exact-artifact campaign publication, with actual API observations injected."""
from copy import deepcopy
from contextlib import ExitStack
import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
from types import SimpleNamespace
from scripts.tests import test_campaign_release as fixtures

release=fixtures.release
COMMIT=fixtures.COMMIT
VERSION='1.10.0'
TREE='b'*40

class RetainedPublication(unittest.TestCase):
    def test_full_bundle_handoff_verifies_catalog_and_live_origin_before_transfer(self):
        candidates = release.producers
        origin = fixtures.Origin()
        with tempfile.TemporaryDirectory() as temporary, patch.object(candidates, 'api', side_effect=origin.api):
            producer = candidates.attest(123, COMMIT, allow_manual=True, version=VERSION, branch='feat/advanced-split')
            signed = candidates.attest_signed_release(456, COMMIT, branch='feat/advanced-split')
            expected = {'release.json': b'original release document', 'native.zip': b'original signed native bytes',
                        'portable.zip': b'original portable bytes', 'release-notes.md': b'original notes'}
            observations = []
            def downloaded(artifact, directory, *, expected_names):
                self.assertIn("airk-1.10.0-x86_64-pc-windows-msvc-portable.zip", expected_names)
                self.assertEqual(artifact, signed['artifact'])
                directory.mkdir()
                for name, data in expected.items(): (directory / name).write_bytes(data)
            def verified(directory, commit, version, tag, run_id, attempt):
                self.assertEqual((commit, version, run_id, attempt), (COMMIT, VERSION, signed["run_id"], signed["attempt"]))
                observations.append({p.name: p.read_bytes() for p in directory.iterdir()})
                return {'channel': 'stable', 'tree': TREE, 'producer': producer}
            fake = SimpleNamespace(identity=lambda version: 'v'+version, verify_bundle=verified)
            real_spec = candidates.importlib.util.spec_from_file_location
            real_module = candidates.importlib.util.module_from_spec
            sentinel = SimpleNamespace(loader=SimpleNamespace(exec_module=lambda module: None))
            def specification(name, path):
                return sentinel if name == 'signed_release' else real_spec(name, path)
            def module(spec):
                return fake if spec is sentinel else real_module(spec)
            destination = Path(temporary) / 'complete'
            with patch.object(candidates, 'download', side_effect=downloaded), patch.object(candidates.importlib.util, 'spec_from_file_location', side_effect=specification), patch.object(candidates.importlib.util, 'module_from_spec', side_effect=module):
                candidates.download_signed_release(signed, COMMIT, destination, VERSION, 'stable', tree=TREE, full_bundle=True)
            self.assertEqual(observations, [expected])
            self.assertEqual({p.name: p.read_bytes() for p in destination.iterdir()}, expected)
            with patch.object(candidates, 'download') as refused:
                with self.assertRaisesRegex(ValueError, 'distinct'):
                    candidates.download_signed_release(signed, COMMIT, Path(temporary)/'invalid', VERSION, 'stable', full_bundle=True, published_only=True)
                refused.assert_not_called()

    def controls(self):
        origin=fixtures.Origin()
        current=deepcopy(fixtures.CASES['publisher']['run'])
        def api(path,paginate=False):
            if path=='actions/runs/789':return deepcopy(current)
            return origin.api(path,paginate)
        environment={**fixtures.CASES['context'],'GITHUB_RUN_ID':'789','GITHUB_RUN_ATTEMPT':'1'}
        return origin,current,api,environment
    def test_campaign_cannot_publish_fresh_or_caller_supplied_directory(self):
        with patch.object(release,'context',return_value=(COMMIT,VERSION,'v'+VERSION)),patch.dict(os.environ,{'GITHUB_REF':'refs/heads/feat/advanced-split'}),patch.object(release,'verify_bundle') as verify,patch.object(release,'_publish_assets') as effects:
            with self.assertRaisesRegex(ValueError,'previously qualified'):
                release.publish(Path('unqualified'))
            with self.assertRaisesRegex(ValueError,'only from'):
                release.publish(Path('caller-supplied'),signed_producer={},expected_producer={},qualified_channel='stable')
            verify.assert_not_called();effects.assert_not_called()
    def exercise(self,change=None):
        origin,current,api,environment=self.controls();captured={}
        with ExitStack() as stack:
            stack.enter_context(patch.dict(os.environ,environment))
            stack.enter_context(patch.object(release,'context',return_value=(COMMIT,VERSION,'v'+VERSION)))
            stack.enter_context(patch.object(release.producers,'api',side_effect=api))
            stack.enter_context(patch.object(release.extension.package,'source_tree',return_value=TREE))
            producer=release.producers.attest(123,COMMIT,allow_manual=True,version=VERSION,branch='feat/advanced-split')
            signed=release.producers.attest_signed_release(456,COMMIT,branch='feat/advanced-split')
            record={'producer':producer,'channel':'stable','tree':TREE}
            original={'release.json':json.dumps(record).encode(),'native.zip':b'qualified bytes, not rebuilt','release-notes.md':b'original notes'}
            def downloaded(observed,commit,destination,version,channel,**kwargs):
                self.assertEqual(observed,signed);self.assertEqual((commit,version,channel),(COMMIT,VERSION,'stable'))
                self.assertEqual(kwargs,{'tree':TREE,'full_bundle':True})
                destination.mkdir()
                for name,data in original.items():(destination/name).write_bytes(data)
                if change=='cancel':current['status']='completed';current['conclusion']='cancelled'
                if change=='artifact_changed':origin.bundle['digest']='sha256:'+'f'*64
            download=stack.enter_context(patch.object(release.producers,'download_signed_release',side_effect=downloaded))
            verify=stack.enter_context(patch.object(release,'verify_bundle',return_value=record))
            def published(directory,actual,tag,commit,resume):
                captured.update(files={path.name:path.read_bytes() for path in directory.iterdir()},record=actual,
                                tag=tag,commit=commit,resume=resume,path=str(directory))
            effects=stack.enter_context(patch.object(release,'_publish_assets',side_effect=published))
            if change=='nomination':signed['artifact']['digest']='sha256:'+'0'*64
            if change=='producer':producer=deepcopy(producer);producer['workflow_id']=4.0
            if change is not None:
                with self.assertRaises(ValueError):
                    release.publish(None,resume=True,signed_producer=signed,expected_producer=producer,qualified_channel='stable')
                effects.assert_not_called()
                if change in ('nomination','producer'):download.assert_not_called()
            else:
                release.publish(None,resume=True,signed_producer=signed,expected_producer=producer,qualified_channel='stable')
                self.assertEqual(captured['files'],original)
                self.assertEqual((captured['tag'],captured['commit'],captured['resume']),('v'+VERSION,COMMIT,True))
                self.assertFalse(Path(captured['path']).exists())
                self.assertEqual(verify.call_args.args[4:],('456','3'))
            return captured
    def test_publishes_original_owned_bundle_using_old_assembly_identity(self):
        self.exercise()
    def test_mutated_signed_nomination_and_malformed_ci_source_refuse_before_download(self):
        for fault in ('nomination','producer'):
            with self.subTest(fault=fault):self.exercise(fault)
    def test_cancelled_actual_publisher_or_changed_signed_artifact_refuses_after_download(self):
        for fault in ('cancel','artifact_changed'):
            with self.subTest(fault=fault):self.exercise(fault)
    def test_main_publishes_original_rehearsal_bytes_and_refuses_a_different_producer(self):
        from scripts.tests import test_ci_candidates as cases
        candidate = cases.ReleaseCandidateTests()
        candidate.setUp()
        commit = cases.COMMIT
        current = {**candidate.run, "id": 789, "status": "in_progress", "conclusion": None}
        candidate.artifacts.append(dict(id=500, name=f"airk-release-{commit}-123-1", expired=False,
            digest="sha256:" + "4" * 64, created_at="2026-12-12T12:01:00Z",
            workflow_run=dict(id=123, head_sha=commit, head_branch="main")))
        candidate.outcomes.append(dict(name="assemble", conclusion="success", started_at="2026-12-12T12:00:00Z",
                                       completed_at="2026-12-12T12:02:00Z"))
        def api(path, paginate=False):
            return current if path == "actions/runs/789" else candidate.api(path, paginate)

        environment = dict(GITHUB_REPOSITORY="iokaio/airk", GITHUB_REF="refs/heads/main", GITHUB_SHA=commit,
            GITHUB_EVENT_NAME="workflow_dispatch", GITHUB_RUN_ID="789", GITHUB_RUN_ATTEMPT="1",
            GITHUB_WORKFLOW_REF="iokaio/airk/.github/workflows/github-release.yml@refs/heads/main")
        with ExitStack() as stack:
            stack.enter_context(patch.dict(os.environ, environment, clear=True))
            stack.enter_context(patch.object(release, "context", return_value=(commit, "1.10.0", "v1.10.0")))
            stack.enter_context(patch.object(release.producers, "api", side_effect=api))
            stack.enter_context(patch.object(release.extension.package, "source_tree", return_value=TREE))
            producer = release.producers.release_candidate("123", commit)
            signed = release.producers.attest_signed_release("123", commit)
            expected = b"original signed installer from rehearsal"
            def restore(record, sha, dest, version, channel, *, tree, full_bundle):
                self.assertEqual((record, sha, version, channel, tree, full_bundle),
                                 (signed, commit, "1.10.0", "stable", TREE, True))
                dest.mkdir()
                (dest / "installer.exe").write_bytes(expected)
            download = stack.enter_context(patch.object(release.producers, "download_signed_release", side_effect=restore))
            stack.enter_context(patch.object(release, "verify_bundle", return_value={"producer": producer}))
            def publish(path, record, tag, sha, resume):
                self.assertEqual((tag, sha, resume), ("v1.10.0", commit, True))
                self.assertEqual((path / "installer.exe").read_bytes(), expected)
            effects = stack.enter_context(patch.object(release, "_publish_assets", side_effect=publish))
            with self.assertRaisesRegex(ValueError, "its own tested candidate"):
                release.publish_qualified(signed, {**producer, "workflow_id": 45}, "stable", resume=True)
            download.assert_not_called()
            effects.assert_not_called()
            release.publish_qualified(signed, producer, "stable", resume=True)
            effects.assert_called_once()

    def test_only_publication_of_the_rehearsed_artifact_can_write_the_release(self):
        source=(fixtures.ROOT/'.github/workflows/github-release.yml').read_text(encoding='utf-8')
        self.assertIn('signed_run_id:',source)
        for job in ('sign','package-linux','assemble'):
            block=source.split('\n  '+job+':\n',1)[1].split('runs-on:',1)[0]
            self.assertIn("!inputs.publish",block)
        qualified=source.split('\n  publish_qualified:\n',1)[1].split('\n  downloads:',1)[0]
        self.assertIn('--signed-producer artifacts/signed-producer.json',qualified)
        self.assertNotIn('package-native.py',qualified);self.assertNotIn('sign-native.py',qualified)
        self.assertNotIn('--directory',qualified)
        downloads=source.split('\n  downloads:\n',1)[1]
        self.assertIn('needs: [preflight, publish_qualified]',downloads)
        self.assertIn('published_tag: ${{ needs.preflight.outputs.tag }}',downloads)

if __name__=='__main__':unittest.main()
