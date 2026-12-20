// SPDX-License-Identifier: Apache-2.0
// Index status on the Indexes page: what one `indexes.status` reply shows.
// Each expected value is written out here; none is derived from the module.
import assert from 'node:assert/strict';
import test from 'node:test';
import { build } from 'esbuild';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('../', import.meta.url));
const bundle = await build({
  absWorkingDir: root,
  entryPoints: ['src/indexStatus.ts'],
  bundle: true,
  write: false,
  format: 'esm',
  platform: 'node',
});
const { indexActivity, indexStatusView, READINESS_LABEL } = await import(
  `data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].contents).toString('base64')}`
);

const ok = status => ({ kind: 'ok', status: 200, envelope: { schema: 'airk-admin/1', ok: true, operation: 'indexes.status',
  result: { status: 'tool_result', result: { content: [{ type: 'text', text: 'status' }], structuredContent: status, isError: false } } } });
/** The reader's time zone decides the hour. Noon UTC is the same day nearly everywhere. */
const untimed = view => view.freshness === undefined ? view
  : { ...view, freshness: view.freshness.replace(/(Dec \d+, 2026), \d+:\d\d\s[AP]M/g, '$1') };
const noon = day => Date.UTC(2026, 11, day, 12);
const published = {
  schema: 'airk.index.status/3', health: 'ok', index_state: 'available', publication: { token: 'p-17' },
  files: 1441, chunks: 20250, retired_vector_inputs: [],
  freshness: { state: 'current', checked_unix_ms: noon(14) },
};

test('the index states have the labels the page shows', () => {
  assert.deepEqual({ ...READINESS_LABEL }, {
    ready: 'Ready', indexing: 'Indexing', paused: 'Paused', attention: 'Needs attention', failed: 'Failed',
    starting: 'Service starting', waiting_memory: 'Waiting for memory', unavailable: 'Status unavailable',
  });
});

test('a status that lists omissions carries them, and one without them adds nothing', () => {
  assert.equal('leftOut' in indexStatusView(ok(published)), false);
  const view = indexStatusView(ok({ ...published, omissions: { files: 2, formats: [{ extension: 'pdf', files: 2, paths: ['a.pdf'] }] } }));
  assert.equal(view.readiness, 'ready');
  assert.deepEqual(view.leftOut, {
    formats: { summary: '2 files have formats that AIRK cannot read as text.', rows: ['.pdf: 2 files, such as a.pdf'] },
    folders: [], notes: [],
  });
});

test('a scoped memory wait keeps index facts unobserved and presents the native reason', () => {
  const message = 'Waiting for memory';
  const wait = ok({ index_state: 'unknown', files: null, publication: null,
    index_error: { code: 'memory_budget', stage: 'setup', message, retryable: true } });
  const view = indexStatusView(wait);
  assert.deepEqual(view, {
    readiness: 'waiting_memory', files: null,
    reason: null,
    retryable: true,
  });
  assert.equal(READINESS_LABEL[view.readiness], message);
  assert.equal(indexStatusView(ok(published)).readiness, 'ready');
});

test('Admin explains the worker startup refusal and offers no automatic retry', () => {
  const error = { code: 'worker_start_exhausted',
    message: 'Review the project worker startup log, then use Restart project to retry.',
    retryable: false, query_submitted: false };
  const reply = ok({ error });
  reply.envelope.result.result.isError = true;
  assert.deepEqual(indexStatusView(reply), {
    readiness: 'unavailable', reason: 'AIRK stopped using this worker after it failed to respond. Open Service and recovery and check the affected folder.',
    files: null, retryable: false,
  });
});

test('an older index asks for an explicit rebuild and lists retained inputs', () => {
  const error = { code: 'index_old_format', message: 'The saved index requires a fresh rebuild.', retryable: false };
  const inputs = ['objects/models', 'vector-policy.json'];
  const view = indexStatusView(ok({ schema: 'airk.index.status/3', index_state: 'unavailable',
    index_error: error, retired_vector_inputs: inputs }));
  assert.equal(view.reason, 'This index was made with an older search format. Open Indexes and sources to rebuild it.');
  assert.equal(view.reindexRequired, true);
  assert.deepEqual(view.retiredVectorInputs, inputs);
  assert.equal(view.retryable, false);
  assert.equal(indexStatusView(ok({ index_state: 'unavailable', index_error: { ...error, retryable: true } })).reindexRequired, undefined);
});
test('a published, idle index is ready', () => {
  assert.deepEqual(untimed(indexStatusView(ok(published))), {
    readiness: 'ready', reason: null, files: 1441, retryable: false, freshness: 'Up to date (checked Dec 14, 2026)',
  });
});

