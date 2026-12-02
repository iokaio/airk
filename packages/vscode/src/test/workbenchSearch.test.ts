// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import * as fs from 'node:fs';
import * as path from 'node:path';
import Module from 'node:module';
import test from 'node:test';

const wire = JSON.parse(fs.readFileSync(path.resolve(__dirname, '../../../../fixtures/wire/workbench_scope_evidence_cases.json'), 'utf8'));
const fixture = wire.cases[0];
const indexIds = fixture.expected.agent_evidence.members.map((member: any) => member.index_id);
const roots = indexIds.map((id: string, at: number) => ({ id, name: at === 0 ? 'Exporter' : 'Importer', root: at === 0 ? path.resolve('/workspace/exporter') : path.resolve('/workspace/importer') }));
function combinedPayload() {
    const expected = fixture.expected;
    return {
        schema: 'airk.combined-read/1', partial: false, truncated: false, agent_evidence: expected.agent_evidence,
        operation: 'find_code', request: { query: 'settlement date', limit: 2 },
        members: fixture.input.native_member_results.map((result: unknown) => ({ result })),
        publications: expected.publications, publication_vector: { members: expected.publications.map((publication: unknown) => publication) },
    };
}

class Disposable { constructor(private readonly action: () => void = () => {}) {} dispose() { this.action(); } }
class Emitter<T> { readonly listeners = new Set<(value: T) => void>(); event = (listener: (value: T) => void) => { this.listeners.add(listener); return new Disposable(() => this.listeners.delete(listener)); }; fire(value: T) { for (const listener of [...this.listeners]) listener(value); } }
function loadWithVscode(stub: any) {
    const loader = Module as unknown as { _load: (name: string, ...args: any[]) => any };
    const original = loader._load;
    loader._load = function (name: string, ...args: any[]) { return name === 'vscode' ? stub : original.call(this, name, ...args); };
    try {
        delete require.cache[require.resolve('../workbench/index')];
        delete require.cache[require.resolve('../workbench/panel')];
        return { api: require('../workbench/index'), panelApi: require('../workbench/panel') };
    } finally { loader._load = original; }
}
function vscodeFixture() {
    const commands = new Map<string, (...args: any[]) => any>(), posted: any[] = [], invocations: string[][] = [];
    const signals: AbortSignal[] = [];
    let receive: ((value: unknown) => void) | undefined;
    const panels: any[] = [];
    const workspaceRoot = path.resolve('/workspace');
    const panel = () => ({ webview: { html: '', postMessage: async (value: unknown) => { posted.push(structuredClone(value)); return true; }, onDidReceiveMessage: (listener: (value: unknown) => void) => { receive = listener; return new Disposable(); } },
        onDidDispose: () => new Disposable(), reveal: () => {}, dispose: () => {} });
    const uri = (fsPath: string) => ({ fsPath, scheme: 'file', toString: () => 'file:' + fsPath.replaceAll('\\', '/') });
    const stub = {
        FileType: { Directory: 2, SymbolicLink: 64 },
        Disposable: class { static from(...items: any[]) { return { dispose: () => items.forEach(item => item.dispose?.()) }; } },
        EventEmitter: Emitter, ViewColumn: { Active: 1 }, Range: class { constructor(readonly start: number, readonly startCharacter: number, readonly end: number, readonly endCharacter: number) {} },
        Uri: { file: uri, joinPath: (base: any, ...parts: string[]) => uri(path.join(base.fsPath, ...parts)) },
        window: { activeTextEditor: { selection: {}, document: { getText: () => 'settlement date' } },
            createWebviewPanel: () => { const value = panel(); panels.push(value); return value; },
            showTextDocument: async (target: any, options: any) => { posted.push({ opened: target, options }); return { document: { uri: target } }; } },
        workspace: { workspaceFolders: [{ uri: uri(workspaceRoot), name: 'workspace' }], fs: { readDirectory: async () => [['contracts', 2], ['exporter', 2], ['importer', 2], ['payments', 2]] }, textDocuments: [{ uri: uri('/workspace/exporter/src/csv.rs'), isDirty: true }] },
        commands: { registerCommand: (name: string, action: (...args: any[]) => any) => { commands.set(name, action); return new Disposable(); },
            executeCommand: async (name: string, ...args: any[]) => { posted.push({ command: name, args }); } },
    };
    const session = { closed: false, invoke: async (argv: string[], options: { signal?: AbortSignal } = {}) => {
        invocations.push([...argv]); if (options.signal) signals.push(options.signal);
        return { exitCode: 0, class: 'success', stdout: JSON.stringify({ content: [{ type: 'text', text: JSON.stringify(combinedPayload()) }] }), stderr: '' };
    } };
    const choices = { indexes: roots.map((root: { id: string; name: string; root: string }) => ({ id: root.id, name: root.name, tombstone: false, backing: { root: root.root } })) };
    const host = { windowScope: { loadChoices: async () => {}, readIndexSets: async () => {}, searchScopeChoices: () => ({ ...choices, indexSets: Object.fromEntries(roots.map((root: { id: string }) => [root.id, ['prj_' + root.id.slice(-32)]])) }) } };
    const context = { extensionUri: uri('/extension'), subscriptions: [] };
    return { stub, commands, posted, panels, invocations, signals, session, host, context, send: (value: unknown) => receive?.(value) };
}

