// SPDX-License-Identifier: Apache-2.0
// The messages between a page and the window, and where VS Code shows each page.
import assert from 'node:assert/strict';
import test from 'node:test';
import type { Ask, HostMessage, ViewState } from '../views/protocol';
import { FakePanel, FakeView, fakeVscode, withVscode } from './fakeVscode';

const STATE: ViewState = { appearance: 'editor', service: { kind: 'ready', sentence: 'AIRK 1.9.201 is running.', starting: false, instance: 'a'.repeat(32) },
    setup: { offer: 'connected', bundle: 'present', platform: 'Windows', sentence: '', update: false, step: { kind: 'idle' } } };
function fixture(state = STATE) {
    const vscode = fakeVscode(), asked: { ask: Ask; signal: AbortSignal; answer(value: unknown): void }[] = [], acted: unknown[] = [], admin: unknown[] = [], log: string[] = [];
    const host = {
        state: () => state, preferences: () => ({ wide: true }), activeFile: () => ({ path: '/a.rs', unsaved: true }), act: async (action: unknown) => { acted.push(action); }, log: (line: string) => { log.push(line); },
        admin: async (request: unknown) => { admin.push(request); if ((request as { operation?: string }).operation === 'catalog.apply') { throw new Error('admin_ui_not_ready'); } return { epoch: 1 }; },
        ask: (ask: Ask, signal: AbortSignal) => new Promise<unknown>(answer => { asked.push({ ask, signal, answer }); }),
    };
    const { Surfaces } = withVscode(vscode, () => require('../views/surfaces') as typeof import('../views/surfaces'));
    const open = new Map(), start = () => new Surfaces(host as never, open, { light: vscode.Uri.file('/light.svg'), dark: vscode.Uri.file('/dark.svg') } as never);
    const show = (id: string) => { const view = new FakeView(); vscode.providers.get(id)!.provider.resolveWebviewView(view); return view; };
    return { vscode, host, asked, acted, admin, log, open, start, show };
}
const flush = async () => { for (let turn = 0; turn < 5; turn++) { await Promise.resolve(); } };
const types = (posts: HostMessage[]) => posts.map(post => post.type);

