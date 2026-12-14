// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import Module from 'node:module';
import test, { type TestContext } from 'node:test';
import type { Airkctl } from '../airkctl';
import { runAgentCommand } from '../airkctl/agents/management';
import type { AirkctlExplorerHost } from '../airkctl/features/explorerHost';
import type { CopilotRegistration, ManagementMessage, ManagementState } from '../management/contracts';

const subscription = () => ({ dispose() {} });
const vscode = {
    window: {}, Uri: {}, ViewColumn: {},
    workspace: {
        isTrusted: true, workspaceFolders: [] as { uri: { scheme: string; fsPath: string } }[], onDidChangeConfiguration: subscription,
        getConfiguration: () => ({ inspect: () => undefined, get: () => undefined }),
    },
    Disposable: { from: (...items: ReturnType<typeof subscription>[]) => ({
        dispose: () => items.forEach(item => item.dispose()),
    }) },
};

function withEditor<T>(load: () => T): T {
    const moduleLoader = Module as unknown as { _load(name: string, ...args: unknown[]): unknown };
    const original = moduleLoader._load;
    moduleLoader._load = function (name, ...args) {
        return name === 'vscode' ? vscode : original.call(this, name, ...args);
    };
    try { return load(); }
    finally { moduleLoader._load = original; }
}

function commandRecorder() {
    const calls: { route: 'owner' | 'session'; argv: readonly string[]; input?: string }[] = [];
    const record = async (route: 'owner' | 'session', argv: readonly string[], input?: string) => {
        calls.push({ route, argv: [...argv], ...(input === undefined ? {} : { input }) });
        return {};
    };
    const airkctl = {
        oneShotJson: (argv: readonly string[], options?: { input?: string }) => record('owner', argv, options?.input),
        session: { json: (argv: readonly string[]) => record('session', argv) },
    };
    return { calls, airkctl };
}

test('Agent Management uses handwritten owner and session routes', async () => {
    const routes = [
        { argv: ['settings', 'apply'], input: '{"expected_revision":"absent","changes":[]}', route: 'owner' },
        { argv: ['settings', 'permission', 'claude', 'show'], route: 'owner' },
        { argv: ['settings', 'permission', 'claude', 'automatic', '--expected-revision', 'absent'], route: 'owner' },
        { argv: ['agents', 'skills', 'list', '--agent', 'claude'], route: 'owner' },
        { argv: ['agents', 'skills', 'install', '--agent', 'claude', '--skill', 'airk-workbench-search',
            '--expected-revision', '1'.repeat(64)], route: 'owner' },
        { argv: ['agents', 'sessions', '--index', 'idx_' + '1'.repeat(32)], route: 'owner' },
        { argv: ['workbench', 'clients'], route: 'owner' },
        { argv: ['agents', 'list'], route: 'session' },
        { argv: ['agents', 'connect', '--client', 'codex', '--project-folder', 'C:\\fixture'], route: 'session' },
        { argv: ['agents', 'manual', '--client', 'vscode', '--project-folder', 'C:\\fixture'], route: 'session' },
        { argv: ['agents', 'repair', '--no-user'], route: 'session' },
        { argv: ['agents', 'remove', '--no-user'], route: 'session' },
        { argv: ['agents', 'hooks', 'status', '--client', 'claude'], route: 'session' },
        { argv: ['agents', 'silence'], route: 'session' },
    ];
    for (const expected of routes) {
        const { calls, airkctl } = commandRecorder();
        await runAgentCommand(airkctl as unknown as Airkctl, expected.argv, expected.input);
        assert.deepEqual(calls, [expected], expected.argv.join(' '));
    }
});

