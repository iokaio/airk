// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import Module from 'node:module';
import test from 'node:test';

import { Airkctl as RealAirkctl, type AirkctlOptions } from '../airkctl';
import type { AirkctlState } from '../airkctl/states';
import { SetupObservationReader } from '../setupObservation';
import { setupBinding, setupCatalogDetail, setupIndexProgress, setupIndexStatus } from './setupNativeFixtures';

type Child = { label?: string; command?: { command: string }; iconPath?: { id: string } };
type ViewProvider = { getChildren(item?: Child): readonly Child[] | PromiseLike<readonly Child[]> };
type Command = (...args: unknown[]) => unknown;

function deferred() {
    let resolve!: () => void;
    const promise = new Promise<void>(done => { resolve = done; });
    return { promise, resolve };
}

class ProgressClock {
    private time = 0;
    private timer?: { due: number; callback: () => void };
    private scheduled?: () => void;
    now = () => this.time;
    later = (callback: () => void, delay: number) => {
        assert.equal(this.timer, undefined, 'A window must schedule only one progress timer.');
        const timer = { due: this.time + delay, callback };
        this.timer = timer;
        this.scheduled?.();
        this.scheduled = undefined;
        return () => { if (this.timer === timer) this.timer = undefined; };
    };
    get due() { return this.timer?.due; }
    whenScheduled(): Promise<void> {
        if (this.timer) return Promise.resolve();
        return new Promise<void>(resolve => { this.scheduled = resolve; });
    }
    advance(to: number): void {
        assert.ok(to >= this.time);
        this.time = to;
        const timer = this.timer;
        if (timer && timer.due <= to) {
            assert.equal(timer.due, to, 'Advance through visible updates in order.');
            this.timer = undefined;
            timer.callback();
        }
    }
}

async function sidebarRows(provider: ViewProvider, section: string): Promise<readonly Child[]> {
    const group = (await provider.getChildren()).find(item => item.label === section);
    assert.ok(group, section + ' belongs in the sidebar.');
    return provider.getChildren(group);
}