test('a page is one document that loads nothing and carries its state as text', () => {
    const f = fixture(), { document } = require('../views/page') as typeof import('../views/page');
    const html = document('folders', { state: { ...STATE, service: { ...STATE.service, sentence: '"</script><img>' } }, preferences: null, path: '' }, 'NONCE');
    assert.match(html, /default-src 'none'; style-src 'nonce-NONCE'; script-src 'nonce-NONCE'"/);
    assert.equal(html.includes('</script><img'), false);
    assert.equal(/\s(?:src|href)=/.test(html.slice(0, html.indexOf('<script'))), false);
    f.start().dispose();
});

test('messages wait until the script of the page runs, and it then starts from the current state', async () => {
    const f = fixture(), surfaces = f.start(), view = f.show('airk.folders');
    surfaces.post({ type: 'state', state: STATE }); surfaces.post({ type: 'changed' });
    assert.deepEqual(view.webview.posts, []);
    view.webview.send({ type: 'ready' });
    assert.deepEqual(view.webview.posts, [{ type: 'state', state: STATE }, { type: 'changed' }]);
    surfaces.dispose();
});

test('answers return to their own question in any order, and an ended question gets none', async () => {
    const f = fixture(), surfaces = f.start(), { webview } = f.show('airk.workbench');
    webview.send({ type: 'ready' }); webview.posts.length = 0;
    for (const id of [1, 2, 3]) { webview.send({ type: 'ask', id, ask: { kind: 'evidence', request: { n: id } } }); }
    webview.send({ type: 'cancel', id: 2 });
    assert.deepEqual(f.asked.map(item => item.signal.aborted), [false, true, false]);
    f.asked[2].answer('third'); await flush(); f.asked[1].answer('second'); await flush(); f.asked[0].answer('first'); await flush();
    assert.deepEqual(webview.posts, [{ type: 'answer', id: 3, value: 'third' }, { type: 'answer', id: 1, value: 'first' }]);
    surfaces.dispose();
});

test('a page that VS Code loads again ends the questions of the page before it', async () => {
    const f = fixture(), surfaces = f.start(), { webview } = f.show('airk.workbench');
    webview.send({ type: 'ready' }); webview.send({ type: 'ask', id: 1, ask: { kind: 'evidence', request: {} } });
    webview.send({ type: 'ready' }); webview.posts.length = 0;
    webview.send({ type: 'ask', id: 1, ask: { kind: 'evidence', request: {} } });
    f.asked[0].answer('old evidence'); await flush(); f.asked[1].answer('new'); await flush();
    assert.deepEqual(webview.posts, [{ type: 'answer', id: 1, value: 'new' }]);
    surfaces.dispose();
});

test('a view gets only the prepared actions that it can run', async () => {
    const f = fixture(), surfaces = f.start(), prepared = (operation: string) => ({ operation, body: { lifecycle: { action: 'stop' } }, preparation: {} }), all = ['service.stop', 'service.restart', 'recovery.plan_create'].map(prepared);
    f.host.admin = async () => ({ epoch: 1, serviceInstance: 'a'.repeat(32), pending: all });
    surfaces.openAdmin('/admin/manage/folders');
    for (const [{ webview }, pending] of [[f.show('airk.folders'), []], [f.show('airk.workbench'), []], [f.vscode.panels[0], all]] as const) {
        webview.send({ type: 'ready' }); webview.posts.length = 0;
        webview.send({ v: 1, type: 'admin.session', requestId: 'page-1', epoch: 1 }); await flush();
        assert.deepEqual(webview.posts, [{ type: 'admin-result', requestId: 'page-1', result: { epoch: 1, serviceInstance: 'a'.repeat(32), pending } }]);
    }
    surfaces.dispose();
});

test('a refused Admin call gives its code', async () => {
    const f = fixture(), surfaces = f.start();
    surfaces.openAdmin('/admin/manage/folders');
    const [{ webview }] = f.vscode.panels;
    webview.send({ type: 'ready' }); webview.posts.length = 0;
    webview.send({ type: 'admin.call', requestId: 'page-1', operation: 'catalog.apply' });
    webview.send({ type: 'admin.call', requestId: 'page-2', operation: 'catalog.page' });
    await flush();
    assert.deepEqual(webview.posts, [{ type: 'admin-result', requestId: 'page-1', result: { refusal: 'admin_ui_not_ready' } }, { type: 'admin-result', requestId: 'page-2', result: { epoch: 1 } }]);
    surfaces.dispose();
});

// ---- What each view may send ----
const EVIDENCE = { kind: 'evidence', request: { anything: ['the service checks it'] } }, SHOWN = { base: {}, locations: {}, context: {} };
const ORIGINAL = { kind: 'open-original', at: { index_id: 'idx_1', source_root_id: 'src_1', path: 'src/a.rs' }, location: { Lines: { start: 1, end: 2 } }, shown: SHOWN };
const APPROVAL = { kind: 'setup-approve', review: 'r1', action: 'repair', acknowledged: false }, NAMED = { base: { kind: 'named', name: 'folder:Docs' } };
const ask = (value: object) => ({ type: 'ask', id: 7, ask: value }), act = (value: object) => ({ type: 'do', action: value }), calls = (operation: string, body: unknown = {}) => ({ type: 'admin.call', requestId: 'page-1', operation, payload: { body } });
const change = (operation: string) => ({ request: { operation: { operation } } });
/** Written by hand from the pages: message, and the views that may send it. */
const MESSAGES: [string, object, string][] = [
    ['evidence', ask(EVIDENCE), 'workbench'], ['locations', ask({ kind: 'tree', request: {} }), 'workbench'], ['an original', ask(ORIGINAL), 'workbench'],
    ['Open settings file', ask({ kind: 'open-agent-file', client: 'codex' }), 'admin'],
    ['Agent setup', ask({ kind: 'agent-setup', operation: 'service.startup', body: {} }), 'admin'],
    ['the open folders', ask({ kind: 'workspace-folders' }), 'admin'],
    ['copy', ask({ kind: 'copy', text: 'a' }), 'workbench admin'], ['save', ask({ kind: 'save', name: 'a.md', text: '' }), 'admin'],
    ['appearance', act({ kind: 'appearance', value: 'dark' }), 'folders workbench admin'], ['preferences', act({ kind: 'preferences', value: {} }), 'workbench'],
    ['an Admin page', act({ kind: 'admin', path: '/admin/manage/folders#add' }), 'folders workbench admin'], ['the Workbench', act({ kind: 'workbench', opening: NAMED }), 'folders admin'],
    ['Show Log', act({ kind: 'setup-log' }), 'workbench admin'],
    ['a check', act({ kind: 'check' }), 'folders workbench admin'], ['a start', act({ kind: 'start' }), 'folders workbench admin'], ['trust', act({ kind: 'trust' }), 'folders workbench admin'],
    ['the extension page', act({ kind: 'update-extension' }), 'admin'], ['a review', act({ kind: 'setup-review' }), 'admin'], ['an approval', act(APPROVAL), 'admin'],
    ['the folder list', calls('catalog.page'), 'folders workbench admin'], ['a folder state', calls('indexes.status'), 'folders admin'], ['progress', calls('indexes.progress'), 'folders workbench admin'],
    ['policy status', calls('catalog.policy_status', { catalog_policy_status: { index_id: 'idx_1' } }), 'folders admin'],
    ['a new group', calls('catalog.preview', { catalog_preview: change('create_group') }), 'workbench admin'], ['a changed group', calls('catalog.apply', { method: { catalog_apply: change('set_group_rules') }, review: 'a' }), 'workbench admin'],
    ['a removed folder', calls('catalog.preview', { catalog_preview: change('remove_index') }), 'admin'], ['its approval', calls('catalog.apply', { method: { catalog_apply: change('remove_index') }, review: 'a' }), 'admin'],
    ['a refresh', calls('jobs.enqueue', { enqueue: { project: 'p', kind: 'index' } }), 'workbench admin'], ['another job', calls('jobs.enqueue', { enqueue: { project: 'p', kind: 'compact' } }), 'admin'],
    ['a stop', calls('service.stop', { lifecycle: { action: 'stop' } }), 'admin'],
];
/** One page of each view, and what it made the window do. */
function pages(state = STATE) {
    const f = fixture(state), surfaces = f.start();
    surfaces.openAdmin('/admin/manage/folders');
    const views = { folders: f.show('airk.folders').webview, workbench: f.show('airk.workbench').webview, admin: f.vscode.panels[0].webview };
    for (const view of Object.values(views)) { view.send({ type: 'ready' }); view.posts.length = 0; }
    const did = () => f.asked.length + f.acted.length + f.admin.length;
    return { f, views, surfaces, passes: (view: keyof typeof views, message: unknown) => { const before = did(); views[view].send(message); return did() > before; } };
}
test('each view may send only what it uses', () => {
    const { views, passes, surfaces } = pages();
    for (const [name, message, allowed] of MESSAGES) {
        for (const view of ['folders', 'workbench', 'admin'] as const) { assert.equal(passes(view, message), allowed.split(' ').includes(view), `${name} from ${view}`); }
    }
    assert.equal(views.folders.posts.some(post => (post as { result?: { refusal?: string } }).result?.refusal === 'admin_ui_invalid_request'), true);
    surfaces.dispose();
});
test('a message with a field that the window uses wrongly, or with one that it does not know, does nothing', async () => {
    const { f, views, passes, surfaces } = pages();
    for (const message of [null, 'run', [], { type: 'exec', command: 'calc' }, { type: 'do' }, { type: 'ask', id: 'x', ask: EVIDENCE }, { ...ask(EVIDENCE), more: 1 }, ask({ ...EVIDENCE, more: 1 }), ask({ kind: 'evidence', request: 'x' }),
        ask({ ...ORIGINAL, path: 'C:\\tool.exe' }), ask({ kind: 'open-original', path: 'C:\\tool.exe', location: null }), ask({ ...ORIGINAL, at: { ...ORIGINAL.at, path: 7 } }), ask({ ...ORIGINAL, shown: { base: {}, locations: {} } }), ask({ kind: 'copy', text: { a: 1 } }),
        act({ kind: 'admin', path: 'https://example.test/admin' }), act({ kind: 'admin', path: '/admin/../x' }), act({ kind: 'appearance', value: 'blue' }), act({ kind: 'preferences', value: 'x' }), act({ kind: 'start', now: true }),
        calls('shell.execute'), { type: 'admin.call' }, { ...calls('catalog.page'), type: 'admin.page' }]) { assert.equal(passes('workbench', message), false, JSON.stringify(message)); }
    for (const message of [ask({ kind: 'open-agent-file', client: 'codex', path: '/other' }), ask({ kind: 'open-agent-file', client: 'other' }), ask({ kind: 'workspace-folders', path: 'C:\\' }),
        act({ ...APPROVAL, review: undefined }), act({ ...APPROVAL, action: 'remove' }), act({ ...APPROVAL, acknowledged: 'yes' }), act({ ...APPROVAL, shortcut: { kind: 'named' } }), act({ ...APPROVAL, shortcut: { kind: 'other' } }),
        act({ kind: 'workbench', opening: { base: { kind: 'workspace', path: 'C:\\' } } }), act({ kind: 'workbench', opening: { ...NAMED, tab: 'find' } })]) { assert.equal(passes('admin', message), false, JSON.stringify(message)); }
    // Whoever waits for an answer gets one, and the log says what happened.
    views.workbench.posts.length = 0;
    views.workbench.send(ask({ kind: 'save', name: 'a', text: '' })); views.workbench.send(calls('service.stop'));
    assert.deepEqual(views.workbench.posts, [{ type: 'answer', id: 7, value: null }, { type: 'admin-result', requestId: 'page-1', result: { refusal: 'admin_ui_invalid_request' } }]);
    assert.equal(f.log.at(-1), 'AIRK workbench: the page sent a message that it may not send.');
    surfaces.dispose();
});
test('Management refuses malformed Agent setup asks and its operations on admin.call', () => {
    const { passes, surfaces } = pages();
    try {
        const question = { kind: 'agent-setup', operation: 'service.startup', body: {} };
        for (const invalid of [
            { ...question, operation: '' },
            { ...question, operation: 7 },
            { ...question, operation: 'a'.repeat(65) },
            { ...question, body: null },
            { ...question, body: [] },
            { ...question, path: '/private' },
            { kind: question.kind, operation: question.operation },
        ]) assert.equal(passes('admin', ask(invalid)), false, JSON.stringify(invalid));
        for (const operation of ['agents.status', 'agents.config', 'agents.preview', 'agents.apply', 'agents.test',
            'service.startup', 'service.startup_set']) {
            assert.equal(passes('admin', calls(operation)), false, operation);
        }
    } finally { surfaces.dispose(); }
});
test('Open original takes only a place that a citation can name', () => {
    const { passes, surfaces } = pages(), sheet = (name: string, row: number) => ({ WorksheetRow: { sheet: name, row } });
    const cell = { kind: 'notebook_cell', cell_id: null, position: 3, local_start_line: 1, local_end_line: 2, original_spans: [] };
    for (const location of [null, { Lines: { start: 1, end: 1 } }, { Lines: { start: 87, end: 89 } }, { Block: { number: 4 } }, { Slide: { number: 2 } }, { TableRow: { table: 1, row: 3 } }, sheet('Payouts', 1_048_576), { Mapped: { region: cell } }]) {
        assert.equal(passes('workbench', ask({ ...ORIGINAL, location })), true, JSON.stringify(location));
    }
    for (const location of [{}, 'Lines', [], undefined, { Lines: { start: 9, end: 2 } }, { Lines: { start: 0, end: 2 } }, { Lines: { start: 1.5, end: 2 } }, { Lines: { start: 1 } }, { Lines: { start: 1, end: 2, more: 3 } }, { Lines: null }, { Lines: { start: 1, end: 2 }, Block: { number: 1 } },
        { Block: { number: 0 } }, { Slide: { number: '2' } }, { TableRow: { table: 0, row: 3 } }, sheet('', 1), sheet(' ', 1), sheet('a\0', 1), sheet('x'.repeat(257), 1), sheet('Payouts', 0), sheet('Payouts', 1_048_577), { Mapped: { region: { kind: 'other' } } }, { Mapped: {} }, { Path: { file: 'C:\\tool.exe' } }]) {
        assert.equal(passes('workbench', ask({ ...ORIGINAL, location })), false, JSON.stringify(location));
    }
    surfaces.dispose();
});
test('native execution is turned on only from a page that says it is off', () => {
    const gated = (gate: 'workspace_untrusted' | 'native_execution_disabled'): ViewState => ({ ...STATE, service: { kind: 'gated', gate, sentence: '', starting: false } }), turnOn = act({ kind: 'enable-native' });
    for (const [state, allowed] of [[STATE, false], [gated('workspace_untrusted'), false], [gated('native_execution_disabled'), true]] as const) {
        const { passes, surfaces } = pages(state);
        for (const view of ['folders', 'workbench', 'admin'] as const) { assert.equal(passes(view, turnOn), allowed, `${view} ${state.service.gate}`); }
        surfaces.dispose();
    }
});

test('the Workbench opens where the user keeps it, and the last question waits for it', async () => {
    const f = fixture(), surfaces = f.start(), source = { path: '/a.rs', name: 'a.rs', line: 1, symbol: 'a', unsaved: false };
    await surfaces.openWorkbench({ kind: 'opening', opening: { tab: 'find' } });
    await surfaces.openWorkbench({ kind: 'source', source });
    // VS Code moves with the view, so its own focus command is the only one that is right.
    assert.deepEqual(f.vscode.executed.map(item => item.command), ['airk.workbench.focus', 'airk.workbench.focus']);
    const first = f.show('airk.workbench');
    first.webview.send({ type: 'ready' });
    assert.deepEqual(first.webview.posts.filter(post => post.type === 'open'), [{ type: 'open', request: { kind: 'source', source } }]);
    // The user moves the view: VS Code disposes it and creates it elsewhere.
    first.disposed.fire();
    const moved = f.show('airk.workbench');
    moved.webview.send({ type: 'ready' });
    assert.deepEqual(types(moved.webview.posts), ['state', 'active'], 'a question is asked once');
    await surfaces.openWorkbench({ kind: 'opening', opening: { tab: 'map' } });
    assert.deepEqual(types(moved.webview.posts), ['state', 'active', 'open']);
    assert.equal(first.webview.posts.length, 3);
    // A covered view stops showing evidence, and access is checked before it shows any again.
    moved.show(false); moved.show(true);
    assert.deepEqual(types(moved.webview.posts).slice(3), ['hidden', 'shown']);
    assert.deepEqual(new Set(f.vscode.executed.map(item => item.command)), new Set(['airk.workbench.focus']));
    surfaces.dispose();
});

test('Admin has one tab, which moves to the page that is asked for', () => {
    const f = fixture(), surfaces = f.start();
    surfaces.openAdmin('/admin/manage/folders');
    const [panel] = f.vscode.panels;
    assert.deepEqual([panel.viewType, panel.title], ['airk.admin', 'AIRK Admin']);
    panel.webview.send({ type: 'ready' });
    surfaces.openAdmin('/admin/help'); surfaces.openAdmin('');
    assert.deepEqual([f.vscode.panels.length, panel.reveals], [1, 2]);
    assert.deepEqual(panel.webview.posts.slice(1), [{ type: 'go', path: '/admin/help' }]);
    surfaces.closeAdmin(); surfaces.openAdmin('/admin/setup');
    assert.equal(f.vscode.panels.length, 2);
    surfaces.dispose();
});

test('a page hears that it was covered and that it is on screen again', () => {
    const f = fixture(), surfaces = f.start(), view = f.show('airk.folders');
    view.webview.send({ type: 'ready' }); view.webview.posts.length = 0;
    view.show(false); view.show(true);
    assert.deepEqual(view.webview.posts, [{ type: 'hidden' }, { type: 'shown' }]);
    surfaces.dispose();
});

test('an updated extension draws the open views again and none of the old listeners stays', async () => {
    const f = fixture(), before = f.start(), view = f.show('airk.workbench');
    before.openAdmin('/admin/manage/folders');
    const [panel] = f.vscode.panels, oldHtml = view.webview.html;
    view.webview.send({ type: 'ready' }); view.webview.send({ type: 'ask', id: 1, ask: { kind: 'evidence', request: {} } });
    before.dispose();
    assert.equal(f.asked[0].signal.aborted, true);
    assert.deepEqual([f.vscode.providers.size, f.vscode.serializers.size, view.webview.received.listeners.size, panel.webview.received.listeners.size], [0, 0, 0, 0]);
    const after = f.start();
    assert.notEqual(view.webview.html, oldHtml, 'a new document, with its own nonce');
    assert.deepEqual([view.webview.received.listeners.size, panel.webview.received.listeners.size, f.vscode.panels.length], [1, 1, 1]);
    after.dispose();
});

test('VS Code restores the Admin tab of the window before', async () => {
    const f = fixture(), surfaces = f.start(), panel = new FakePanel('airk.admin', 'AIRK Admin', 1, {});
    await f.vscode.serializers.get('airk.admin')!.deserializeWebviewPanel(panel, null);
    assert.match(panel.webview.html, /class="view-admin"/);
    surfaces.openAdmin('/admin/help');
    assert.deepEqual([f.vscode.panels.length, panel.reveals], [0, 1]);
    surfaces.dispose();
});
