// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import Module from 'node:module';
import test from 'node:test';

import { Airkctl as RealAirkctl, type AirkctlOptions } from '../airkctl';
import type { AirkctlState } from '../airkctl/states';

type Child = { label?: string; command?: { command: string } };
type ViewProvider = { getChildren(item?: Child): readonly Child[] | PromiseLike<readonly Child[]> };
type Command = (...args: unknown[]) => unknown;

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
    installTabs(): number;
    reveals(): number;
    modals: { message: string; detail: string }[];
    output: string[];
    installerDownloads(): number;
    releaseDiscoveries(): number;
    setupHtml(): string;
    sendSetupMessage(message: unknown): Promise<void>;
}) => Promise<void>, options: {
    check?: Error;
    start?: Error;
    blockedSetup?: boolean;
    untrusted?: boolean;
    nativeDisabled?: boolean;
    offer?: import('../airkctl/bootstrap/controller').InstallerOffer;
} = {}): Promise<void> {
    const disposable = () => ({ dispose() {} });
    const commands: string[] = [];
    const registered = new Map<string, Command>();
    const notifications: string[][] = [];
    const browserOpens: (readonly string[])[] = [];
    const modals: { message: string; detail: string }[] = [];
    const output: string[] = [];
    let workbenchOpens = 0;
    let nativeStarts = 0;
    let discoveryReads = 0;
    let installTabs = 0;
    let reveals = 0;
    let provider: ViewProvider | undefined;
    let stateListener: ((state: AirkctlState) => void) | undefined;
    let startEntered: (() => void) | undefined;
    let startRelease: (() => void) | undefined;
    let startGate: Promise<void> | undefined;
    let installerDownloads = 0;
    let releaseDiscoveries = 0;
    let setupHtml = '';
    let setupMessage: ((message: unknown) => unknown) | undefined;
    let checkEntered: (() => void) | undefined;
    let checkRelease: (() => void) | undefined;
    let checkGate: Promise<void> | undefined;
    let checkError: Error | undefined;
    const status = { text: '', tooltip: '', command: undefined as string | undefined, show() {}, dispose() {} };
    const suppress = { name: 'fictional AIRK', fsPath: 'C:/fictional/airk' };
    const report = async (...args: string[]) => { notifications.push(args); return undefined; };
    const editor = {
        ExtensionMode: { Production: 1, Test: 3 },
        StatusBarAlignment: { Left: 1 },
        ProgressLocation: { Notification: 15 },
        ViewColumn: { Active: 1 },
        TreeItem: class { constructor(readonly label: string) {} },
        TreeItemCollapsibleState: { None: 0, Collapsed: 1, Expanded: 2 },
        ThemeIcon: class { constructor(readonly id: string) {} },
        EventEmitter: class { event() { return disposable(); } fire() {} dispose() {} },
        Disposable: { from: (...subscriptions: { dispose(): void }[]) => ({ dispose: () => subscriptions.forEach(item => item.dispose()) }) },
        env: options.blockedSetup ? { remoteName: 'fictional-remote' } : {},
        window: {
            createOutputChannel: () => ({ ...disposable(), appendLine: (line: string) => { output.push(line); } }),
            createStatusBarItem: () => status,
            createWebviewPanel: () => {
                installTabs++;
                return {
                ...disposable(), reveal: () => { reveals++; },
                onDidDispose: disposable,
                webview: {
                    set html(value: string) { setupHtml = value; },
                    onDidReceiveMessage: (listener: (message: unknown) => unknown) => {
                        setupMessage = listener;
                        return disposable();
                    },
                },
                };
            },
            createTreeView(view: string, options: { treeDataProvider: typeof provider }) {
                assert.equal(view, 'airk.workbenchLauncher');
                provider = options.treeDataProvider;
                return { visible: true, ...disposable(), onDidChangeVisibility: disposable };
            },
            onDidChangeWindowState: disposable,
            showInformationMessage: report,
            showWarningMessage: async (...args: unknown[]) => {
                if (typeof args[1] === 'object' && args[1] !== null && 'modal' in args[1]) {
                    modals.push({ message: String(args[0]), detail: String(Reflect.get(args[1], 'detail')) });
                    return undefined;
                }
                return report(...args.map(String));
            },
            showQuickPick: async (items: { value?: string }[]) =>
                items.find(item => item.value === 'automatic'),
            withProgress: async (_options: unknown, run: (progress: unknown, token: unknown) => unknown) =>
                run({ report() {} }, { onCancellationRequested: disposable }),
            showErrorMessage: report,
        },
        workspace: {
            workspaceFolders: [],
            isTrusted: !options.blockedSetup && !options.untrusted,
            getConfiguration: () => ({ inspect: () => ({ defaultValue: true, globalValue: !options.blockedSetup && !options.nativeDisabled }), get: (key: string) => key !== 'mcp.registrationEnabled' }),
            onDidChangeWorkspaceFolders: disposable,
            onDidGrantWorkspaceTrust: disposable,
            onDidChangeConfiguration: disposable,
        },
        commands: {
            registerCommand: (name: string, action: Command) => { registered.set(name, action); return disposable(); },
            executeCommand: async (command: string) => { commands.push(command); },
        },
    };
    const mockRegistration = { ...disposable(), open: async () => { workbenchOpens++; }, isOpen: () => false };
    const loader = Module as unknown as { _load(name: string, ...args: unknown[]): unknown };
    const original = loader._load;
    loader._load = (name, ...args) => {
        if (name === 'vscode') return editor;
        if (name === './airkctl/index') return {
            ...original.call(loader, name, ...args) as object,
            Airkctl: class {
                private commandChecks = 0;
                constructor(private readonly options: Pick<AirkctlOptions, 'gate'>) {}
                get state() { return state; }
                get checkingForCommand() { return this.commandChecks > 0; }
                checkForCommand = RealAirkctl.prototype.checkForCommand;
                async openAdmin(args: readonly string[]) {
                    browserOpens.push([...args]);
                    return { class: 'success' };
                }
                async check() {
                    discoveryReads++;
                    checkEntered?.();
                    if (checkGate) await checkGate;
                    const heldError = checkError;
                    checkEntered = undefined;
                    checkRelease = undefined;
                    checkError = undefined;
                    if (heldError) throw heldError;
                    if (options.check) throw options.check;
                    return state;
                }
                async start() {
                    nativeStarts++;
                    startEntered?.();
                    await startGate;
                    if (options.start) throw options.start;
                    return { class: 'success' };
                }
                onDidChangeState = (listener: (state: AirkctlState) => void) => {
                    stateListener = listener;
                    return disposable();
                };
                dispose() {}
            },
        };
        if (name === './airkctl/features/explorerHost') return {
            AirkctlExplorerHost: class { async refresh() {} dispose() {} },
        };
        if (name === './airkctl/bootstrap/system') return {
            SystemInstaller: class {
                async discover() { releaseDiscoveries++; return options.offer; }
                async downloadAndVerify() { installerDownloads++; throw Error('Declining must not download'); }
            },
        };
        if (name === './management/index') return { registerManagementVscode: () => disposable() };
        if (name === './workbench/index') return {
            ...original.call(loader, name, ...args) as object,
            registerWorkbenchVscode: () => mockRegistration,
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
            globalState: { get: (key: string) => options.blockedSetup && key === 'airk.installation.pending' ? true : undefined },
        } as unknown as Parameters<typeof entry.activate>[0]);
        try {
            await active.whenReady();
            assert.ok(provider, 'Activation must register the AIRK view.');
            await verify({
                provider, commands, registered, notifications, status, workbenchOpens: () => workbenchOpens, nativeStarts: () => nativeStarts,
                browserOpens, discoveryReads: () => discoveryReads, installTabs: () => installTabs, reveals: () => reveals,
                modals, output, installerDownloads: () => installerDownloads,
                releaseDiscoveries: () => releaseDiscoveries, setupHtml: () => setupHtml,
                sendSetupMessage: async message => { await setupMessage?.(message); },
                emitState: next => { state = next; stateListener?.(next); },
                holdStart: () => {
                    let entered!: () => void, release!: () => void;
                    const enteredPromise = new Promise<void>(resolve => { entered = resolve; });
                    startGate = new Promise<void>(resolve => { release = resolve; });
                    startEntered = entered;
                    startRelease = release;
                    return { entered: enteredPromise, release: () => { startRelease?.(); startGate = undefined; } };
                },
                holdCheck: error => {
                    let entered!: () => void, release!: () => void;
                    const enteredPromise = new Promise<void>(resolve => { entered = resolve; });
                    checkGate = new Promise<void>(resolve => { release = resolve; });
                    checkEntered = entered;
                    checkRelease = release;
                    checkError = error;
                    return { entered: enteredPromise, release: () => { checkRelease?.(); checkGate = undefined; } };
                },
            });
        } finally { for (const subscription of subscriptions) subscription.dispose(); }
    } finally { loader._load = original; }
}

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
            'AIRK: AIRK Service is installed but not running.',
            'Start', 'Check again',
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
        assert.equal(host.status.command, 'airk.workbench2.open');
    });
});

test('a failed Start restores the stopped status action', async () => {
    const stopped: AirkctlState = { kind: 'stopped', version: '1.9.1', explicitlyStopped: false };
    await inExtension(stopped, async host => {
        const start = host.registered.get('airk.serviceStart');
        assert.ok(start);
        await assert.rejects(async () => start(), /fictional start failure/);
        assert.equal(host.status.command, 'airk.serviceStart');
        assert.match(String(host.status.tooltip), /Click to start AIRK Service/);
        const row = (await sidebarRows(host.provider, 'Setup')).find(item => item.label === 'AIRK Service is not running');
        assert.equal(row?.command?.command, 'airk.serviceStart');
    }, { start: Error('fictional start failure') });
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