async function inExtension(state: AirkctlState, verify: (host: {
    provider: ViewProvider;
    commands: string[];
    registered: Map<string, Command>;
    notifications: string[][];
    workbenchOpens: () => number;
    status: { text?: string; tooltip?: string; command?: string };
    holdStart(): { entered: Promise<void>; release(): void };
    holdCheck(error?: Error): { entered: Promise<void>; release(): void };
    emitState(state: AirkctlState): void;
    nativeStarts(): number;
    discoveryReads(): number;
    browserOpens: readonly (readonly string[])[];
    editorFolderOpens: readonly string[];
    defaultFolderOpens: readonly string[];
    clearOpenFolders(): void;
    indexFromWorkbench(folder: string): Promise<void>;
    managementPanels: readonly { visible: boolean }[];
    managementMessages: readonly { type: string; requestId?: string; state?: { indexSetup?: { folder: string; sequence: number }; folderDefault?: { folder: string; sequence: number } } }[];
    managementMessage(message: unknown): void;
    waitForManagementReply(requestId: string): Promise<void>;
    setTrusted(trusted: boolean): void;
    setDiscoveredState(state: AirkctlState): void;
    setEditorOverviewVisible(visible: boolean): void;
    managementSetup(): ReturnType<import('../management/panel').ManagementSetupSource['read']>;
    installTabs(): number;
    reveals(): number;
    modals: { message: string; detail: string }[];
    output: string[];
    installerDownloads(): number;
    releaseDiscoveries(): number;
    setupHtml(): string;
    sendSetupMessage(message: unknown): Promise<void>;
    mark(): unknown;
    setMark(value: unknown): void;
    nativeInstallerLaunches(): number;
    markWrites: unknown[];
    closeSetupTab(): void;
    context(key: string): unknown;
    whenSetupChangesUntil(predicate: () => boolean): Promise<void>;
    focusedJobs: readonly unknown[][];
    refocus(): void;
    setFocus(focused: boolean): void;
    setSidebarVisible(visible: boolean): void;
    setupFolderReads(): number;
}) => Promise<void>, options: {
    check?: Error;
    start?: Error;
    startResult?: import('../airkctl/session').InvokeResult;
    blockedSetup?: boolean;
    untrusted?: boolean;
    nativeDisabled?: boolean;
    offer?: import('../airkctl/bootstrap/controller').InstallerOffer;
    approve?: boolean;
    pending?: unknown;
    competingMark?: unknown;
    denyAtLaunch?: 'trust' | 'native' | 'installed';
    installerRunning?: () => Promise<void>;
    agentInventory?: unknown;
    chooseAgent?(items: { label?: string; client?: string }[]): unknown;
    scopeDefaults?: unknown;
    scopeRequests?: string[][];
    chooseNotification?(items: string[]): Promise<string | undefined> | string | undefined;
    connectRequests?: string[][];
    agentRead?(): Promise<unknown>;
    clock?: ProgressClock;
    initialSidebarVisible?: boolean;
    pickFolder?: string;
    chooseFolder?(): Promise<string | undefined>;
    indexSetupReply?(operation: string, body: unknown): unknown;
    setup?: { folder: string; index: string; project: string; status(): Promise<SetupIndexReply>;
        inScope?: boolean | (() => boolean); notCovered?(): boolean; noProject?(): boolean; removed?(): boolean };
} = {}): Promise<void> {
    const disposable = () => ({ dispose() {} });
    const commands: string[] = [];
    const registered = new Map<string, Command>();
    const notifications: string[][] = [];
    const browserOpens: (readonly string[])[] = [];
    const editorFolderOpens: string[] = [];
    const defaultFolderOpens: string[] = [];
    let indexFromWorkbench: ((folder: string) => Promise<void>) | undefined;
    const managementPanels: { visible: boolean }[] = [];
    const managementMessages: { type: string; requestId?: string; state?: { indexSetup?: { folder: string; sequence: number }; folderDefault?: { folder: string; sequence: number } } }[] = [];
    const pendingManagementReplies = new Map<string, () => void>();
    let managementMessage: ((message: unknown) => void) | undefined;
    const adminIdentity = { serviceInstance: '76'.repeat(16) };
    let managementSetup: import('../management/panel').ManagementSetupSource;
    const modals: { message: string; detail: string }[] = [];
    const output: string[] = [];
    const contexts = new Map<string, unknown>();
    const focusedJobs: unknown[][] = [];
    const listeners = new Set<() => void>();
    let workbenchOpens = 0;
    let nativeStarts = 0;
    let discoveryReads = 0;
    let installTabs = 0;
    let reveals = 0;
    let provider: ViewProvider | undefined;
    let windowFocus: ((state: { focused: boolean }) => void) | undefined;
    let sidebarVisibility: ((event: { visible: boolean }) => void) | undefined;
    let setupFolderReads = 0;
    const scopeIsActive = () => typeof options.setup?.inScope === 'function' ? options.setup.inScope() : options.setup?.inScope;
    let stateListener: ((state: AirkctlState) => void) | undefined;
    let discoveredState: AirkctlState | undefined;
    let startEntered: (() => void) | undefined;
    let startRelease: (() => void) | undefined;
    let startGate: Promise<void> | undefined;
    let installerDownloads = 0;
    let nativeInstallerLaunches = 0;
    let pendingMark = options.blockedSetup ? true : options.pending;
    let nativeAllowed = !options.blockedSetup && !options.nativeDisabled;
    const markWrites: unknown[] = [];
    let closeSetupTab: (() => void) | undefined;
    let releaseDiscoveries = 0;
    let setupHtml = '';
    let setupMessage: ((message: unknown) => unknown) | undefined;
    let nextCheck: { entered(): void; gate: Promise<void>; error?: Error } | undefined;
    const status = { text: '', tooltip: '', command: undefined as string | undefined, show() {}, dispose() {} };
    const suppress = { name: 'fictional AIRK', fsPath: 'C:/fictional/airk' };
    const report = async (...args: string[]) => { notifications.push(args); return undefined; };
    const editor = {
        ExtensionMode: { Production: 1, Test: 3 },
        StatusBarAlignment: { Left: 1 },
        ProgressLocation: { Notification: 15 },
        ViewColumn: { Active: 1 },
        Uri: { joinPath: () => ({}) },
        TreeItem: class { constructor(readonly label: string) {} },
        TreeItemCollapsibleState: { None: 0, Collapsed: 1, Expanded: 2 },
        ThemeIcon: class { constructor(readonly id: string) {} },
        EventEmitter: class { event() { return disposable(); } fire() { for (const listener of listeners) listener(); } dispose() {} },
        Disposable: { from: (...subscriptions: { dispose(): void }[]) => ({ dispose: () => subscriptions.forEach(item => item.dispose()) }) },
        env: options.blockedSetup ? { remoteName: 'fictional-remote' } : {},
        window: {
            createOutputChannel: () => ({ ...disposable(), appendLine: (line: string) => { output.push(line); } }),
            createStatusBarItem: () => status,
            createWebviewPanel: (view: string) => {
                if (view === 'airk.management.v2') {
                    const disposeListeners: (() => void)[] = [];
                    const panel = { visible: true, reveal() {}, onDidChangeViewState: disposable,
                        onDidDispose(listener: () => void) { disposeListeners.push(listener); return disposable(); },
                        dispose() { disposeListeners.splice(0).forEach(listener => listener()); },
                        webview: { onDidReceiveMessage(listener: (message: unknown) => void) {
                            managementMessage = listener; return disposable();
                        }, postMessage(message: typeof managementMessages[number]) {
                            managementMessages.push(message);
                            if (message.type === 'management.admin-result' && message.requestId) {
                                pendingManagementReplies.get(message.requestId)?.();
                                pendingManagementReplies.delete(message.requestId);
                            }
                            return Promise.resolve(true);
                        } },
                    };
                    managementPanels.push(panel);
                    return panel;
                }
                installTabs++;
                let disposeListener: (() => void) | undefined;
                const close = () => { disposeListener?.(); };
                closeSetupTab = close;
                return {
                dispose: close, reveal: () => { reveals++; },
                onDidDispose: (listener: () => void) => { disposeListener = listener; return disposable(); },
                webview: {
                    set html(value: string) { setupHtml = value; },
                    onDidReceiveMessage: (listener: (message: unknown) => unknown) => {
                        setupMessage = listener;
                        return disposable();
                    },
                },
                };
            },
            state: { focused: true },
            createTreeView(view: string, configuration: { treeDataProvider: typeof provider }) {
                assert.equal(view, 'airk.workbenchLauncher');
                provider = configuration.treeDataProvider;
                return { visible: options.initialSidebarVisible ?? true, ...disposable(),
                    onDidChangeVisibility: (listener: (event: { visible: boolean }) => void) => {
                        sidebarVisibility = listener;
                        return disposable();
                    } };
            },
            onDidChangeWindowState: (listener: (state: { focused: boolean }) => void) => { windowFocus = listener; return disposable(); },
            showInformationMessage: async (...args: string[]) => {
                await report(...args);
                return options.chooseNotification?.(args.slice(1));
            },
            showOpenDialog: async () => {
                const folder = options.chooseFolder ? await options.chooseFolder() : options.pickFolder;
                return folder ? [{ scheme: 'file', fsPath: folder }] : undefined;
            },
            showWarningMessage: async (...args: unknown[]) => {
                if (typeof args[1] === 'object' && args[1] !== null && 'modal' in args[1]) {
                    modals.push({ message: String(args[0]), detail: String(Reflect.get(args[1], 'detail')) });
                    return options.approve ? args[2] : undefined;
                }
                return report(...args.map(String));
            },
            showQuickPick: async (items: { value?: string; label?: string; client?: string }[]) =>
                options.chooseAgent ? options.chooseAgent(items) : items.find(item => item.value === 'automatic'),
            withProgress: async (_options: unknown, run: (progress: unknown, token: unknown) => unknown) =>
                run({ report() {} }, { onCancellationRequested: disposable }),
            showErrorMessage: report,
        },
        workspace: {
            workspaceFolders: options.setup ? [{ name: 'Harbor Atlas', uri: { scheme: 'file', fsPath: options.setup.folder } }] : [],
            isTrusted: !options.blockedSetup && !options.untrusted,
            getConfiguration: () => ({ inspect: () => ({ defaultValue: true, globalValue: nativeAllowed }), get: (key: string) => key !== 'mcp.registrationEnabled' }),
            onDidChangeWorkspaceFolders: disposable,
            onDidGrantWorkspaceTrust: disposable,
            onDidChangeConfiguration: disposable,
        },
        commands: {
            registerCommand: (name: string, action: Command) => { registered.set(name, action); return disposable(); },
            executeCommand: async (command: string, key?: string, value?: unknown) => {
                commands.push(command);
                if (command === 'setContext' && key) {
                    contexts.set(key, value);
                    for (const listener of listeners) listener();
                }
            },
        },
    };
    const mockRegistration = { ...disposable(), open: async () => { workbenchOpens++; }, isOpen: () => false,
        prepareForReload: async () => {} };
    const loader = Module as unknown as { _load(name: string, ...args: unknown[]): unknown };
    const original = loader._load;
    loader._load = (name, ...args) => {
        if (name === 'vscode') return editor;
        if (name === './airkctl/index') return {
            ...original.call(loader, name, ...args) as object,
            Airkctl: class {
                private commandChecks = 0;
                constructor(private readonly options: Pick<AirkctlOptions, 'gate' | 'beforeCheck'>) {}
                get state() { return state; }
                get installation() {
                    return options.connectRequests && state.kind === 'ready' ? { pointer: { install_id: 'fixture-installation' } } : undefined;
                }
                get checkingForCommand() { return this.commandChecks > 0; }
                checkForCommand = RealAirkctl.prototype.checkForCommand;
                private setupProgress = setupIndexProgress('idle');
                session = {
                    hello: adminIdentity,
                    alignAdminService() {},
                    captureAdmin: () => adminIdentity,
                    adminCurrent: (identity: unknown) => identity === adminIdentity,
                    adminClose: async () => {},
                    async adminCall(identity: unknown, operation: string, body: unknown,
                        context: { admit(): boolean }) {
                        assert.equal(identity, adminIdentity);
                        assert.equal(context.admit(), true);
                        const result = options.indexSetupReply!(operation, body);
                        return { httpStatus: 200, body: JSON.stringify({ schema: 'airk-admin/1', ok: true, operation, result }) };
                    },
                    json: async (argv: readonly string[]) => {
                        if (argv[0] === 'scope') {
                            options.scopeRequests?.push([...argv]);
                            if (options.scopeDefaults instanceof Error) throw options.scopeDefaults;
                            return options.scopeDefaults;
                        }
                        if (argv[1] === 'connect') {
                            options.connectRequests?.push([...argv]);
                            return { changed: true, hooks: { skipped: 'AIRK activity recording hooks have been retired.' } };
                        }
                        if (argv[0] !== 'index') {
                            assert.equal(argv[0], 'agents');
                            return options.agentRead ? options.agentRead() : options.agentInventory;
                        }
                        assert.deepEqual(argv, ['index', 'status', '--index', options.setup!.index]);
                        this.setupProgress = setupIndexProgress('idle');
                        const reply = await options.setup!.status();
                        this.setupProgress = reply.progress;
                        return reply.status;
                    },
                    invoke: async () => {
                        const setup = options.setup!;
                        setupFolderReads++;
                        if (setup.notCovered?.()) return { class: 'usage', error: { code: 'catalog_scope_required', native: { covering_indexes: [] } } };
                        if (setup.noProject?.()) return { class: 'usage', error: { code: 'catalog_scope_required',
                            native: { uncovered_index: { id: setup.index } } } };
                        return { class: 'success', stdout: JSON.stringify({
                            index_name: 'Atlas notes', index_root: setup.folder,
                            selection: { namespace: 'ab'.repeat(16), expected_catalog_revision: 2,
                                index_ids: [setup.index], project_ids: [setup.project] },
                        }) };
                    },
                    control: async (method: { progress?: unknown }) => {
                        const setup = options.setup!;
                        if (method.progress) {
                            assert.deepEqual(method, { progress: { project: setupBinding } });
                            return this.setupProgress;
                        }
                        assert.deepEqual(method, { catalog_detail: { entity: { kind: 'index', id: setup.index }, expected_catalog_revision: null } });
                        return setupCatalogDetail(setup.index, setup.removed?.());
                    },
                };
                async openAdmin(args: readonly string[]) {
                    browserOpens.push([...args]);
                    return { class: 'success' };
                }
                async check() {
                    discoveryReads++;
                    const afterCheck = this.options.beforeCheck?.();
                    const held = nextCheck;
                    nextCheck = undefined;
                    if (held) {
                        held.entered();
                        await held.gate;
                        if (held.error) throw held.error;
                    }
                    if (options.check) throw options.check;
                    const gate = this.options.gate();
                    const result: AirkctlState = gate ? { kind: 'gated', reason: gate } : discoveredState ?? state;
                    await afterCheck?.(result);
                    return result;
                }
                async start() {
                    nativeStarts++;
                    startEntered?.();
                    await startGate;
                    if (options.start) throw options.start;
                    return options.startResult ?? { class: 'success' };
                }
                onDidChangeState = (listener: (state: AirkctlState) => void) => {
                    stateListener = listener;
                    return disposable();
                };
                dispose() {}
            },
        };
        if (name === './setupObservation' && options.clock) return {
            ...original.call(loader, name, ...args) as object,
            SetupObservationReader: class extends SetupObservationReader {
                constructor(reads: ConstructorParameters<typeof SetupObservationReader>[0]) { super(reads, options.clock); }
            },
        };
        if (name === './airkctl/features/explorerHost') return {
            AirkctlExplorerHost: class {
                windowScope = {
                    onDidChange: disposable,
                    managementSelection: () => options.setup && scopeIsActive() ? {
                        index_ids: [options.setup.index], project_ids: [options.setup.project], expected_catalog_revision: 2,
                    } : undefined,
                    readRoute: () => ({ state: scopeIsActive() ? 'scope' : 'cleared' }),
                    searchScopeSummary: () => ({ scopeIdentity: 'fictional-scope' }),
                    searchScopeChoices: () => ({ revision: 2, indexes: [{ id: options.setup?.index }],
                        projects: [{ id: options.setup?.project, name: 'Harbor Atlas' }] }),
                };
                async refresh() {} dispose() {}
            },
        };
        if (name === './airkctl/bootstrap/system') return {
            SystemInstaller: class {
                async discover() { releaseDiscoveries++; return options.offer; }
                async downloadAndVerify(offer: import('../airkctl/bootstrap/controller').InstallerOffer) {
                    installerDownloads++;
                    assert.equal(pendingMark, undefined, 'Downloading must not create a setup mark.');
                    return { offer, token: 'fixture image', images: {} };
                }
                async execute(_image: unknown, _signal: AbortSignal, admit: () => Promise<void>) {
                    if (options.denyAtLaunch === 'trust') editor.workspace.isTrusted = false;
                    if (options.denyAtLaunch === 'native') nativeAllowed = false;
                    if (options.denyAtLaunch === 'installed') state = ready;
                    await admit();
                    nativeInstallerLaunches++;
                    await options.installerRunning?.();
                    return { exitCode: 2 };
                }
            },
        };
        if (name === './management/index') return { registerManagementVscode: (...args: unknown[]) => {
            managementSetup = args[6] as typeof managementSetup;
            if (options.indexSetupReply) {
                for (const module of ['../management/panel', '../management/native', '../appearance']) {
                    delete require.cache[require.resolve(module)];
                }
                const { ManagementController }: typeof import('../management/panel') = require('../management/panel');
                const [context, host, airkctl, openFeedback] = args as unknown as ConstructorParameters<typeof ManagementController>;
                const controller = new ManagementController(context, host, airkctl, openFeedback, undefined, managementSetup);
                return { dispose: () => controller.dispose(), openIndexSetup: controller.openIndexSetup.bind(controller),
                    openFolderDefault: async (folder: string) => {
                        defaultFolderOpens.push(folder);
                        await controller.openFolderDefault(folder);
                    } };
            }
            return {
                ...disposable(), focusIndex: (...target: unknown[]) => { focusedJobs.push(target); },
                openIndexSetup: async (folder: string) => { editorFolderOpens.push(folder); },
                openFolderDefault: async (folder: string) => { defaultFolderOpens.push(folder); },
            };
        } };
        if (name === './workbench/index') return {
            ...original.call(loader, name, ...args) as object,
            registerWorkbenchVscode: (...args: unknown[]) => {
                indexFromWorkbench = args[6] as typeof indexFromWorkbench;
                return mockRegistration;
            },
        };
        return original.call(loader, name, ...args);
    };
    try {
        delete require.cache[require.resolve('../serviceExtension')];
        const entry: typeof import('../serviceExtension') = require('../serviceExtension');
        const subscriptions: { dispose(): void }[] = [];
        const active = await entry.activate({
            subscriptions, extension: { packageJSON: { version: '1.9.1' } },
            extensionMode: 1, extensionUri: suppress, globalStorageUri: suppress,
            globalState: {
                get: (key: string) => key === 'airk.installation.pending' ? pendingMark : undefined,
                update: async (key: string, value: unknown) => {
                    assert.equal(key, 'airk.installation.pending');
                    markWrites.push(value);
                    pendingMark = options.competingMark ?? value;
                },
            },
        } as unknown as Parameters<typeof entry.activate>[0]);
        try {
            await active.whenReady();
            assert.ok(provider, 'Activation must register the AIRK view.');
            await verify({
                provider, commands, registered, notifications, status, workbenchOpens: () => workbenchOpens, nativeStarts: () => nativeStarts,
                browserOpens, editorFolderOpens, indexFromWorkbench: async folder => { await indexFromWorkbench!(folder); }, managementPanels, managementMessages,
                managementMessage: message => { assert.ok(managementMessage); managementMessage(message); },
                waitForManagementReply: requestId => managementMessages.some(message => message.type === 'management.admin-result' && message.requestId === requestId)
                    ? Promise.resolve() : new Promise<void>(resolve => pendingManagementReplies.set(requestId, resolve)),
                setTrusted: trusted => { editor.workspace.isTrusted = trusted; },
                defaultFolderOpens, clearOpenFolders: () => { editor.workspace.workspaceFolders = []; },
                setDiscoveredState: next => { discoveredState = next; },
                setEditorOverviewVisible: visible => managementSetup.visible(visible),
                managementSetup: () => managementSetup.read(),
                discoveryReads: () => discoveryReads, installTabs: () => installTabs, reveals: () => reveals,
                modals, output, installerDownloads: () => installerDownloads,
                releaseDiscoveries: () => releaseDiscoveries, setupHtml: () => setupHtml,
                sendSetupMessage: async message => { await setupMessage?.(message); },
                mark: () => pendingMark, setMark: value => { pendingMark = value; },
                nativeInstallerLaunches: () => nativeInstallerLaunches, markWrites,
                closeSetupTab: () => { closeSetupTab?.(); },
                context: key => contexts.get(key), focusedJobs, refocus: () => windowFocus?.({ focused: true }),
                setFocus: focused => windowFocus?.({ focused }),
                setSidebarVisible: visible => sidebarVisibility?.({ visible }),
                setupFolderReads: () => setupFolderReads,
                whenSetupChangesUntil: predicate => {
                    if (predicate()) return Promise.resolve();
                    return new Promise<void>(resolve => {
                        const listener = () => { if (predicate()) { listeners.delete(listener); resolve(); } };
                        listeners.add(listener);
                    });
                },
                emitState: next => { state = next; stateListener?.(next); },
                holdStart: () => {
                    const entered = deferred();
                    const release = deferred();
                    startGate = release.promise;
                    startEntered = entered.resolve;
                    startRelease = release.resolve;
                    return { entered: entered.promise, release: () => { startRelease?.(); startGate = undefined; } };
                },
                holdCheck: error => {
                    const entered = deferred();
                    const release = deferred();
                    nextCheck = { entered: entered.resolve, gate: release.promise, error };
                    return { entered: entered.promise, release: () => release.resolve() };
                },
            });
        } finally { for (const subscription of subscriptions) subscription.dispose(); }
    } finally { loader._load = original; }
}

