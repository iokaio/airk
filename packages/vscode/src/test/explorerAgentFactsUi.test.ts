// SPDX-License-Identifier: Apache-2.0
// Step 5.2: the actual Explorer components (Code › Outline panel, outline-row buttons, Management › Agents
// sessions) are bundled and driven through their own handlers. Every message they post must satisfy the
// host's message contract. Hooks are the minimal slot stub the notices test uses; the host is not involved.
import { strict as assert } from 'node:assert';
import { createRequire } from 'node:module';
import * as path from 'node:path';
import * as vm from 'node:vm';
import { test } from 'node:test';
import { buildSync } from 'esbuild';
import { parseWebviewMessage } from '../explorerContracts';

const file = path.resolve(__dirname, '../../src/explorerWebview/agentFacts.tsx');
// eslint-disable-next-line @typescript-eslint/no-explicit-any
type VNode = { type: unknown; props: Record<string, any> };
const isNode = (value: unknown): value is VNode => !!value && typeof value === 'object' && 'props' in (value as object);
const children = (node: VNode): unknown[] => { const value = node.props.children; return Array.isArray(value) ? value.flat(Infinity) : value === undefined ? [] : [value]; };
const textOf = (node: unknown): string => typeof node === 'string' || typeof node === 'number' ? String(node) : isNode(node) ? children(node).map(textOf).join('') : '';
function find(node: unknown, match: (node: VNode) => boolean, found: VNode[] = []): VNode[] {
    if (Array.isArray(node)) { node.forEach(entry => find(entry, match, found)); } else if (isNode(node)) { if (match(node)) { found.push(node); } children(node).forEach(entry => find(entry, match, found)); }
    return found;
}
const button = (tree: unknown, label: string) => { const [match] = find(tree, node => node.type === 'button' && textOf(node) === label); assert.ok(match, `button ${label}`); return match; };

function harness() {
    const code = buildSync({ entryPoints: [file], bundle: true, write: false, platform: 'node', format: 'cjs', jsx: 'automatic', jsxImportSource: 'preact',
        external: ['preact', 'preact/hooks', 'preact/jsx-runtime'] }).outputFiles[0].text;
    const slots: unknown[] = [], sent: any[] = [], effects: Array<() => void> = [];
    let cursor = 0;
    const hooks = {
        useState(initial: unknown) { const at = cursor++; if (!(at in slots)) { slots[at] = typeof initial === 'function' ? (initial as () => unknown)() : initial; }
            return [slots[at], (next: unknown) => { slots[at] = typeof next === 'function' ? (next as (value: unknown) => unknown)(slots[at]) : next; }]; },
        useEffect(effect: () => void) { effects.push(effect); }, useContext: () => ({}),
    };
    const nativeRequire = createRequire(file), module = { exports: {} as any };
    vm.runInNewContext(code, { module, exports: module.exports, require: (id: string) => id === 'preact/hooks' ? hooks : nativeRequire(id),
        acquireVsCodeApi: () => ({ getState() {}, setState() {}, postMessage: (message: unknown) => sent.push(message) }),
        window: { addEventListener() {} }, setTimeout: () => 0, clearTimeout() {} });
    const facts = { busy: false, run: (work: () => Promise<unknown>) => { void work(); return Promise.resolve(); } };
    const state = (overrides: Record<string, unknown> = {}) => ({ trusted: true, nativeExecutionEnabled: true, connection: 'ready', sourceFile: 'src/App/Widget.cs', ...overrides });
    return { exports: module.exports, sent, effects, facts, state, render: <T,>(component: (props: any) => unknown, props: unknown) => { cursor = 0; return component(props) as T; } };
}

