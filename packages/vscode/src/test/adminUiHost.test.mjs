// SPDX-License-Identifier: Apache-2.0
// The Admin host of a window over an injected native session.
import assert from 'node:assert/strict';
import test from 'node:test';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
const require = createRequire(import.meta.url), { build } = require('esbuild');
const { AdminUiHost } = require('../../out/adminUiHost.js'), { SessionError } = require('../../out/airkctl/session.js');
const root = fileURLToPath(new URL('../../../../', import.meta.url));
const built = await build({ stdin: { contents: `export { parseEnvelope } from './packages/admin/src/envelope';
export { createPreparedMutations, preparationOf } from './packages/admin/src/preparedMutations';
export { isUnknownOutcome } from './packages/admin/src/api';
export { presentError } from './packages/ui/src/errorCatalog';`, resolveDir: root, loader: 'ts' }, bundle: true, write: false, format: 'esm', platform: 'node' });
const { parseEnvelope, createPreparedMutations, preparationOf, isUnknownOutcome, presentError } = await import(`data:text/javascript;base64,${Buffer.from(built.outputFiles[0].text).toString('base64')}`);
const identity = { serviceInstance: 'a'.repeat(32) }, token = 'b'.repeat(32);
const context = { epoch: 4, ready: true, trusted: true, nativeEnabled: true };
const message = (type, rest = {}) => ({ v: 1, type, requestId: 'w1', epoch: 4, ...rest });
const call = (operation, body) => message('admin.call', { operation, payload: { body } });
const envelope = (operation, result) => ({ schema: 'airk-admin/1', ok: true, operation, result });
function fixture(send) {
  let open = true; const calls = []; const session = { hello: {}, alignAdminService() {}, captureAdmin: () => identity, adminCurrent: held => open && held === identity,
    control() { throw Error('unexpected spawn/control'); }, adminCall: async (held, operation, body, options) => { calls.push({ held, operation, body }); return send(operation, body, options); },
    adminClose: async held => { assert.equal(held, identity); open = false; } };
  const owner = new AdminUiHost(session); return { owner, calls, session };
}
test('the host preserves full envelope/body and refuses arbitrary operation before native dispatch', async () => {
  const full = envelope('service.health', { future_native: { text: 'é中', all: ['retained'] } });
  const held = fixture(async () => ({ httpStatus: 200, body: JSON.stringify(full) }));
  await held.owner.request(message('admin.session'), () => context);
  const outcome = await held.owner.request(call('service.health', 'health'), () => context);
  assert.deepEqual(JSON.parse(outcome.reply.body), full); assert.equal(outcome.current, true);
  await assert.rejects(held.owner.request(call('shell.execute', {}), () => context)); assert.equal(held.calls.length, 1);
});
test('the host retains original preparation before renderer return and READY recover cannot replace immutable body', async () => {
  const preparation = { preparation: token }, body = { lifecycle: { action: 'stop' } };
  const held = fixture(async () => ({ httpStatus: 200, body: JSON.stringify(envelope('service.stop', preparation)) }));
  await held.owner.request(message('admin.session'), () => context);
  await held.owner.request(call('service.stop', body), () => context);
  await held.owner.request(call('service.stop', { recover: token }), () => context);
  const reopened = await held.owner.request(message('admin.session'), () => context);
  assert.equal(reopened.pending.length, 1); assert.deepEqual(reopened.pending[0].body, body);
  assert.deepEqual(reopened.pending[0].acknowledgment.envelope, envelope('service.stop', preparation));
});
test('a preparation result with an extra key grants no host custody', async () => {
  const result = { preparation: token, receipt_operation: null };
  const held = fixture(async () => ({ httpStatus: 200, body: JSON.stringify(envelope('service.stop', result)) }));
  await held.owner.request(message('admin.session'), () => context);
  await held.owner.request(call('service.stop', { lifecycle: { action: 'stop' } }), () => context);
  const session = await held.owner.request(message('admin.session'), () => context);
  assert.deepEqual(session.pending, []);
  await assert.rejects(held.owner.request(call('service.stop', { prepared: token }), () => context));
  assert.equal(held.calls.length, 1);
});
test('the host requires current trust, native execution and epoch before dispatch, and closes without a native start', async () => {
  const held = fixture(async () => { throw Error('unexpected dispatch'); });
  await held.owner.request(message('admin.session'), () => context);
  for (const state of [{ ...context, trusted: false }, { ...context, nativeEnabled: false }, { ...context, epoch: 5 }])
    await assert.rejects(held.owner.request(call('service.stop', {}), () => state));
  await held.owner.close();
  assert.equal(held.session.adminCurrent(identity), false); assert.equal(held.calls.length, 0);
});
test('submission/recovery/acknowledgment require original host-retained preparation and matching operation', async () => {
  const held = fixture(async () => ({ httpStatus: 200, body: JSON.stringify(envelope('service.stop', { preparation: token })) }));
  await held.owner.request(message('admin.session'), () => context);
  for (const body of [{ prepared: token }, { recover: token }, { acknowledged: token }])
    await assert.rejects(held.owner.request(call('service.stop', body), () => context));
  assert.equal(held.calls.length, 0);
  await held.owner.request(call('service.stop', { lifecycle: { action: 'stop' } }), () => context);
  await assert.rejects(held.owner.request(call('service.restart', { prepared: token }), () => context));
  assert.equal(held.calls.length, 1);
});
test('an observed 401 is delivered before failed body and no fabricated I3 envelope appears', async () => {
  const observed = [], held = fixture(async (_operation, _body, options) => { options.onStatus(401); assert.deepEqual(observed, [401]); throw Error('body broken'); });
  await held.owner.request(message('admin.session'), () => context);
  const result = await held.owner.request(call('service.health', 'health'), () => context, status => observed.push(status));
  assert.equal(result.reply.httpStatus, 401); assert.equal(result.reply.transport, true); assert.equal('body' in result.reply, false);
});
test('a late 401 of a closed session cannot end the session that replaced it', async () => {
  const replacement = { serviceInstance: identity.serviceInstance }; let current = identity, pendingOptions, fail;
  const pending = new Promise((_resolve, reject) => { fail = reject; });
  const session = { hello: {}, alignAdminService() {}, captureAdmin: () => current, adminCurrent: value => value === current,
    adminCall: async (_identity, _operation, _body, options) => { pendingOptions = options; return pending; },
    adminClose: async () => { current = replacement; } };
  const owner = new AdminUiHost(session), observed = [];
  await owner.request(message('admin.session'), () => context);
  const waiting = [call('service.health', 'health'), call('catalog.apply', { method: {}, review: token })].map(asked => owner.request(asked, () => context, status => observed.push(status)));
  const read = assert.rejects(waiting[0], /admin_ui_context_changed/);
  await owner.close();
  await owner.request(message('admin.session'), () => context);
  pendingOptions.onStatus(401); fail(Error('old body rejected'));
  await read;
  // What became of a change is told, also to the session that follows.
  const old = await waiting[1];
  assert.deepEqual(observed, []); assert.equal(old.current, false); assert.equal(old.reply.httpStatus, 401); assert.equal(old.reply.transport, true);
  assert.equal(session.adminCurrent(replacement), true);
});
test('a read that answers for an earlier session is dropped, and the receipt of a change is kept', async () => {
  const replies = [], answers = new Map(), session = { hello: {}, alignAdminService() {}, captureAdmin: () => ({ ...identity }), adminCurrent: () => true,
    adminCall: (_held, operation) => new Promise(resolve => answers.set(operation, () => resolve({ httpStatus: 200, body: JSON.stringify(envelope(operation, { done: operation })) }))), adminClose: async () => {} };
  const owner = new AdminUiHost(session);
  await owner.request(message('admin.session'), () => context);
  const read = owner.request(call('catalog.page', { catalog_page: {} }), () => context), change = owner.request(call('catalog.apply', { method: {}, review: token }), () => context);
  await owner.close(); await owner.request(message('admin.session'), () => context);
  for (const answer of answers.values()) answer();
  await assert.rejects(read, /admin_ui_context_changed/);
  replies.push(await change);
  assert.equal(replies[0].current, false);
  assert.deepEqual(JSON.parse(replies[0].reply.body).result, { done: 'catalog.apply' });
});
test('a read is delivered only while its session and the gates still hold, and the receipt of a change always', async () => {
  const lost = [['its session ended', f => { f.open = false; }], ['the workspace lost its trust', f => { f.now = { ...context, trusted: false }; }], ['native execution was turned off', f => { f.now = { ...context, nativeEnabled: false }; }],
    ['the service stopped', f => { f.now = { ...context, ready: false }; }], ['another process answers', f => { f.now = { ...context, serviceInstance: 'c'.repeat(32) }; }], ['another epoch', f => { f.now = { ...context, epoch: 5 }; }]];
  for (const [name, lose] of lost) {
    const f = { open: true, now: context }, answers = new Map(), session = { hello: {}, alignAdminService() {}, captureAdmin: () => identity, adminCurrent: held => f.open && held === identity, adminClose: async () => {},
      adminCall: (_held, operation) => new Promise(resolve => answers.set(operation, () => resolve({ httpStatus: 200, body: JSON.stringify(envelope(operation, { done: operation })) }))) };
    const owner = new AdminUiHost(session);
    await owner.request(message('admin.session'), () => f.now);
    const read = owner.request(call('catalog.page', { catalog_page: {} }), () => f.now), change = owner.request(call('catalog.apply', { method: {}, review: token }), () => f.now);
    lose(f);
    for (const answer of answers.values()) answer();
    await assert.rejects(read, /admin_ui_context_changed/, name);
    const { current, reply } = await change;
    assert.deepEqual([current, JSON.parse(reply.body).result], [false, { done: 'catalog.apply' }], name);
  }
});
test('the refusal of the present session ends it, is told once, and leaves the outcome of a change', async () => {
  let open = true; const observed = [], refusal = JSON.stringify({ schema: 'airk-admin/1', ok: false, error: { code: 'unauthenticated', class: 'unauthenticated', retryable: false } });
  const session = { hello: {}, alignAdminService() {}, captureAdmin: () => identity, adminCurrent: () => open, adminClose: async () => {},
    // As the session does, before it tells the status.
    adminCall: async (_held, _operation, _body, options) => { open = false; options.onStatus(401); return { httpStatus: 401, body: refusal }; } };
  for (const [operation, body] of [['catalog.page', { catalog_page: {} }], ['catalog.apply', { method: {}, review: token }]]) {
    open = true;
    const owner = new AdminUiHost(session);
    await owner.request(message('admin.session'), () => context);
    const asked = owner.request(call(operation, body), () => context, status => observed.push([operation, status]));
    if (operation === 'catalog.page') await assert.rejects(asked, /admin_ui_context_changed/);
    else assert.deepEqual(await asked, { epoch: 4, current: false, reply: { httpStatus: 401, body: refusal } });
  }
  assert.deepEqual(observed, [['catalog.page', 401], ['catalog.apply', 401]]);
});
test('a page that asks for a session replaces one that the service ended, before the window checks the service', async () => {
  // As the session does: the process of an ended session gives no other session until it is replaced.
  const first = { serviceInstance: identity.serviceInstance }, second = { serviceInstance: identity.serviceInstance };
  const f = { current: first, ended: false, aligned: [], replaced: 0 };
  const session = { hello: {},
    alignAdminService(instance, reconnect) { f.aligned.push([instance, reconnect]); if (reconnect && f.ended) { f.ended = false; f.current = second; f.replaced++; } },
    captureAdmin() { if (f.ended) throw new SessionError('admin_close_unconfirmed', false); return f.current; },
    adminCurrent: held => !f.ended && held === f.current, adminClose: async () => {},
    adminCall: async (held, operation, _body, options) => {
      if (held === first) { f.ended = true; options.onStatus(401); throw Object.assign(new SessionError('admin_session_ended_outcome_unknown', true, false, true), { observedStatus: 401 }); }
      return { httpStatus: 200, body: JSON.stringify(envelope(operation, { read: 'again' })) };
    } };
  const owner = new AdminUiHost(session), observed = [];
  await owner.request(message('admin.session'), () => context);
  await assert.rejects(owner.request(call('service.health', 'health'), () => context, status => observed.push(status)), /admin_ui_context_changed/);
  assert.deepEqual(observed, [401]);
  // The page asks again. The state of the window is the same as before.
  const reopened = await owner.request(message('admin.session'), () => context);
  assert.deepEqual([reopened.serviceInstance, reopened.pending, f.replaced], [identity.serviceInstance, [], 1]);
  const answer = await owner.request(call('service.health', 'health'), () => context);
  assert.deepEqual([answer.current, JSON.parse(answer.reply.body).result], [true, { read: 'again' }]);
  // A page names no service of its own, so a process is replaced only for an ended session.
  assert.deepEqual(f.aligned, [[undefined, true], [undefined, true]]);
});
const NOT_SENT = { schema: 'airk-admin/1', ok: false, error: { code: 'admin_request_not_sent', class: 'unavailable', retryable: true, native: { code: 'session_queue_full' } } };
const unsent = () => { throw new SessionError('session_queue_full', false); };
/** What the page makes of a reply, as the page does. */
const onPage = reply => reply.transport ? { kind: 'transport', status: reply.httpStatus, message: reply.message } : parseEnvelope(reply.httpStatus, reply.body);
async function opened(send) {
  const held = fixture(send); await held.owner.request(message('admin.session'), () => context);
  return { ...held, ask: async (operation, body) => (await held.owner.request(call(operation, body), () => context)).reply,
    pending: async () => (await held.owner.request(message('admin.session'), () => context)).pending };
}
test('a page read that was not sent fails definitely and offers its own retry', async () => {
  const held = await opened(unsent);
  const result = onPage(await held.ask('service.health', 'health'));
  assert.deepEqual(result, { kind: 'failed', status: 503, envelope: NOT_SENT });
  assert.equal(isUnknownOutcome(result), false);
  const shown = presentError(result.envelope.error, { action: 'checking the service', dispatch: 'read' });
  assert.equal(shown.title, 'Could not load the result');
  assert.equal(shown.message + ' ' + shown.nextStep, 'AIRK did not send this request, so nothing changed. Try again.');
  assert.equal(held.calls.length, 1, 'the host does not repeat it');
});
test('a first submission that was not sent changed nothing and may be submitted again', async () => {
  const held = await opened(unsent);
  for (const [operation, body] of [['catalog.apply', { method: {}, review: token }], ['service.stop', { lifecycle: { action: 'stop' } }]]) {
    const result = onPage(await held.ask(operation, body));
    assert.deepEqual(result, { kind: 'failed', status: 503, envelope: NOT_SENT });
    assert.equal(isUnknownOutcome(result), false);
    assert.equal(presentError(result.envelope.error, { dispatch: 'not-sent' }).checkOriginalRequest, undefined);
  }
  assert.deepEqual(await held.pending(), []); assert.equal(held.calls.length, 2);
  const owner = createPreparedMutations({ serviceInstance: identity.serviceInstance, current: () => true, send: async (operation, body) => onPage(await held.ask(operation, body)) });
  await owner.run('service.stop', { lifecycle: { action: 'stop' } });
  assert.deepEqual(owner.list(), []); assert.equal(owner.blocked(), false);
  await owner.run('service.stop', { lifecycle: { action: 'stop' } });
  assert.equal(held.calls.length, 4, 'a second submission by the user is sent');
});
test('a recovery that was not sent keeps the original action unresolved and recoverable', async () => {
  let answer = 'lost';
  const held = await opened(async (operation, body) => {
    if (body.lifecycle) return { httpStatus: 200, body: JSON.stringify(envelope(operation, { preparation: token })) };
    if (answer === 'unsent') return unsent();
    if (answer === 'lost') throw new SessionError('session_exited', true);
    return { httpStatus: 200, body: JSON.stringify(envelope(operation, body.acknowledged ? { acknowledged: token } : { lifecycle: 'stopping' })) };
  });
  const owner = createPreparedMutations({ serviceInstance: identity.serviceInstance, current: () => true, send: async (operation, body) => onPage(await held.ask(operation, body)) });
  const submitted = await owner.run('service.stop', { lifecycle: { action: 'stop' } });
  assert.equal(isUnknownOutcome(submitted), true);
  answer = 'unsent';
  for (const body of [{ recover: token }, { acknowledged: token }, { prepared: token }]) {
    assert.deepEqual(await held.ask('service.stop', body), { transport: true, httpStatus: null,
      message: 'AIRK did not send this request. The outcome of the original action is still unknown. Check the original request again.' });
  }
  const recovered = await owner.recover(token);
  assert.equal(isUnknownOutcome(recovered), true); assert.equal(preparationOf(recovered).state, 'unknown');
  assert.equal((await held.pending()).length, 1);
  // No second submission is admitted while the first is unresolved.
  const calls = held.calls.length;
  assert.equal((await owner.run('service.stop', { lifecycle: { action: 'stop' } })).kind, 'transport');
  assert.equal(held.calls.length, calls);
  answer = 'answered';
  assert.equal((await owner.recover(token)).kind, 'ok');
  assert.deepEqual(owner.list(), []); assert.deepEqual(await held.pending(), []);
});
test('a call that was sent, or whose reply had begun, stays unknown', async () => {
  const lost = { transport: true, httpStatus: null, message: 'The original native Admin outcome was not received. Recover the original prepared action; do not submit a replacement.' };
  for (const cause of [new SessionError('session_exited', true), new SessionError('session_cancelled', true, false, false), Error('unexpected')]) {
    const held = await opened(async () => { throw cause; });
    const reply = await held.ask('catalog.apply', { method: {}, review: token });
    assert.deepEqual(reply, lost); assert.equal(isUnknownOutcome(onPage(reply)), true);
  }
  // The call ran; only a later read of its reply found no place.
  const begun = await opened(async (_operation, _body, options) => { options.onStatus(200); return unsent(); });
  assert.deepEqual(await begun.ask('catalog.apply', { method: {}, review: token }), { ...lost, httpStatus: 200 });
});