const atlasSetup = { folder: 'C:/fictional/Harbor Atlas', index: 'idx_' + '1'.repeat(32), project: 'prj_' + '2'.repeat(32) };
const checkedAgents = { findings: [], blockers: [], entries: [{
    agent: 'codex', scope: 'project', file: 'C:/fictional/Harbor Atlas/.codex/config.toml', containerPath: ['mcp_servers'],
    serverKey: 'airk', transport: 'https', status: 'ok',
}] };

type SetupIndexReply = { status: unknown; progress: ReturnType<typeof setupIndexProgress> };
const settledReply = (state: 'ready' | 'paused' | 'failed'): SetupIndexReply => ({
    status: setupIndexStatus(state === 'ready'),
    progress: setupIndexProgress(state === 'ready' ? 'idle' : state),
});
const buildingReply = (done: number, total: number): SetupIndexReply => ({
    status: setupIndexStatus(false),
    progress: setupIndexProgress('running', done, total),
});

const noAgentEntries = { entries: [], blockers: [], findings: [] };

test('the focused status bar stays current for a twelve-minute first index, with or without the sidebar', { timeout: 5000 }, async t => {
    for (const visible of [true, false]) await t.test(visible ? 'sidebar visible' : 'sidebar hidden', async () => {
        const clock = new ProgressClock();
        const seconds = visible
            ? [...Array.from({ length: 30 }, (_, n) => 10 * (n + 1)),
                330, 360, 390, 420, 450, 480, 510, 540, 570, 600, 630, 660, 690, 720]
            : [60, 120, 180, 240, 300, 360, 420, 480, 540, 600, 660, 720];
        let reads = 0;
        await inExtension(ready, async host => {
            await host.whenSetupChangesUntil(() => host.status.tooltip?.includes('1 of 180 files.') === true);
            for (const [i, second] of seconds.entries()) {
                assert.equal(clock.due, second * 1_000);
                clock.advance(second * 1_000);
                const words = 'AIRK is reading this folder. ' + (i + 2) + ' of 180 files.';
                await host.whenSetupChangesUntil(() => host.status.tooltip?.startsWith(words) === true);
                const [summary] = await sidebarRows(host.provider, 'Setup');
                assert.equal(summary.label, words);
                assert.equal(summary.iconPath?.id, 'sync~spin');
                assert.equal(host.status.text, '$(sync~spin) AIRK: indexing');
            }
            assert.equal(reads, seconds.length + 1);
            assert.equal(clock.due, visible ? 750_000 : 780_000);
            host.emitState({ kind: 'stopped', version: '1.9.1', explicitlyStopped: false });
            assert.equal(clock.due, undefined);
            assert.match(host.status.text ?? '', /Service stopped/);
        }, { clock, initialSidebarVisible: visible, setup: { ...atlasSetup, async status() { return buildingReply(++reads, 180); } },
            agentInventory: noAgentEntries });
    });
});