test('a ready index whose freshness is unknown says both things', () => {
  const view = freshness => untimed(indexStatusView(ok({ ...published, freshness: { checked_unix_ms: noon(14), ...freshness } })));
  for (const [freshness, expected] of [
    [{ state: 'unknown', reason: 'watch_gap', last_reconciled_unix_ms: noon(13) },
      'Couldn’t confirm whether the index is up to date (checked Dec 14, 2026): AIRK may have missed changes since its last full check; last full check Dec 13, 2026'],
    [{ state: 'unknown', reason: 'unwatched' },
      'Couldn’t confirm whether the index is up to date (checked Dec 14, 2026): AIRK is not watching the folder for changes'],
    [{ state: 'unknown', reason: 'evidence_unavailable' },
      'Couldn’t confirm whether the index is up to date (checked Dec 14, 2026): the service has no check that it can report'],
  ]) assert.deepEqual(view(freshness), { readiness: 'ready', reason: null, files: 1441, retryable: false, freshness: expected });
  // Nothing is claimed for an index that could not be read.
  assert.equal(indexStatusView(ok({ ...published, index_state: 'unavailable' })).freshness, undefined);
});

test('running source work is indexing and keeps the published counts', () => {
  const view = indexStatusView(ok({ ...published, files: 1200,
    freshness: { state: 'refreshing', checked_unix_ms: noon(14) } }));
  assert.deepEqual(untimed(view), {
    readiness: 'indexing', files: 1200, retryable: true,
    freshness: 'May be out of date (checked Dec 14, 2026): saved changes are being indexed',
    reason: 'Saved source changes are being indexed. Counts describe the published snapshot.',
  });
});

test('a first build with no publication is indexing without a file count', () => {
  const view = indexStatusView(ok({ version: '1.9.0', health: 'ok', index_state: 'unavailable', publication: null,
    files: null, chunks: null, freshness: { ...{ state: 'refreshing', checked_unix_ms: 1 }, reason: 'never_indexed' } }));
  assert.equal(view.readiness, 'indexing');
  assert.equal(view.files, null);
  assert.equal(view.reason, 'The first publication is not ready yet.');
});

test('an unreadable index shows a failed status and advice to check again', () => {
  const view = indexStatusView(ok({ version: '1.9.0', health: 'degraded', index_state: 'unavailable', publication: null,
    files: null, chunks: null, freshness: { ...{ state: 'unknown', reason: 'reconciliation_failed', checked_unix_ms: 1, failure: 'source_unavailable' }, reason: 'never_indexed' },
    index_error: { code: 'index_open_failed', retryable: false, message: 'The published snapshot could not be opened.' } }));
  assert.equal(view.readiness, 'failed');
  assert.equal(view.files, null);
  assert.equal(view.reason, 'AIRK could not open the published index. Check Service and recovery before trying again.');
  assert.equal(view.retryable, false);
});

test('a readable index whose latest update failed needs attention', () => {
  assert.deepEqual(
    (({ readiness, files, reason }) => ({ readiness, files, reason }))(indexStatusView(ok({ ...published, freshness: { state: 'unknown', reason: 'reconciliation_failed', checked_unix_ms: 1, failure: 'source_unavailable' } }))),
    { readiness: 'attention', files: 1441, reason: 'The latest source update failed. The published snapshot is still readable.' },
  );
  assert.equal(indexStatusView(ok({ ...published, freshness: { state: 'unknown', reason: 'reconciliation_interrupted', checked_unix_ms: 1 } })).readiness, 'attention');
  // A change that waits is indexing. A folder that nothing watches is simply ready.
  for (const [freshness, readiness] of [
    [{ state: 'unknown', reason: 'reconciliation_pending', checked_unix_ms: 1 }, 'indexing'], [{ state: 'changes_detected', checked_unix_ms: 1 }, 'indexing'],
    [{ state: 'unknown', reason: 'unwatched', checked_unix_ms: 1 }, 'ready'], [{ state: 'unknown', reason: 'watch_gap', checked_unix_ms: 1 }, 'ready'],
  ]) assert.equal(indexStatusView(ok({ ...published, freshness })).readiness, readiness, freshness.reason ?? freshness.state);
});

test('a paused index says so, unless its last update failed', () => {
  const state = status => { const { readiness, files, reason } = indexStatusView(ok({ ...published, work: { project_paused: true }, ...status })); return [readiness, files, reason]; };
  assert.deepEqual(state({}), ['paused', 1441, null]);
  assert.deepEqual(state({ freshness: { state: 'unknown', reason: 'reconciliation_failed', checked_unix_ms: 1, failure: 'source_unavailable' } }), ['attention', 1441, 'The latest source update failed. The published snapshot is still readable.']);
});

