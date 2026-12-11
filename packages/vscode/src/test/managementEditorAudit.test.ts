// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import Module from 'node:module';
import test from 'node:test';
import type { ExtensionContext } from 'vscode';
import type { Airkctl } from '../airkctl';
import type { AirkctlExplorerHost } from '../airkctl/features/explorerHost';
import { resultSignals, type ManagementMessage, type ManagementScreen, type ManagementState, type NativeObservation } from '../management/contracts';

const index = 'idx_' + '11'.repeat(16), project = 'prj_' + '22'.repeat(16);
const session = '45'.repeat(16), otherSession = '54'.repeat(16), review = '65'.repeat(16);
const scope = { scope_identity: '33'.repeat(32), window_scope_selection: {
    namespace: '44'.repeat(16), expected_catalog_revision: 7, index_ids: [index], project_ids: [project],
} };
const signal = () => ({ dispose() {} });
const folder = { kind: 'index' as const, id: index, name: 'Coastal Atlas', folder: 'C:/fictional/coastal-atlas', selected: true };

let windowApi: Record<string, unknown>;
const vscode = {
    get window() { return windowApi; },
    workspace: { isTrusted: true, workspaceFolders: [], getConfiguration: () => ({ get: () => undefined, inspect: () => undefined }), onDidChangeConfiguration: signal },
    Uri: { joinPath() {} },
    ViewColumn: { Active: 1 },
    Disposable: { from: (...items: ReturnType<typeof signal>[]) => ({ dispose: () => items.forEach(item => item.dispose()) }) },
};
const loader = Module as unknown as { _load(name: string, ...args: unknown[]): unknown };
const original = loader._load;
loader._load = function (name, ...args) { return name === 'vscode' ? vscode : original.call(this, name, ...args); };
let Controller: typeof import('../management/panel').ManagementController;
try { ({ ManagementController: Controller } = require('../management/panel')); }
finally { loader._load = original; }

function fixture(folders = [folder]) {
    const indexIds = folders.map(choice => choice.id);
    const observedScope = { ...scope, window_scope_selection: { ...scope.window_scope_selection, index_ids: indexIds } };
    let handler: (message: unknown) => void = () => assert.fail('No Management message listener');
    let warningChoice: string | undefined, pick: string | Error | undefined;
    let browserFailure = '';
    let admitted = true;
    let notice: { message: string; label: string; select(choice?: string): void } | undefined;
    let state: ManagementState | undefined;
    let reveals = 0;
    const confirmations: { text: string; detail: string; label: string }[] = [];
    const calls: string[][] = [];
    const diagnostics: string[] = [];
    const webview = { onDidReceiveMessage: (listen: typeof handler) => { handler = listen; return signal(); },
        postMessage: (message: { state: ManagementState }) => { state = message.state; return Promise.resolve(true); } };
    windowApi = {
        createWebviewPanel: () => ({ webview, onDidChangeViewState: signal, onDidDispose: signal, dispose() {}, reveal: () => reveals++ }),
        showWarningMessage: async (text: string, { detail }: { detail: string }, label: string) => {
            confirmations.push({ text, detail, label }); return warningChoice;
        },
        showErrorMessage: (message: string, label: string) => new Promise(resolve => { notice = { message, label, select: resolve }; }),
        showInformationMessage: async () => 'Open browser Workbench',
        showQuickPick: async () => { if (pick instanceof Error) throw pick; return pick; },
        createOutputChannel: () => ({ appendLine: (line: string) => diagnostics.push(line), dispose() {} }),
    };
    const host = {
        trusted: () => true, windowScope: {
            identity: () => admitted ? scope.scope_identity : undefined,
            managementSelection: () => observedScope.window_scope_selection, retryScope: () => admitted ? observedScope : undefined,
            searchScopeSummary: () => ({ label: folder.name, automatic: !admitted }), onDidChange: signal,
            searchScopeChoices: () => ({ indexes: folders.map(choice => ({ id: choice.id, name: choice.name, backing: { root: choice.folder } })),
                selectedIndexIds: indexIds, selectedProjectIds: [project], projects: [] }),
        },
    };
    const airkctl = { state: { kind: 'ready' }, onDidChangeState: signal,
        session: { hello: { serviceInstance: 'fictional' }, close() {} },
        async oneShotJson(argv: string[]) {
            calls.push(argv);
            assert.equal(argv[0], 'agents');
            return { index_id: index, plan: { session_id: session, event_count: 1 }, review };
        },
        async openAdmin() { throw Error(browserFailure); },
    };
    const controller = new Controller({ subscriptions: [] } as unknown as ExtensionContext, host as unknown as AirkctlExplorerHost,
        airkctl as unknown as Airkctl, async () => {});
    const testHost = controller as unknown as {
        receive(message: ManagementMessage): Promise<void>;
        recordObservation(observation: NativeObservation): void;
        native: { read(screen: ManagementScreen): Promise<unknown> };
    };
    testHost.native.read = async () => ({ observations: [], workspaceChoices: [], workspaceFolders: [] });
    return {
        controller, testHost, confirmations, calls, diagnostics, observedScope, onMessage: (input: unknown) => handler(input),
        notice: () => notice, state: () => state, reveals: () => reveals,
        chooseWarning: (value: string) => { warningChoice = value; },
        chooseRecipe: (value: typeof pick) => { pick = value; }, browserError: (error: string) => { browserFailure = error; },
        setAdmitted: (value: boolean) => { admitted = value; },
    };
}

function observed(operation: string, input: unknown, output: unknown): NativeObservation {
    return { id: operation, screen: 'agents', operation, input, output, httpStatus: null, ok: true, retryable: false,
        capturedAt: '', signals: resultSignals(output) };
}