test('a busy reply labels the last count as stale and resumes progress after a minute', { timeout: 5000 }, async () => {
    const clock = new ProgressClock();
    let reads = 0;
    await inExtension(ready, async host => {
        await host.whenSetupChangesUntil(() => host.status.tooltip?.includes('8 of 20 files.') === true);
        clock.advance(10_000);
        const stale = 'Indexing progress may be out of date. Last reported: 8 of 20 files.';
        await host.whenSetupChangesUntil(() => host.status.tooltip?.startsWith(stale) === true);
        const [summary] = await sidebarRows(host.provider, 'Setup');
        assert.equal(summary.label, stale);
        assert.equal(summary.iconPath?.id, 'warning');
        assert.equal(host.status.text, '$(warning) AIRK: indexing');
        assert.equal(clock.due, 70_000);

        host.setSidebarVisible(false);
        host.setSidebarVisible(true);
        assert.equal(clock.due, 70_000);
        clock.advance(69_999);
        host.emitState(ready);
        assert.equal(clock.due, 70_000, 'A readiness notification must not bypass the active progress backoff.');
        assert.equal(reads, 2);
        clock.advance(70_000);
        const resumed = 'AIRK is reading this folder. 12 of 20 files.';
        await host.whenSetupChangesUntil(() => host.status.tooltip?.startsWith(resumed) === true);
        const [current] = await sidebarRows(host.provider, 'Setup');
        assert.equal(current.label, resumed);
        assert.equal(current.iconPath?.id, 'sync~spin');
        assert.equal(host.status.text, '$(sync~spin) AIRK: indexing');
        assert.equal(clock.due, 80_000);
    }, { clock, setup: { ...atlasSetup, async status() {
        if (++reads === 2) throw Error('AIRK Service is busy.');
        return buildingReply(reads === 1 ? 8 : 12, 20);
    } }, agentInventory: noAgentEntries });
});

test('losing focus stops progress and refocus reads once without using the old reply', { timeout: 5000 }, async () => {
    const clock = new ProgressClock(), entered = deferred(), release = deferred();
    let reads = 0;
    await inExtension(ready, async host => {
        await host.whenSetupChangesUntil(() => host.status.tooltip?.includes('3 of 100 files.') === true);
        clock.advance(10_000);
        await entered.promise;
        try {
            host.setFocus(false);
            assert.equal(clock.due, undefined);
            clock.advance(120_000);
            assert.equal(reads, 2);
            host.setFocus(true);
            assert.equal(reads, 2, 'Focus must not start a second overlapping progress read.');
        } finally { release.resolve(); }
        await clock.whenScheduled();
        assert.equal(clock.due, 120_000);
        assert.ok(host.status.tooltip?.startsWith('AIRK is reading this folder. 3 of 100 files.'));
        assert.equal((await sidebarRows(host.provider, 'Setup'))[0].label, 'AIRK is reading this folder. 3 of 100 files.');
        clock.advance(120_000);
        await host.whenSetupChangesUntil(() => host.status.tooltip?.includes('42 of 100 files.') === true);
        assert.equal(reads, 3);
        assert.equal((await sidebarRows(host.provider, 'Setup'))[0].label, 'AIRK is reading this folder. 42 of 100 files.');
        assert.equal(clock.due, 130_000);
        host.setFocus(false);
        assert.equal(clock.due, undefined);
    }, { clock, setup: { ...atlasSetup, async status() {
        if (++reads === 2) {
            entered.resolve();
            await release.promise;
            return buildingReply(99, 100);
        }
        return buildingReply(reads === 1 ? 3 : 42, 100);
    } }, agentInventory: noAgentEntries });
});

test('failed, paused or removed indexes stop the progress timer and leave both surfaces out of indexing', { timeout: 5000 }, async t => {
    for (const end of ['failed', 'paused', 'removed'] as const) await t.test(end, async () => {
        const clock = new ProgressClock();
        let ended = false;
        await inExtension(ready, async host => {
            await host.whenSetupChangesUntil(() => host.status.text === '$(sync~spin) AIRK: indexing');
            ended = true;
            clock.advance(10_000);
            await host.whenSetupChangesUntil(() => host.status.command === 'airk.showSetup');
            const [summary] = await sidebarRows(host.provider, 'Setup');
            assert.equal(clock.due, undefined);
            assert.equal(host.status.text, '$(search) AIRK: set up');
            assert.notEqual(summary.iconPath?.id, 'sync~spin');
            assert.ok(host.status.tooltip?.startsWith(summary.label ?? 'missing setup summary'));
        }, { clock, setup: { ...atlasSetup, removed: () => ended && end === 'removed', async status() {
            if (!ended || end === 'removed') return buildingReply(7, 15);
            return settledReply(end);
        } }, agentInventory: noAgentEntries });
    });
});

test('the first text publication rereads the project once before showing setup complete', { timeout: 5000 }, async () => {
    const clock = new ProgressClock();
    let reads = 0, projectExists = false;
    await inExtension(ready, async host => {
        await host.whenSetupChangesUntil(() => host.status.tooltip?.includes('11 of 11 files.') === true);
        const before = await sidebarRows(host.provider, 'Setup');
        assert.ok(before.some(row => row.label === 'No project covers this folder'));
        assert.equal(host.setupFolderReads(), 1);
        clock.advance(10_000);
        await host.whenSetupChangesUntil(() => host.status.command === 'airk.workbench2.open');
        assert.equal(host.setupFolderReads(), 2);
        assert.equal(host.status.text, '$(search) AIRK');
        assert.equal(host.status.tooltip, 'AIRK is set up. Click to open AIRK Workbench.');
        assert.equal((await sidebarRows(host.provider, 'Setup'))[0].label, 'AIRK is set up.');
        await host.registered.get('airk.toggleSetupDetails')!();
        const after = await sidebarRows(host.provider, 'Setup');
        assert.ok(after.some(row => row.label === 'Project available'));
        assert.ok(after.some(row => row.label === 'Text search is ready'));
        assert.ok(!after.some(row => row.label === 'No project covers this folder'));
        assert.equal(host.context('airk.setup.indexed'), true);
        assert.equal(clock.due, undefined);
    }, { clock, setup: { ...atlasSetup, noProject: () => !projectExists, inScope: () => projectExists, async status() {
        if (++reads === 1) return buildingReply(11, 11);
        projectExists = true;
        return settledReply('ready');
    } }, agentInventory: noAgentEntries });
});

test('a failed optional agent check leaves both setup surfaces ready', { timeout: 5000 }, async () => {
    const clock = new ProgressClock();
    let agentReads = 0;
    await inExtension(ready, async host => {
        await host.whenSetupChangesUntil(() => host.status.command === 'airk.workbench2.open');
        assert.equal(agentReads, 1);
        assert.equal(host.status.text, '$(search) AIRK');
        assert.equal(host.status.tooltip, 'AIRK is set up. Click to open AIRK Workbench.');
        const rows = await sidebarRows(host.provider, 'Setup');
        assert.deepEqual(rows.map(row => row.label), ['AIRK is set up.', 'Show setup']);
        assert.equal(host.context('airk.setup.agentConnected'), false);
        assert.equal(clock.due, undefined);
    }, { clock, setup: { ...atlasSetup, inScope: true, async status() { return settledReply('ready'); } },
        async agentRead() { agentReads++; throw Error('Fixture agent inventory refused.'); } });
});

