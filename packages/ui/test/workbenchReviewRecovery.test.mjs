// SPDX-License-Identifier: Apache-2.0
// The run, editorial and witnessed-case reviews and the decision form share one way to save and to check Records.
import assert from 'node:assert/strict';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { createRequire } from 'node:module';

const { build } = createRequire(new URL('../../admin/package.json', import.meta.url))('esbuild');
const output = await build({ entryPoints: [fileURLToPath(new URL('../src/workbench/reviewHost.ts', import.meta.url))],
  bundle: true, write: false, platform: 'neutral', format: 'esm' });
const { checkReviewSave, reviewSaveAction, saveProjectReview, unconfirmedReview, unsettledSaves } =
  await import('data:text/javascript;base64,' + Buffer.from(output.outputFiles[0].contents).toString('base64'));

const ABSENT = 'The folder where the save went is not in this project now. Check Records works when it returns.';
const review = (disposition, text) => ({ action: 'save', disposition, author: 'Harbor QA', text, evidence: [] });
const FAMILIES = [
  ['run', review('hold_sign_off', 'Run review'), 'reopen', { status: 'found' }],
  ['editorial', review('accept_wording', 'Wording'), 'reopen', { status: 'found' }],
  ['witnessed case', { action: 'accept_case', run_id: '42'.repeat(16), case: {}, author: 'Harbor QA', text: 'One fixture' }, 'reopen_case', { status: 'case_found' }],
];

function fixture() {
  const project = { id: 'harbor' }, calls = [];
  let members = [];
  const host = {
    verifyReviewWrites: true,
    composerIndexes: () => members,
    projectSelection: (_, index_ids) => ({ project_ids: [project.id], index_ids }),
    projectDisposition: (id, request) => new Promise((resolve, reject) => calls.push({ project: id, ...request, resolve, reject })),
  };
  const attempt = { changed: () => {} };
  return { project, calls, host, attempt, folders: (...ids) => { members = ids.map(id => ({ id })); },
    offered: index => { const { check, disabled, notice } = reviewSaveAction(host, project, index, attempt); return { check, disabled, notice }; } };
}

for (const [family, request, reopen, found] of FAMILIES) {
  test(`${family}: each folder keeps its own unconfirmed save until its own check answers`, async () => {
    const { project, calls, host, attempt, folders, offered } = fixture();
    const save = index => saveProjectReview(host, project, index, request, attempt);
    const lost = async (index, at) => {
      const saving = save(index);
      await Promise.resolve();
      assert.deepEqual(offered(index), { check: true, disabled: true, notice: 'Waiting for the save reply.' });
      calls[at].reject(Error('The reply was lost.'));
      await assert.rejects(saving, { message: unconfirmedReview });
    };
    folders('exporter', 'importer');
    await lost('exporter', 0);
    assert.throws(() => save('exporter'), { message: unconfirmedReview }, 'the same folder is checked, and not saved to again');

    // Without its folder the first save waits. It does not stop the other folder.
    folders('importer');
    assert.deepEqual(offered(''), { check: true, disabled: true, notice: ABSENT });
    assert.deepEqual(offered('importer'), { check: false, disabled: false, notice: ABSENT });
    await lost('importer', 1);
    assert.equal(unsettledSaves(attempt), 2);
    assert.notEqual(calls[0].id, calls[1].id);

    folders('exporter', 'importer');
    for (const [index, at] of [['importer', 1], ['exporter', 0]]) {
      assert.deepEqual(offered(index), { check: true, disabled: false, notice: unconfirmedReview });
      const checking = checkReviewSave(host, project, index, attempt), read = calls.at(-1);
      assert.deepEqual([read.project, read.index_id, read.id, read.request.action], ['harbor', index, calls[at].id, reopen]);
      assert.equal(offered(index).disabled, true, 'one check at a time');
      read.resolve({ ...found, id: read.id });
      assert.deepEqual(await checking, { index, result: { ...found, id: calls[at].id } });
      assert.equal(unsettledSaves(attempt), at);
    }
    assert.deepEqual(offered('exporter'), { check: false, disabled: false, notice: '' });
  });

  test(`${family}: a save that another folder confirms, or a check that fails, leaves the first one open`, async () => {
    const { project, calls, host, attempt, folders, offered } = fixture();
    folders('exporter', 'importer');
    const first = saveProjectReview(host, project, 'exporter', request, attempt);
    await Promise.resolve();
    folders('importer');
    // The reply to the first save is still on its way.
    const second = saveProjectReview(host, project, 'importer', request, attempt);
    await Promise.resolve();
    calls[1].resolve({ status: family === 'witnessed case' ? 'case_accepted' : 'saved', id: calls[1].id });
    await second;
    assert.equal(unsettledSaves(attempt), 1);
    calls[0].reject(Error('The reply was lost.'));
    await assert.rejects(first, { message: unconfirmedReview });

    folders('exporter', 'importer');
    for (const [answer, left] of [[{ status: 'recording_off' }, 1], [{ status: 'missing' }, 0]]) {
      assert.equal(offered('exporter').check, true);
      assert.throws(() => saveProjectReview(host, project, 'exporter', request, attempt), { message: unconfirmedReview });
      const checking = checkReviewSave(host, project, 'exporter', attempt);
      assert.deepEqual([calls.at(-1).index_id, calls.at(-1).id], ['exporter', calls[0].id]);
      calls.at(-1).resolve(answer);
      if (left) await assert.rejects(checking, { message: unconfirmedReview });
      else await checking;
      assert.equal(unsettledSaves(attempt), left);
    }
    assert.equal(calls.filter(call => call.request.action === request.action).length, 2, 'no save went out twice');
  });
}
