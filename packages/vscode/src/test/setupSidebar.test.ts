// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import Module from 'node:module';
import test from 'node:test';

test('the AIRK sidebar shows setup and routes without opening or closing its editor', async () => {
    const state = { kind: 'not_installed', predecessor: false };
    const disposable = () => ({ dispose() {} });
    const commands: string[] = [];
    let workbenchOpens = 0;
    let provider: { getChildren(): readonly { label?: string }[] | PromiseLike<readonly { label?: string }[]> } | undefined;
    const suppress = { name: 'fictional AIRK', fsPath: 'C:/fictional/airk' };
    const editor = {
        ExtensionMode: { Production: 1, Test: 3 },
        StatusBarAlignment: { Left: 1 },
        TreeItem: class { constructor(readonly label: string) {} },
        TreeItemCollapsibleState: { None: 0, Collapsed: 1, Expanded: 2 },
        ThemeIcon: class { constructor(readonly id: string) {} },
        EventEmitter: class { event() { return disposable(); } fire() {} dispose() {} },
        Disposable: { from: (...subscriptions: { dispose(): void }[]) => ({ dispose: () => subscriptions.forEach(item => item.dispose()) }) },
        env: {},
        window: {
            createOutputChannel: () => ({ ...disposable(), appendLine() {} }),
            createStatusBarItem: () => ({ ...disposable(), show() {} }),
            createTreeView(view: string, options: { treeDataProvider: typeof provider }) {
                assert.equal(view, 'airk.workbenchLauncher');
                provider = options.treeDataProvider;
                return { visible: true, ...disposable(), onDidChangeVisibility: disposable };
            },
            onDidChangeWindowState: disposable,
            showInformationMessage: async () => undefined,
        },
        workspace: {
            workspaceFolders: [],
            isTrusted: true,
            getConfiguration: () => ({ inspect: () => ({ defaultValue: true }) }),
            onDidChangeWorkspaceFolders: disposable,
            onDidGrantWorkspaceTrust: disposable,
            onDidChangeConfiguration: disposable,
        },
        commands: {
            registerCommand: disposable,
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
                state = state;
                async check() { return state; }
                onDidChangeState = disposable;
                dispose() {}
            },
        };
        if (name === './airkctl/features/explorerHost') return {
            AirkctlExplorerHost: class { async refresh() {} dispose() {} },
        };
        if (name === './management/index') return { registerManagementVscode: () => disposable() };
        if (name === './workbench/index') return {
            ...original.call(loader, name, ...args) as object,
            registerWorkbenchVscode: () => mockRegistration,
        };
        return original.call(loader, name, ...args);
    };
    try {
        const entry: typeof import('../serviceExtension') = require('../serviceExtension');
        const subscriptions: { dispose(): void }[] = [];
        const active = await entry.activate({
            subscriptions, extension: { packageJSON: { version: '1.9.1' } },
            extensionMode: 1, extensionUri: suppress, globalStorageUri: suppress,
            globalState: { get: () => undefined },
        } as unknown as Parameters<typeof entry.activate>[0]);
        try {
            await active.whenReady();
            assert.ok(provider, 'Activation must register the AIRK view.');
            const labels = (await provider.getChildren()).map(item => item.label);
            for (const expected of ['AIRK Service is not installed', 'Open Workbench', 'Open Management', 'Recent projects']) {
                assert.ok(labels.includes(expected), String(expected) + ' belongs in the sidebar.');
            }
            assert.equal(workbenchOpens, 0);
            assert.ok(!commands.includes('workbench.action.closeSidebar'));
        } finally {
            for (const subscription of subscriptions) subscription.dispose();
        }
    } finally { loader._load = original; }
});
