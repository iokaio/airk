// SPDX-License-Identifier: Apache-2.0
// Actual Service callbacks and API body-rejection path; no native process.
import assert from 'node:assert/strict';
import test from 'node:test';
const preparationStorage = new Map();
globalThis.window = { sessionStorage: { getItem: key => preparationStorage.get(key) ?? null,
  setItem: (key, value) => preparationStorage.set(key, value), removeItem: key => preparationStorage.delete(key) } };
import { build } from 'esbuild';
import { fileURLToPath } from 'node:url';
import { readFile } from 'node:fs/promises';
const src = fileURLToPath(new URL('../src/', import.meta.url));
const bundle = await build({ stdin: { contents: `export {Service} from './pages';export {Signed} from './app';`, resolveDir: src }, bundle: true,
  write: false, platform: 'node', format: 'esm', jsx: 'automatic', jsxImportSource: 'preact',
  plugins: [{ name: 'lifecycle-host', setup(plugin) {
    plugin.onLoad({filter:/app\.tsx$/},async args=>({contents:await readFile(args.path,'utf8')+'\nexport {Signed};',loader:'tsx'}));
    plugin.onResolve({ filter: /^preact\/hooks$/ }, () => ({ path: 'hooks', namespace: 'lifecycle' }));
    plugin.onLoad({ filter: /^hooks$/, namespace: 'lifecycle' }, () => ({ contents: `
      export function useState(initial){const h=globalThis.__lifecycleHooks,i=h.cursor++;if(!(i in h.slots))h.slots[i]=typeof initial==='function'?initial():initial;
        return[h.slots[i],next=>{h.slots[i]=typeof next==='function'?next(h.slots[i]):next;}];}
      export function useRef(initial){const h=globalThis.__lifecycleHooks,i=h.cursor++;return h.slots[i]??={current:initial};}
      export function useLayoutEffect(effect,deps){const h=globalThis.__lifecycleHooks,i=h.cursor++,old=h.slots[i];
        if(!old||deps.some((d,n)=>d!==old.deps[n])){h.effects.push(()=>{old?.cleanup?.();h.slots[i]={deps,cleanup:effect()};});}}
      export {useLayoutEffect as useEffect};export function useMemo(make){globalThis.__lifecycleHooks.cursor++;return make();}
      export function useContext(){globalThis.__lifecycleHooks.cursor++;return true;}
    ` }));
    plugin.onResolve({ filter: /(?:^|\/)session$/ }, () => ({ path: 'session', namespace: 'lifecycle' }));
    plugin.onLoad({ filter: /^session$/, namespace: 'lifecycle' }, () => ({ contents: `export function currentSession(){return globalThis.__lifecycleSession;}export function dropSession(){globalThis.__lifecycleSession=null;}
      export function onSessionChange(){return()=>{};}export async function logout(){dropSession();}export function takeInitialRoute(){return null;}` }));
  } }],
});
const actual = await import(`data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString('base64')}`);
const nodes = value => value == null || typeof value !== 'object' ? [] : Array.isArray(value) ? value.flatMap(nodes) : [value, ...nodes(value.props?.children)];
const text = value => value == null ? '' : Array.isArray(value) ? value.map(text).join('') : typeof value === 'object' ? text(value.props?.children) : String(value);
function host(editor = false) {
  const hooks = { cursor: 0, slots: [], effects: [] };
  return { hooks, render() { globalThis.__lifecycleHooks = hooks; hooks.cursor = 0; const tree = actual.Service({ editor, onLifecycle() {} });
    for (const effect of hooks.effects.splice(0)) effect(); return tree; }, close() { for (const slot of hooks.slots) slot?.cleanup?.(); } };
}
const confirm = (tree, action = 'stop') => nodes(tree).find(node => node.props?.phrase === action + ' service')?.props.onConfirm;
const trigger = (tree, action) => nodes(tree).find(node => node.type === 'button' && text(node) === 'Review ' + action);
function review(mounted, action) {
  const button = trigger(mounted.render(), action);
  assert.ok(button && !button.props.disabled, 'Enabled review for ' + action);
  button.props.onClick({ currentTarget: { focus() {} } });
  const tree = mounted.render();
  assert.ok(confirm(tree, action), 'Typed confirmation for ' + action);
  return tree;
}

async function settle(hooks) {
  const deadline = Date.now() + 1000;
  while (hooks.slots.some(slot => slot?.phase === 'pending') && Date.now() < deadline) await new Promise(resolve => setImmediate(resolve));
  assert.equal(hooks.slots.some(slot => slot?.phase === 'pending'), false);
}

const fixture = () => ({ kind: 'browser', space: 'service', serviceInstance: '34'.repeat(16) });
const reply = (operation, result) => ({
  status: 200, text: async () => JSON.stringify({ schema: 'airk-admin/1', ok: true, operation, result }),
});
function lifecycleFetch(onMutation) {
  return async (url, init) => {
    const operation = String(url).split('/').at(-1);
    if (operation === 'service.health') return reply(operation, { observation: { instance: fixture().serviceInstance } });
    if (operation === 'service.resources') return reply(operation, { status: 'resources' });
    return onMutation(operation, JSON.parse(init.body));
  };
}
async function ready(mounted) {
  mounted.render();
  await settle(mounted.hooks);
}

