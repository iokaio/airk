// SPDX-License-Identifier: Apache-2.0
import * as path from 'node:path';
import * as vscode from 'vscode';
import type { AirkctlSession } from '../airkctl/session';
import { AirkctlToolSession } from '../airkctl/tools';
import type { AirkctlExplorerHost } from '../airkctl/features/explorerHost';
import { initialState, projectSearch, toggle, withQuery } from './model';
import { indexedRelativePath, parseWebviewMessage, type IndexedRoot, type MissingRoot, type SearchState, type WebviewMessage } from './contracts';
import { freshNonce, workbenchHtml } from './webview';

const MAX_SELECTION = 32;
const inside = (child: string, parent: string): boolean => { const relative = path.relative(parent, child); return relative === '' || !relative.startsWith(`..${path.sep}`) && relative !== '..' && !path.isAbsolute(relative); };
const record = (value: unknown): Record<string, unknown> => value && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : {};
const toolBody = (value: unknown): Record<string, unknown> => {
    const envelope = record(value), content = Array.isArray(envelope.content) ? envelope.content : [];
    const text = content.map(record).find(part => part.type === 'text')?.text;
    if (envelope.isError === true) throw new Error(typeof text === 'string' ? text.slice(0, 4096) : 'AIRK refused the Workbench search.');
    if (typeof text !== 'string') throw new Error('AIRK returned no complete combined result.');
    try { return record(JSON.parse(text)); } catch { throw new Error('AIRK returned an invalid combined result.'); }
};

export interface WorkbenchSearchDependencies {
    readonly session: AirkctlSession;
    readonly host: AirkctlExplorerHost;
    readonly output: Pick<vscode.OutputChannel, 'appendLine'>;
    readonly openIndexing?: (root: string) => Thenable<unknown> | Promise<unknown>;
}

export class WorkbenchSearchPanel implements vscode.Disposable {
    private panel?: vscode.WebviewPanel;
    private state: SearchState = initialState();
    private disposed = false;
    private generation = 0;
    private activeTransport?: AirkctlToolSession;
    private readonly listeners: vscode.Disposable[] = [];

    constructor(private readonly context: vscode.ExtensionContext, private readonly deps: WorkbenchSearchDependencies) {}

    snapshot(): SearchState { return structuredClone(this.state); }

    async open(query?: string): Promise<void> {
        if (this.disposed) throw new Error('AIRK Workbench is closed.');
        if (!this.panel) this.create();
        else this.panel.reveal(vscode.ViewColumn.Active, false);
        if (query) this.state = withQuery(this.state, query);
        this.send();
        if (query) await this.search(query);
    }

    private create(): void {
        const panel = vscode.window.createWebviewPanel(WORKBENCH2_VIEW_TYPE_CONST, 'AIRK Workbench', vscode.ViewColumn.Active, {
            enableScripts: true, enableCommandUris: false, retainContextWhenHidden: true, localResourceRoots: [],
        });
        panel.iconPath = vscode.Uri.joinPath(this.context.extensionUri, 'images', 'airk.svg');
        panel.webview.html = workbenchHtml(freshNonce());
        this.panel = panel;
        this.listeners.push(panel.webview.onDidReceiveMessage(raw => { const message = parseWebviewMessage(raw); if (!message) { this.error('The Workbench request is invalid or exceeds its byte limit.'); return; } void this.receive(message).catch(error => this.error(error instanceof Error ? error.message : String(error))); }),
            panel.onDidDispose(() => { if (this.panel === panel) { this.panel = undefined; this.generation++; this.cancelRead(); for (const listener of this.listeners.splice(0)) listener.dispose(); } }));
    }

    async search(queryInput: string): Promise<void> {
        const query = queryInput.trim();
        if (!query) { this.error('Enter a search query.'); return; }
        this.cancelRead();
        const generation = ++this.generation;
        this.state = withQuery(this.state, query, true); this.send();
        let transport: AirkctlToolSession | undefined;
        try {
            const { indexes, sets, missing } = await this.workspaceIndexes();
            if (generation !== this.generation || this.disposed) return;
            if (!indexes.length) {
                this.state = { ...this.state, busy: false, initialized: true, error: missing.length ? 'No indexed folders are available yet. Index a listed workspace folder, then retry; the query is retained.' : 'No AIRK index belongs to the active workspace.', results: [], coverage: [], partial: true, missing, roots: [] }; this.send(); return;
            }
            transport = new AirkctlToolSession(this.deps.session, { open: { indexes: indexes.map(index => index.id), sets } });
            this.activeTransport = transport;
            const response = await transport.request('tools/call', { name: 'airk_find_code', arguments: { query, limit: 32, max_bytes: 65536, detail: true, response_mode: 'full' } }, 90_000);
            if (generation !== this.generation || this.disposed) return;
            this.state = projectSearch(toolBody(response), indexes, missing, this.state); this.send();
        } catch (error) {
            if (generation !== this.generation || this.disposed) return;
            this.error(error instanceof Error ? error.message : String(error));
        } finally {
            transport?.close();
            if (this.activeTransport === transport) this.activeTransport = undefined;
        }
    }