test('Management sends scoring and record policy commands through the native owner', async () => {
    const { ManagementNative: Native } = withEditor(
        (): typeof import('../management/native') => require('../management/native'),
    );

    const { calls, airkctl } = commandRecorder();
    const windowScope = { async loadChoices() {}, searchScopeChoices: () => undefined, managementSelection: () => undefined };
    const native = new Native({
        airkctl: airkctl as unknown as Airkctl,
        host: { windowScope } as unknown as AirkctlExplorerHost,
    });
    try {
        assert.ok((await native.scoringStatus()).ok);
        assert.ok((await native.changeScoring({ type: 'scoring-setting', expectedRevision: 'absent', setting: 'search', enabled: true })).ok);
        assert.ok((await native.read('records')).observations.every(observation => observation.ok));
        assert.ok((await native.applyRecordSettings('conversation', 'absent', 'outline')).ok);
        assert.ok((await native.recordDisclosure(true)).ok);
        assert.deepEqual(calls, [
            { route: 'owner', argv: ['scoring', 'status'] },
            { route: 'owner', argv: ['settings', 'apply'],
                input: '{"expected_revision":"absent","changes":[{"key":"workbench.scoring.search","value":true}]}' },
            { route: 'session', argv: ['settings', 'show'] },
            { route: 'owner', argv: ['records', 'settings', 'disclosure'] },
            { route: 'owner', argv: ['records', 'settings', 'set', 'conversation', '--expected-revision', 'absent', '--capture', 'outline'] },
            { route: 'owner', argv: ['records', 'settings', 'disclosure', '--full-text', 'true'] },
        ]);
    } finally {
        native.dispose();
    }
});

test('Agents reports a delayed check before refusal and Overview uses the next result', { timeout: 5000 }, async () => {
    const { ManagementController: Controller } = withEditor(
        (): typeof import('../management/panel') => require('../management/panel'),
    );
    type AgentsState = ManagementState & { readonly agentCheckPending?: boolean;
        readonly overview?: { readonly agents?: readonly { id: string; state: string }[] } };
    const states: AgentsState[] = [];
    const calls: string[][] = [];
    let noteEntered!: () => void;
    const entered = new Promise<void>(resolve => { noteEntered = resolve; });
    let rejectOwner!: (error: Error) => void;
    const held = new Promise<unknown>((_, reject) => { rejectOwner = reject; });
    const refusal = { airkctl_error: 1, class: 'refused', code: 'fixture_agents_unavailable',
        message: 'The fixture could not check its agent. Try again.', retryable: false } as const;
    const result = { schema: 'airk.workbench.clients/1',
        clients: [
            { adapter_id: 'codex', executable: 'C:/fixture/codex.exe', available: true, status_label: 'ChatGPT subscription' },
            { adapter_id: 'claude', executable: 'C:/fixture/claude.exe', available: true, status_label: 'Sign-in unverified' },
        ] };
    const airkctl = {
        state: { kind: 'ready' }, onDidChangeState: subscription, session: {},
        oneShotJson: async (argv: readonly string[]) => {
            calls.push([...argv]);
            if (calls.length === 1) {
                noteEntered();
                return held;
            }
            return argv[0] === 'workbench' ? result : {};
        },
    };
    const windowScope = { onDidChange: subscription, async loadChoices() {},
        searchScopeChoices: () => undefined, managementSelection: () => undefined };
    const controller = new Controller({ subscriptions: [] } as unknown as import('vscode').ExtensionContext,
        { windowScope } as unknown as AirkctlExplorerHost, airkctl as unknown as Airkctl, async () => {});
    const inspect = controller as unknown as {
        attach(panel: import('vscode').WebviewPanel): void;
        receive(message: ManagementMessage): Promise<void>;
    };
    inspect.attach({ webview: { onDidReceiveMessage: subscription,
        postMessage: (message: { type: string; state: AgentsState }) => {
            if (message.type === 'state') states.push(message.state);
        } }, onDidChangeViewState: subscription, onDidDispose: subscription } as unknown as import('vscode').WebviewPanel);
    try {
        await inspect.receive({ type: 'screen', screen: 'agents' });
        const check = inspect.receive({ type: 'agent-clients' });
        await entered;
        try {
            assert.deepEqual(calls, [['workbench', 'clients']]);
            assert.equal(states.at(-1)?.agentCheckPending, true, 'publish pending during the held read');
            await inspect.receive({ type: 'ready' });
            assert.equal(states.at(-1)?.screen, 'agents');
            assert.equal(states.at(-1)?.agentCheckPending, true);
        } finally {
            rejectOwner(Object.assign(new Error(refusal.message), { code: refusal.code, result: { error: refusal } }));
            await check;
        }
        assert.ok(!states.at(-1)?.agentCheckPending);
        assert.equal(states.at(-1)?.observations.at(-1)?.operation, 'workbench.clients');
        assert.deepEqual(states.at(-1)?.observations.at(-1)?.nativeError, refusal);
        await inspect.receive({ type: 'agent-clients' });
        assert.deepEqual(calls, [['workbench', 'clients'], ['workbench', 'clients']]);
        assert.deepEqual(states.at(-1)?.observations.at(-1)?.output, result);
        assert.ok(!states.at(-1)?.agentCheckPending);
        await inspect.receive({ type: 'screen', screen: 'overview' });
        assert.deepEqual(states.at(-1)?.overview?.agents,
            [{ id: 'codex', state: 'ready' }, { id: 'claude', state: 'unconfirmed' }]);
        assert.deepEqual(calls, [['workbench', 'clients'], ['workbench', 'clients'], ['scoring', 'status']]);
    } finally {
        controller.dispose();
    }
});