test('Workbench 2 commands open the editor panel and carry the selected query through one read only', async () => {
    const f = vscodeFixture(), { api } = loadWithVscode(f.stub);
    const output: string[] = [];
    const owned = api.registerWorkbenchVscode(f.context, f.host, f.session, { appendLine: (line: string) => output.push(line) });
    assert.deepEqual([...f.commands.keys()], ['airk.workbench2.open', 'airk.workbench2.searchSelection']);
    await f.commands.get('airk.workbench2.open')!(); assert.equal(f.panels.length, 1); assert.equal(f.invocations.length, 0);
    await f.commands.get('airk.workbench2.searchSelection')!();
    assert.equal(f.panels.length, 1, 'the editor panel is a singleton'); assert.equal(f.invocations.length, 1);
    assert.deepEqual(f.invocations[0].slice(0, 4), ['tools', 'call', 'airk_find_code', '--args']);
    assert.ok(f.invocations[0].includes('--index')); assert.ok(!JSON.stringify(f.invocations).match(/workbench open|agent|claude|codex|copilot/i), 'search starts no agent process');
    const state = f.posted.filter(value => value?.type === 'state').at(-1).state;
    assert.equal(state.query, 'settlement date'); assert.deepEqual(state.results.map((row: any) => row.relative), ['src/probe.rs', 'src/probe.rs']);
    assert.ok(state.missing.some((row: any) => row.name === 'payments'), 'unindexed fixture child remains explicit');
    owned.dispose();
});

test('the editor panel preserves query around local indexing and local context/pin actions', async () => {
    const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub); const opened: string[] = [];
    const panel = new panelApi.WorkbenchSearchPanel(f.context, { session: f.session, host: f.host, output: { appendLine: () => {} }, openIndexing: async (root: string) => { opened.push(root); } });
    await panel.open('settlement date'); const first = panel.snapshot().results[0];
    const payments = panel.snapshot().missing.find((item: { name: string }) => item.name === 'payments')!;
    f.send({ type: 'context', id: first.id }); f.send({ type: 'pin', id: first.id }); f.send({ type: 'index', root: payments.root });
    await new Promise(resolve => setImmediate(resolve));
    const state = panel.snapshot(); assert.equal(state.query, 'settlement date'); assert.deepEqual(state.context, [first.id]); assert.deepEqual(state.pinned, [first.id]); assert.deepEqual(opened, [payments.root]);
    f.send({ type: 'index', root: '/workspace/not-missing' });
    f.send({ type: 'index', root: '/workspace/payments\u0007' });
    await new Promise(resolve => setImmediate(resolve));
    assert.deepEqual(opened, [payments.root], 'unknown and control-bearing roots never reach the indexing owner');
    assert.match(panel.snapshot().error ?? '', /current missing-index|invalid|byte limit/i);
    panel.dispose();
});

test('opening a result keeps the dirty editor and the webview uses strict accessible VS Code styling', async () => {
    const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub), { workbenchHtml } = require('../workbench/webview');
    const output: string[] = [];
    const panel = new panelApi.WorkbenchSearchPanel(f.context, { session: f.session, host: f.host, output: { appendLine: (line: string) => output.push(line) } });
    await panel.open('settlement date'); const first = panel.snapshot().results[0];
    const target = path.resolve(first.root, ...first.relative.split('/'));
    f.stub.workspace.textDocuments = [{ uri: f.stub.Uri.file(target), isDirty: true }];
    await panel.openResult(first.id);
    const opened = f.posted.find(value => value?.options?.selection);
    assert.ok(opened, 'the cited line is selected in the existing editor');
    assert.equal(opened.opened.fsPath, target, 'the already-open dirty editor identity is retained');
    assert.match(output.at(-1) ?? '', /unsaved editor content retained/);
    const html = workbenchHtml('fixture-nonce'); assert.match(html, /script-src 'nonce-fixture-nonce'/); assert.match(html, /connect-src 'none'/); assert.match(html, /forced-colors:active/);
    assert.match(html, /focus-visible/); assert.match(html, /button\[data-action\].*\.focus\(\)/s); assert.match(html, /@media\(max-width:620px\)/);
    panel.dispose();
});