test('sidebar and status share the first text index, file counts and scoped progress route', { timeout: 5000 }, async () => {
    const delayed = deferred(), entered = deferred();
    let phase = 'building';
    await inExtension(ready, async host => {
        await entered.promise;
        try {
            assert.match(host.status.tooltip ?? '', /Checking AIRK Service and setup/);
            const open = await sidebarRows(host.provider, 'Open');
            assert.ok(open.some(row => row.command?.command === 'airk.workbench2.open'));
            assert.notEqual(host.context('airk.setup.indexed'), true);
        } finally { delayed.resolve(); }
        await host.whenSetupChangesUntil(() => host.status.command === 'airk.setupViewProgress');
        assert.match(host.status.text ?? '', /AIRK: indexing/);
        assert.match(host.status.tooltip ?? '', /AIRK is reading this folder[.] 96 of 312 files[.] Click to view indexing progress[.]/);
        const building = await sidebarRows(host.provider, 'Setup');
        assert.ok(building.some(row => row.label === 'AIRK is reading this folder. 96 of 312 files.'));
        assert.ok(building.some(row => row.label === 'Project available'));
        assert.deepEqual(building.filter(row => row.command).map(row => row.label), ['View progress']);
        await host.registered.get('airk.setupViewProgress')!();
        assert.deepEqual(host.focusedJobs, [['jobs', { index: atlasSetup.index, project: atlasSetup.project, revision: 2, identity: 'fictional-scope' }]]);
        phase = 'ready';
        await host.registered.get('airk.checkAgain')!();
        await host.whenSetupChangesUntil(() => host.context('airk.setup.indexed') === true && host.context('airk.setup.agentConnected') === true);
        assert.equal(host.status.text, '$(search) AIRK');
        assert.equal(host.status.tooltip, 'AIRK is set up. Click to open AIRK Workbench.');
        assert.equal(host.status.command, 'airk.workbench2.open');
        assert.deepEqual((await sidebarRows(host.provider, 'Setup')).map(row => row.label), ['AIRK is set up.', 'Show setup']);
        await host.registered.get('airk.toggleSetupDetails')!();
        const expanded = await sidebarRows(host.provider, 'Setup');
        assert.ok(expanded.some(row => row.label === 'Hide setup'));
        assert.ok(expanded.some(row => row.label === 'Text search is ready'));
        await host.registered.get('airk.toggleSetupDetails')!();
        assert.deepEqual((await sidebarRows(host.provider, 'Setup')).map(row => row.label), ['AIRK is set up.', 'Show setup']);
        assert.equal(host.workbenchOpens(), 0);
    }, { setup: { ...atlasSetup, inScope: true, async status() {
        entered.resolve();
        await delayed.promise;
        return phase === 'ready' ? settledReply('ready') : buildingReply(96, 312);
    } }, agentInventory: checkedAgents });
});

test('The sidebar Add this folder sends the active workspace folder to the editor command', { timeout: 5000 }, async () => {
    await inExtension(ready, async host => {
        await host.whenSetupChangesUntil(() => host.status.tooltip?.startsWith('This folder is not indexed.') === true);
        const rows = await sidebarRows(host.provider, 'Setup');
        assert.deepEqual(rows.filter(row => row.command).map(row => row.label), ['Add this folder']);
        assert.equal(host.status.command, 'airk.showSetup');
        assert.equal(host.context('airk.setup.indexed'), false);
        await host.registered.get('airk.setupAddFolder')!();
        assert.deepEqual(host.editorFolderOpens, [atlasSetup.folder]);
        await host.indexFromWorkbench('/workspace/payments');
        assert.deepEqual(host.editorFolderOpens, [atlasSetup.folder, '/workspace/payments'], 'Index this folder in the Workbench keeps its folder');
        assert.deepEqual(host.browserOpens, []);
        assert.equal(host.managementSetup().facts.indexCount, 0);
    }, { setup: { ...atlasSetup, notCovered: () => true, async status() {
        return assert.fail('The folder is not indexed.');
    } }, agentInventory: noAgentEntries });
});

test('Cancel in the local folder picker creates no Management panel', async () => {
    await inExtension(ready, async host => {
        await host.registered.get('airk.setupAddFolder')!();
        assert.equal(host.managementPanels.length, 0);
        assert.deepEqual(host.browserOpens, []);
    }, { indexSetupReply: () => assert.fail('Cancelling must not send a native request.') });
});

test('Add a folder rechecks service and trust after the folder picker', { timeout: 5000 }, async t => {
    for (const gate of ['stopped', 'untrusted'] as const) await t.test(gate, async () => {
        const entered = deferred(), chosen = deferred();
        await inExtension(ready, async host => {
            const opening = host.registered.get('airk.setupAddFolder')!();
            await entered.promise;
            if (gate === 'stopped') host.setDiscoveredState({ kind: 'stopped', version: '1.9.1', explicitlyStopped: true });
            else host.setTrusted(false);
            const noticesBeforeChoice = host.notifications.length;
            const readsBeforeChoice = host.discoveryReads();
            chosen.resolve();
            await opening;
            assert.equal(host.managementPanels.length, 0);
            assert.equal(host.discoveryReads() - readsBeforeChoice, gate === 'stopped' ? 1 : 0);
            const [notice] = host.notifications.slice(noticesBeforeChoice);
            assert.equal(host.notifications.length - noticesBeforeChoice, 1);
            if (gate === 'stopped') {
                assert.match(notice![0]!, /service.*stopped/i);
                assert.ok(notice!.includes('Start AIRK Service'));
            } else {
                assert.equal(notice![0], 'AIRK: AIRK is paused until you trust this workspace.');
                assert.ok(notice!.includes('Manage Workspace Trust'));
            }
        }, { async chooseFolder() { entered.resolve(); await chosen.promise; return atlasSetup.folder; },
            indexSetupReply: () => assert.fail('The gate must prevent any Management call.') });
    });
});

test('Management prefill opens the real controller and confirmed apply and receipt refresh the setup reader', { timeout: 5000 }, async t => {
    for (const operation of ['catalog.index_setup_apply', 'catalog.index_setup_receipt']) await t.test(operation, async () => {
        let published = false;
        const input = { method: operation.endsWith('_apply') ? { catalog_index_setup_apply: { draft: {} } }
            : { catalog_index_setup_receipt: {} }, review: '42'.repeat(16) };
        const nativeCalls: string[] = [];
        await inExtension(ready, async host => {
            await host.whenSetupChangesUntil(() => host.managementSetup().facts.indexCount === 0);
            await host.registered.get('airk.setupAddFolder')!();
            assert.equal(host.managementPanels.length, 1, JSON.stringify({ notifications: host.notifications, output: host.output }));
            assert.deepEqual(host.managementMessages.filter(message => message.type === 'state').at(-1)?.state?.indexSetup,
                { folder: atlasSetup.folder, sequence: 1 });
            host.managementMessage({ v: 1, epoch: 1, type: 'admin.session', requestId: 'session' });
            await host.waitForManagementReply('session');
            host.managementMessage({ v: 1, epoch: 1, type: 'admin.call', requestId: 'setup-result', operation, payload: { body: input } });
            await host.waitForManagementReply('setup-result');
            await host.whenSetupChangesUntil(() => host.managementSetup().facts.textReady === 'ready');
            assert.deepEqual(nativeCalls, [operation]);
            assert.equal(host.managementSetup().facts.indexCount, 1);
        }, { setup: { ...atlasSetup, notCovered: () => !published, async status() { return settledReply('ready'); } },
            agentInventory: noAgentEntries, indexSetupReply: (requested, body) => {
                nativeCalls.push(requested);
                assert.equal(requested, operation);
                assert.deepEqual(body, input);
                published = true;
                return { status: requested.endsWith('_apply') ? 'catalog_index_setup_applied' : 'catalog_index_setup_receipt',
                    receipt: { index_id: atlasSetup.index, stage: 'ready' } };
            } });
    });
});

test('Showing Overview again refreshes setup after the ordinary cooldown', { timeout: 5000 }, async () => {
    const clock = new ProgressClock();
    await inExtension(ready, async host => {
        await host.whenSetupChangesUntil(() => host.managementSetup().facts.indexCount === 0);
        assert.equal(host.setupFolderReads(), 1);
        host.setEditorOverviewVisible(true);
        assert.equal(host.setupFolderReads(), 1);
        host.setEditorOverviewVisible(false);
        clock.advance(30_000);
        host.setEditorOverviewVisible(true);
        assert.equal(host.setupFolderReads(), 2);
        await host.whenSetupChangesUntil(() => !host.managementSetup().checking);
    }, { clock, initialSidebarVisible: false, setup: { ...atlasSetup, notCovered: () => true,
        async status() { return assert.fail('There is no registered index.'); } }, agentInventory: noAgentEntries });
});

test('published text without a current scope offers Choose folders and retains facts after a refused read', { timeout: 5000 }, async () => {
    let failRead = false;
    await inExtension(ready, async host => {
        await host.whenSetupChangesUntil(() => host.context('airk.setup.indexed') === true);
        const rows = await sidebarRows(host.provider, 'Setup');
        assert.deepEqual(rows.filter(row => row.command).map(row => [row.label, row.command?.command]),
            [['Choose folders for this window', 'airk.management2.workspace']]);
        assert.equal(host.status.text, '$(search) AIRK: set up');
        assert.match(host.status.tooltip ?? '', /This folder is indexed[.] Choose it for this window to search it[.] Click to show AIRK setup/);
        assert.equal(host.context('airk.setup.agentConnected'), false);
        failRead = true;
        await host.registered.get('airk.checkAgain')!();
        await host.whenSetupChangesUntil(() => host.status.tooltip?.includes('Setup information may be out of date.') === true);
        const stale = await sidebarRows(host.provider, 'Setup');
        assert.ok(stale.some(row => row.label === 'Setup information may be out of date.'));
        assert.ok(stale.some(row => row.label === 'Text search is ready'));
        assert.equal(host.context('airk.setup.indexed'), true);
        assert.equal(host.context('airk.setup.searched'), undefined);
    }, { setup: { ...atlasSetup, async status() {
        if (failRead) throw Error('fixture read refused');
        return settledReply('ready');
    } }, agentInventory: { entries: [], blockers: [], findings: [] } });
});

