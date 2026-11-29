// SPDX-License-Identifier: Apache-2.0
// Step 5.2 in the Workbench: the actual host turns the four agent facts into session turns, sends them
// through the evidence client like every other read, keeps the complete reply, and refuses a late reply
// after the window authority changed. Expected requests and replies are written out here. The evidence
// client is a recording fake: this proves request shape and turn handling, not a live service.
import { strict as assert } from 'node:assert';
import Module from 'node:module';
import { test } from 'node:test';
import type { LaunchSpec } from '../model';
import { agentFactViewOfTurn, AGENT_REQUEST_SCHEMA } from '../agentFacts';
import { EvidenceFailure } from '../explorerEvidence';
import { explorerError } from '../explorerErrors';
import type { Value, WorkbenchSession } from '../workbenchContracts';
import { renderExport } from '../workbenchRender';

const A = 'aa'.repeat(32);
/** The reads a test sent, without the status read that choosing a project makes. */
const sent = (client: { requests: { tool: string; args: Value; options?: Value }[] }) => client.requests.filter(entry => entry.tool !== 'airk_status');
const tick = () => new Promise<void>(resolve => setImmediate(resolve));
function deferred<T>() { let resolve!: (value: T) => void; const promise = new Promise<T>(done => { resolve = done; }); return { promise, resolve }; }
class Emitter<T> {
    readonly listeners = new Set<(event: T) => unknown>();
    readonly event = (listener: (event: T) => unknown) => { this.listeners.add(listener); return { dispose: () => this.listeners.delete(listener) }; };
    fire(event: T): void { for (const listener of this.listeners) { listener(event); } }
    dispose(): void { this.listeners.clear(); }
}
const testsReply = { schema: 'airk.agent.tests/1', target: { path: 'src/App/Widget.cs', symbol: 'Widget' }, role: 'source', language: 'csharp', catalog_entry: 'dotnet', symbols: ['Widget'],
    links: [{ path: 'tests/WidgetTests.cs', evidence: 'reference', confidence: 'high', uses: ['Widget'], tests: ['Widget_renders'] }], more_links: 4, commands: [], examined: 9, examination_truncated: false };
const sessionsOutcome = { ok: true, argv: ['agents', 'sessions', '--output', 'json'], class: 'success', exitCode: 0,
    result: { schema: 1, cleared: 0, sessions: [{ key: { client: 'claude-code', session: 's-1' }, cwd: 'D:/src/app', last_event: 1700000000, working_state: true, supplied: ['map'] }] } };

