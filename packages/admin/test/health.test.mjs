// SPDX-License-Identifier: Apache-2.0
// What Admin says about one index. The states and codes are written by hand
// from the contract of the freshness report, so a new or renamed one shows here.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { build } from 'esbuild';

const root = fileURLToPath(new URL('../', import.meta.url));
const built = await build({ absWorkingDir: root, stdin: { contents: "export * from './src/manage/health'; export { AUTOMATIC_VERIFY_KIND, BLOCKING_JOB_KINDS, blockingJobLabel, failureOf, READ_ONLY_JOB_KINDS } from './src/manage/native';", resolveDir: root }, bundle: true, write: false, format: 'esm', platform: 'node' });
const { healthOf, nextAction, healthLine, progressText, failureOf, BLOCKING_JOB_KINDS, AUTOMATIC_VERIFY_KIND, blockingJobLabel, READ_ONLY_JOB_KINDS } = await import(`data:text/javascript;base64,${Buffer.from(built.outputFiles[0].text).toString('base64')}`);
const sharedJobKinds = JSON.parse(readFileSync(new URL('../../../crates/airk-core/src/blocking_job_kinds.json', import.meta.url), 'utf8'));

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
    ['ignore_control_git_reference', /Run git status there to see if the link is broken/, false],
    ['ignore_control_git_layout', /Remove the exclusions of this folder to index it\./, false],
    ['ignore_control_git_unreadable', /Another program may be using them/, false],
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

test('a folder that did not start says so in full, and only for its own code', () => {
  const unknown = code => healthOf({ index_state: 'unknown', index_error: { code, retryable: true, message: 'An internal message.' } }, null, null, UNREAD);
  const health = unknown('project_restart_backoff');
  assert.deepEqual([health.tone, health.label, health.text, health.searchable], ['quiet', 'Unknown',
    'AIRK could not start reading this folder. On a Mac, check whether macOS is asking for access, then try again.', false]);
  for (const code of ['scoped_connection_unavailable', 'scoped_read_unavailable']) assert.equal(unknown(code).text, UNREAD, code);
});

test('a missing index blocks refresh and unverified settings still offer a rebuild', () => {
  const health = code => healthOf(missing({ state: 'unknown', failure: 'reconciliation_failed' },
    { index_error: { code, message: 'The rebuild was refused.' } }), null, null, UNREAD);
  const lost = health('rebuild_index_storage_missing');
  assert.equal(lost.storageMissing, true);
  assert.equal(lost.needsRebuild, false);
  for (const code of [
    'rebuild_source_folders_unverified', 'rebuild_exclusions_unverified',
    'rebuild_folder_change_unverified', 'rebuild_scan_limits_unverified',
    'rebuild_inspection_unverified', 'rebuild_settings_unverified',
  ]) {
    assert.equal(health(code).storageMissing, false, code);
    assert.equal(health(code).needsRebuild, true, code);
  }
});

test('progress is only what the service counted, names every step, and never offers Stop indexing for read-only jobs', () => {
  const mk = (overrides = {}) => ({
    id: 'job', kind: 'index', running: true, stoppable: true, phase: 'extracting', activity: null,
    discovered: null, captured: null, extracted: null, prepared: null, committed: null, verified: null,
    done: null, total: null, elapsedMs: null, idleMs: null, paused: false, stalled: false,
    ...overrides,
  });
  assert.equal(progressText(mk({ running: false })), 'Waiting to start');
  assert.equal(progressText(mk({ phase: 'discovering', discovered: null })), 'Looking for files');
  assert.equal(progressText(mk({ phase: 'discovering', discovered: 320, elapsedMs: 12_000 })), 'Looking for files: 320 files found · Running for 12s');
  assert.equal(progressText(mk({ phase: 'extracting', done: 1204, total: null, elapsedMs: 45_000 })), 'Reading files: 1,204 files read · Running for 45s');
  assert.equal(progressText(mk({ phase: 'extracting', done: 1204, total: 3870, elapsedMs: 135_000 })), 'Reading files: 1,204 of 3,870 files read · Running for 2m 15s');
  assert.equal(progressText(mk({ phase: 'publishing', prepared: 20, committed: 15, elapsedMs: 5_000 })), 'Saving the index: 15 of 20 changes saved · Running for 5s');
  assert.equal(progressText(mk({ kind: 'configure', activity: 'applying_exclusion', phase: 'preparing', prepared: 480, total: 1200, elapsedMs: 65_000 })), 'Applying an exclusion: 480 of 1,200 excluded files processed · Running for 1m 5s');
  assert.equal(progressText(mk({ kind: 'configure', activity: 'applying_exclusion', phase: 'publishing', committed: 1200, total: 1200, elapsedMs: 72_000 })), 'Applying an exclusion: 1,200 of 1,200 excluded files removed · Running for 1m 12s');
  assert.equal(progressText(mk({ kind: 'verify', stoppable: false, phase: 'verifying', verified: 88, elapsedMs: 9_000 })), 'Checking the index: 88 files checked · Running for 9s');
  assert.equal(progressText(mk({ kind: 'maintain', stoppable: false, phase: 'retiring', verified: 15, elapsedMs: 6_000 })), 'Cleaning up: 15 files cleaned up · Running for 6s');
  assert.equal(progressText(mk({ phase: 'discovering', discovered: 100, elapsedMs: 95_000, idleMs: 45_000 })), 'Looking for files: 100 files found · Running for 1m 35s · No progress for 45s');
  // Never prints "0 files read" during steps that read no files or before reading begins.
  for (const step of [
    mk({ phase: 'starting', elapsedMs: 2_000 }),
    mk({ phase: 'discovering', discovered: 0, elapsedMs: 5_000 }),
    mk({ phase: 'extracting', done: 0, elapsedMs: 3_000 }),
    mk({ kind: 'configure', activity: 'applying_exclusion', phase: 'preparing', prepared: 0, elapsedMs: 20_000 }),
    mk({ kind: 'maintain', stoppable: false, phase: 'retiring', verified: 0, elapsedMs: 4_000 }),
  ]) {
    assert.doesNotMatch(progressText(step), /0 files read/);
  }

  const indexHealth = healthOf(indexed({ state: 'current' }), running('index'), null, UNREAD);
  assert.equal(indexHealth.label, 'Indexing');
  assert.equal(indexHealth.job?.stoppable, true);
  assert.equal(indexHealth.job?.done, 1204);
  assert.equal(indexHealth.job?.total, 3870);

  // Read-only jobs show their real activity and label, never Indexing and never stoppable from the folder card.
  for (const [kind, expectedLabel] of [
    ['inspect', 'Checking'],
    ['plan_inspect', 'Checking'],
    ['verify', 'Checking'],
    ['maintain', 'Cleaning up'],
  ]) {
    const health = healthOf(indexed({ state: 'current' }), running(kind), null, UNREAD);
    assert.equal(health.label, expectedLabel, kind);
    assert.equal(health.job?.stoppable, false, kind);
  }
});