const reviewFolder = 'C:\\reviewed-folder';
const reviewInstall = 'fixture-installation';
const reviewed = { folders: [reviewFolder], installation: reviewInstall };
const repair = { type: 'agent-repair', reviewed } as const;
const repairArgv = ['agents', 'repair', '--project-folder', reviewFolder, '--no-user'];
const emptyConnections = { entries: [], findings: [], blockers: [] };
const repairReply = { schema: 1, actions: [], blockers: [] };

function deferred<T>() {
    let release!: (value: T) => void;
    const reply = new Promise<T>(resolve => { release = resolve; });
    return { reply, release };
}


test('Management Overview keeps a delayed shared setup observation and drops a late health reply after navigation', async () => {
    const { ManagementController: Controller } = withEditor(
        (): typeof import('../management/panel') => require('../management/panel'),
    );
    const health = deferred<void>();
    const entered = deferred<void>();
    type View = ReturnType<import('../management/panel').ManagementSetupSource['read']>;
    const states: (ManagementState & { setup?: View })[] = [];
    let setup: View = { facts: {}, checking: true, outdated: false, starting: false, folderOpen: true };
    let setupChanged: (() => void) | undefined;
    const reads: boolean[] = [];
    const windowScope = { onDidChange: subscription };
    const airkctl = { state: { kind: 'ready' }, onDidChangeState: subscription, session: {} };
    const controller = new Controller({ subscriptions: [] } as unknown as import('vscode').ExtensionContext,
        { windowScope } as unknown as AirkctlExplorerHost, airkctl as unknown as Airkctl, async () => {}, undefined, {
            read: () => setup, changed: listener => { setupChanged = listener; return subscription(); },
            refresh: explicit => { reads.push(explicit ?? false); }, visible: () => {},
        });
    const inspect = controller as unknown as {
        native: { read(screen: string): Promise<unknown> };
        attach(panel: import('vscode').WebviewPanel): void;
        receive(message: ManagementMessage): Promise<void>;
    };
    inspect.native.read = async screen => {
        assert.equal(screen, 'overview');
        entered.release();
        await health.reply;
        return { observations: [{ operation: 'service.health', ok: true }], workspaceChoices: [], workspaceFolders: [] };
    };
    inspect.attach({ webview: { onDidReceiveMessage: subscription,
        postMessage: (message: { type: string; state: ManagementState & { setup?: View } }) => {
            if (message.type === 'state') states.push(message.state);
        } }, onDidChangeViewState: subscription, onDidDispose: subscription } as unknown as import('vscode').WebviewPanel);
    const opening = inspect.receive({ type: 'screen', screen: 'overview' });
    try {
        await entered.reply;
        assert.deepEqual(reads, [false]);
        assert.equal(states.at(-1)?.busy, true);
        assert.equal(states.at(-1)?.setup?.checking, true);
        setup = { ...setup, checking: false, facts: { indexCount: 1, textReady: 'building', textFilesDone: 96, textFilesTotal: 312 } };
        setupChanged?.();
        assert.equal(states.at(-1)?.setup?.facts.textFilesDone, 96);
        assert.equal(states.at(-1)?.busy, true);
        await inspect.receive({ type: 'screen', screen: 'indexes' });
        assert.equal(states.at(-1)?.screen, 'indexes');
        assert.equal(states.at(-1)?.setup, undefined);
        const updates = states.length;
        health.release();
        await opening;
        assert.equal(states.length, updates);
        assert.equal(states.at(-1)?.observations.length, 0);
    } finally {
        health.release();
        await opening;
        controller.dispose();
    }
});