test('the Setup sidebar distinguishes an empty window from an unindexed folder', async () => {
    await inExtension(ready, async host => {
        const rows = await sidebarRows(host.provider, 'Setup');
        assert.ok(rows.some(row => row.label === 'No folder is open.'));
        assert.ok(!rows.some(row => row.label === 'No folder indexed'));
        assert.ok(rows.some(row => row.command?.command === 'airk.setupAddFolder' && row.label === 'Add a folder'));
        assert.equal(host.setupFolderReads(), 0);
    });
});

test('the AIRK sidebar shows setup and routes without opening or closing its editor', async () => {
    await inExtension({ kind: 'not_installed', predecessor: false }, async host => {
        assert.deepEqual((await host.provider.getChildren()).map(item => item.label), ['Setup', 'Open', 'Recent projects']);
        assert.deepEqual((await sidebarRows(host.provider, 'Setup')).map(item => item.label),
            ['AIRK Service is not installed', 'Workspace is trusted', 'Native execution is on']);
        assert.deepEqual((await sidebarRows(host.provider, 'Open')).map(item => item.label),
            ['Open Workbench', 'Open Management', 'Help']);
        assert.equal((await sidebarRows(host.provider, 'Recent projects'))[0].label,
            'Recent projects appear when AIRK Service is running.');
        host.emitState({ kind: 'ready', version: '1.9.1', capabilities: [], disabled: [], signature: 'signed' });
        assert.equal((await sidebarRows(host.provider, 'Recent projects'))[0].label, 'No recent projects.');
        assert.equal(host.workbenchOpens(), 0);
        assert.ok(!host.commands.includes('workbench.action.closeSidebar'));
    });
});

test('a fresh check that finds the service stopped produces one actionable notification', { timeout: 5000 }, async () => {
    await inExtension({ kind: 'checking' }, async host => {
        const connect = host.registered.get('airk.setupAgent');
        assert.ok(connect, 'Activate the actual Connect Coding Agent command.');
        const probe = host.holdCheck();
        const pending = connect();
        await probe.entered;
        try {
            host.emitState({ kind: 'stopped', version: '1.9.1', explicitlyStopped: false });
            assert.deepEqual(host.notifications, [], 'The pending command owns the refusal notice.');
        } finally { probe.release(); }
        await pending;
        assert.deepEqual(host.notifications, [[
            'AIRK: AIRK Service is stopped. Start it before connecting a coding agent.',
            'Start AIRK Service',
        ]]);
    });
});

test('Start AIRK Service reports starting and removes its own action while the native reply is pending', async () => {
    const stopped: AirkctlState = { kind: 'stopped', version: '1.9.1', explicitlyStopped: false };
    await inExtension(stopped, async host => {
        const start = host.registered.get('airk.serviceStart');
        assert.ok(start, 'Activate the actual Start AIRK Service command.');
        const gate = host.holdStart();
        const pending = start();
        await gate.entered;
        assert.match(host.status.text ?? '', /starting/i);
        assert.equal(host.status.command, undefined);
        assert.match(String(host.status.tooltip), /Wait for the service check to finish/);
        const row = (await sidebarRows(host.provider, 'Setup')).find(item => item.label === 'AIRK Service is starting');
        assert.ok(row);
        assert.equal(row.command, undefined);
        await start();
        assert.equal(host.nativeStarts(), 1);

        gate.release();
        await pending;
        host.emitState({ kind: 'ready', version: '1.9.1', capabilities: [], disabled: [], signature: 'signed' });
        assert.equal(host.status.command, 'airk.showSetup');
    });
});

test('a failed Start restores the stopped status action', async () => {
    const stopped: AirkctlState = { kind: 'stopped', version: '1.9.1', explicitlyStopped: false };
    await inExtension(stopped, async host => {
        const start = host.registered.get('airk.serviceStart');
        assert.ok(start);
        const delayed = host.holdStart();
        const pending = start();
        await delayed.entered;
        try {
            assert.match(host.status.text ?? '', /starting/i);
            assert.deepEqual(host.notifications, []);
        } finally { delayed.release(); }
        assert.equal(await pending, false);
        assert.deepEqual(host.notifications, [[
            'AIRK: AIRK could not reach its local service. Open Service and recovery, check the service, and start it if stopped.',
            'Review Service', 'Check again',
        ]]);
        assert.equal(host.status.command, 'airk.serviceStart');
        assert.match(String(host.status.tooltip), /Click to start AIRK Service/);
        const row = (await sidebarRows(host.provider, 'Setup')).find(item => item.label === 'AIRK Service is not running');
        assert.equal(row?.command?.command, 'airk.serviceStart');
    }, { start: Object.assign(Error('fictional start failure'), { code: 'service_unavailable' }) });
});

const setupOffer: import('../airkctl/bootstrap/controller').InstallerOffer = {
    version: '1.9.1', target: 'x86_64-pc-windows-msvc', name: 'fixture',
    url: 'https://example.invalid/fixture', sha256: 'a'.repeat(64), bytes: 10 * 1024 * 1024,
    signature: 'authenticode', headlessArguments: ['--silent'],
};
const absent: AirkctlState = { kind: 'not_installed', predecessor: false };
const ready: AirkctlState = { kind: 'ready', version: '1.9.1', capabilities: [], disabled: [], signature: 'signed' };

test('a competing window replacing the setup mark prevents native launch', { timeout: 5000 }, async () => {
    const competingMark = { id: 'another-window', installerExited: false };
    await inExtension(absent, async host => {
        await host.registered.get('airk.downloadService')!();
        assert.equal(host.installerDownloads(), 1);
        assert.equal(host.nativeInstallerLaunches(), 0);
        assert.equal(host.markWrites.length, 1);
        assert.deepEqual(host.mark(), competingMark);
    }, { offer: setupOffer, approve: true, competingMark });
});

test('native installer launch rechecks trust, native execution and absence after staging', async t => {
    for (const entry of [
        ['trust', 'Trust this workspace'],
        ['native', 'Native execution is off'],
        ['installed', 'AIRK Service is already installed'],
    ] as const) await t.test(entry[0], async () => {
        await inExtension(absent, async host => {
            await host.registered.get('airk.downloadService')!();
            assert.equal(host.installerDownloads(), 1);
            assert.equal(host.nativeInstallerLaunches(), 0);
            assert.deepEqual(host.markWrites, []);
            assert.equal(host.installTabs(), 1);
            assert.ok(host.setupHtml().includes(entry[1]), host.setupHtml());
        }, { offer: setupOffer, approve: true, denyAtLaunch: entry[0] });
    });
});

test('a second Install is refused while the first command awaits initial discovery', { timeout: 5000 }, async () => {
    await inExtension(absent, async host => {
        const install = host.registered.get('airk.downloadService')!;
        const check = host.holdCheck();
        const first = install();
        await check.entered;
        const reads = host.discoveryReads();
        const second = install();
        const concurrentReads = host.discoveryReads();
        const simultaneousNotice = host.notifications.at(-1);
        check.release();
        await Promise.all([first, second]);
        assert.equal(concurrentReads, reads);
        assert.deepEqual(simultaneousNotice, ['AIRK: Automatic AIRK setup is already running.']);
        assert.equal(host.modals.length, 1);
    }, { offer: setupOffer });
});

test('fresh discovery ends an unresolved recorded attempt only when AIRK is ready', async t => {
    const states: AirkctlState[] = [ready,
        { kind: 'stopped', version: '1.9.1', explicitlyStopped: false },
        absent, { kind: 'updating', program: 'C:/fictional/program' }];
    for (const mark of [true, { id: 'unproved', installerExited: false }]) {
        for (const state of states) await t.test((mark === true ? 'legacy' : 'unproved') + ' / ' + state.kind, async () => {
            await inExtension(state, async host => {
                assert.deepEqual(host.mark(), state.kind === 'ready' ? undefined : mark);
                assert.deepEqual(host.markWrites, state.kind === 'ready' ? [undefined] : []);
            }, { pending: mark });
        });
    }
});

test('a ready result cannot clear a mark replaced while discovery was pending', { timeout: 5000 }, async () => {
    await inExtension(absent, async host => {
        const check = host.holdCheck();
        const pending = host.registered.get('airk.checkAgain')!();
        await check.entered;
        const replacement = { id: 'other-window', installerExited: false };
        try {
            host.setMark(replacement);
            host.emitState(ready);
        } finally { check.release(); }
        await pending;
        assert.deepEqual(host.mark(), replacement);
        assert.deepEqual(host.markWrites, []);
    }, { pending: { id: 'original-window', installerExited: false } });
});