test('non-indexing jobs, partial-index continuation, reused-file scans, and pending cleanup use truthful copy across existing, partial, and empty indexes', () => {
  const partialStatus = indexed({ state: 'unknown', reason: 'never_indexed', failure: 'source_limit_exceeded', last_reconciled_unix_ms: null });
  const existingStatus = indexed({ state: 'current', last_reconciled_unix_ms: 1_700_000_000_000 });
  const emptyStatus = missing({ state: 'unknown', reason: 'never_indexed' });

  // Exclusion (Configure) on partial, existing, and empty index: never "Indexing" or "building the first index".
  const exclProgress = {
    observation: {
      job: { id: 'cfg1', state: 'running', kind: 'configure' },
      progress: { phase: 'preparing', activity: 'applying_exclusion', prepared_changes: 400, committed_changes: 0, total_files: 1_000, elapsed_ms: 120_000, unpaused_idle_ms: 500 },
    },
  };
  for (const [name, status] of [['partial', partialStatus], ['existing', existingStatus], ['empty', emptyStatus]]) {
    const h = healthOf(status, exclProgress, null, UNREAD);
    assert.equal(h.label, 'Updating', name);
    assert.equal(h.text, 'AIRK is applying an exclusion.', name);
    assert.doesNotMatch(h.text, /Indexing|first index/i, name);
    assert.equal(progressText(h.job), 'Applying an exclusion: 400 of 1,000 excluded files processed · Running for 2m', name);
  }

  // Continuing an index after a failed partial first pass says "continuing the index", never "building the first index".
  const reuseProgress = {
    observation: {
      job: { id: 'idx1', state: 'running', kind: 'index' },
      progress: { phase: 'extracting', captured_files: 12_500, extracted_files: 0, elapsed_ms: 35_000, unpaused_idle_ms: 100 },
    },
  };
  const continuing = healthOf(partialStatus, reuseProgress, null, UNREAD);
  assert.equal(continuing.label, 'Indexing');
  assert.match(continuing.text, /continuing the index/);
  assert.doesNotMatch(continuing.text, /building the first index/);
  assert.equal(progressText(continuing.job), 'Reading files: 12,500 files read · Running for 35s');

  // Empty index still says "building the first index".
  const first = healthOf(emptyStatus, reuseProgress, null, UNREAD);
  assert.equal(first.label, 'Indexing');
  assert.equal(first.text, 'AIRK is building the first index.');

  // Existing complete index says "indexing saved changes".
  const existing = healthOf(existingStatus, reuseProgress, null, UNREAD);
  assert.equal(existing.label, 'Indexing');
  assert.match(existing.text, /indexing saved changes/);

  // Pending cleanup surfaces when idle; promises automatic retry only when retry === 'automatic' (S10).
  const cleanupPending = healthOf(
    indexed({ state: 'current' }, { source_policy: { application: { physical_cleanup_pending: true, cleanup_error: 'current_object_cleanup_failed' } } }),
    { observation: { job: { id: 'mnt0', state: 'failed', kind: 'maintain', work: 'cleaning_up', retry: 'automatic' } }, queued_jobs: [] }, null, UNREAD,
  );
  assert.equal(cleanupPending.cleanupPending, true);
  assert.match(cleanupPending.text, /Cleanup of excluded data did not finish yet; AIRK will retry automatically\./);
});

test('a folder whose first full pass never finished shows Partial index and never claims the previous index is kept', () => {
  const failedPartial = healthOf(indexed({ state: 'unknown', reason: 'never_indexed', failure: 'storage_full', last_reconciled_unix_ms: null }), null, null, UNREAD);
  assert.equal(failedPartial.label, 'Partial index');
  assert.equal(failedPartial.tone, 'bad');
  assert.match(failedPartial.text, /Free some space/);
  assert.match(failedPartial.text, /Only part of this folder is indexed so far/);
  assert.doesNotMatch(failedPartial.text, /previous index is kept/);

  const unfinishedPartial = healthOf(indexed({ state: 'unknown', reason: 'never_indexed', last_reconciled_unix_ms: null }), null, null, UNREAD);
  assert.equal(unfinishedPartial.label, 'Partial index');
  assert.equal(unfinishedPartial.tone, 'wait');
  assert.doesNotMatch(unfinishedPartial.text, /previous index is kept/);

  const failedWithoutComplete = healthOf(indexed({ state: 'unknown', reason: 'reconciliation_failed', failure: 'storage_full', last_reconciled_unix_ms: null }), null, null, UNREAD);
  assert.equal(failedWithoutComplete.label, 'Failed');
  assert.doesNotMatch(failedWithoutComplete.text, /previous index is kept/);

  const failedWithComplete = healthOf(indexed({ state: 'unknown', reason: 'reconciliation_failed', failure: 'storage_full', last_reconciled_unix_ms: 1_700_000_000_000 }), null, null, UNREAD);
  assert.equal(failedWithComplete.label, 'Failed');
  assert.match(failedWithComplete.text, /The previous index is kept\.$/);
});