test('Overview settles health while local scoring is held and drops scoring after navigation', { timeout: 5000 }, async () => {
    const { ManagementController: Controller } = withEditor(
        (): typeof import('../management/panel') => require('../management/panel'),
    );
    const entered = deferred<void>(), score = deferred<unknown>();
    const calls: string[][] = [];
    type View = ManagementState & { overview?: { scoring?: string } };
    const states: View[] = [];
    const airkctl = { state: { kind: 'ready' }, onDidChangeState: subscription, session: {},
        async oneShotJson(argv: readonly string[]) { calls.push([...argv]); entered.release(); return score.reply; } };
    const controller = new Controller({ subscriptions: [] } as unknown as import('vscode').ExtensionContext,
        { windowScope: { onDidChange: subscription } } as unknown as AirkctlExplorerHost,
        airkctl as unknown as Airkctl, async () => {});
    const inspect = controller as unknown as {
        native: { read(screen: string): Promise<unknown> };
        attach(panel: import('vscode').WebviewPanel): void;
        receive(message: ManagementMessage): Promise<void>;
    };
    inspect.native.read = async screen => {
        assert.equal(screen, 'overview');
        return { observations: [{ operation: 'service.health', ok: true }], workspaceChoices: [], workspaceFolders: [] };
    };
    inspect.attach({ webview: { onDidReceiveMessage: subscription,
        postMessage: (message: { type: string; state: View }) => { if (message.type === 'state') states.push(message.state); }
    }, onDidChangeViewState: subscription, onDidDispose: subscription } as unknown as import('vscode').WebviewPanel);
    try {
        await inspect.receive({ type: 'screen', screen: 'overview' });
        assert.deepEqual(calls, [['scoring', 'status']]);
        await entered.reply;
        assert.equal(states.at(-1)?.overview?.scoring, 'checking');
        assert.equal(states.at(-1)?.busy, false);
        assert.equal(states.at(-1)?.observations.at(-1)?.ok, true);
        await inspect.receive({ type: 'screen', screen: 'indexes' });
        const updates = states.length;
        score.release({});
        await new Promise<void>(resolve => setImmediate(resolve));
        assert.equal(states.length, updates);
        assert.equal(states.at(-1)?.screen, 'indexes');
        assert.equal(states.at(-1)?.overview, undefined);
    } finally { score.release({}); controller.dispose(); }
});