test('result opening refuses traversal and rejects source or workspace escapes', async () => {
    const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub);
    const panel = new panelApi.WorkbenchSearchPanel(f.context, { session: f.session, host: f.host, output: { appendLine: () => {} } });
    await panel.open('settlement date');
    const internal = panel as unknown as { state: any };
    const first = panel.snapshot().results[0];
    for (const relative of ['../secret.rs', '/absolute.rs', 'src\\\\secret.rs', 'src//secret.rs', 'src/./secret.rs', 'C:\\\\secret.rs', 'src/\u0007secret.rs']) {
        internal.state = { ...panel.snapshot(), results: [{ ...first, relative }] };
        await assert.rejects(panel.openResult(first.id), /canonical indexed-relative path|escapes its/);
    }
    internal.state = { ...panel.snapshot(), results: [{ ...first, root: '/outside', relative: 'src/csv.rs' }] };
    await assert.rejects(panel.openResult(first.id), /not open in this workspace|escapes its workspace/);
    panel.dispose();
});

test('a whole indexed workspace is not reported as missing and dot metadata folders are ignored', async () => {
    const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub);
    const workspaceRoot = f.stub.workspace.workspaceFolders[0].uri.fsPath;
    f.stub.workspace.fs.readDirectory = async () => [['.git', 2], ['.airk', 2], ['exporter', 2], ['payments', 2]];
    f.host.windowScope.searchScopeChoices = () => ({ indexes: [{ id: roots[0].id, name: 'Workspace', tombstone: false, backing: { root: workspaceRoot } }],
        indexSets: { [roots[0].id]: ['prj_' + roots[0].id.slice(-32)] } });
    const panel = new panelApi.WorkbenchSearchPanel(f.context, { session: f.session, host: f.host, output: { appendLine: () => {} } });
    const scope = await panel.workspaceIndexes();
    assert.equal(scope.missing.length, 0);
    panel.dispose();
});

test('superseding and disposing searches abort admitted helper reads', async () => {
    const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub);
    let calls = 0;
    const aborted: AbortSignal[] = [];
    f.session.invoke = async (argv: string[], options: { signal?: AbortSignal } = {}) => {
        calls++;
        if (calls === 1 || calls === 3) {
            await new Promise((resolve, reject) => {
                options.signal?.addEventListener('abort', () => { aborted.push(options.signal!); reject(new Error('aborted')); }, { once: true });
            });
        }
        return { exitCode: 0, class: 'success', stdout: JSON.stringify({ content: [{ type: 'text', text: JSON.stringify(combinedPayload()) }] }), stderr: '' };
    };
    const panel = new panelApi.WorkbenchSearchPanel(f.context, { session: f.session, host: f.host, output: { appendLine: () => {} } });
    const first = panel.search('first'); await new Promise(resolve => setImmediate(resolve));
    await panel.search('second'); await Promise.allSettled([first]);
    assert.equal(aborted.length, 1, 'the superseded read was aborted');
    const pending = panel.search('third'); await new Promise(resolve => setImmediate(resolve));
    panel.dispose(); await Promise.allSettled([pending]);
    assert.equal(aborted.length, 2, 'dispose aborts the admitted read');
});

test('combined 1A partial and missing coverage remains visible from the fixture', () => {
    const loader = Module as unknown as { _load: (name: string, ...args: any[]) => any };
    const original = loader._load; loader._load = function (name: string, ...args: any[]) { return name === 'vscode' ? {} : original.call(this, name, ...args); };
    let model: typeof import('../workbench/model'); try { model = require('../workbench/model'); } finally { loader._load = original; }
    const unavailable = wire.cases[2], expected = unavailable.expected.agent_evidence;
    const payload = { ...unavailable.expected, agent_evidence: expected, members: unavailable.input.native_member_results.map((result: unknown) => ({ result })), request: { query: 'settlement date' } };
    const state = model.projectSearch(payload, roots.concat([{ id: expected.members[2].index_id, name: 'Missing member', root: '/workspace/payments' }]), [{ root: '/workspace/payments', name: 'payments' }]);
    assert.equal(state.partial, true); assert.deepEqual(state.coverage.map(row => row.coverage), ['complete', 'complete', 'unavailable']); assert.equal(state.missing[0].name, 'payments');
    const incomplete = model.projectSearch({ ...combinedPayload(), agent_evidence: { ...fixture.expected.agent_evidence, continuation: { state: 'unavailable', reason: 'incomplete_member_coverage' } } }, roots, []);
    assert.equal(incomplete.partial, true, 'non-complete continuation is partial even when member coverage is complete');
});