test('source_change_jobs_pending matches every shared JobKind, uses plain screen copy without IDs or commands, and offers Stop indexing only when the folder card can cancel it', () => {
  const jobId = '4a'.repeat(32);
  const indexId = 'idx_' + '11'.repeat(16);
  const busyFailure = (busy) => failureOf({
    kind: 'error',
    envelope: {
      ok: false,
      error: {
        code: 'source_change_jobs_pending',
        class: 'refused',
        retryable: true,
        native: {
          status: 'source_change_busy',
          code: 'source_change_jobs_pending',
          busy: { index_id: indexId, ...busy },
        },
      },
    },
  }, 'changing exclusions');

  // Exact key parity with crates/airk-core/src/blocking_job_kinds.json: no missing
  // kinds and no invented kinds such as plan_execute.
  const expectedKinds = [...new Set(sharedJobKinds.map(entry => entry.kind))].sort();
  assert.deepEqual(Object.keys(BLOCKING_JOB_KINDS).sort(), expectedKinds);
  assert.equal('plan_execute' in BLOCKING_JOB_KINDS, false);

  for (const entry of sharedJobKinds) {
    const described = blockingJobLabel(entry.kind, entry.automatic);
    assert.deepEqual(described, { label: entry.label, phrase: entry.phrase }, `${entry.kind}/${entry.automatic}`);
    // Confirm whether the folder card actually shows Stop indexing for this kind.
    // Note: configure jobs can be exclusions (Decision 197), which never offer Stop indexing.
    const cardShowsStop = entry.kind !== 'configure'
      && healthOf(indexed({ state: 'current' }), running(entry.kind), null, UNREAD).job?.stoppable === true;
    assert.equal(cardShowsStop, !READ_ONLY_JOB_KINDS.has(entry.kind) && entry.kind !== 'configure', `READ_ONLY_JOB_KINDS drift for ${entry.kind}`);

    for (const state of ['running', 'pending']) {
      const stateWord = state === 'running' ? 'running' : 'waiting';
      const failure = busyFailure({
        pending_jobs: state === 'pending' ? 1 : 0,
        running_jobs: state === 'running' ? 1 : 0,
        jobs: [{ id: jobId, kind: entry.kind, state, automatic: entry.automatic }],
      });
      assert.equal(failure.code, 'source_change_jobs_pending');
      assert.ok(
        failure.message.includes(`Cannot change this folder while ${entry.phrase} is ${stateWord}, so nothing was changed.`),
        `${entry.kind}/${state}: ${failure.message}`
      );
      // Screen copy never exposes internal IDs, terminal commands, or bracketed states.
      assert.doesNotMatch(failure.message, /idx_|airk job|\(running\)|\(waiting\)|active job/i, `${entry.kind}/${state}: ${failure.message}`);
      assert.doesNotMatch(failure.message, new RegExp(jobId), `${entry.kind}/${state}: ${failure.message}`);
      if (cardShowsStop) {
        assert.match(failure.message, /open the folder card and select Stop indexing/, `${entry.kind}/${state}: ${failure.message}`);
      } else {
        assert.doesNotMatch(failure.message, /Stop indexing/, `${entry.kind}/${state}: ${failure.message}`);
        assert.match(failure.message, /Wait for it to finish, then try again\./, `${entry.kind}/${state}: ${failure.message}`);
      }
    }
  }

  // Automatic verify entry matches AUTOMATIC_VERIFY_KIND.
  const autoEntry = sharedJobKinds.find(entry => entry.kind === 'verify' && entry.automatic);
  assert.deepEqual(AUTOMATIC_VERIFY_KIND, { label: autoEntry.label, phrase: autoEntry.phrase });

  // Mixed jobs where one is not stoppable from the card (verify + index) must NOT offer Stop indexing.
  const mixed = busyFailure({
    pending_jobs: 1,
    running_jobs: 1,
    jobs: [
      { id: jobId, kind: 'verify', state: 'running', automatic: false },
      { id: '5b'.repeat(32), kind: 'index', state: 'pending', automatic: false },
    ],
  });
  assert.equal(
    mixed.message,
    'Cannot change this folder while an integrity check you started is running and indexing is waiting, so nothing was changed. Wait for them to finish, then try again.'
  );

  // Multiple card-stoppable jobs (reconcile + repair) DO offer Stop indexing.
  const stoppablePair = busyFailure({
    pending_jobs: 1,
    running_jobs: 1,
    jobs: [
      { id: jobId, kind: 'reconcile', state: 'running', automatic: false },
      { id: '5b'.repeat(32), kind: 'repair', state: 'pending', automatic: false },
    ],
  });
  assert.equal(
    stoppablePair.message,
    'Cannot change this folder while a folder refresh is running and an index repair is waiting, so nothing was changed. Wait for them to finish, or open the folder card and select Stop indexing, then try again.'
  );

  // Stop timeout message uses plain screen copy without IDs, commands, or Stop indexing.
  const timedOut = busyFailure({
    pending_jobs: 0,
    running_jobs: 1,
    jobs: [{ id: jobId, kind: 'verify', state: 'running', automatic: true }],
    automatic_check_stop_timed_out: true,
  });
  assert.equal(
    timedOut.message,
    'AIRK asked its automatic integrity check to stop, and it did not finish in time, so nothing was changed. Wait a moment for it to finish, then try again.'
  );

  // Fallback without native.busy uses plain screen copy without terminal commands.
  const fallback = failureOf({
    kind: 'error',
    envelope: {
      ok: false,
      error: { code: 'source_change_jobs_pending', class: 'refused', retryable: true },
    },
  }, 'changing exclusions');
  assert.equal(
    fallback.message,
    'Cannot change this folder while other work is still waiting or running, so nothing was changed. Wait for the active work to finish, then try again.'
  );
});

test('F2-C3 and F2-C5/Decision 197: step is said once per line, running exclusion is not stoppable, cancel refusal explains why, and failed exclusion names removing it', () => {
  assert.equal(typeof healthLine, 'function', 'healthLine helper must exist');

  // F2-C3: non-indexing jobs must not repeat the step name on one line.
  const exclHealth = healthOf(
    indexed({ state: 'current' }, { source_policy: { removal_pending: true } }),
    { observation: { job: { id: 'cfg1', state: 'running', kind: 'configure' }, progress: { phase: 'preparing', activity: 'applying_exclusion', prepared_changes: 480, total_files: 1200, elapsed_ms: 135_000 } } },
    null, UNREAD,
  );
  const exclLine = healthLine(exclHealth);
  assert.equal(exclLine, 'Applying an exclusion: 480 of 1,200 excluded files processed · Running for 2m 15s.');
  assert.equal((exclLine.match(/exclusion/gi) ?? []).length, 1, `repeated step: ${exclLine}`);

  const checkHealth = healthOf(
    indexed({ state: 'current' }),
    { observation: { job: { id: 'ver1', state: 'running', kind: 'verify' }, progress: { phase: 'verifying', verified_objects: 88, elapsed_ms: 9_000 } } },
    null, UNREAD,
  );
  const checkLine = healthLine(checkHealth);
  assert.equal(checkLine, 'Checking the index: 88 files checked · Running for 9s.');
  assert.equal((checkLine.match(/checking/gi) ?? []).length, 1, `repeated step: ${checkLine}`);

  const cleanHealth = healthOf(
    indexed({ state: 'current' }),
    { observation: { job: { id: 'mnt1', state: 'running', kind: 'maintain' }, progress: { phase: 'retiring', verified_objects: 15, elapsed_ms: 6_000 } } },
    null, UNREAD,
  );
  const cleanLine = healthLine(cleanHealth);
  assert.equal(cleanLine, 'Cleaning up: 15 files cleaned up · Running for 6s.');
  assert.equal((cleanLine.match(/cleaning up/gi) ?? []).length, 1, `repeated step: ${cleanLine}`);

  // F2-C5 / Decision 197: running or waiting exclusion offers no Stop button.
  assert.equal(exclHealth.job?.stoppable, false, 'running exclusion must not be stoppable in Admin/VS Code');
  const waitingExcl = healthOf(
    indexed({ state: 'current' }, { source_policy: { removal_pending: true } }),
    { pending_job: { id: 'cfg2', state: 'pending', kind: 'configure' } },
    null, UNREAD,
  );
  assert.equal(waitingExcl.job?.stoppable, false, 'waiting exclusion must not be stoppable in Admin/VS Code');

  // Decision 197: exclusion_job_not_cancelable refusal text.
  const refused = failureOf({
    kind: 'error',
    envelope: { ok: false, error: { code: 'exclusion_job_not_cancelable', class: 'refused', retryable: false } },
  }, 'stopping work');
  assert.equal(refused.code, 'exclusion_job_not_cancelable');
  assert.equal(refused.message, 'AIRK is applying an exclusion. Stopping it would leave the folder unsearchable, so wait for it to finish.');

  // Decision 197: after the last failed retry with an exclusion still listed, folder error tells the user to refresh or remove the exclusion (never Rebuild).
  const failedPolicy = healthOf(
    missing({ state: 'unknown', reason: 'evidence_unavailable' }, { index_error: { code: 'source_policy_unavailable' }, source_policy: { removal_pending: true, control_dependencies: ['source_policy'] } }),
    { observation: { job: { id: 'cfg-end', state: 'failed', kind: 'configure', work: 'applying_exclusion', can_stop: false, retry: 'none' } }, queued_jobs: [] }, null, UNREAD,
    { snapshot: { policy: { denies: [{ rule_id: 'r1', path: 'secret' }] }, application: null }, job: { id: 'cfg-end', state: 'failed', kind: 'configure', work: 'applying_exclusion', can_stop: false, retry: 'none' } },
  );
  assert.equal(failedPolicy.label, 'Failed');
  assert.equal(failedPolicy.needsRebuild, false);
  assert.match(failedPolicy.text, /Refresh the folder to try again/i);
  assert.match(failedPolicy.text, /remove the exclusion/i);
  assert.doesNotMatch(failedPolicy.text, /rebuild/i);
});