// The replies of one index as the service sends them: the status never names a
// job, and `indexes.progress` always does.
const progressOf = result => ({ kind: 'ok', status: 200, envelope: { schema: 'airk-admin/1', ok: true, operation: 'indexes.progress',
  result: { status: 'progress', project: '5c'.repeat(32), project_paused: false, pending_job: null, queued_jobs: [], observation: null, ...result } } });
const work = (kind, state, progress = { phase: 'finished', captured_files: 0, total_files: null }) =>
  ({ job: { id: '9e'.repeat(32), kind, state }, progress });
const live = { ...published, freshness: { state: 'unknown', reason: 'evidence_unavailable', checked_unix_ms: 1 } };
const unpublished = { version: '1.9.1', health: 'unknown', index_state: 'unavailable', publication: null, files: null, chunks: null,
  freshness: { state: 'unknown', reason: 'never_indexed', checked_unix_ms: 1 }, index_error: { code: 'index_status_unavailable', retryable: false } };

test('a refused status follows the change that is waiting or being applied, and only that', () => {
  const refused = code => ({ kind: 'failed', status: 409, envelope: { schema: 'airk-admin/1', ok: false, error: { code, class: 'refused', retryable: false } } });
  const jobs = (paused, kind, state) => ({ kind: 'ok', status: 200, envelope: { schema: 'airk-admin/1', ok: true, operation: 'indexes.progress',
    result: { status: 'progress', project_paused: paused, queued_jobs: [], observation: null, pending_job: kind ? { id: 'a1'.repeat(32), kind, state } : null } } });
  const state = (code, progress) => { const { readiness, reason, files, retryable } = indexStatusView(refused(code), progress); return [readiness, reason, files, retryable]; };
  const waiting = ['paused', 'A change to this index is waiting until indexing resumes.', null, false];
  const applying = ['indexing', 'AIRK is applying a change to this index. You can search it again when that finishes.', null, true];
  assert.deepEqual(state('scoped_read_unavailable', jobs(true, 'configure', 'pending')), waiting);
  assert.deepEqual(state('index_read_unavailable', jobs(false, 'index', 'pending')), applying);
  assert.deepEqual(state('catalog_clock_pending', jobs(false)), applying);
  const other = ['unavailable', 'The selected action is unavailable for this folder or permission. Review which folders this connection can access.', null, false];
  assert.deepEqual(state('scoped_read_unavailable', jobs(true)), other);
  assert.deepEqual(state('scoped_read_unavailable', jobs(false, 'verify', 'pending')), other);
  assert.deepEqual(state('scoped_read_unavailable'), other);
  // A refusal with another cause is never explained by a job that happens to wait or run.
  for (const code of ['admin_session_invalid', 'admin_operation_unknown', 'service_draining', 'admin_native_busy', 'memory_budget']) {
    for (const progress of [jobs(true, 'configure', 'pending'), jobs(false, 'index', 'running')]) {
      assert.deepEqual(state(code, progress), state(code), code);
      assert.equal(state(code, progress)[0], 'unavailable', code);
    }
  }
});

test('an index without a publication is indexing while its first jobs wait or run', () => {
  for (const [name, progress, reason] of [
    ['nothing started', {}, 'AIRK has not started indexing this folder yet.'],
    ['the first index job waits', { pending_job: { id: '9e'.repeat(32), kind: 'index', state: 'pending' } }, 'The first publication is not ready yet.'],
    ['the first index job runs', { observation: work('index', 'running') }, 'The first publication is not ready yet.'],
  ]) {
    const view = indexStatusView(ok(unpublished), progressOf(progress));
    assert.deepEqual([view.readiness, view.reason, view.retryable, view.files], ['indexing', reason, true, null], name);
  }
  for (const [name, progress, readiness] of [
    ['the first index job failed', { observation: work('index', 'failed') }, 'failed'],
    ['indexing is paused', { project_paused: true }, 'paused'],
  ]) assert.equal(indexStatusView(ok(unpublished), progressOf(progress)).readiness, readiness, name);
  // Without the progress reply, nothing says that work is on its way.
  assert.equal(indexStatusView(ok(unpublished)).readiness, 'failed');
});