test('restart guidance explains the local start before confirmation and after native acceptance', async () => {
  const fetch = globalThis.fetch;
  globalThis.__lifecycleSession = fixture();
  globalThis.fetch = lifecycleFetch(() => { assert.fail('The review must not send a mutation'); });
  const mounted = host(), editor = host(true);
  try {
    await ready(mounted);
    await ready(editor);
    const tree = review(mounted, 'restart');
    const guidance = text(tree).replace(/\s+/g, ' ');
    assert.match(guidance, /Stopping ends the service connection/);
    assert.match(guidance, /airk service start.*airk open/);
    const editorGuidance = text(review(editor, 'restart')).replace(/\s+/g, ' ');
    assert.match(editorGuidance, /Start AIRK Service in the VS Code Command Palette, then reconnect/);
    assert.doesNotMatch(editorGuidance, /airk open/);
    assert.equal(nodes(tree).find(node => node.props?.phrase === 'restart service').props.action, 'Stop for restart');
    const after = text(actual.Signed({ gate: { kind: 'restarted' } })).replace(/\s+/g, ' ');
    assert.match(after, /accepted stop for restart/);
    assert.match(after, /airk service start locally and reload this bookmark/);
    assert.match(after, /If the endpoint changed, run airk open/);
    assert.doesNotMatch(after, /When it is back|service is restarting/);
  } finally { mounted.close(); editor.close(); globalThis.fetch = fetch; }
});

test('R20 lifecycle body-loss unknown blocks fresh Stop and Restart keys', async () => {
  const fetch = globalThis.fetch;
  const calls = [];
  globalThis.__lifecycleSession = fixture();
  globalThis.fetch = lifecycleFetch(operation => {
    calls.push(operation);
    return { status: 200, text: async () => { throw Error('body rejected'); } };
  });
  const mounted = host();
  try {
    await ready(mounted);
    const original = confirm(review(mounted, 'stop'));
    await original();
    await settle(mounted.hooks);
    const settled = mounted.render();
    assert.equal(trigger(settled, 'stop').props.disabled, true);
    assert.equal(trigger(settled, 'restart').props.disabled, true);
    await original();
    assert.deepEqual(calls, ['service.stop']);
  } finally { mounted.close(); globalThis.fetch = fetch; }
});

test('R20 lifecycle same-session remount retains unknown original action and full transport status', async () => {
  const fetch = globalThis.fetch;
  const calls = [];
  globalThis.__lifecycleSession = fixture();
  globalThis.fetch = lifecycleFetch(operation => {
    calls.push(operation);
    return { status: 202, text: async () => { throw Error('body rejected'); } };
  });
  const first = host(), next = host();
  try {
    await ready(first);
    await confirm(review(first, 'stop'))();
    await settle(first.hooks);
    first.close();
    await ready(next);
    const retained = next.render();
    assert.equal(trigger(retained, 'restart').props.disabled, true);
    assert.deepEqual(calls, ['service.stop']);
    const technical = nodes(retained).find(node => node.props?.state?.result?.kind === 'transport');
    assert.ok(technical);
    assert.equal(technical.props.state.result.status, 202);
  } finally { next.close(); globalThis.fetch = fetch; }
});

test('R20 lifecycle admits one in-flight original action before rendering', async () => {
  const fetch = globalThis.fetch;
  const calls = [];
  let release;
  const pending = new Promise((_resolve, reject) => { release = () => reject(Error('body rejected')); });
  globalThis.__lifecycleSession = fixture();
  globalThis.fetch = lifecycleFetch(operation => {
    calls.push(operation);
    return { status: 200, text: () => pending };
  });
  const mounted = host();
  try {
    await ready(mounted);
    const stop = confirm(review(mounted, 'stop'));
    const restart = confirm(review(mounted, 'restart'), 'restart');
    const inFlight = stop();
    await restart();
    release();
    await inFlight;
    await settle(mounted.hooks);
    assert.deepEqual(calls, ['service.stop']);
  } finally { mounted.close(); globalThis.fetch = fetch; }
});

test('Service reads health and resources on opening, independently of lifecycle mutations', async () => {
  const fetch = globalThis.fetch, urls = [];
  globalThis.__lifecycleSession = fixture();
  globalThis.fetch = async url => {
    urls.push(String(url));
    return { status: 200, text: async () => { throw Error('offline'); } };
  };
  const mounted = host();
  try {
    await ready(mounted);
    assert.deepEqual(urls, ['/admin/api/v1/call/service.resources', '/admin/api/v1/call/service.health']);
    mounted.render();
    assert.equal(urls.length, 2);
  } finally { mounted.close(); globalThis.fetch = fetch; }
});
