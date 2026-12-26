// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { fileURLToPath } from 'node:url';
import test from 'node:test';
import { build } from 'esbuild';

const { outputFiles } = await build({
  absWorkingDir: fileURLToPath(new URL('../../..', import.meta.url)),
  stdin: { contents: "export * from './packages/ui/src/errorCatalog';",
    resolveDir: fileURLToPath(new URL('../../..', import.meta.url)) },
  bundle: true, write: false, format: 'esm', platform: 'node',
});
const { presentError } =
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
test('a folder that AIRK left out for its size is not called missing', () => {
  const { message, nextStep } = presentError({ code: 'left_out_for_size', class: 'not_found' }, { dispatch: 'read' });
  assert.equal(message, 'AIRK left this folder out of the index because the index was over a size limit.');
  assert.match(nextStep, /choose in Admin what to leave out instead/);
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
