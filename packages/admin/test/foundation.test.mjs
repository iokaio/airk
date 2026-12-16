// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { fileURLToPath } from 'node:url';
import test from 'node:test';
import { build } from 'esbuild';

const { outputFiles } = await build({
  absWorkingDir: fileURLToPath(new URL('../../..', import.meta.url)),
  stdin: { contents: "export * from './packages/ui/src/errorCatalog'; export * from './packages/ui/src/nameResolver'; export * from './packages/ui/src/resultPresenter';",
    resolveDir: fileURLToPath(new URL('../../..', import.meta.url)) },
  bundle: true, write: false, format: 'esm', platform: 'node',
});
const { presentError, createNameResolver, presentResult } =
  await import('data:text/javascript;base64,' + Buffer.from(outputFiles[0].contents).toString('base64'));

test('each of the 21 native Admin error codes has direct human wording and a next step', () => {
  const native = [
    'admin_host_refused', 'admin_origin_refused', 'admin_peer_refused', 'admin_preflight_refused',
    'admin_bearer_refused', 'admin_session_invalid', 'admin_not_found', 'admin_operation_unknown',
    'admin_method_not_allowed', 'admin_upgrade_refused', 'admin_malformed_request', 'admin_request_too_large',
    'admin_stream_limit', 'admin_internal', 'not_yet_served', 'service_draining', 'upgrade_in_progress',
    'cookie_on_bearer_plane', 'admin_review_unknown', 'admin_review_capacity', 'admin_confirmation_mismatch',
  ];
  assert.equal(new Set(native).size, 21);
  const unknown = presentError({ code: '__new_native_code__' }, { action: 'adding the folder' });
  for (const code of native) {
    const { message, nextStep } = presentError({ code }, { action: 'adding the folder' });
    assert.notEqual(message, unknown.message, code);
    assert.ok(nextStep.trim(), code);
    assert.equal((message + nextStep).includes(code), false, code);
  }
});
test('Workbench kernel refusal gives the minimum version and keeps read activities available', () => {
  const result = presentError({ code: 'recording_peer_proof_unavailable' },
    { action: 'this agent turn', dispatch: 'not-sent' });
  assert.match(result.message, /Agents cannot start from AIRK Workbench.*Linux 6\.5 or newer/);
  assert.match(result.nextStep, /Search, evidence and records still work/);
  assert.match(result.nextStep, /Your draft is kept/);
  assert.match(result.nextStep, /wsl --update in Windows/);
});
test('unknown or scoped diagnostics retain permitted recovery without displaying their codes', () => {
  assert.equal(presentError({ code: 'later_code', class: 'forbidden' }, { target: 'Field Notes' }).message,
    'This connection cannot access Field Notes.');
  assert.equal(presentError({ code: 'constructor' }).message, 'AIRK couldn’t finish this action.');
  assert.match(presentError({ code: 'unknown_tool' }, { area: 'help' }).message, /Help library/);
  assert.match(presentError({ code: 'unknown_tool' }, { area: 'evidence' }).message, /evidence read/);
  assert.equal(presentError({ code: 'REQUEST_TIMEOUT' }).nextStep, 'Narrow your search and try again.');
  assert.equal(presentError({ code: 'RATE_LIMITED' }).nextStep, 'Wait for the current search to finish, then try again.');
  const uncertain = presentError({ code: 'folder_not_readable', retryable: true, retry_after_ms: 250 }, {
    dispatch: 'unknown', action: 'adding the folder', target: 'Field Notes',
  });
  assert.deepEqual(uncertain, {
    title: 'Change could not be confirmed',
    message: 'The change for Field Notes may already have taken effect.',
    nextStep: 'Check the original request before making another change.',
    checkOriginalRequest: true,
  });
});
test('unavailable service status and internal read failures offer checks without mutation recovery', () => {
  const read = { dispatch: 'read', action: 'the service check' };
  const status = presentError({ code: 'service_health_unavailable', class: 'internal' }, read);
  assert.equal(status.title, 'Service status unavailable');
  assert.equal(status.message, 'Couldn’t check whether the service is running.');
  assert.equal(status.nextStep, 'Check again or open Service and recovery.');
  assert.equal(status.checkOriginalRequest, undefined);

  for (const code of ['admin_internal', 'future_internal_failure']) {
    const result = presentError({ code, class: 'internal' }, read);
    assert.equal(result.nextStep, 'Check again or open Jobs and logs.');
    assert.equal(result.checkOriginalRequest, undefined);
  }
});