function connectionFixture(t: TestContext, copilot?: () => Promise<CopilotRegistration>) {
    const states: ManagementState[] = [];
    const calls: string[][] = [];
    const notifications: Array<{ severity: string; message: string; action: string }> = [];
    const modals: string[] = [];
    const confirmation = deferred<string>();
    const modalEntered = deferred<void>();
    const panels: import('vscode').WebviewPanel[] = [];
    const windows = {
        createWebviewPanel: () => {
            const listeners = new Set<() => void>();
            const panel = {
                webview: {
                    onDidReceiveMessage: subscription,
                    postMessage: (message: { type: string; state: ManagementState }) => {
                        if (message.type === 'state') states.push(message.state);
                        return Promise.resolve(true);
                    },
                },
                onDidChangeViewState: subscription,
                onDidDispose: (listener: () => void) => {
                    listeners.add(listener);
                    return { dispose: () => listeners.delete(listener) };
                },
                dispose: () => { for (const listener of [...listeners]) listener(); },
                reveal() {},
            } as unknown as import('vscode').WebviewPanel;
            panels.push(panel);
            return panel;
        },
        showWarningMessage: async (message: string, options: string | { modal?: boolean }, action?: string) => {
            if (options === 'Open Agents') {
                notifications.push({ severity: 'warning', message, action: options });
                return undefined;
            }
            assert.deepEqual(options, { modal: true });
            assert.equal(action, 'Run reviewed action');
            modals.push(message);
            modalEntered.release();
            return confirmation.reply;
        },
        showInformationMessage: async (message: string, action: string) => {
            notifications.push({ severity: 'info', message, action });
            return undefined;
        },
    };
    const setFolders = (...folders: string[]) => {
        vscode.workspace.workspaceFolders = folders.map(fsPath => ({ uri: { scheme: 'file', fsPath } }));
    };
    setFolders(reviewFolder);
    Object.assign(vscode, { window: windows, Uri: { joinPath: () => ({}) }, ViewColumn: { Active: 1 } });
    const { ManagementController: Controller } = withEditor(
        (): typeof import('../management/panel') => require('../management/panel'),
    );
    let onCommand = async (argv: readonly string[]): Promise<unknown> => argv[1] === 'list' ? emptyConnections : repairReply;
    const airkctl = {
        state: { kind: 'ready' }, installation: { pointer: { install_id: reviewInstall } }, onDidChangeState: subscription,
        session: { json: (argv: readonly string[]) => {
            calls.push([...argv]);
            return onCommand(argv);
        } },
    };
    const windowScope = { onDidChange: subscription, async loadChoices() {},
        searchScopeChoices: () => undefined, managementSelection: () => undefined };
    const controller = new Controller({ subscriptions: [] } as unknown as import('vscode').ExtensionContext,
        { windowScope } as unknown as AirkctlExplorerHost, airkctl as unknown as Airkctl, async () => {},
        copilot ? { registration: copilot, manage: async () => {} } : undefined);
    const inspect = controller as unknown as { receive(message: ManagementMessage): Promise<void> };
    t.after(() => { controller.dispose(); setFolders(); });
    return {
        receive: inspect.receive.bind(controller),
        open: () => controller.open('agents'),
        close: () => panels.at(-1)!.dispose(),
        state: () => states.at(-1)!,
        setFolders, notifications, calls, modals, modalEntered,
        confirm: () => confirmation.release('Run reviewed action'),
        handleCommands: (handle: typeof onCommand) => { onCommand = handle; },
    };
}

test('A background page read leaves the reviewed Repair confirmation valid', { timeout: 5000 }, async t => {
    const fixture = connectionFixture(t);
    await fixture.open();
    const repairing = fixture.receive(repair);
    await fixture.modalEntered.reply;

    const readEntered = deferred<void>();
    const nativeWrite = deferred<void>();
    const read = deferred<unknown>();
    let heldRead = false;
    fixture.handleCommands(async argv => {
        if (argv[1] === 'list' && !heldRead) {
            heldRead = true;
            readEntered.release();
            return read.reply;
        }
        if (argv[1] === 'repair') nativeWrite.release();
        return argv[1] === 'list' ? emptyConnections : repairReply;
    });
    const refreshing = fixture.receive({ type: 'refresh' });
    await readEntered.reply;
    fixture.confirm();
    try {
        const started = await Promise.race([nativeWrite.reply.then(() => true), repairing.then(() => false)]);
        assert.equal(started, true, 'the write starts while the unrelated page read is held');
        assert.deepEqual(fixture.calls.filter(argv => argv[1] === 'repair'), [repairArgv]);
        assert.equal(fixture.state().agentConnectionNotice, undefined);
    } finally {
        read.release(emptyConnections);
        await Promise.all([refreshing, repairing]);
    }
    const result = fixture.state().observations.find(row => row.operation === 'agents.repair');
    assert.equal(result?.ok, true);
    assert.deepEqual(result?.output, { reviewedList: emptyConnections, result: repairReply });
});