test('Ruling 1, S6, S7, S10: native work/unit/can_stop/retry drive Admin health without guessing', () => {
  // S6: A pending configure job WITHOUT removal_pending in status still offers NO Stop button.
  const waitingCfg = healthOf(
    indexed({ state: 'current' }),
    { pending_job: { id: 'cfg3', state: 'pending', kind: 'configure', work: 'applying_exclusion', can_stop: false, retry: 'automatic' } },
    null, UNREAD,
  );
  assert.equal(waitingCfg.label, 'Updating');
  assert.equal(waitingCfg.job?.stoppable, false, 'S6: waiting exclusion must never be stoppable');
  assert.equal(progressText(waitingCfg.job), 'Waiting to apply an exclusion');

  // S6: Even without native work/can_stop (stale/older status), an ambiguous pending configure is never stoppable.
  const ambiguousCfg = healthOf(
    indexed({ state: 'current' }),
    { pending_job: { id: 'cfg4', state: 'pending', kind: 'configure' } },
    null, UNREAD,
  );
  assert.equal(ambiguousCfg.job?.stoppable, false, 'S6: ambiguous configure job must never offer Stop');

  // S6: When progress could not be read (progress === null), a pending exclusion must NOT be called failed.
  const unreadableProgress = healthOf(
    missing({ state: 'unknown', reason: 'evidence_unavailable' }, { index_error: { code: 'source_policy_unavailable' }, source_policy: { removal_pending: true } }),
    null, null, UNREAD,
  );
  assert.notEqual(unreadableProgress.label, 'Failed', 'S6: missing progress must not claim exclusion failed');
  assert.doesNotMatch(unreadableProgress.text, /could not finish/i);

  // S7: Ended exclusion job with NO exclusion remaining says Refresh to try again, and does NOT tell user to remove an exclusion.
  const failedNoRules = healthOf(
    missing({ state: 'unknown', reason: 'evidence_unavailable' }, { index_error: { code: 'source_policy_unavailable' }, source_policy: { removal_pending: true } }),
    { observation: { job: { id: 'cfg5', state: 'failed', kind: 'configure', work: 'applying_exclusion', can_stop: false, retry: 'none' } }, queued_jobs: [] },
    null, UNREAD,
    { snapshot: { policy: { denies: [] }, application: null }, job: { id: 'cfg5', state: 'failed', kind: 'configure', work: 'applying_exclusion', can_stop: false, retry: 'none' } },
  );
  assert.equal(failedNoRules.label, 'Failed');
  assert.equal(failedNoRules.text, 'AIRK could not finish applying the exclusions of this folder. Refresh the folder to try again.');

  // S7: Ended exclusion job WITH an exclusion still listed adds that it can be removed instead.
  const failedWithRules = healthOf(
    missing(
      { state: 'unknown', reason: 'evidence_unavailable' },
      { index_error: { code: 'source_policy_unavailable' }, source_policy: { removal_pending: true, control_dependencies: ['source_policy'] } },
    ),
    { observation: { job: { id: 'cfg6', state: 'failed', kind: 'configure', work: 'applying_exclusion', can_stop: false, retry: 'none' } }, queued_jobs: [] },
    null, UNREAD,
    { snapshot: { policy: { denies: [{ rule_id: 'r1', path: 'secret' }] }, application: null }, job: { id: 'cfg6', state: 'failed', kind: 'configure', work: 'applying_exclusion', can_stop: false, retry: 'none' } },
  );
  assert.equal(failedWithRules.label, 'Failed');
  assert.match(failedWithRules.text, /^AIRK could not finish applying the exclusions of this folder\. Refresh the folder to try again\./);
  assert.match(failedWithRules.text, /remove the exclusion/i);

  // S3: Running exclusion while indexing is paused STILL shows the running exclusion, never "has no index yet".
  const pausedExcl = healthOf(
    missing({ state: 'unknown', reason: 'evidence_unavailable' }, { index_error: { code: 'source_policy_unavailable' }, source_policy: { removal_pending: true } }),
    {
      project_paused: true,
      observation: {
        job: { id: 'cfg7', state: 'running', kind: 'configure', work: 'applying_exclusion', can_stop: false, retry: 'automatic' },
        progress: { job: 'cfg7', phase: 'preparing', work: 'applying_exclusion', unit: 'excluded_files_removed', can_stop: false, retry: 'automatic', activity: 'applying_exclusion', prepared_changes: 40, total_files: 100, elapsed_ms: 12_000, unpaused_idle_ms: 500 },
      },
    },
    null, UNREAD,
    {
      snapshot: { policy: { denies: [{ rule_id: 'r1', path: 'secret' }] }, application: null },
      job: { id: 'cfg7', state: 'running', kind: 'configure', work: 'applying_exclusion', can_stop: false, retry: 'automatic' },
    },
  );
  assert.equal(pausedExcl.label, 'Updating');
  assert.match(healthLine(pausedExcl), /Applying an exclusion: 40 of 100 excluded files processed/);
  assert.doesNotMatch(healthLine(pausedExcl), /no index yet/i);

  // S10: Cleanup error promises automatic retry ONLY when retry === 'automatic', never when retry === 'none' or absent.
  const cleanupStatus = indexed(
    { state: 'current' },
    { source_policy: { application: { physical_cleanup_pending: true, cleanup_error: 'current_object_cleanup_failed' } } },
  );
  const cleanupNoRetry = healthOf(
    cleanupStatus,
    { observation: { job: { id: 'mnt1', state: 'failed', kind: 'maintain', work: 'cleaning_up', can_stop: false, retry: 'none' } }, queued_jobs: [] },
    null, UNREAD,
  );
  assert.doesNotMatch(cleanupNoRetry.text, /retry automatically/i, 'S10: must not promise retry when retry is none');
  assert.match(cleanupNoRetry.text, /Cleanup of excluded data did not finish/i);

  const cleanupAutoRetry = healthOf(
    cleanupStatus,
    { observation: { job: { id: 'mnt2', state: 'failed', kind: 'maintain', work: 'cleaning_up', can_stop: false, retry: 'automatic' } }, queued_jobs: [] },
    null, UNREAD,
  );
  assert.match(cleanupAutoRetry.text, /retry automatically/i, 'S10: should note automatic retry when retry is automatic');

  // S5: Units control nouns (objects checked / reclaimed vs files checked / cleaned up).
  const inspectionHealth = healthOf(
    indexed({ state: 'current' }),
    {
      observation: {
        job: { id: 'ins1', state: 'running', kind: 'inspect', work: 'checking', can_stop: true, retry: 'none' },
        progress: { phase: 'verifying', work: 'checking', unit: 'objects_checked', verified_objects: 1, elapsed_ms: 4_000 },
      },
    },
    null, UNREAD,
  );
  assert.doesNotMatch(progressText(inspectionHealth.job), /1 file checked/i, 'S5: inspection must not call metadata object a file');
  const retiringHealth = healthOf(
    indexed({ state: 'current' }),
    {
      observation: {
        job: { id: 'cfg8', state: 'running', kind: 'configure', work: 'applying_exclusion', can_stop: false, retry: 'automatic' },
        progress: { phase: 'retiring', work: 'applying_exclusion', unit: 'objects_checked', verified_objects: 2, total_files: 10, elapsed_ms: 8_000 },
      },
    },
    null, UNREAD,
  );
  assert.doesNotMatch(progressText(retiringHealth.job), /of 10/i, 'B6: retiring must not pair checked objects with excluded file total');
  assert.doesNotMatch(progressText(retiringHealth.job), /reclaimed/i, 'B6: exclusion cleanup must never say reclaimed');
  assert.match(progressText(retiringHealth.job), /2 objects checked/i);
});