function fixture() {
    let trusted = true, scopeIdentity: string | undefined, scopeGeneration = 0;
    const specs: LaunchSpec[] = [{ command: '/fixture/airk', root: '/fixture/a', dataDir: '/fixture/data-a', collection: 'fixture', name: 'A', service: { installDir: '/fixture/runtime', project: A } }];
    const scopeChanged = new Emitter<void>(), changed = new Emitter<void>(), configuration = new Emitter<{ affectsConfiguration(key: string): boolean }>();
    const created: FakeClient[] = [], sessionReads: string[] = [];
    let response: (tool: string) => Promise<{ payload: Value }> = async () => ({ payload: {} });
    const store = { list: async (): Promise<WorkbenchSession[]> => [], remove: async () => undefined, save: async (session: WorkbenchSession) => { session.revision++; }, findShortcut: async () => undefined };
    class FakeClient {
        readonly requests: { tool: string; args: Value; options?: Value }[] = [];
        constructor(readonly spec: LaunchSpec) { created.push(this); }
        call(tool: string, args: Value = {}, options?: Value) { this.requests.push({ tool, args: structuredClone(args), ...(options ? { options: { ...options } } : {}) }); return response(tool); }
        cancel(): void { /* nothing is queued */ }
        dispose(): void { /* nothing is held */ }
    }
    const stub = { env: { clipboard: { writeText: async () => undefined } }, EventEmitter: Emitter, ViewColumn: { Active: 1 },
        workspace: { getConfiguration: () => ({ get: (_key: string, fallback: unknown) => fallback, inspect: () => ({ globalValue: true }) }), onDidChangeConfiguration: configuration.event, fs: { writeFile: async () => undefined } },
        window: { showWarningMessage: async () => undefined, showSaveDialog: async () => undefined }, commands: { executeCommand: async () => undefined },
        Uri: { file: (fsPath: string) => ({ fsPath }), joinPath: (base: { fsPath: string }, ...parts: string[]) => ({ fsPath: [base.fsPath, ...parts].join('/') }) } };
    const loader = Module as unknown as { _load: (name: string, ...args: unknown[]) => unknown }, original = loader._load;
    loader._load = function (this: unknown, name: string, ...args: unknown[]) {
        if (name === 'vscode') { return stub; }
        if (name === './explorerEvidence') { return { ...(original.call(this, name, ...args) as object), EvidenceClient: FakeClient }; }
        if (name === './explorerWorkspaceIO') { return { openSource: async () => ({ message: 'opened' }), saveStudioInWorkspace: async () => ({ saved: false }) }; }
        return original.call(this, name, ...args);
    };
    let WorkbenchView: typeof import('../workbenchView').WorkbenchView;
    try { delete require.cache[require.resolve('../workbenchView')]; ({ WorkbenchView } = require('../workbenchView')); } finally { loader._load = original; }
    const host = { trusted: () => trusted, specs: () => specs, activeProject: () => undefined, onDidChangeSpecs: changed.event, version: '1.8.209',
        windowScope: { identity: () => scopeIdentity, get generation() { return scopeGeneration; }, onDidChange: scopeChanged.event, searchScopeChoices: () => undefined },
        agentSessions: async () => { sessionReads.push('read'); return structuredClone(sessionsOutcome); } };
    const provider = new WorkbenchView({ globalStorageUri: { fsPath: '/unused' }, extensionUri: { fsPath: '/fixture/extension' } } as never, host as never);
    const state = provider as unknown as { sessions: typeof store; session?: WorkbenchSession; notice?: string; saveQueue: Promise<void>; select(id: string): Promise<void>; message(value: unknown): Promise<void> };
    state.sessions = store;
    return { provider, state, created, sessionReads, respond: (handler: typeof response) => { response = handler; },
        scope: (identity: string | undefined) => { scopeIdentity = identity; scopeGeneration++; scopeChanged.fire(); }, trust: (value: boolean) => { trusted = value; changed.fire(); } };
}

test('an agent fact becomes a turn with its exact request, the complete reply and a view stating the cut', async () => {
    const f = fixture();
    try {
        await f.state.select(A); await tick(); f.respond(async () => ({ payload: structuredClone(testsReply) }));
        await f.state.message({ type: 'agentFact', read: 'tests', path: 'src/App/Widget.cs', symbol: 'Widget' }); await f.state.saveQueue;
        assert.deepEqual(sent(f.created[0]), [{ tool: 'airk_covering_tests', args: { path: 'src/App/Widget.cs', symbol: 'Widget' }, options: { timeout: 125000 } }]);
        const turn = f.state.session!.turns.at(-1)!;
        assert.equal(turn.input, 'Covering tests · src/App/Widget.cs · Widget');
        assert.deepEqual(turn.request, { schema: AGENT_REQUEST_SCHEMA, read: 'tests', tool: 'airk_covering_tests', arguments: { path: 'src/App/Widget.cs', symbol: 'Widget' } });
        assert.deepEqual(turn.envelope, testsReply, 'the complete native reply is the turn envelope');
        const view = agentFactViewOfTurn(turn.request, turn.envelope);
        assert.deepEqual(view?.cuts, ['4 further test files also link to this target and are not listed.']);
        const exported = JSON.parse(renderExport(f.state.session!, 'json', turn.id));
        assert.deepEqual(exported.turns[0].envelope, testsReply); assert.deepEqual(exported.turns[0].request, turn.request);
        const text = renderExport(f.state.session!, 'markdown', turn.id);
        assert.match(text, /Cut: 4 further test files also link to this target and are not listed\./); assert.match(text, /"more_links": 4/);
        // Related code and the map send their own tools with only the fields given.
        f.respond(async tool => ({ payload: { tag: tool } }));
        await f.state.message({ type: 'agentFact', read: 'related', change: 'Make Widget refresh', purpose: 'trace', detail: true });
        await f.state.message({ type: 'agentFact', read: 'map', focus: 'testing' });
        assert.deepEqual(sent(f.created[0]).slice(1).map(entry => [entry.tool, entry.args]), [
            ['airk_related_code', { change: 'Make Widget refresh', purpose: 'trace', detail: true }], ['airk_session_map', { focus: 'testing' }]]);
        assert.equal(f.state.session!.turns.at(-2)!.input, 'Call path · Make Widget refresh');
        assert.equal(f.state.session!.turns.at(-1)!.input, 'Session map · testing');
    } finally { f.provider.dispose(); }
});