test('the open setup review updates when the installer exits', { timeout: 5000 }, async () => {
    const entered = deferred();
    const exited = deferred();
    await inExtension(absent, async host => {
        const pending = host.registered.get('airk.downloadService')!();
        await entered.promise;
        try {
            await host.registered.get('airk.reviewSetupAttempt')!();
            assert.match(host.setupHtml(), /An AIRK installer is still running/);
        } finally { exited.resolve(); }
        await pending;
        assert.match(host.setupHtml(), /Installer stopped/);
        assert.doesNotMatch(host.setupHtml(), /An AIRK installer is still running/);
        assert.equal(host.installTabs(), 1);
        assert.equal(host.nativeInstallerLaunches(), 1);
        assert.equal((host.mark() as { installerExited: boolean }).installerExited, true);
    }, { offer: setupOffer, approve: true, installerRunning: () => {
        entered.resolve();
        return exited.promise;
    } });
});

test('a failed setup review check is visible and a late reply cannot overwrite a reopened tab', { timeout: 5000 }, async () => {
    await inExtension(absent, async host => {
        const review = host.registered.get('airk.reviewSetupAttempt')!;
        await review();
        const failed = host.holdCheck(Error('fictional review check failure'));
        const failedReview = host.sendSetupMessage({ type: 'setup.check-again' });
        await failed.entered;
        try { assert.match(host.setupHtml(), /Checking the current AIRK installation/); }
        finally { failed.release(); }
        await failedReview;
        assert.match(host.setupHtml(), /AIRK could not check the current installation/);
        assert.match(host.setupHtml(), /disabled>Clear this attempt/);

        const late = host.holdCheck(Error('fictional old tab check failure'));
        const oldReview = host.sendSetupMessage({ type: 'setup.check-again' });
        await late.entered;
        try {
            host.closeSetupTab();
            await review();
            assert.equal(host.installTabs(), 2);
            assert.match(host.setupHtml(), /Setup outcome unknown/);
        } finally { late.release(); }
        const reopened = host.setupHtml();
        await oldReview;
        assert.equal(host.setupHtml(), reopened);
    }, { pending: true });
});

test('Repair Agent Connections reports invalid inventory once and resolves', async () => {
    await inExtension(ready, async host => {
        await host.registered.get('airk.reconnectAgents')!();
        assert.deepEqual(host.notifications, [[
            'AIRK: AIRK could not read the agent configuration inventory.', 'Open Agents', 'Review details',
        ]]);
    }, { agentInventory: { entries: null } });
});

test('a native Start refusal preserves its specific reason and recovery', async () => {
    await inExtension({ kind: 'stopped', version: '1.9.1', explicitlyStopped: false }, async host => {
        assert.equal(await host.registered.get('airk.serviceStart')!(), false);
        assert.deepEqual(host.notifications, [[
            'AIRK: The AIRK service exited (exit status: 1) before it was ready. Open Service and recovery to check the current status.',
            'Review Service', 'Check again',
        ]]);
    }, { startResult: { exitCode: 6, class: 'service_missing', stdout: '', stderr: '',
        error: { airkctl_error: 1, class: 'service_missing', code: 'service_start_failed',
            retryable: false, message: 'the AIRK service exited (exit status: 1) before it was ready' } } });
});

test('a delayed pre-Start check failure presents one notice without launching Start', { timeout: 5000 }, async () => {
    await inExtension({ kind: 'stopped', version: '1.9.1', explicitlyStopped: false }, async host => {
        const check = host.holdCheck(Object.assign(Error('fictional check failure'), { code: 'service_unavailable' }));
        const pending = host.registered.get('airk.serviceStart')!();
        await check.entered;
        try {
            assert.match(host.status.text ?? '', /starting/i);
            assert.equal(host.status.command, undefined);
            assert.deepEqual(host.notifications, []);
        } finally { check.release(); }
        assert.equal(await pending, false);
        assert.equal(host.nativeStarts(), 0);
        assert.equal(host.notifications.length, 1);
        assert.match(host.notifications[0][0], /could not reach its local service/);
        assert.equal(host.status.command, 'airk.serviceStart');
    });
});

test('an unexpected startup check failure explains the actual cause and offers Check again and Show Output', async () => {
    const error = Object.assign(Error('fictional startup connection failure'), { code: 'service_unavailable' });
    await inExtension({ kind: 'checking' }, async host => {
        assert.deepEqual(host.notifications, [[
            'AIRK: AIRK could not reach its local service. Open Service and recovery, check the service, and start it if stopped.',
            'Check again', 'Show Output',
        ]]);
    }, { check: error });
});

test('the automatic installer review uses the approved three-line decision', async t => {
    for (const platform of [
        { target: 'x86_64-pc-windows-msvc', label: 'Windows (x64)', folderEnd: 'AIRK Service\\program', signature: 'authenticode', start: 'Starts at sign-in.' },
        { target: 'aarch64-apple-darwin', label: 'macOS (Arm64)', folderEnd: 'Application Support/AIRK/program',
            signature: 'developer_id', start: 'Starts once. macOS login startup is skipped.' },
        { target: 'x86_64-unknown-linux-gnu', label: 'Linux (x64)', folderEnd: '.local/lib/airk-service',
            signature: 'unsigned_digest', start: 'Starts at sign-in.' },
    ] as const) {
        await t.test(platform.label, async () => {
            const offer: import('../airkctl/bootstrap/controller').InstallerOffer = {
                version: '1.9.1', target: platform.target, name: 'fixture',
                url: 'https://example.invalid/fixture', sha256: 'a'.repeat(64), bytes: 10 * 1024 * 1024,
                signature: platform.signature, headlessArguments: ['--silent'],
            };
            await inExtension({ kind: 'not_installed', predecessor: false }, async host => {
                const install = host.registered.get('airk.downloadService');
                assert.ok(install);
                await install();
                assert.equal(host.modals.length, 1);
                assert.equal(host.modals[0].message, 'Install AIRK Service 1.9.1?');
                const lines = host.modals[0].detail.split('\n');
                assert.equal(lines.length, 3);
                assert.equal(lines[0], 'Installs AIRK Service 1.9.1 for this account on ' + platform.label + ', 10.0 MiB, verified official release.');
                assert.ok(lines[1].startsWith('Folders: ') &&
                    lines[1].endsWith(platform.folderEnd + '. Choose manual installation to pick other folders.'), 'Show the program folder in the decision.');
                assert.equal(lines[2], platform.start);
                assert.ok(host.output.some(line => line.startsWith('AIRK setup indexes folder: ')), 'Put the index location in AIRK Output.');
                assert.ok(host.output.some(line => line.includes('reset acknowledgement')), 'Put predecessor guidance in AIRK Output.');
                assert.equal(host.installerDownloads(), 0);
            }, { offer });
        });
    }
});

test('automatic setup shows every blocked prerequisite and its action before discovery', async () => {
    const offer: import('../airkctl/bootstrap/controller').InstallerOffer = {
        version: '1.9.1', target: 'x86_64-pc-windows-msvc', name: 'fictional-installer.exe',
        url: 'https://example.invalid/installer', sha256: 'c'.repeat(64), bytes: 10 * 1024 * 1024,
        signature: 'authenticode', headlessArguments: ['--silent'],
    };
    await inExtension({ kind: 'gated', reason: 'workspace_untrusted' }, async host => {
        const install = host.registered.get('airk.downloadService');
        assert.ok(install);
        await install();
        assert.equal(host.releaseDiscoveries(), 0);
        assert.equal(host.installerDownloads(), 0);
        assert.equal(host.modals.length, 0);
        await install();
        assert.equal(host.installTabs(), 1);
        assert.equal(host.reveals(), 1);
        const html = host.setupHtml();
        assert.match(html, /Automatic installation needs these changes before it can continue[.]/);
        assert.match(html, /<h2>Use manual installation on this host<[/]h2>/);
        assert.equal(html.match(/>Check again<[/]button>/g)?.length, 1);
        for (const control of ['Manage Workspace Trust', 'Enable Native Execution', 'Install manually', 'Check again', 'Review Setup Attempt']) {
            assert.ok(html.includes(control), 'Show the recovery action ' + control + '.');
        }
        assert.match(html, /disabled[^>]*>Download and install automatically/);
        const commandsBefore = host.commands.length;
        await host.sendSetupMessage({ type: 'setup.prerequisite', id: 'airk.management2.service' });
        assert.equal(host.commands.length, commandsBefore, 'Reject a raw command that is not a rendered prerequisite ID.');
        await host.sendSetupMessage({ type: 'setup.prerequisite', id: 'trusted' });
        assert.deepEqual(host.commands.slice(-1), ['airk.manageWorkspaceTrust']);

        const gate = host.holdCheck(Error('fictional admission read failure'));
        const recheck = host.sendSetupMessage({ type: 'setup.recheck' });
        await gate.entered;
        assert.match(host.setupHtml(), /Checking the current AIRK installation/);
        assert.match(host.setupHtml(), /disabled[^>]*>Download and install automatically/);
        await host.sendSetupMessage({ type: 'setup.prerequisite', id: 'supported' });
        assert.deepEqual(host.commands.slice(-1), ['airk.installationInstructions']);
        await host.sendSetupMessage({ type: 'setup.automatic' });
        assert.equal(host.releaseDiscoveries(), 0);
        gate.release();
        await recheck;
        assert.match(host.setupHtml(), /could not check the current installation/);
        assert.match(host.setupHtml(), /disabled[^>]*>Download and install automatically/);
    }, { offer, blockedSetup: true });
});