test('B3: policy failure uses policyStatus (claim gap, denies list, read failure), ignores stale worker counts, and takes cleanup retry only from cleanup jobs', () => {
  const blockedStatus = missing(
    { state: 'unknown', reason: 'evidence_unavailable' },
    { index_error: { code: 'source_policy_unavailable' }, source_policy: { removal_pending: true, control_dependencies: ['source_policy'] } },
  );
  const emptyProgress = { observation: null, pending_job: null, queued_jobs: [] };

  // 1. Gap between claim and first progress: observation is null & queue is empty,
  //    but policyStatus reports the policy job is running -> Updating, NOT Failed!
  const claimGapRunning = healthOf(
    blockedStatus,
    emptyProgress,
    null,
    UNREAD,
    {
      snapshot: { policy: { denies: [{ rule_id: 'r1', path: 'secret' }] }, application: null },
      job: { id: 'pol1', kind: 'configure', state: 'running', work: 'applying_exclusion', can_stop: false, retry: 'automatic' },
    },
  );
  assert.equal(claimGapRunning.label, 'Updating', `B3: claim gap with running policy job must be Updating, got ${claimGapRunning.label}: ${claimGapRunning.text}`);
  assert.equal(claimGapRunning.text, 'AIRK is applying an exclusion.');

  // 2. Policy job waiting in policyStatus while progress queue is empty -> Updating (waiting).
  const claimGapWaiting = healthOf(
    blockedStatus,
    emptyProgress,
    null,
    UNREAD,
    {
      snapshot: { policy: { denies: [] }, application: null },
      job: { id: 'pol2', kind: 'configure', state: 'pending', work: 'applying_exclusion', can_stop: false, retry: 'automatic' },
    },
  );
  assert.equal(claimGapWaiting.label, 'Updating');
  assert.match(claimGapWaiting.text, /waiting to apply an exclusion/i);

  // 3. Policy status read failed (null) -> Unknown, NOT Failed!
  const policyReadFailed = healthOf(blockedStatus, emptyProgress, null, UNREAD, null);
  assert.equal(policyReadFailed.label, 'Unknown', `B3: unreadable policyStatus must be Unknown, got ${policyReadFailed.label}: ${policyReadFailed.text}`);

  // 4. Failed policy job with control_dependencies set (e.g. include list) but NO deny rules ->
  //    must NOT tell user to remove the exclusion!
  const failedIncludeOnly = healthOf(
    blockedStatus,
    emptyProgress,
    null,
    UNREAD,
    {
      snapshot: { policy: { denies: [] }, application: null },
      job: { id: 'pol3', kind: 'configure', state: 'failed', work: 'applying_exclusion', can_stop: false, retry: 'none' },
    },
  );
  assert.equal(failedIncludeOnly.label, 'Failed');
  assert.doesNotMatch(failedIncludeOnly.text, /remove the exclusion/i, `B3: empty denies must not suggest removing an exclusion: ${failedIncludeOnly.text}`);

  // 5. Failed policy job WITH a deny rule in snapshot.policy.denies -> suggests removing the exclusion.
  const failedWithRule = healthOf(
    blockedStatus,
    emptyProgress,
    null,
    UNREAD,
    {
      snapshot: { policy: { denies: [{ rule_id: 'r1', path: 'secret' }] }, application: null },
      job: { id: 'pol4', kind: 'configure', state: 'failed', work: 'applying_exclusion', can_stop: false, retry: 'none' },
    },
  );
  assert.equal(failedWithRule.label, 'Failed');
  assert.match(failedWithRule.text, /You can also remove the exclusion in Exclusions\./);

  // 6. Restart with stale worker observation (worker.fencing_generation=1 !== current_fencing_generation=2):
  //    must NOT lend old prepared_changes=40 to the current job!
  const staleSample = healthOf(
    blockedStatus,
    {
      observation: {
        worker: { service: 's1', worker: 'w1', project: 'p1', fencing_generation: 1 },
        current_fencing_generation: 2,
        job: { id: 'pol5', state: 'running', kind: 'configure', fencing_generation: 2, work: 'applying_exclusion', can_stop: false, retry: 'automatic' },
        progress: { phase: 'preparing', work: 'applying_exclusion', unit: 'excluded_files_removed', prepared_changes: 40, total_files: 100, elapsed_ms: 99_000 },
      },
      pending_job: null,
      queued_jobs: [],
    },
    null,
    UNREAD,
    {
      snapshot: { policy: { denies: [{ rule_id: 'r1', path: 'secret' }] }, application: null },
      job: { id: 'pol5', kind: 'configure', state: 'running', work: 'applying_exclusion', can_stop: false, retry: 'automatic' },
    },
  );
  assert.equal(staleSample.label, 'Updating');
  assert.equal(staleSample.job?.id, 'pol5', 'C3: active policy job is kept for polling even when observation is stale');
  assert.equal(staleSample.job?.prepared, null, 'B3: stale worker observation must not surface old worker counts');
  assert.equal(staleSample.job?.total, null, 'B3: stale worker observation must not surface old worker total');
  assert.equal(staleSample.job?.elapsedMs, null, 'B3: stale worker observation must not surface old elapsed time');

  // 7. Exhausted cleanup alongside an automatic Index job must NOT promise automatic cleanup retry!
  const cleanupStatus = indexed(
    { state: 'current' },
    { source_policy: { application: { physical_cleanup_pending: true, cleanup_error: 'current_object_cleanup_failed' } } },
  );
  const exhaustedBesideAutoIndex = healthOf(
    cleanupStatus,
    {
      observation: {
        worker: { service: 's1', worker: 'w2', project: 'p1', fencing_generation: 2 },
        current_fencing_generation: 2,
        job: { id: 'idx1', state: 'succeeded', kind: 'index', fencing_generation: 2, work: 'indexing', can_stop: false, retry: 'automatic' },
      },
      pending_job: { id: 'idx2', state: 'pending', kind: 'index', work: 'indexing', can_stop: true, retry: 'automatic' },
      queued_jobs: [],
    },
    null,
    UNREAD,
  );
  assert.equal(exhaustedBesideAutoIndex.cleanupRetrying, false, 'B3: automatic Index job must not lend retry promise to exhausted cleanup');
  assert.doesNotMatch(exhaustedBesideAutoIndex.text, /retry automatically/i);
});