test('a published index shows work, a pause and a check without confusing them', () => {
  const state = progress => [indexStatusView(ok(live), progressOf(progress)).readiness, indexActivity(ok(live), progressOf(progress))];
  const idle = { searchable: true, paused: false, work: null, changes: 'idle' };
  assert.deepEqual(state({ observation: work('index', 'succeeded') }), ['ready', idle]);
  assert.deepEqual(state({ observation: work('index', 'running', { phase: 'extracting', captured_files: 12, total_files: 38 }) }),
    ['indexing', { ...idle, work: { phase: 'extracting', job: '9e'.repeat(32), done: 12, total: 38 }, changes: 'running' }]);
  // Checking an index changes nothing that a search finds.
  assert.deepEqual(state({ observation: work('verify', 'running', { phase: 'verifying', captured_files: 0, total_files: null }) }),
    ['ready', { ...idle, work: { phase: 'verifying', job: '9e'.repeat(32), done: 0, total: null } }]);
  assert.deepEqual(state({ project_paused: true, pending_job: { id: '9e'.repeat(32), kind: 'index', state: 'pending' }, observation: work('index', 'succeeded') }),
    ['paused', { ...idle, paused: true, changes: 'pending' }]);
  assert.equal(state({ observation: work('index', 'failed') })[1].changes, 'failed');
  // A refused progress read reports no pause and no work.
  const refused = { kind: 'failed', status: 404, envelope: { schema: 'airk-admin/1', ok: false, operation: 'indexes.progress',
    error: { class: 'not_found', code: 'admin_operation_unknown', retryable: false } } };
  assert.deepEqual(indexActivity(ok(live), refused), { ...idle, paused: null, changes: 'unknown' });
});

test('a starting service shows its own message and no counts (decision 84)', () => {
  const starting = { version: '1.9.0', health: 'unknown', index_state: 'unknown', publication: null, files: null, chunks: null,
    requested_scope: { confirmed: false, selection: {} },
    index_error: { code: 'service_starting', stage: 'observation', retryable: true,
      message: 'The AIRK service is starting, so index readiness is not observed yet. Check status again shortly.',
      warm_up: { uptime_ms: 41000, startup_window_ms: 300000 } } };
  assert.deepEqual(indexStatusView(ok(starting)), {
    readiness: 'starting', files: null, retryable: true,
    reason: 'AIRK Service is starting. Check index status again shortly.',
  });
  // Counts beside a starting status would not describe an observed index.
  assert.equal(indexStatusView(ok({ ...starting, files: 1441 })).readiness, 'starting');
});

test('a status that observed no index shows a check-again message', () => {
  const view = indexStatusView(ok({ version: '1.9.0', health: 'unknown', index_state: 'unknown', publication: null, files: null,
    chunks: null, index_error: { code: 'status_timeout', stage: 'setup', retryable: true } }));
  assert.deepEqual(view, { readiness: 'unavailable', files: null, retryable: true,
    reason: 'AIRK did not finish checking the index in time. Check index status again.' });
});

test('refused, lost and malformed replies are unavailable with a reason and never a number', () => {
  const refused = { kind: 'failed', status: 409, envelope: { schema: 'airk-admin/1', ok: false, operation: 'indexes.status',
    error: { class: 'refused', code: 'scoped_read_unavailable', retryable: false } } };
  assert.deepEqual(indexStatusView(refused), { readiness: 'unavailable', files: null,
    retryable: false, reason: 'The selected action is unavailable for this folder or permission. Review which folders this connection can access.' });
  assert.equal(indexStatusView({ kind: 'transport', status: null, message: 'unused' }).reason, 'AIRK Service did not return index status. Check the service, then try again.');
  assert.equal(indexStatusView({ kind: 'no_session' }).reason, 'Reconnect to AIRK Service to check this index.');
  const other = { kind: 'ok', status: 200, envelope: { schema: 'airk-admin/1', ok: true, operation: 'indexes.status',
    result: { status: 'projects', page: { projects: [{ files: 1441 }] } } } };
  assert.deepEqual(indexStatusView(other), { readiness: 'unavailable', files: null,
    retryable: false, reason: 'AIRK Service did not report index status. Check the service, then try again.' });
});

test('registry busy tells users to wait for current work and then check again', () => {
  const busy = { kind: 'failed', status: 503, envelope: { schema: 'airk-admin/1', ok: false, operation: 'indexes.status',
    error: { class: 'unavailable', code: 'registry_busy', retryable: true, retry_after_ms: 100 } } };
  assert.deepEqual(indexStatusView(busy), { readiness: 'unavailable', files: null,
    retryable: true, reason: 'AIRK is already handling other work. Wait for the current work to finish, then try again.' });
});

test('scoped status timeout points to the selected folders and reports no file count', () => {
  const toolError = { kind: 'ok', status: 200, envelope: { schema: 'airk-admin/1', ok: true, operation: 'indexes.status',
    result: { status: 'tool_result', result: { content: [], isError: true,
      structuredContent: { files: 1441, error: { code: 'scoped_status_timeout', retryable: true } } } } } };
  assert.deepEqual(indexStatusView(toolError), { readiness: 'unavailable', files: null,
    retryable: true, reason: 'AIRK did not finish checking the selected folders in time. Check the folder selection, then try the status read again.' });
});