test('a late prerequisite check cannot write to a reopened install tab', { timeout: 5000 }, async () => {
    await inExtension({ kind: 'gated', reason: 'workspace_untrusted' }, async host => {
        const install = host.registered.get('airk.downloadService')!;
        await install();
        const check = host.holdCheck(Error('fictional old install tab check failure'));
        const pending = host.sendSetupMessage({ type: 'setup.recheck' });
        await check.entered;
        try {
            assert.match(host.setupHtml(), /Checking the current AIRK installation/);
            host.closeSetupTab();
            await install();
            assert.equal(host.installTabs(), 2);
            assert.match(host.setupHtml(), /Trust this workspace/);
        } finally { check.release(); }
        const reopened = host.setupHtml();
        await pending;
        assert.equal(host.setupHtml(), reopened);
        assert.equal(host.installerDownloads(), 0);
    }, { blockedSetup: true });
});

test('a gated window gives one notification for each observed prerequisite', async () => {
    await inExtension({ kind: 'checking' }, async host => {
        for (const reason of ['workspace_untrusted', 'native_execution_disabled'] as const) {
            host.emitState({ kind: 'gated', reason });
            host.emitState({ kind: 'gated', reason });
        }
        assert.deepEqual(host.notifications, [
            ['AIRK: AIRK is paused until you trust this workspace.', 'Manage Workspace Trust'],
            ['AIRK: Native execution is off. AIRK cannot run on this computer from this window.', 'Enable Native Execution'],
        ]);
    });
});

test('palette commands explain workspace trust or disabled native execution without starting discovery', async t => {
    for (const fixture of [
        { options: { untrusted: true, nativeDisabled: true }, reason: 'AIRK is paused until you trust this workspace.', action: 'Manage Workspace Trust' },
        { options: { nativeDisabled: true }, reason: 'Native execution is off. AIRK cannot run on this computer from this window.', action: 'Enable Native Execution' },
    ]) {
        await t.test(fixture.action, async () => {
            await inExtension({ kind: 'checking' }, async host => {
                const readers = host.discoveryReads();
                for (const id of ['airk.openAdmin', 'airk.setupAgent', 'airk.manageVscodeMcp']) {
                    const command = host.registered.get(id);
                    assert.ok(command);
                    await command();
                }
                assert.deepEqual(host.notifications, Array.from({ length: 3 }, () => ['AIRK: ' + fixture.reason, fixture.action]));
                assert.equal(host.discoveryReads(), readers);
                assert.deepEqual(host.browserOpens, []);
            }, fixture.options);
        });
    }
});

test('Connect Coding Agent opens the folder default form without writing a selection', async t => {
    for (const scenario of ['accept', 'decline', 'covered', 'refused', 'trust changed', 'folder closed'] as const) await t.test(scenario, async () => {
        const connectRequests: string[][] = [], scopeRequests: string[][] = [];
        const prompt = deferred(), answer = deferred();
        const offer = ['Set folder default', 'Not now'];
        const shouldOffer = scenario !== 'covered' && scenario !== 'refused';
        const connected = 'AIRK saved the Codex connection for ' + atlasSetup.folder + '. Restart the agent to connect.';
        await inExtension(ready, async host => {
            const connecting = Promise.resolve(host.registered.get('airk.setupAgent')!());
            if (shouldOffer) {
                await Promise.race([prompt.promise, connecting.then(() => assert.fail('The command closed without offering the form'))]);
                try {
                    assert.deepEqual(host.notifications.at(-1), [connected, ...offer]);
                    assert.deepEqual(host.defaultFolderOpens, []);
                    if (scenario === 'trust changed') host.setTrusted(false);
                    if (scenario === 'folder closed') host.clearOpenFolders();
                } finally {
                    answer.resolve();
                    await connecting;
                }
                if (scenario === 'trust changed' || scenario === 'folder closed') {
                    assert.match(host.notifications.at(-1)?.[0] ?? '', /folder.*changed/i);
                }
            } else {
                await connecting;
                assert.equal(host.notifications.some(row => row.includes(offer[0])), false);
                assert.ok(host.notifications.some(row => row[0].includes(connected)));
                if (scenario === 'refused') assert.ok(host.notifications.some(row => row[0].includes('Check the folder default in Projects.')));
            }
            assert.deepEqual(connectRequests, [['agents', 'connect', '--client', 'codex', '--project-folder', atlasSetup.folder]]);
            assert.deepEqual(scopeRequests, scenario === 'accept' ? [['scope', 'defaults'], ['scope', 'defaults']] : [['scope', 'defaults']]);
            assert.deepEqual(host.defaultFolderOpens, scenario === 'accept' ? [atlasSetup.folder] : []);
            if (scenario === 'accept') {
                assert.equal(host.managementPanels.length, 1);
                assert.deepEqual(host.managementMessages.filter(row => row.type === 'state').at(-1)?.state?.folderDefault,
                    { folder: atlasSetup.folder, sequence: 1 });
                host.managementMessage({ type: 'screen', screen: 'workspace' });
                assert.equal(host.managementMessages.filter(row => row.type === 'state').at(-1)?.state?.folderDefault, undefined);
                assert.ok(scopeRequests.every(argv => argv.join(' ') === 'scope defaults'));
            }
        }, {
            setup: { ...atlasSetup, inScope: false, async status() { return settledReply('ready'); } },
            connectRequests, scopeRequests, agentInventory: noAgentEntries, approve: true,
            indexSetupReply: scenario === 'accept' ? () => assert.fail('Opening the editor does not dispatch an Admin call') : undefined,
            scopeDefaults: scenario === 'refused' ? Error('fixture scope defaults refusal') : { schema: 1, entries: scenario === 'covered' ? [
                { folder: atlasSetup.folder, index_ids: [atlasSetup.index], index_set_ids: [], applied_unix_ms: 1 },
            ] : [] },
            chooseNotification: items => {
                if (!items.includes(offer[0])) return undefined;
                prompt.resolve();
                return answer.promise.then(() => scenario === 'decline' ? 'Not now' : 'Set folder default');
            },
            chooseAgent: items => {
                assert.deepEqual(items.map(({ label, client }) => [label, client]), [
                    ['Claude Code', 'claude'], ['GitHub Copilot', 'vscode'], ['Codex', 'codex'], ['Open Agents', undefined],
                ]);
                return items.find(item => item.client === 'codex');
            },
        });
    });
});

test('Connect Coding Agent rechecks a stale stopped service before deciding it is unavailable', { timeout: 5000 }, async () => {
    await inExtension({ kind: 'stopped', version: '1.9.1', explicitlyStopped: false }, async host => {
        const connect = host.registered.get('airk.setupAgent');
        assert.ok(connect);
        const readers = host.discoveryReads();
        const probe = host.holdCheck();
        const pending = connect();
        await probe.entered;
        try {
            assert.deepEqual(host.notifications, []);
            host.emitState({ kind: 'ready', version: '1.9.1', capabilities: [], disabled: [], signature: 'signed' });
        } finally { probe.release(); }
        await pending;
        assert.equal(host.discoveryReads(), readers + 1);
        assert.deepEqual(host.notifications, [['AIRK: Open a local folder to connect an agent to it.', 'Open Agents']]);
    });
});

test('Open Management in Browser waits for an in-flight startup check', { timeout: 5000 }, async () => {
    await inExtension({ kind: 'checking' }, async host => {
        const open = host.registered.get('airk.openAdmin');
        assert.ok(open);
        const readers = host.discoveryReads();
        const probe = host.holdCheck();
        const pending = open();
        await probe.entered;
        try {
            assert.deepEqual(host.browserOpens, []);
            assert.deepEqual(host.notifications, []);
            host.emitState({ kind: 'ready', version: '1.9.1', capabilities: [], disabled: [], signature: 'signed' });
        } finally { probe.release(); }
        await pending;
        assert.equal(host.discoveryReads(), readers + 1);
        assert.deepEqual(host.browserOpens, [['--page', 'overview']]);
        assert.deepEqual(host.notifications, []);
    });
});