    async workspaceIndexes(): Promise<{ indexes: IndexedRoot[]; sets: string[]; missing: MissingRoot[] }> {
        await this.deps.host.windowScope.loadChoices();
        await this.deps.host.windowScope.readIndexSets();
        const choices = this.deps.host.windowScope.searchScopeChoices();
        const folders = (vscode.workspace.workspaceFolders ?? []).filter(folder => folder.uri.scheme === 'file' || folder.uri.scheme === 'vscode-remote');
        const indexes = (choices?.indexes ?? []).flatMap(value => {
            const item = record(value), backing = record(item.backing), id = item.id, root = backing.root;
            if (typeof id !== 'string' || typeof root !== 'string' || item.tombstone === true) return [];
            if (!folders.some(folder => inside(root, folder.uri.fsPath) || inside(folder.uri.fsPath, root))) return [];
            return [{ id, root, name: typeof item.name === 'string' ? item.name : path.basename(root) }];
        }).slice(0, MAX_SELECTION);
        const indexedRoots = indexes.map(index => path.resolve(index.root));
        const missing: MissingRoot[] = [];
        for (const folder of folders) {
            let entries: [string, vscode.FileType][] = [];
            try { entries = await vscode.workspace.fs.readDirectory(folder.uri); }
            catch { /* A provider that cannot enumerate still gets exact indexed roots, without inventing missing ones. */ }
            for (const [name, type] of entries) {
                if (name.startsWith('.') || !(type & vscode.FileType.Directory) || (type & vscode.FileType.SymbolicLink)) continue;
                const root = vscode.Uri.joinPath(folder.uri, name).fsPath;
                if (!indexedRoots.some(indexed => inside(indexed, root) || inside(root, indexed))) missing.push({ root, name });
            }
        }
        const unique = [...new Map(missing.map(row => [path.resolve(row.root), row])).values()];
        const sets = [...new Set(indexes.flatMap(index => choices?.indexSets?.[index.id] ?? []))].slice(0, MAX_SELECTION);
        if (indexes.length && !sets.length) throw new Error('The indexed workspace roots are not in a readable index set. Choose an index set in AIRK Indexing.');
        return { indexes, sets, missing: unique };
    }

    async openResult(id: string): Promise<void> {
        const result = this.state.results.find(item => item.id === id);
        if (!result) throw new Error('The selected Workbench result is no longer current. Search again.');
        const relative = indexedRelativePath(result.relative);
        if (!relative) throw new Error('The cited Workbench path is not a canonical indexed-relative path.');
        const sourceRoot = path.resolve(result.root), target = path.resolve(sourceRoot, ...relative.split('/'));
        if (!inside(target, sourceRoot)) throw new Error('The cited Workbench path escapes its indexed source root.');
        const folder = (vscode.workspace.workspaceFolders ?? []).find(item => inside(result.root, item.uri.fsPath) || inside(item.uri.fsPath, result.root));
        if (!folder) throw new Error('The indexed source is not open in this workspace window.');
        const workspaceRoot = path.resolve(folder.uri.fsPath);
        if (!inside(target, workspaceRoot)) throw new Error('The cited Workbench path escapes its workspace folder.');
        const uri = vscode.Uri.joinPath(folder.uri, path.relative(workspaceRoot, target));
        const dirty = vscode.workspace.textDocuments.some(document => document.uri.toString() === uri.toString() && document.isDirty);
        if (/\.(txt|md|rs|ts|tsx|js|jsx|json|toml|yaml|yml|py|c|h|cpp|cc|java|kt|go|cs)$/i.test(result.relative)) {
            await vscode.window.showTextDocument(uri, { viewColumn: vscode.ViewColumn.Active, preview: true, selection: new vscode.Range(result.startLine - 1, 0, result.startLine - 1, 0), preserveFocus: false });
        } else {
            await vscode.commands.executeCommand('vscode.open', uri, { viewColumn: vscode.ViewColumn.Active });
        }
        this.deps.output.appendLine(`AIRK Workbench opened ${result.relative}:${result.startLine}${dirty ? ' (unsaved editor content retained)' : ''}.`);
    }

    private async receive(message: WebviewMessage): Promise<void> {
        if (message.type === 'ready') { this.send(); return; }
        if (message.type === 'search') { await this.search(message.query); return; }
        if (message.type === 'open') { await this.openResult(message.id); return; }
        if (message.type === 'context' || message.type === 'pin') { this.state = toggle(this.state, message.type === 'context' ? 'context' : 'pinned', message.id); this.send(); return; }
        if (message.type === 'index') {
            const missing = this.state.missing.find(item => item.root === message.root);
            if (!missing) throw new Error('Choose Index this folder from the current missing-index list.');
            await (this.deps.openIndexing ? this.deps.openIndexing(missing.root) : vscode.commands.executeCommand('airk.explorer.open', 'indexing/library'));
            this.state = withQuery(this.state, this.state.query); this.send();
        }
    }
    private error(message: string): void {
        this.state = { ...this.state, busy: false, initialized: true, error: message }; this.send();
    }
    private send(): void { void this.panel?.webview.postMessage({ type: 'state', state: this.state }); }
    private cancelRead(): void { this.activeTransport?.close(); this.activeTransport = undefined; }
    dispose(): void { if (this.disposed) return; this.disposed = true; this.generation++; this.cancelRead(); for (const listener of this.listeners.splice(0)) listener.dispose(); this.panel?.dispose(); this.panel = undefined; }
}

const WORKBENCH2_VIEW_TYPE_CONST = 'airk.workbench2';