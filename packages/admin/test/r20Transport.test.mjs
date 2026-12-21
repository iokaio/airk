// SPDX-License-Identifier: Apache-2.0
// Actual adapter and session source with injected fetch and host observations.
import assert from 'node:assert/strict';
import test from 'node:test';
import { build } from 'esbuild';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const src = resolve(dirname(fileURLToPath(import.meta.url)), '../src');
let instance = 0;
async function actual() {
  const result = await build({
    stdin: { contents: `export * from './api'; export * from './session'; export { useCall } from './render';`,
      resolveDir: src, sourcefile: `r20-${instance++}.ts` },
    bundle: true, write: false, format: 'esm', platform: 'node', target: 'node24', jsx: 'automatic', jsxImportSource: 'preact',
    plugins: [{ name: 'r20-host', setup(plugin) {
      plugin.onResolve({ filter: /^preact\/hooks$/ }, () => ({ path: 'hooks', namespace: 'r20' }));
      plugin.onLoad({ filter: /^hooks$/, namespace: 'r20' }, () => ({ contents: `
        export function useState(initial){const h=globalThis.__r20Hooks,i=h.cursor++;h.slots[i]??=initial;return[h.slots[i],v=>{h.slots[i]=v;}];}
        export function useRef(initial){const h=globalThis.__r20Hooks,i=h.cursor++;return h.slots[i]??={current:initial};}
        export function useEffect(){}

      ` }));
    } }],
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
  globalThis.__r20Hooks = { cursor: 0, slots: [] };
  const rendered = [];
  globalThis.__r20Render = tree => rendered.push(tree);
  return { root, rendered, storage, close() {
    Object.assign(globalThis, saved); delete globalThis.__r20Hooks; delete globalThis.__r20Render;
  } };
}
const instanceId = '23'.repeat(16);
const projectId = 'prj_' + '25'.repeat(16);
const envelope = (operation, result) => ({ schema: 'airk-admin/1', ok: true, operation, result });
const serviceView = module => module.adoptBrowserSpace('service', instanceId);

function brokenBody(status) {
  return { status, text: async () => { throw new Error('private-body-diagnostic'); } };
}

for (const operation of ['service.health', 'catalog.policy_resume']) {
  test(`R20 ${operation} body rejection settles actual useCall without replay`, async () => {
    const host = environment();
    try {
      const module = await actual();
      serviceView(module);
      let calls = 0;
      globalThis.fetch = async () => { calls++; return brokenBody(200); };
      const [, run] = module.useCall();
      const result = await run(operation, { fixture: 'original' });
      assert.equal(result.kind, 'transport');
      assert.equal(result.status, 200);
      assert.equal(globalThis.__r20Hooks.slots[0].phase, 'done');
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

test('an old project reply cannot enter a replacement project view', async () => {
  const host = environment();
  let release;
  let pending;
  try {
    const module = await actual();
    module.adoptBrowserSpace(projectId, null);
    let requested;
    globalThis.fetch = async (path, options) => {
      requested = [path, options];
      return { status: 200, text: () => new Promise(resolve => { release = resolve; }) };
    };
    pending = module.callProject(projectId, 'project.describe', {});
    await Promise.resolve();
    assert.equal(requested[0], '/admin/api/v1/spaces/' + projectId + '/call/project.describe');
    assert.equal(requested[1].credentials, 'same-origin');
    assert.deepEqual(requested[1].headers, { 'Content-Type': 'application/json', 'X-AIRK-Request': '1' });
    module.adoptBrowserSpace('prj_' + '26'.repeat(16), null);
    release(JSON.stringify(envelope('project.describe', { state: 'unindexed', project_id: projectId })));
    assert.deepEqual(await pending, { kind: 'no_session' });
  } finally { release?.(''); await pending?.catch(() => {}); host.close(); }
});

test('R20 lost fetch settles as uncertain and never supplies a recovery handle', async () => {
  const host = environment();
  try {
    const module = await actual();
    serviceView(module);
    let calls = 0;
    globalThis.fetch = async () => { calls++; throw new Error('private-fetch-diagnostic'); };
    const result = await module.call('catalog.policy_resume', {});
    assert.equal(result.kind, 'transport');
    assert.equal(result.status, null);
    assert.equal(module.isUnknownOutcome(result), true);
    assert.equal(module.recoveryOf(result), null);
    assert.equal(calls, 1);
    assert.doesNotMatch(result.message, /private-fetch-diagnostic/);
  } finally { host.close(); }
});

test('browser policy changes are refused before issuing an HTTP request', async () => {
  const host = environment();
  try {
    const module = await actual();
    serviceView(module);
    globalThis.fetch = async () => assert.fail('owner policy must stay off the browser channel');
    const result = await module.call('agents.settings_apply', {});
    assert.equal(result.kind, 'failed');
    assert.equal(result.envelope.error.code, 'settings_owner_required');
  } finally { host.close(); }
});