test('B4 and B6: mixed extraction sample (1 fresh, 9 reused) and Repair classified as indexing use native count rule; exclusion payload cleanup says objects checked', () => {
  const repairAsIndexing = healthOf(
    indexed({ state: 'current' }),
    {
      observation: {
        worker: { service: 's1', worker: 'w1', project: 'p1', fencing_generation: 1 },
        current_fencing_generation: 1,
        job: { id: 'rep1', state: 'running', kind: 'repair', fencing_generation: 1, work: 'indexing', can_stop: true, retry: 'none' },
        progress: {
          phase: 'extracting', work: 'indexing', unit: 'files_read',
          captured_files: 10, extracted_files: 1, indexed_files: 10, total_files: 20, elapsed_ms: 4_000,
        },
      },
    },
    null, UNREAD,
  );
  assert.equal(repairAsIndexing.label, 'Indexing');
  assert.equal(progressText(repairAsIndexing.job), 'Reading files: 10 of 20 files read · Running for 4s');
});

test('C3: policy reply decides first, retains active policy job even when paused, distinguishes waiting/applying/failed/unknown, and marks policyFailed for paused Refresh', () => {
  const blockedStatus = missing(
    { state: 'unknown', reason: 'evidence_unavailable' },
    { index_error: { code: 'source_policy_unavailable' }, source_policy: { removal_pending: true, control_dependencies: ['source_policy'] } },
  );

  // 1. Claim gap while PAUSED: observation is null & queue is empty, policyStatus has running policy job.
  //    Must return label='Updating', non-null active policy job (for polling & hiding Resume indexing),
  //    stoppable=false, text='AIRK is applying an exclusion.'
  const pausedGap = healthOf(
    blockedStatus,
    { project_paused: true, observation: null, pending_job: null, queued_jobs: [] },
    null,
    UNREAD,
    {
      snapshot: { policy: { denies: [{ rule_id: 'r1', path: 'secret' }] }, application: null },
      job: { id: 'pol-gap', kind: 'configure', state: 'running', work: 'applying_exclusion', can_stop: false, retry: 'automatic' },
    },
  );
  assert.equal(pausedGap.label, 'Updating');
  assert.equal(pausedGap.text, 'AIRK is applying an exclusion.');
  assert.ok(pausedGap.job !== null, 'C3: active policy job must be retained during claim gap so polling continues');
  assert.equal(pausedGap.job.id, 'pol-gap');
  assert.equal(pausedGap.job.running, true);
  assert.equal(pausedGap.job.work, 'applying_exclusion');
  assert.equal(pausedGap.job.stoppable, false);

  // 2. Waiting exclusion in BOTH progress and policyStatus: label='Updating', text says waiting
  //    (distinct from applying, including in copied diagnostics!), healthLine says waiting, job kept.
  const waitingExcl = healthOf(
    blockedStatus,
    {
      project_paused: true,
      observation: null,
      pending_job: { id: 'pol-wait', kind: 'configure', state: 'pending', work: 'applying_exclusion', can_stop: false, retry: 'automatic' },
      queued_jobs: [],
    },
    null,
    UNREAD,
    {
      snapshot: { policy: { denies: [{ rule_id: 'r1', path: 'secret' }] }, application: null },
      job: { id: 'pol-wait', kind: 'configure', state: 'pending', work: 'applying_exclusion', can_stop: false, retry: 'automatic' },
    },
  );
  assert.equal(waitingExcl.label, 'Updating');
  assert.equal(waitingExcl.text, 'AIRK is waiting to apply an exclusion.', 'C3: waiting text must be distinct from applying for Diagnostics copy');
  assert.equal(healthLine(waitingExcl), 'Waiting to apply an exclusion.');
  assert.equal(waitingExcl.job?.id, 'pol-wait');
  assert.equal(waitingExcl.job?.running, false);

  // 3. Waiting exclusion in progress when policyStatus read FAILS (null): must NOT mask failure as Updating!
  const waitingPolicyFailed = healthOf(
    blockedStatus,
    {
      observation: null,
      pending_job: { id: 'pol-wait', kind: 'configure', state: 'pending', work: 'applying_exclusion', can_stop: false, retry: 'automatic' },
      queued_jobs: [],
    },
    null,
    UNREAD,
    null,
  );
  assert.equal(waitingPolicyFailed.label, 'Unknown', `C3: failed policy read must yield Unknown even with pending queue, got ${waitingPolicyFailed.label}`);
  assert.equal(waitingPolicyFailed.job, null);

  // 4. Active policy job merges progress ONLY when observation.job.id === policyJob.id.
  const wrongJobProgress = healthOf(
    blockedStatus,
    {
      observation: {
        worker: { service: 's1', worker: 'w1', project: 'p1', fencing_generation: 1 },
        current_fencing_generation: 1,
        job: { id: 'other-job', kind: 'configure', state: 'running', fencing_generation: 1, work: 'applying_exclusion', can_stop: false, retry: 'automatic' },
        progress: { job: 'other-job', phase: 'preparing', work: 'applying_exclusion', unit: 'excluded_files_removed', prepared_changes: 99, total_files: 100, elapsed_ms: 9_000 },
      },
      pending_job: null,
      queued_jobs: [],
    },
    null,
    UNREAD,
    {
      snapshot: { policy: { denies: [{ rule_id: 'r1', path: 'secret' }] }, application: null },
      job: { id: 'pol-real', kind: 'configure', state: 'running', work: 'applying_exclusion', can_stop: false, retry: 'automatic' },
    },
  );
  assert.equal(wrongJobProgress.job?.id, 'pol-real');
  assert.equal(wrongJobProgress.job?.prepared, null, 'C3: must not merge progress from a different job ID');

  // 5. Paused folder with failed exclusion: label='Failed', policyFailed=true (so NextStep offers Refresh now, not Resume indexing!).
  const pausedFailed = healthOf(
    blockedStatus,
    { project_paused: true, observation: null, pending_job: null, queued_jobs: [] },
    null,
    UNREAD,
    {
      snapshot: { policy: { denies: [{ rule_id: 'r1', path: 'secret' }] }, application: null },
      job: { id: 'pol-fail', kind: 'configure', state: 'failed', work: 'applying_exclusion', can_stop: false, retry: 'none' },
    },
  );
  assert.equal(pausedFailed.label, 'Failed');
  assert.equal(pausedFailed.policyFailed, true);
  assert.match(pausedFailed.text, /Refresh the folder to try again/);
});

