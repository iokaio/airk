// SPDX-License-Identifier: Apache-2.0
// The parts of the VS Code API that this extension uses, for tests in Node. It
// records what the extension asked for and lets a test act as the user.
import Module from 'node:module';
import * as path from 'node:path';

export class Emitter<T> {
    readonly listeners = new Set<(value: T) => unknown>();
    readonly event = (listener: (value: T) => unknown) => { this.listeners.add(listener); return { dispose: () => { this.listeners.delete(listener); } }; };
    fire(value: T): void { for (const listener of [...this.listeners]) { listener(value); } }
    dispose(): void { this.listeners.clear(); }
}
class Uri {
    constructor(readonly scheme: string, readonly fsPath: string) {}
    static file(value: string) { return new Uri('file', value); }
    static parse(value: string) { return new Uri(value.split(':')[0], value); }
    static joinPath(base: Uri, ...parts: string[]) { return new Uri(base.scheme, path.join(base.fsPath, ...parts)); }
    toString() { return this.scheme === 'file' ? `file://${this.fsPath}` : this.fsPath; }
}
export class Position { constructor(readonly line: number, readonly character: number) {} }
export class Range {
    readonly start: Position; readonly end: Position;
    constructor(a: number, b: number, c: number, d: number) { this.start = new Position(a, b); this.end = new Position(c, d); }
}
export class FakeWebview {
    html = ''; options: unknown;
    readonly posts: any[] = [];
    readonly received = new Emitter<unknown>();
    readonly onDidReceiveMessage = this.received.event;
    async postMessage(message: unknown) { this.posts.push(message); return true; }
    /** The page sends one message. */
    send(message: unknown) { this.received.fire(message); }
}
export class FakeView {
    readonly webview = new FakeWebview();
    visible = true;
    readonly disposed = new Emitter<void>(); readonly visibility = new Emitter<void>();
    readonly onDidDispose = this.disposed.event; readonly onDidChangeVisibility = this.visibility.event;
    show(visible: boolean) { this.visible = visible; this.visibility.fire(); }
}
export class FakePanel {
    readonly webview = new FakeWebview();
    visible = true; viewColumn = 1; iconPath: unknown; reveals = 0;
    readonly disposed = new Emitter<void>(); readonly viewState = new Emitter<void>();
    readonly onDidDispose = this.disposed.event; readonly onDidChangeViewState = this.viewState.event;
    constructor(readonly viewType: string, readonly title: string, readonly column: unknown, readonly panelOptions: unknown) {}
    reveal() { this.reveals++; }
    dispose() { this.disposed.fire(); }
}
class Memento {
    readonly values = new Map<string, unknown>();
    get(key: string, fallback?: unknown) { return this.values.has(key) ? this.values.get(key) : fallback; }
    async update(key: string, value: unknown) { if (value === undefined) { this.values.delete(key); } else { this.values.set(key, value); } }
    keys() { return [...this.values.keys()]; }
}

