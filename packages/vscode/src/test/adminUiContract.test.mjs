// SPDX-License-Identifier: Apache-2.0
// Which Admin requests of a page reach the window session. Native method and
// body checks stay native-owned.
import assert from 'node:assert/strict';
import test from 'node:test';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
import { build } from 'esbuild';
const require = createRequire(import.meta.url), actual = require('../../out/adminUiContract.js'), { CALLS } = require('../../out/adminCalls.js');
const request = (change = {}) => ({ v: 1, type: 'admin.call', requestId: 'w1', epoch: 3, operation: 'service.health', payload: { body: 'health' }, ...change });
for (const [name, operation, body] of [
  ['health', 'service.health', 'health'], ['index progress', 'indexes.progress', { index_progress: { index_id: 'idx_1' } }],
  ['catalog', 'catalog.page', { catalog_page: { request: { kind: 'indexes' } } }],
  ['reviewed apply', 'catalog.apply', { method: { catalog_apply: { request: { future: true } } }, review: 'a'.repeat(32), confirm_text: 'Exact target' }],
  ['stop', 'service.stop', { stop: {} }],
]) test(`the host accepts a ${name} call and keeps its complete body`, () => {
  const parsed = actual.parseAdminUiRequest(request({ operation, payload: { body } }));
  assert.ok(parsed); assert.deepEqual(parsed.payload.body, body); assert.equal(Object.isFrozen(parsed.payload), true);
});

const invalid = [
  ['version', { v: 2 }], ['request identity', { requestId: 'https://example.test' }], ['negative epoch', { epoch: -1 }], ['fraction epoch', { epoch: 1.5 }],
  ['arbitrary operation', { operation: 'shell.execute' }], ['raw control operation', { operation: 'control' }],
  ['argv', { argv: ['anything'] }], ['URL', { url: 'https://example.test' }], ['cookie', { cookie: 'forbidden' }],
  ['CSRF', { csrf: 'forbidden' }], ['caller', { caller: 'forbidden' }], ['key', { key: 'forbidden' }], ['authority', { ready: true }],
  ['missing payload body', { payload: {} }], ['extra payload key', { payload: { body: 'health', csrf: 'forbidden' } }],
  ['primitive payload', { payload: 'health' }], ['undefined body', { payload: { body: undefined } }],
  ['NaN body', { payload: { body: NaN } }], ['Date body', { payload: { body: new Date(0) } }],
];
for (const [name, change] of invalid) test(`the host refuses ${name} before a native call`, () => assert.equal(actual.parseAdminUiRequest(request(change)), null));

test('a body of 64 KiB passes whole and one more byte is refused', () => {
  assert.ok(actual.parseAdminUiRequest(request({ payload: { body: 'é'.repeat(32767) } })));
  assert.equal(actual.parseAdminUiRequest(request({ payload: { body: 'é'.repeat(32768) } })), null);
  assert.equal(actual.ADMIN_UI_BODY_BYTES, 65536); assert.equal(actual.ADMIN_UI_PAYLOAD_BYTES, 65545);
});
test('the host keeps an immutable copy and refuses cycles, accessors and lost array members', () => {
  const body = { future: { complete: [true, null, 'original'] } }, parsed = actual.parseAdminUiRequest(request({ payload: { body } }));
  body.future.complete[2] = 'edited'; assert.equal(parsed.payload.body.future.complete[2], 'original');
  assert.equal(Object.isFrozen(parsed.payload.body.future.complete), true);
  const cycle = {}; cycle.self = cycle; assert.equal(actual.captureAdminBody(cycle), null);
  let invoked = 0; const getter = { get field() { invoked++; return 1; } };
  assert.equal(actual.captureAdminBody(getter), null); assert.equal(invoked, 0);
  const array = [1]; array.future = 'must not disappear'; assert.equal(actual.captureAdminBody(array), null);
  assert.equal(actual.captureAdminBody(Array(1)), null);
});
const ready = { epoch: 3, ready: true, trusted: true, nativeEnabled: true };
for (const [name, change, expected] of [
  ['ready', {}, null], ['untrusted', { trusted: false }, 'admin_ui_untrusted'],
  ['native disabled', { nativeEnabled: false }, 'admin_ui_native_disabled'], ['disconnected', { ready: false }, 'admin_ui_not_ready'],
  ['stale generation', { epoch: 4 }, 'admin_ui_context_changed'],
]) test(`admission by the window: ${name}`, () => assert.equal(actual.admitAdminUiRequest(actual.parseAdminUiRequest(request()), { ...ready, ...change }), expected));

test('a page cannot close the Admin session that the views share', () => {
  assert.equal(actual.parseAdminUiRequest({ v: 1, type: 'admin.close', requestId: 'close_1', epoch: 3 }), null);
});

test('the shared pages reserve evidence and Agent setup operations for their own hosts', () => {
  const pages = Object.values(CALLS);
  const withheld = [
    'agents.apply', 'agents.config', 'agents.preview', 'agents.status', 'agents.test',
    'airk.search-expression/1', 'evidence.locations', 'evidence.read', 'service.startup', 'service.startup_set',
    'skills.apply', 'skills.compare', 'skills.list', 'skills.preview',
  ];
  assert.deepEqual(pages.filter(operation => !actual.OPERATIONS.has(operation)).sort(), withheld);
  assert.deepEqual([...actual.OPERATIONS].filter(operation => !pages.includes(operation)), []);
  for (const operation of [...withheld, 'service.resources', 'session.login', 'session.logout', 'admin.shutdown']) {
    assert.equal(actual.parseAdminUiRequest(request({ operation })), null, operation);
  }
});

test('the window ends the access for the same replies as the shared Workbench', async () => {
  const { outputFiles: [bundle] } = await build({ entryPoints: [fileURLToPath(new URL('../../../ui/src/evidence/host.ts', import.meta.url))], bundle: true, write: false, format: 'esm', platform: 'neutral', logLevel: 'warning' });
  const { accessEnd } = await import(`data:text/javascript;base64,${Buffer.from(bundle.text).toString('base64')}`), { withdraws } = require('../../out/views/protocol.js');
  const refused = (code, details) => ({ kind: 'refused', code, message: '', retryable: false, ...(details === undefined ? {} : { details }) });
  for (const [reply, over] of [
    [{ kind: 'signed_out' }, true], [{ kind: 'cut_off' }, true], [refused('scoped_read_unavailable'), true], [refused('read_context_changed', { kind: 'changed', what: 'scope' }), true],
    [refused('read_context_changed', { kind: 'changed', what: 'publication' }), false], [refused('read_context_changed'), false], [refused('read_context_changed', null), false], [refused('project_restart_backoff'), false], [refused('scope_refused'), false],
    [{ kind: 'unreachable' }, false], [{ kind: 'cancelled' }, false], [{ kind: 'ok', value: {} }, false],
  ]) assert.deepEqual([withdraws(reply), accessEnd(reply) !== null], [over, over], JSON.stringify(reply));
});