test('the Outline panel posts the contract-valid reads for the chosen file, symbol, change and map focus', () => {
    const h = harness(), props = (overrides = {}) => ({ state: h.state(overrides), facts: h.facts });
    const panel = () => h.render<VNode>(h.exports.AgentFilePanel, props());
    // Defaults: the file alone.
    button(panel(), 'Covering tests').props.onClick();
    button(panel(), 'Related code').props.onClick();
    // A typed symbol and the call-path option.
    const [symbol] = find(panel(), node => node.type === 'input' && node.props.placeholder === 'A name the file defines, e.g. refreshSession');
    (symbol.props.onInput as (event: unknown) => void)({ target: { value: 'Widget.Render' } });
    const [trace] = find(panel(), node => node.type === 'input' && node.props.type === 'checkbox'); // the first checkbox is Call path, the second Detail
    (trace.props.onChange as (event: unknown) => void)({ target: { checked: true } });
    button(panel(), 'Covering tests').props.onClick();
    button(panel(), 'Related code').props.onClick();
    // A described change posts no file or symbol, and the map posts its focus.
    const [changeInput] = find(panel(), node => node.type === 'input' && node.props.placeholder === 'One or two sentences: what is to be changed');
    (changeInput.props.onInput as (event: unknown) => void)({ target: { value: 'Make Widget refresh on resume' } });
    const [changeForm] = find(panel(), node => node.type === 'form' && /Or describe a change/.test(textOf(node)));
    (changeForm.props.onSubmit as (event: unknown) => void)({ preventDefault() {} });
    const [select] = find(panel(), node => node.type === 'select' && /full/.test(textOf(node)) && /testing/.test(textOf(node)));
    (select.props.onChange as (event: unknown) => void)({ target: { value: 'components' } });
    const [mapForm] = find(panel(), node => node.type === 'form' && /Session map for/.test(textOf(node)));
    (mapForm.props.onSubmit as (event: unknown) => void)({ preventDefault() {} });
    const posted = h.sent.map(({ v, requestId, ...fields }) => { assert.equal(v, 1); assert.match(requestId, /^w\d+$/); return fields; });
    assert.deepEqual(posted, [
        { type: 'agent.tests' },
        { type: 'agent.related', purpose: 'change' },
        { type: 'agent.tests', symbol: 'Widget.Render' },
        { type: 'agent.related', symbol: 'Widget.Render', purpose: 'trace' },
        { type: 'agent.related', change: 'Make Widget refresh on resume', purpose: 'trace' },
        { type: 'agent.map', focus: 'components' },
    ]);
    h.sent.forEach(message => assert.ok(parseWebviewMessage(message), JSON.stringify(message)));
});

test('the panel offers no read without a file or a ready connection, and the map needs no file', () => {
    const h = harness();
    const noFile = h.render<VNode>(h.exports.AgentFilePanel, { state: h.state({ sourceFile: undefined }), facts: h.facts });
    assert.equal(button(noFile, 'Covering tests').props.disabled, true); assert.equal(button(noFile, 'Related code').props.disabled, true);
    assert.equal(button(noFile, 'Show session map').props.disabled, false);
    const offline = h.render<VNode>(h.exports.AgentFilePanel, { state: h.state({ connection: 'connecting' }), facts: h.facts });
    for (const label of ['Covering tests', 'Related code', 'Show session map']) { assert.equal(button(offline, label).props.disabled, true, label); }
    const untrusted = h.render<VNode>(h.exports.AgentFilePanel, { state: h.state({ trusted: false }), facts: h.facts });
    assert.equal(button(untrusted, 'Covering tests').props.disabled, true);
    assert.equal(h.sent.length, 0, 'nothing is sent until a person chooses a read');
});

test('outline rows offer tests and related code only for a located definition, naming the row by its handle', () => {
    const h = harness();
    const row = h.render<VNode>(h.exports.AgentRowActions, { item: { ref: 'h7', name: 'Render', path: 'src/App/Widget.cs', kind: 'definition', evidenceClass: 'E2' }, facts: h.facts });
    button(row, 'Tests').props.onClick(); button(row, 'Related').props.onClick();
    const unnamed = h.render<VNode>(h.exports.AgentRowActions, { item: { ref: 'h8', name: '', path: 'a.ts', kind: 'import', evidenceClass: 'E2' }, facts: h.facts });
    assert.equal(find(unnamed, node => node.type === 'button' && textOf(node) === 'Tests').length, 0, 'no symbol, no narrowed tests');
    assert.equal(h.render(h.exports.AgentRowActions, { item: { name: 'x', path: 'a.ts', kind: 'definition', evidenceClass: 'E2' }, facts: h.facts }), null, 'an unlocated row has no handle to send');
    const posted = h.sent.map(({ v: _v, requestId: _id, ...fields }) => fields);
    assert.deepEqual(posted, [{ type: 'agent.tests', ref: 'h7', symbol: 'Render' }, { type: 'agent.related', ref: 'h7' }]);
    h.sent.forEach(message => assert.ok(parseWebviewMessage(message)));
});

test('tracked sessions read on open and on refresh, and only when the host is ready', () => {
    const h = harness();
    const ready = h.render<VNode>(h.exports.TrackedSessions, { state: h.state() });
    h.effects.forEach(effect => effect());
    assert.deepEqual(h.sent.map(({ v: _v, requestId: _id, ...fields }) => fields), [{ type: 'work.sessions' }], 'one read when it opens');
    button(ready, 'Refresh sessions').props.onClick();
    assert.equal(h.sent.length, 2);
    const down = h.render<VNode>(h.exports.TrackedSessions, { state: h.state({ connection: 'connecting' }) });
    assert.equal(button(down, 'Refresh sessions').props.disabled, true);
    assert.match(textOf(ready), /review a removal.*airkctl agents sessions --index/, 'the legacy surface points to reviewed removal');
    h.sent.forEach(message => assert.ok(parseWebviewMessage(message)));
});