test('Repair tells the user to review again when folders change during confirmation', { timeout: 5000 }, async t => {
    const fixture = connectionFixture(t);
    await fixture.open();
    const repairing = fixture.receive(repair);
    await fixture.modalEntered.reply;
    fixture.setFolders('C:\\different-folder');
    fixture.confirm();
    await repairing;
    assert.equal(fixture.calls.filter(argv => argv[1] === 'repair').length, 0);
    assert.deepEqual(fixture.state().agentConnectionNotice, {
        client: undefined, kind: 'unchanged', message: 'The open workspace folders changed. Review the action again.',
    });
    assert.equal(fixture.state().agentConnectionPending, false);
});

test('A duplicate Repair cannot start another modal or write', { timeout: 5000 }, async t => {
    const fixture = connectionFixture(t);
    const nativeWrite = deferred<void>();
    const nativeReply = deferred<unknown>();
    fixture.handleCommands(async argv => {
        if (argv[1] !== 'repair') return emptyConnections;
        nativeWrite.release();
        return nativeReply.reply;
    });
    await fixture.open();
    const repairing = fixture.receive(repair);
    await fixture.modalEntered.reply;
    const repeated = fixture.receive(repair);
    assert.deepEqual(fixture.modals, ['Repair AIRK entries in the open workspace?']);
    await repeated;
    fixture.confirm();
    await nativeWrite.reply;
    try {
        await fixture.receive(repair);
        assert.deepEqual(fixture.modals, ['Repair AIRK entries in the open workspace?']);
        assert.deepEqual(fixture.calls.filter(argv => argv[1] === 'repair'), [repairArgv]);
    } finally {
        nativeReply.release(repairReply);
        await repairing;
    }
});

test('Connect shows a Copilot row refusal when a delayed prerequisite check no longer passes', { timeout: 5000 }, async t => {
    const reading = deferred<void>();
    const registration = deferred<CopilotRegistration>();
    let checks = 0;
    const fixture = connectionFixture(t, async () => {
        if (++checks === 1) return { state: 'ready' };
        reading.release();
        return registration.reply;
    });
    await fixture.open();
    const connecting = fixture.receive({ type: 'agent-connect', client: 'vscode', project: reviewFolder, reviewed });
    await reading.reply;
    assert.equal(fixture.state().agentConnectionPending, true);
    registration.release({ state: 'not_enabled' });
    await connecting;
    assert.equal(fixture.calls.filter(argv => argv[1] === 'connect').length, 0);
    assert.deepEqual(fixture.state().agentConnectionNotice, {
        client: 'vscode', kind: 'unchanged',
        message: 'Make AIRK available to Copilot in this window first. Review the action again.',
    });
});

test('Closing Management preserves the delayed connection receipt and warns about an unknown result', { timeout: 5000 }, async t => {
    const fixture = connectionFixture(t);
    const nativeWrite = deferred<void>();
    const nativeReply = deferred<void>();
    const refusal = { class: 'refused', code: 'agent_config_edit_refused', message: 'Inspect the retained fixture receipt.',
        retryable: false, native: { reason: 'outcome_unknown' } };
    fixture.handleCommands(async argv => {
        if (argv[1] !== 'connect') return emptyConnections;
        nativeWrite.release();
        await nativeReply.reply;
        throw Object.assign(new Error(refusal.message), { code: refusal.code, result: { error: refusal } });
    });
    await fixture.open();
    const connecting = fixture.receive({ type: 'agent-connect', client: 'codex', project: reviewFolder, reviewed });
    await nativeWrite.reply;
    fixture.close();
    nativeReply.release();
    await connecting;
    assert.deepEqual(fixture.notifications, [{
        severity: 'warning', message: 'AIRK could not confirm the change. Check connections again before trying again.', action: 'Open Agents',
    }]);
    assert.deepEqual(fixture.calls.filter(argv => argv[1] === 'connect'), [
        ['agents', 'connect', '--client', 'codex', '--project-folder', reviewFolder],
    ]);
    await fixture.open();
    const result = fixture.state().observations.find(row => row.operation === 'agents.connect');
    assert.equal(result?.ok, false);
    assert.deepEqual(result?.nativeError, refusal);
    assert.equal(fixture.state().agentConnectionPending, false);
});