export function fakeVscode() {
    const settings = new Map<string, unknown>(), writes: { key: string; value: unknown; target: unknown }[] = [];
    const messages: { kind: 'info' | 'warning' | 'error'; text: string; choices: string[] }[] = [];
    const executed: { command: string; args: unknown[] }[] = [], registered = new Map<string, (...args: unknown[]) => unknown>();
    const providers = new Map<string, { provider: { resolveWebviewView(view: unknown): void }; options: any }>(), panels: FakePanel[] = [];
    const serializers = new Map<string, { deserializeWebviewPanel(panel: unknown, state: unknown): Promise<void> }>();
    const configuration = new Emitter<{ affectsConfiguration(key: string): boolean }>(), trust = new Emitter<void>(), focus = new Emitter<{ focused: boolean }>();
    const editor = new Emitter<void>(), edited = new Emitter<void>(), saved = new Emitter<void>();
    const remove = <K, V>(map: Map<K, V>, key: K) => ({ dispose: () => { map.delete(key); } });
    const api = {
        settings, writes, messages, executed, registered, providers, panels, serializers, configuration, trust, focus, editor, edited, saved,
        refuseSettings: false,
        defaults: new Map<string, unknown>(),
        workspaceSettings: new Map<string, unknown>(),
        folderSettings: new Map<string, unknown>(),
        beforeUpdate: undefined as (() => Promise<void>) | undefined,
        /** The choice in each notification, by its text. */
        answer: (_text: string, _choices: string[]): string | undefined => undefined,
        opened: [] as { path: string; options: any }[], external: [] as string[], clipboardText: [] as string[], written: [] as { path: string; text: string }[],
        savePath: undefined as string | undefined, documentLines: 100, status: undefined as any, output: [] as string[],
        Uri, Position, Range, EventEmitter: Emitter,
        ConfigurationTarget: { Global: 1, Workspace: 2 }, StatusBarAlignment: { Left: 1, Right: 2 }, ViewColumn: { Active: -1, Beside: -2 },
        ExtensionMode: { Production: 1, Development: 2, Test: 3 }, EnvironmentVariableMutatorType: { Replace: 1, Append: 2, Prepend: 3 },
        McpHttpServerDefinition: class { constructor(readonly label: string, readonly uri: unknown, readonly headers: unknown, readonly version: string) {} },
        env: {
            remoteName: undefined as string | undefined,
            clipboard: { writeText: async (text: string) => { api.clipboardText.push(text); } },
            openExternal: async (uri: Uri) => { api.external.push(uri.fsPath); return true; },
        },
        workspace: {
            isTrusted: true, name: 'fixture', workspaceFolders: undefined as { uri: Uri }[] | undefined,
            onDidChangeConfiguration: configuration.event, onDidGrantWorkspaceTrust: trust.event, onDidChangeTextDocument: edited.event, onDidSaveTextDocument: saved.event,
            getConfiguration: (section: string) => ({
                get: (key: string, fallback?: unknown) => settings.has(`${section}.${key}`) ? settings.get(`${section}.${key}`) : fallback,
                inspect: (key: string) => {
                    const name = `${section}.${key}`;
                    return {
                        defaultValue: api.defaults.get(name), globalValue: settings.get(name),
                        workspaceValue: api.workspaceSettings.get(name),
                        workspaceFolderValue: api.folderSettings.get(name),
                    };
                },
                async update(key: string, value: unknown, target: unknown) {
                    if (api.beforeUpdate) { await api.beforeUpdate(); }
                    if (api.refuseSettings) { throw new Error('User settings are read-only'); }
                    const name = `${section}.${key}`;
                    writes.push({ key: name, value, target });
                    if (value === undefined) { settings.delete(name); } else { settings.set(name, value); }
                    configuration.fire({ affectsConfiguration: asked => name === asked || name.startsWith(asked + '.') });
                },
            }),
            openTextDocument: async (uri: Uri) => ({ uri, lineCount: api.documentLines, validateRange: (range: Range) => range }),
            fs: { writeFile: async (uri: Uri, bytes: Uint8Array) => { api.written.push({ path: uri.fsPath, text: Buffer.from(bytes).toString('utf8') }); } },
        },
        window: {
            activeTextEditor: undefined as unknown,
            onDidChangeWindowState: focus.event, onDidChangeActiveTextEditor: editor.event,
            createOutputChannel: () => ({ appendLine: (line: string) => { api.output.push(line); }, show: () => { executed.push({ command: 'output.show', args: [] }); }, dispose() {} }),
            createStatusBarItem: () => api.status = { text: '', tooltip: '', command: '', show() {}, dispose() {} },
            registerWebviewViewProvider: (id: string, provider: any, options: any) => { providers.set(id, { provider, options }); return remove(providers, id); },
            registerWebviewPanelSerializer: (id: string, serializer: any) => { serializers.set(id, serializer); return remove(serializers, id); },
            createWebviewPanel: (type: string, title: string, column: unknown, options: unknown) => { const panel = new FakePanel(type, title, column, options); panels.push(panel); return panel; },
            showTextDocument: async (document: { uri: Uri }, options: unknown) => { api.opened.push({ path: document.uri.fsPath, options }); },
            showSaveDialog: async () => api.savePath === undefined ? undefined : Uri.file(api.savePath),
            showQuickPick: async (items: { label: string }[]) => items.find(item => item.label === api.answer('pick', items.map(row => row.label))),
            ...Object.fromEntries((['Information', 'Warning', 'Error'] as const).map(name => [`show${name}Message`, async (text: string, ...choices: string[]) => {
                messages.push({ kind: name === 'Information' ? 'info' : name === 'Warning' ? 'warning' : 'error', text, choices });
                return api.answer(text, choices);
            }])),
        },
        commands: {
            registerCommand: (command: string, action: (...args: unknown[]) => unknown) => { registered.set(command, action); return remove(registered, command); },
            executeCommand: async (command: string, ...args: unknown[]) => { executed.push({ command, args }); return registered.get(command)?.(...args); },
        },
        lm: { registerMcpServerDefinitionProvider: () => ({ dispose() {} }) },
    };
    return api;
}
export type FakeVscode = ReturnType<typeof fakeVscode>;

/** Loads one module of the extension, and everything it needs, against `vscode`. */
export function withVscode<T>(vscode: FakeVscode, load: () => T): T {
    const loader = Module as unknown as { _load(name: string, ...args: unknown[]): unknown }, original = loader._load;
    const own = path.join(__dirname, '..') + path.sep, tests = __dirname + path.sep;
    // A module keeps the API that it was loaded with, so each fixture loads its own copy.
    for (const file of Object.keys(require.cache)) { if (file.startsWith(own) && !file.startsWith(tests)) { delete require.cache[file]; } }
    loader._load = function (name, ...args) { return name === 'vscode' ? vscode : original.call(this, name, ...args); };
    try { return load(); } finally { loader._load = original; }
}

export function fakeContext(vscode: FakeVscode, extensionPath: string, version = '1.9.201', mode = vscode.ExtensionMode.Test) {
    return {
        extension: { id: 'iokaio.airk', packageJSON: { version } }, extensionPath, extensionUri: vscode.Uri.file(extensionPath), extensionMode: mode,
        globalState: new Memento(), workspaceState: new Memento(), globalStorageUri: vscode.Uri.file(path.join(extensionPath, 'storage')),
        environmentVariableCollection: { get: () => undefined, delete() {} }, subscriptions: [] as { dispose(): unknown }[],
    };
}