test('name resolution uses only supplied scope, preserving observed folders and times without identifier fallbacks', () => {
  const index = 'idx_' + 'a'.repeat(32);
  const job = 'b'.repeat(64);
  const entries = [
    { kind: 'index', id: index, name: 'Field Notes', folder: '/home/demo/notes', at: 0 },
    { kind: 'set', id: 'set_demo', name: 'Coastal project folders' },
    { kind: 'project', id: 'prj_demo', name: 'Coastal Atlas' },
    { kind: 'job', id: job, name: job, folder: '/home/demo/notes', at: 1400 },
    { kind: 'session', id: 'ses_demo', name: 'Weekly review', at: 1234 },
  ];
  entries.push({ kind: 'session', id: 'ses_legacy', name: '51c283dd-f839-4c72-9df5-7859e021b680', folder: '0a1b2c3' });
  const names = createNameResolver(entries);
  assert.deepEqual(names.resolve('index', index), { label: 'Field Notes', folder: '/home/demo/notes', at: 0, unavailable: false });
  assert.deepEqual(names.resolve('index', job), { label: 'Unavailable index (refresh)', unavailable: true });
  assert.deepEqual(names.resolve('job', job), { label: '/home/demo/notes', folder: '/home/demo/notes', at: 1400, unavailable: false });
  assert.equal(names.resolve('session', 'ses_legacy').label, 'Unavailable session (refresh)');
  assert.equal(names.resolve('session', 'ses_legacy').folder, undefined);
  for (const entry of entries.slice(1, -1).filter(row => row.kind !== 'job')) {
    assert.equal(names.resolve(entry.kind, entry.id).label, entry.name);
  }
});
test('names can be numeric or short hex-letter words while identity-shaped values are hidden', () => {
  const examples = [
    ['2026001', '2026001'],
    ['deadbeef', 'deadbeef'],
    ['a123bcd', 'Unavailable project (refresh)'],
    ['51c283dd-f839-4c72-9df5-7859e021b680', 'Unavailable project (refresh)'],
    ['1234567890123456', 'Unavailable project (refresh)'],
    ['deadbeefdeadbeef', 'Unavailable project (refresh)'],
    ['prj_0123abcd', 'Unavailable project (refresh)'],
  ];
  const names = createNameResolver(examples.map(([name], i) => ({ kind: 'project', id: 'internal-' + i, name })));
  for (const [index, [name, label]] of examples.entries()) {
    assert.equal(names.resolve('project', 'internal-' + index).label, label, name);
  }
});

test('a typed success, pending read and delayed read refusal keep their distinct states and permitted actions', () => {
  const action = { label: 'View indexing job', href: '/jobs' };
  const description = {
    title: 'Add a folder', pending: 'Adding a folder…', empty: 'Choose a folder to add.',
    success: payload => ({ title: payload.name + ' was added', status: 'Indexing is queued.', facts: [{ label: 'Jobs queued', value: payload.jobs }], action }),
  };
  assert.equal(presentResult({ phase: 'loading' }, description).status, description.pending);
  assert.equal(presentResult({ phase: 'empty' }, description).status, description.empty);
  assert.deepEqual(presentResult({ phase: 'success', value: { name: 'Field Notes', jobs: 1 } }, description), {
    phase: 'success', title: 'Field Notes was added', status: 'Indexing is queued.', facts: [{ label: 'Jobs queued', value: 1 }], action,
  });
  assert.deepEqual(presentResult({ phase: 'accepted', value: { name: 'Field Notes', jobs: 1 } }, description), {
    phase: 'accepted', title: 'Request accepted', status: 'The service accepted the request. Check its progress before continuing.',
  });
  assert.deepEqual(presentResult({ phase: 'submitted', value: { name: 'Field Notes', jobs: 1 } }, description), {
    phase: 'submitted', title: 'Request sent', status: 'Waiting for the service to confirm it.',
  });
  assert.equal(presentResult({ phase: 'error', diagnostic: { code: 'folder_not_readable' } }, {
    ...description, errorTitle: () => 'AIRK couldn’t read Field Notes',
  }).title, 'AIRK couldn’t read Field Notes');
  const read = { code: 'registry_busy', retryable: true, retry_after_ms: 3450 };
  assert.match(presentResult({ phase: 'error', diagnostic: read, context: { dispatch: 'read' } }, description).nextStep,
    /Wait at least 4 seconds/);
  assert.doesNotMatch(presentResult({ phase: 'error', diagnostic: read, context: { dispatch: 'unknown' } }, description).nextStep,
    /try again/i);
});