test('read again sends the recorded request; a tampered saved request is refused before any call', async () => {
    const f = fixture();
    try {
        await f.state.select(A); await tick(); f.respond(async () => ({ payload: structuredClone(testsReply) }));
        await f.state.message({ type: 'agentFact', read: 'related', path: 'src/App/Widget.cs', symbol: 'Widget.Render' }); await f.state.saveQueue;
        const turn = f.state.session!.turns.at(-1)!;
        await f.state.message({ type: 'rerun', turn: turn.id });
        assert.deepEqual(sent(f.created[0]).map(entry => [entry.tool, entry.args]), [['airk_related_code', { target: 'Widget.Render' }], ['airk_related_code', { target: 'Widget.Render' }]]);
        assert.equal(sent(f.created[0]).some(entry => entry.tool === 'airk_parse'), false, 'a re-read never turns into a parse');
        const tampered = f.state.session!.turns.at(-1)!;
        (tampered.request as Value).tool = 'airk_search';
        await assert.rejects(f.state.message({ type: 'rerun', turn: tampered.id }), /cannot be sent again/);
        assert.equal(sent(f.created[0]).length, 2);
    } finally { f.provider.dispose(); }
});

test('tracked sessions are one read of airkctl agents sessions with the complete outcome as the reply, and no tool call', async () => {
    const f = fixture();
    try {
        await f.state.select(A); await tick();
        await f.state.message({ type: 'agentFact', read: 'sessions' }); await f.state.saveQueue;
        assert.deepEqual(f.sessionReads, ['read']); assert.equal(sent(f.created[0]).length, 0);
        const turn = f.state.session!.turns.at(-1)!;
        assert.deepEqual(turn.request, { schema: AGENT_REQUEST_SCHEMA, read: 'sessions', argv: ['agents', 'sessions', '--output', 'json'] });
        assert.deepEqual(turn.envelope, sessionsOutcome);
        assert.equal(agentFactViewOfTurn(turn.request, turn.envelope)?.headline, '1 tracked session');
        await f.state.message({ type: 'rerun', turn: turn.id });
        assert.deepEqual(f.sessionReads, ['read', 'read']);
    } finally { f.provider.dispose(); }
});

test('a refused read keeps the native refusal; an invalid input adds no turn; a late reply never crosses the window authority fence', async () => {
    const f = fixture();
    try {
        await f.state.select(A); await tick();
        const refusal = { content: [{ type: 'text', text: '{"error":{"code":"scope_refused","message":"Outside the scope."}}' }], isError: true };
        f.respond(async () => { throw new EvidenceFailure(explorerError('scope_refused'), refusal); });
        await f.state.message({ type: 'agentFact', read: 'tests', path: 'src/App/Widget.cs' }); await f.state.saveQueue;
        const refused = f.state.session!.turns.at(-1)!;
        assert.deepEqual(refused.nativeFailure, refusal); assert.equal(refused.envelope, undefined); assert.match(refused.error!, /./);
        const before = f.state.session!.turns.length;
        await f.state.message({ type: 'agentFact', read: 'tests' });
        assert.equal(f.state.session!.turns.length, before, 'a request the native tool would refuse is never sent or recorded');
        assert.match(f.state.notice ?? '', /Choose an indexed source file/);
        const held = deferred<{ payload: Value }>();
        f.respond(() => held.promise);
        const reading = f.state.message({ type: 'agentFact', read: 'map', focus: 'full' }); await tick();
        f.scope('replacement-window-grant');
        held.resolve({ payload: { schema: 'airk.agent.map/1', text: 'late-private-original' } });
        await reading;
        assert.ok(!f.state.session!.turns.some(turn => JSON.stringify(turn.envelope ?? {}).includes('late-private-original')));
    } finally { f.provider.dispose(); }
});
