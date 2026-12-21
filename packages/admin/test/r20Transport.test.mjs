// SPDX-License-Identifier: Apache-2.0
// Actual adapter and session source with injected fetch and host observations.
import assert from 'node:assert/strict';
import test from 'node:test';
import { readFile } from 'node:fs/promises';
import { build } from 'esbuild';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const src = resolve(dirname(fileURLToPath(import.meta.url)), '../src');
let instance = 0;
async function actual() {
  const result = await build({
    stdin: { contents: `export * from './api'; export * from './session'; export * from './envelope';`,
      resolveDir: src, sourcefile: `r20-${instance++}.ts` },
    bundle: true, write: false, format: 'esm', platform: 'node', target: 'node24', jsx: 'automatic', jsxImportSource: 'preact',
  });
  // Distinct module state per test, including session identity.
  return import(`data:text/javascript;base64,${Buffer.from(`${result.outputFiles[0].text}\n// ${instance}`).toString('base64')}`);
}
function environment() {
  const saved = { fetch: globalThis.fetch, window: globalThis.window, document: globalThis.document,
    MutationObserver: globalThis.MutationObserver };
  const storage = new Map();
  const root = { className: 'loading', textContent: 'Loading AIRK Admin…', replaceChildren() {} };
  globalThis.window = { location: { hash: '', pathname: '/admin/spaces/service/manage/overview', search: '' },
    addEventListener() {}, removeEventListener() {},
    localStorage: { getItem: () => null },
    history: { replaceState(_state, _unused, path) { window.location.hash = path.includes('#') ? path.slice(path.indexOf('#')) : ''; } },
    sessionStorage: { get length() { return storage.size; }, key(i) { return [...storage.keys()][i] ?? null; },
      getItem(key) { return storage.get(key) ?? null; }, setItem(key, value) { storage.set(key, value); }, removeItem(key) { storage.delete(key); } } };
  globalThis.document = { getElementById: () => root, body: {
    classList: new Set(), dataset: {}, querySelector: () => null, addEventListener() {}, removeEventListener() {},
  } };
  globalThis.MutationObserver = class { observe() {} disconnect() {} };
  return { close() { Object.assign(globalThis, saved); } };
}
const instanceId = '23'.repeat(16);
const envelope = (operation, result) => ({ schema: 'airk-admin/1', ok: true, operation, result });
const serviceView = module => module.adoptBrowserSpace('service', instanceId);

function brokenBody(status) {
  return { status, text: async () => { throw new Error('private-body-diagnostic'); } };
}

for (const operation of ['service.health', 'service.restart']) {
  test(`R20 ${operation} body rejection settles without replay`, async () => {
    const host = environment();
    try {
      const module = await actual();
      serviceView(module);
      let calls = 0;
      globalThis.fetch = async () => { calls++; return brokenBody(200); };
      const result = await module.call(operation, { fixture: 'original' });
      assert.equal(result.kind, 'transport');
      assert.equal(result.status, 200);
      assert.equal(calls, 1);
      assert.equal(module.isUnknownOutcome(result), true, 'transport cannot prove that a sent mutation had no effects');
      assert.equal(module.recoveryOf(result), null, 'lost body cannot invent a recovery handle');
      assert.doesNotMatch(result.message, /private-body-diagnostic/);
    } finally { host.close(); }
  });
}

test('a 401 without a readable body ends the session, and another refusal without one does not', async () => {
  const host = environment();
  try {
    const module = await actual(), ends = [];
    module.onSessionChange((session, end) => ends.push([session === null, end]));
    serviceView(module);
    const view = module.currentSession();
    globalThis.fetch = async () => brokenBody(503);
    assert.equal((await module.call('service.health', {})).status, 503);
    assert.equal(module.currentSession(), view);
    globalThis.fetch = async () => brokenBody(401);
    const result = await module.call('service.health', {});
    assert.deepEqual([result.kind, result.status], ['transport', 401]);
    assert.equal(module.currentSession(), null);
    assert.deepEqual(ends, [[false, undefined], [true, 'expired']]);
  } finally { host.close(); }
});

test('a whole reply of an earlier session never reaches the page', async () => {
  const host = environment();
  try {
    const module = await actual();
    for (const next of [() => serviceView(module), () => module.dropSession('logged_out')]) {
      let release;
      serviceView(module);
      globalThis.fetch = async () => ({ status: 200, text: () => new Promise(resolve => { release = resolve; }) });
      const pending = module.call('evidence.read', { op: 'search' });
      await new Promise(done => setImmediate(done));
      next();
      release(JSON.stringify(envelope('evidence.read', { rows: ['settlement'] })));
      assert.deepEqual(await pending, { kind: 'no_session' });
    }
  } finally { host.close(); }
});

test('R20 lost fetch settles as uncertain and never supplies a recovery handle', async () => {
  const host = environment();
  try {
    const module = await actual();
    serviceView(module);
    let calls = 0;
    globalThis.fetch = async () => { calls++; throw new Error('private-fetch-diagnostic'); };
    const result = await module.call('service.restart', {});
    assert.equal(result.kind, 'transport');
    assert.equal(result.status, null);
    assert.equal(module.isUnknownOutcome(result), true);
    assert.equal(module.recoveryOf(result), null);
    assert.equal(calls, 1);
    assert.doesNotMatch(result.message, /private-fetch-diagnostic/);
  } finally { host.close(); }
});

const recoveryCases = JSON.parse(await readFile(new URL('../../../fixtures/split/i3/recovery_reviews.json', import.meta.url), 'utf8'));
const token = '5f'.repeat(16);
/** A refusal of the service with its native detail. The retained fixture owns the codes. */
function refusal(code, { review = true, status = 503 } = {}) {
  return { status, body: { schema: 'airk-admin/1', ok: false,
    error: { code, class: status === 409 ? 'refused' : 'unavailable', retryable: false, native: { status: 'retained-native', future: { detail: ['complete', code] } } },
    ...(review ? { review: token } : {}) } };
}
test('a lost change keeps its whole refusal, and its handle only finds the receipt', async () => {
  const host = environment();
  try {
    const module = await actual(), observed = reply => module.parseEnvelope(reply.status, JSON.stringify(reply.body));
    serviceView(module);
    assert.ok(recoveryCases.unknown_codes.length > 0 && recoveryCases.not_unknown_codes.length > 0);
    for (const code of recoveryCases.unknown_codes) {
      const reply = refusal(code);
      globalThis.fetch = async () => ({ status: reply.status, text: async () => JSON.stringify(reply.body) });
      const result = await module.call('catalog.apply', { fixture: 'original' });
      assert.equal(result.kind, 'failed');
      assert.deepEqual(result.envelope, reply.body, code);
      assert.equal(module.reviewOf(result), null, 'the handle of a failure never permits an apply');
      assert.equal(module.recoveryOf(result), token, code);
      assert.equal(module.isUnknownOutcome(result), true, code);
    }
    for (const change of [
      reply => { delete reply.body.review; },
      reply => { reply.body.review = 'short'; },
      reply => { reply.body.review = 'AB'.repeat(16); },
      reply => { reply.body.error.retryable = true; },
      reply => { reply.body.error.class = 'refused'; },
      reply => { reply.status = 409; },
    ]) {
      const reply = refusal('catalog_apply_outcome_unknown');
      change(reply);
      assert.equal(module.recoveryOf(observed(reply)), null, 'a missing or invalid handle is never used');
    }
    for (const code of recoveryCases.not_unknown_codes) {
      const result = observed(refusal(code, { status: 409 }));
      assert.equal(module.recoveryOf(result), null, code);
      assert.equal(module.isUnknownOutcome(result), false, code);
    }
    const capacity = observed(refusal('admin_review_capacity', { review: false, status: 409 }));
    assert.deepEqual([capacity.kind, module.reviewOf(capacity), module.recoveryOf(capacity)], ['failed', null, null]);
    const success = observed({ status: 200, body: { ...envelope('catalog.preview', { retained: 'complete' }), review: token } });
    assert.deepEqual([module.reviewOf(success), module.recoveryOf(success)], [token, null]);
  } finally { host.close(); }
});