test('Activity removal confirmation names the scoped saved session and folder before writing', async () => {
    const f = fixture();
    try {
        await f.controller.open('agents');
        f.testHost.recordObservation(observed('agents.sessions', { index, selection: scope }, {
            schema: 'airk.workbench.trail-sessions/1', index_id: index, sessions: [otherSession, session], next_after: null,
        }));
        const time = Date.UTC(2026, 11, 9, 14, 0, 0);
        f.testHost.recordObservation(observed('trail_query', { selection: scope, request: { arguments: { session, recording_index: index, limit: 1 } } }, {
            structuredContent: { schema: 'airk.workbench.trail-query/1', result: { index_id: index, session_id: session,
                events: [{ row: { observed_at_ms: time, witness: { client: 'codex' } } }] } },
        }));
        await f.testHost.receive({ type: 'agent-sessions', index, session });
        const expected = ['agents', 'sessions', '--index', index, '--clear', '--session', session];
        assert.deepEqual(f.calls, [expected]);
        await f.testHost.receive({ type: 'agent-sessions', index, session: otherSession, review });
        assert.equal(f.confirmations.length, 0);
        assert.deepEqual(f.calls, [expected]);

        await f.testHost.receive({ type: 'agent-sessions', index, session, review });
        assert.deepEqual(f.confirmations.at(-1), { text: 'Remove 1 saved activity event?',
            detail: 'Session: Codex · ' + new Date(time).toLocaleString() + '\nFolder: Coastal Atlas',
            label: 'Remove reviewed activity' });
        assert.deepEqual(f.calls, [expected], 'Cancel makes no native removal call');

        f.chooseWarning('Remove reviewed activity');
        await f.testHost.receive({ type: 'agent-sessions', index, session, review });
        assert.deepEqual(f.calls, [expected, [...expected, '--review', review]]);
    } finally { f.controller.dispose(); }
});

test('activity removal disambiguates duplicate folder names and numbers a session with no observed client', async () => {
    const f = fixture([{ ...folder, folder: 'C:/fictional/North/Coastal Atlas' },
        { ...folder, id: 'idx_' + '88'.repeat(16), folder: 'C:/fictional/South/Coastal Atlas' }]);
    try {
        await f.controller.open('agents');
        f.testHost.recordObservation(observed('agents.sessions', { index, selection: f.observedScope }, {
            schema: 'airk.workbench.trail-sessions/1', index_id: index, sessions: [session], next_after: null,
        }));
        await f.testHost.receive({ type: 'agent-sessions', index, session });
        await f.testHost.receive({ type: 'agent-sessions', index, session, review });
        assert.equal(f.confirmations.at(-1)?.detail, 'Session: Saved session 1\nFolder: Coastal Atlas (North)');
        assert.equal(f.calls.length, 1);
    } finally { f.controller.dispose(); }
});

test('invalid and oversized messages offer to reopen the same editor without dispatching them', async () => {
    const f = fixture();
    try {
        await f.controller.open('records');
        f.onMessage({ type: 'private-unsupported-action' });
        const invalid = f.notice()!;
        assert.match(invalid.message, /Reopen Management and try the action again/);
        assert.equal(invalid.label, 'Reopen Management');
        assert.doesNotMatch(invalid.message, /private-unsupported-action/);
        invalid.select(invalid.label);
        await new Promise<void>(resolve => setImmediate(resolve));
        assert.equal(f.reveals(), 1);
        assert.equal(f.state()?.screen, 'records');

        f.onMessage({ v: 1, type: 'admin.call', epoch: 1, requestId: 'oversized', operation: 'catalog.page',
            payload: { body: 'é'.repeat(33 * 1024) } });
        assert.match(f.notice()!.message, /64 KiB request limit/);
        f.notice()!.select();
        f.onMessage({ type: 'save', selected: Array(257).fill('row') });
        assert.match(f.notice()!.message, /256 results per export/);
        f.notice()!.select();
        assert.deepEqual(f.calls, []);
        assert.deepEqual(f.diagnostics, ['Management request: Invalid request', 'Management request: Size limit exceeded',
            'Management request: Size limit exceeded']);
    } finally { f.controller.dispose(); }
});

test('saved recipe recovery routes scope, picker and browser failures and keeps private diagnostics out of the notice', async () => {
    const f = fixture();
    try {
        await f.controller.open('records');
        f.setAdmitted(false);
        await f.testHost.receive({ type: 'recipes' });
        assert.equal(f.notice()!.label, 'Open Workspaces');
        f.notice()!.select('Open Workspaces');
        await new Promise<void>(resolve => setImmediate(resolve));
        assert.equal(f.state()?.screen, 'workspace');

        await f.controller.open('records');
        f.setAdmitted(true);
        f.chooseRecipe(new Error('fixture picker diagnostic'));
        await f.testHost.receive({ type: 'recipes' });
        assert.equal(f.notice()!.label, 'Open Record settings');
        assert.doesNotMatch(f.notice()!.message, /fixture picker diagnostic/);
        f.notice()!.select();
        assert.ok(f.diagnostics.some(line => line.includes('fixture picker diagnostic')));

        f.chooseRecipe('Import saved searches and guides');
        f.browserError('fixture connection diagnostic with native path');
        await f.testHost.receive({ type: 'recipes' });
        assert.equal(f.notice()!.label, 'Open Service and recovery');
        assert.match(f.notice()!.message, /Check the service connection before trying the import again/);
        assert.doesNotMatch(f.notice()!.message, /native path/);
        f.notice()!.select('Open Service and recovery');
        await new Promise<void>(resolve => setImmediate(resolve));
        assert.equal(f.state()?.screen, 'service');
        assert.ok(f.diagnostics.some(line => line.includes('fixture connection diagnostic')));
    } finally { f.controller.dispose(); }
});
