// SPDX-License-Identifier: Apache-2.0
// What Admin says about one index. The states and codes are written by hand
// from the contract of the freshness report, so a new or renamed one shows here.
import assert from 'node:assert/strict';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { build } from 'esbuild';

const root = fileURLToPath(new URL('../', import.meta.url));
const built = await build({ absWorkingDir: root, stdin: { contents: "export * from './src/manage/health';", resolveDir: root }, bundle: true, write: false, format: 'esm', platform: 'node' });
const { healthOf, progressText } = await import(`data:text/javascript;base64,${Buffer.from(built.outputFiles[0].text).toString('base64')}`);

const UNREAD = 'AIRK could not read the state of this index.';
const indexed = (freshness, more = {}) => ({ index_state: 'available', files: 12, freshness, ...more });
const missing = (freshness, more = {}) => ({ index_state: 'unavailable', freshness, ...more });
const running = kind => ({ observation: { job: { id: 'job', state: 'running', kind }, progress: { extracted_files: 1204, total_files: 3870 } } });

test('each state of an index has one word, and a search is promised only with a published index', () => {
  for (const [name, status, progress, label, searchable] of [
    ['current', indexed({ state: 'current' }), null, 'Ready', true],
    ['saved changes', indexed({ state: 'changes_detected' }), null, 'Partial', true],
    ['refresh running', indexed({ state: 'refreshing' }), null, 'Indexing', true],
    ['first index', missing({ state: 'unknown', reason: 'never_indexed' }), running('index'), 'Indexing', false],
    ['nothing asked for yet', missing({ state: 'unknown', reason: 'never_indexed' }), null, 'Partial', false],
    ['watching is off', indexed({ state: 'unknown', reason: 'unwatched' }), null, 'Ready', true],
    ['checked from time to time', indexed({ state: 'unknown', reason: 'polled' }), null, 'Ready', true],
    ['missed changes', indexed({ state: 'unknown', reason: 'watch_gap' }), null, 'Partial', true],
    ['refresh failed', indexed({ state: 'unknown', reason: 'reconciliation_failed' }), null, 'Failed', true],
    ['paused with an index', indexed({ state: 'unknown', reason: 'paused' }), { project_paused: true }, 'Paused', true],
    ['paused before the first index', missing({ state: 'unknown', reason: 'paused' }), { project_paused: true }, 'Paused', false],
    ['no evidence', indexed({ state: 'unknown', reason: 'evidence_unavailable' }), null, 'Partial', true],
    ['no answer', null, null, 'Unknown', false],
  ]) {
    const health = healthOf(status, progress, null, UNREAD);
    assert.equal(health.label, label, name);
    assert.equal(health.searchable, searchable, name);
    assert.doesNotMatch(health.text, /_|undefined|null/, name);
  }
  assert.equal(healthOf(null, null, null, UNREAD).text, UNREAD);
});

test('every failure of the contract says what to do, and an index that is kept is named', () => {
  for (const [code, step, rebuild] of [
    ['source_unavailable', /Refresh when it is back, or remove it/, false],
    ['source_changed', /Remove it and add the right one/, false],
    ['source_limit_exceeded', /Exclude some of it, then refresh/, false],
    ['protected_source_boundary', /Exclude that part, then refresh/, false],
    ['storage_full', /Free some space, then refresh/, false],
    ['storage_quota_reached', /Exclude some of the folder, then refresh/, false],
    ['index_old_format', /Rebuild it/, true],
    ['index_damaged', /Rebuild it/, true],
    ['index_busy', /Try again in a moment/, false],
    ['work_stalled', /Refresh to try again/, false],
    ['work_interrupted', /Refresh to try again/, false],
    ['refresh_failed', /Refresh to try again/, false],
  ]) {
    const kept = healthOf(indexed({ state: 'unknown', reason: 'reconciliation_failed', failure: code }), null, null, UNREAD);
    const none = healthOf(missing({ state: 'unknown', reason: 'never_indexed', failure: code }), null, null, UNREAD);
    for (const health of [kept, none]) {
      assert.equal(health.label, 'Failed', code);
      assert.match(health.text, step, code);
      assert.equal(health.needsRebuild, rebuild, code);
    }
    assert.match(kept.text, /The previous index is kept\.$/, code);
    assert.doesNotMatch(none.text, /previous index/, code);
  }
});

test('progress is only what the service counted, and a check of an index is no indexing', () => {
  const at = (done, total, active = true) => progressText({ id: 'job', running: active, done, total });
  assert.equal(at(null, null, false), 'Waiting to start');
  assert.equal(at(null, null), 'Looking for files');
  assert.equal(at(1204, null), '1,204 files read');
  assert.equal(at(1204, 3870), '1,204 of 3,870 files read');
  assert.deepEqual(healthOf(indexed({ state: 'current' }), running('index'), null, UNREAD).job, { id: 'job', running: true, done: 1204, total: 3870 });
  for (const kind of ['inspect', 'plan_inspect', 'verify', 'maintain']) {
    const health = healthOf(indexed({ state: 'current' }), running(kind), null, UNREAD);
    assert.deepEqual([health.label, health.job], ['Ready', null], kind);
  }
});