test('a failure for size decides the state, and what the last complete scan left out stays named', () => {
  const omissions = { files: 0, formats: [],
    in_use_files: { total: 1, stale: 1, missing: 0, files: [{ path: 'budget.xlsx', stale: true }] },
    skipped_links: { total: 2, directories: 1, files: 1, other: 0, paths: ['shared', 'today.txt'] } };
  const left_out_for_size = { total: 1, truncated: false, folders: [{ path: 'runs', limit: 'files', allowed: 100000, measured: 120000, source_bytes: 5, files: 30000 }] };
  const watchOn = { observation: { enabled: true, backend: 'native' } };
  for (const freshness of [
    { state: 'unknown', reason: 'reconciliation_failed', failure: 'source_limit_exceeded' },
    { state: 'changes_detected', reason: 'reconciliation_failed', failure: 'source_limit_exceeded' },
  ]) {
    const health = healthOf(indexed({ ...freshness, last_reconciled_unix_ms: 1 }, { omissions, left_out_for_size }), null, watchOn, UNREAD);
    assert.equal(health.label, 'Failed');
    assert.match(health.text, /over a size limit/);
    assert.match(health.text, /The previous index is kept/);
    assert.doesNotMatch(health.text, /Another program/);
    assert.equal(health.overSize, true);
    assert.deepEqual(health.tooLarge.folders.map(folder => folder.path), ['runs']);
    assert.deepEqual([health.inUseCount, health.skippedLinksCount], [1, 2]);
    assert.deepEqual(health.omissions.inUse.paths, ['budget.xlsx']);
    assert.deepEqual(health.omissions.skippedLinks.paths, ['shared', 'today.txt']);
  }
});

test('#19 files_in_use freshness never shows unqualified Ready, exposes inUseCount, and respects watch/pause state', () => {
  const heldStatus = {
    ...indexed({ state: 'unknown', reason: 'files_in_use' }),
    omissions: {
      files: 0,
      formats: [],
      in_use_files: {
        total: 2,
        stale: 1,
        missing: 1,
        files: [{ path: 'budget.xlsx', stale: true }, { path: 'draft.docx', stale: false }],
      },
    },
  };
  const watchOn = { observation: { enabled: true, backend: 'native' } };
  const watchOff = { observation: { enabled: false, backend: 'native' } };

  // Watching on and not paused: promises automatic retry.
  const withWatch = healthOf(heldStatus, null, watchOn, UNREAD);
  assert.equal(withWatch.label, 'Partial');
  assert.equal(withWatch.tone, 'wait');
  assert.equal(withWatch.inUseCount, 2);
  assert.match(withWatch.text, /Another program is using some files/);
  assert.match(withWatch.text, /will retry automatically/);
  assert.ok(withWatch.omissions?.inUse);
  assert.match(withWatch.omissions.inUse.summary, /AIRK will retry automatically\./);
  assert.deepEqual(withWatch.omissions.inUse.paths, ['budget.xlsx', 'draft.docx']);

  // F7-B2-5 / A5: watching off must NOT promise automatic retry.
  const withoutWatch = healthOf(heldStatus, null, watchOff, UNREAD);
  assert.equal(withoutWatch.label, 'Partial');
  assert.doesNotMatch(withoutWatch.text, /retry automatically/);
  assert.match(withoutWatch.text, /Refresh the folder after you close the program/);
  assert.doesNotMatch(withoutWatch.omissions.inUse.summary, /retry automatically/);
  assert.match(withoutWatch.omissions.inUse.summary, /Refresh the folder after you close the program\./);

  // F7-B2-5 / A5: paused folder (even with watch enabled) must NOT promise automatic retry.
  const whilePaused = healthOf(heldStatus, { project_paused: true }, watchOn, UNREAD);
  assert.equal(whilePaused.label, 'Paused');
  assert.doesNotMatch(whilePaused.omissions.inUse.summary, /retry automatically/);
  assert.match(whilePaused.omissions.inUse.summary, /Refresh the folder after you close the program\./);

  // F7-B2-15: canceled automatic retry (even with watch enabled and not paused) must NOT promise automatic retry.
  const watchCanceled = { observation: { enabled: true, backend: 'native', automatic_retry_canceled: true } };
  const whileCanceled = healthOf(heldStatus, null, watchCanceled, UNREAD);
  assert.equal(whileCanceled.label, 'Partial');
  assert.doesNotMatch(whileCanceled.text, /retry automatically/);
  assert.match(whileCanceled.text, /Refresh the folder after you close the program/);
  assert.doesNotMatch(whileCanceled.omissions.inUse.summary, /retry automatically/);
  assert.match(whileCanceled.omissions.inUse.summary, /Refresh the folder after you close the program\./);

  // Unknown watch state (null) also refrains from promising automatic retry.
  const unknownWatch = healthOf(heldStatus, null, null, UNREAD);
  assert.equal(unknownWatch.label, 'Partial');
  assert.doesNotMatch(unknownWatch.text, /retry automatically/);

  const changedAndHeld = healthOf(
    indexed({ state: 'changes_detected', reason: 'files_in_use' }),
    null,
    watchOn,
    UNREAD,
  );
  assert.equal(changedAndHeld.label, 'Partial');
  assert.match(changedAndHeld.text, /Saved changes are not indexed yet/);
  assert.match(changedAndHeld.text, /Another program is using some files/);

  // F7-B2-2 & F7-B2-16: `source_file_in_use` (refused rebuild or held compile_commands.json)
  // gives unified advice without telling the user to rebuild, and mentions kept previous index only when one exists.
  const heldFailureKept = healthOf(
    indexed({ state: 'unknown', reason: 'reconciliation_failed', failure: 'source_file_in_use' }),
    null,
    watchOn,
    UNREAD,
  );
  assert.equal(heldFailureKept.label, 'Failed');
  assert.equal(heldFailureKept.needsRebuild, false);
  assert.equal(
    heldFailureKept.text,
    'Another program is using a file that AIRK needs. Close the program, then try again. The previous index is kept.',
  );

  const heldFailureFirst = healthOf(
    missing({ state: 'unknown', reason: 'never_indexed', failure: 'source_file_in_use' }),
    null,
    watchOn,
    UNREAD,
  );
  assert.equal(heldFailureFirst.label, 'Failed');
  assert.equal(heldFailureFirst.needsRebuild, false);
  assert.equal(
    heldFailureFirst.text,
    'Another program is using a file that AIRK needs. Close the program, then try again.',
  );
});

test('a rebuild waiting for its source, a terminal refusal and a published rebuild have distinct status', () => {
  const waiting = 'The source folder is unavailable. AIRK is waiting for it to return.';
  const pending = { pending_job: { id: 'rebuild', kind: 'rebuild', state: 'pending', work: 'indexing' } };
  const source = healthOf(missing(null, { index_error: { code: 'source_unavailable', retryable: true, message: waiting } }), pending, null, UNREAD);
  assert.equal(source.label, 'Updating');
  assert.equal(source.text, waiting);
  assert.equal(source.searchable, false);
  const failure = 'The stored index of this folder is missing, so AIRK did not rebuild it. Remove the folder, then add it again with a new name.';
  const refused = healthOf(missing(null, { index_error: { code: 'rebuild_index_storage_missing', message: failure } }), null, null, UNREAD);
  assert.equal(refused.label, 'Failed');
  assert.equal(refused.text, failure);
  const rebuilt = healthOf(indexed({ state: 'current' }), {
    observation: { job: { id: 'rebuild', kind: 'repair', state: 'succeeded', work: 'indexing' } },
  }, null, UNREAD);
  assert.equal(rebuilt.label, 'Ready');
  assert.equal(rebuilt.searchable, true);
});

test('the watch note fits the state of the folder and the button that its card shows', () => {
  const NATIVE = 'AIRK updates this folder when files change, but it cannot confirm that it saw every change.';
  const REFRESH = `${NATIVE} Use Refresh now to be sure.`;
  const LIMIT = 'AIRK cannot watch all of this folder because it is over a watch limit.', NOW = 'AIRK cannot watch all of this folder right now.', CHECKS = ' AIRK checks it from time to time.';
  const polled = { state: 'unknown', reason: 'polled' }, native = { enabled: true, backend: 'native', failure: null };
  const limit = { enabled: true, backend: 'native', failure: 'project_directory_limit' }, fallback = { enabled: true, backend: 'periodic_fallback', failure: 'backend_unavailable' };
  const old = { state: 'unknown', reason: 'reconciliation_failed', failure: 'source_unavailable' };
  for (const [name, status, progress, watch, action, text, note] of [
    ['watched', indexed(polled), null, native, 'refresh', 'Later changes may be missing.', REFRESH],
    ['over a limit', indexed(polled), null, limit, 'refresh', 'Later changes may be missing.', LIMIT + CHECKS],
    ['fallback', indexed(polled), null, fallback, 'refresh', 'Later changes may be missing.', NOW + CHECKS],
    ['paused', indexed(polled), { project_paused: true }, native, 'resume', 'Indexing is paused. Searches use the last index.', null],
    ['paused over a limit', indexed(polled), { project_paused: true }, limit, 'resume', 'Indexing is paused. Searches use the last index.', LIMIT],
    ['paused fallback', indexed(polled), { project_paused: true }, fallback, 'resume', 'Indexing is paused. Searches use the last index.', NOW],
    ['damaged', indexed({ ...polled, failure: 'index_damaged' }), null, native, 'rebuild', 'The index is damaged. Rebuild it. The previous index is kept.', null],
    ['damaged over a limit', indexed({ ...polled, failure: 'index_damaged' }), null, limit, 'rebuild', 'The index is damaged. Rebuild it. The previous index is kept.', LIMIT],
    ['old format', indexed(polled, { index_error: { code: 'index_old_format' } }), null, fallback, 'rebuild', 'An earlier version of AIRK made this index. Rebuild it. The previous index is kept.', NOW],
    ['storage is gone', missing(polled, { index_error: { code: 'rebuild_index_storage_missing', message: 'The index files are gone.' } }), null, native, null, 'The index files are gone.', null],
    ['the folder cannot be opened', indexed(old), null, limit, 'refresh', /AIRK cannot open this folder/, LIMIT],
    ['damaged and paused', indexed({ ...polled, failure: 'index_damaged' }), { project_paused: true }, native, 'resume', 'Indexing is paused. Searches use the last index.', null],
    ['just refreshed', indexed({ state: 'current', reason: 'polled' }), null, native, 'refresh', 'The index matches the saved files.', null],
    ['just refreshed over a limit', indexed({ state: 'current', reason: 'polled' }), null, limit, 'refresh', 'The index matches the saved files.', LIMIT + CHECKS],
    ['indexing', indexed(polled), running('reconcile'), native, 'stop', /AIRK is indexing saved changes/, NATIVE],
    ['checking', indexed(polled), running('verify'), native, null, 'AIRK is checking this index.', NATIVE],
    // The two reads may differ in time: a limit has just cleared, or watching has just been switched.
    ['a limit has cleared since the status', indexed(polled), null, native, 'refresh', 'Later changes may be missing.', REFRESH],
    ['watching is on since the status', indexed({ state: 'unknown', reason: 'unwatched' }), null, native, 'refresh', 'Later changes may be missing.', null],
    ['watching is off since the status', indexed(polled), null, { ...native, enabled: false }, 'refresh', 'Later changes may be missing.', null],
    ['watching is off', indexed({ state: 'unknown', reason: 'unwatched' }), null, { ...native, enabled: false }, 'refresh', 'Changes since the last refresh are not checked, because watching is off.', null],
    ['every change was seen', indexed({ state: 'current' }), null, native, 'refresh', 'The index matches the saved files.', null],
  ]) {
    const health = healthOf(status, progress, { observation: watch }, UNREAD);
    if (text instanceof RegExp) assert.match(health.text, text, name); else assert.equal(health.text, text, name);
    assert.equal(health.watching.note, note, name);
    assert.equal(nextAction(health), action, name);
    assert.doesNotMatch(health.watching.note ?? '', /Mac|Windows|Linux/, name);
  }
});
