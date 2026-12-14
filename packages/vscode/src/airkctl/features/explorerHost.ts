// SPDX-License-Identifier: Apache-2.0
import * as path from 'node:path';
import * as vscode from 'vscode';
import { waitingForService } from '../states';
import type { Airkctl } from '../index';
import type { LaunchSpec } from '../../model';
import { displayPath } from '../../explorerSource';
import { libraryCommands, WindowScope } from './windowScope';
import { WindowAgents } from './windowAgents';

/** One registered project as `airk projects --output json` lists it. */
export interface ProjectRow { project: string; root: string; data_root: string; collection: string; name?: string }

/** Parse the `projects` document; malformed rows are dropped, never invented. */
export function projectRows(value: unknown): ProjectRow[] {
    const projects = value && typeof value === 'object' ? (value as { projects?: unknown }).projects : undefined;
    if (!Array.isArray(projects)) { return []; }
    return projects.flatMap(row => {
        const item = row as Record<string, unknown>;
        return typeof item?.project === 'string' && /^[0-9a-f]{64}$/.test(item.project) && typeof item.root === 'string'
            && typeof item.data_root === 'string' && typeof item.collection === 'string'
            ? [{ project: item.project, root: item.root, data_root: item.data_root, collection: item.collection, ...(typeof item.name === 'string' ? { name: item.name } : {}) }]
            : [];
    });
}
const within = (child: string, parent: string) => {
    parent = displayPath(parent);
    child = displayPath(child);
    const relative = path.relative(process.platform === 'win32' ? parent.toLowerCase() : parent, process.platform === 'win32' ? child.toLowerCase() : child);
    return relative === '' || !relative.startsWith('..') && !path.isAbsolute(relative);
};
/** Launch specs for the projects that belong to this window's folders; all
 * projects when none does (the user still chooses what to read). */
export function specsFor(rows: readonly ProjectRow[], folders: readonly string[], airkctl: string, program: string): LaunchSpec[] {
    const related = rows.filter(row => folders.some(folder => within(row.root, folder) || within(folder, row.root)));
    return (related.length ? related : rows).map(row => ({
        command: airkctl, root: row.root, dataDir: row.data_root, collection: row.collection,
        name: row.name ?? (path.basename(row.root) || row.collection), service: { installDir: program, project: row.project },
    }));
}

/** Owns the editor window grant across catalog refreshes and service reconnections. */
export class AirkctlExplorerHost implements vscode.Disposable {
    private rows: ProjectRow[] = [];
    private refreshSequence = 0;
    private observedInstallation?: string;
    private disposed = false;
    private readonly subscriptions: vscode.Disposable[] = [];
    readonly windowScope: WindowScope;

    constructor(context: vscode.ExtensionContext, private readonly airkctl: Airkctl, private readonly output: vscode.OutputChannel) {
        const capabilities = () => airkctl.state.kind === 'ready' ? airkctl.state.capabilities : undefined;
        const workspaceFolders = () => (vscode.workspace.workspaceFolders ?? [])
            .filter(folder => folder.uri.scheme === 'file').map(folder => folder.uri.fsPath);
        this.windowScope = new WindowScope(airkctl.session, capabilities, context.workspaceState, () => {
            const installation = airkctl.installation, root = this.workspaceFolder() ?? this.specs()[0]?.root;
            return installation && root ? { command: installation.airkctl, installDir: installation.record.locations.program, root } : undefined;
        }, line => output.appendLine(line), libraryCommands(airkctl.session), () => this.airkctl.installation?.pointer.install_id, workspaceFolders);
        const agents = new WindowAgents(airkctl, workspaceFolders,
            () => { if (airkctl.state.kind !== 'ready') throw new Error('AIRK Service is unavailable.'); },
            line => output.appendLine(line), { scope: this.windowScope,
                folderDefaultRefused: message => { void vscode.window.showWarningMessage(message); } });
        this.subscriptions.push(agents.followExplicitScope(this.windowScope),
            airkctl.onDidChangeState(() => { void this.refresh(false); }),
            airkctl.session.onEvent(event => {
                if (event.kind === 'session_lost') { this.windowScope.lost(); this.reacquire(); }
                if (event.kind === 'resync' && event.reason === 'service_restarted') {
                    this.windowScope.lost();
                    void this.windowScope.restore().then(() => this.ensureWorkspaceScope());
                }
            }));
    }

    trusted(): boolean { return vscode.workspace.isTrusted; }
    specs(): readonly LaunchSpec[] {
        const installation = this.airkctl.installation;
        if (!installation || this.airkctl.state.kind !== 'ready') { return []; }
        return specsFor(this.rows, (vscode.workspace.workspaceFolders ?? []).map(folder => folder.uri.fsPath), installation.airkctl, installation.record.locations.program);
    }
    private workspaceFolder(source?: vscode.Uri): string | undefined {
        const folders = (vscode.workspace.workspaceFolders ?? []).filter(folder =>
            folder.uri.scheme === 'file' || folder.uri.scheme === 'vscode-remote');
        const editor = source ?? vscode.window.activeTextEditor?.document.uri;
        return (source && folders.find(folder => within(source.fsPath, folder.uri.fsPath))
            || editor && folders.find(folder => within(editor.fsPath, folder.uri.fsPath))
            || folders[0])?.uri.fsPath;
    }
    async ensureWorkspaceScope(source?: vscode.Uri, independentSearch = false): Promise<void> {
        if (this.disposed) return;
        if (this.airkctl.state.kind === 'checking') await this.airkctl.check();
        const folder = this.workspaceFolder(source);
        if (independentSearch && await this.windowScope.resumeDefaultSearch(folder)) return;
        await this.windowScope.ensureDefault(folder);
    }
    async resumeDefaultSearch(): Promise<void> {
        await this.windowScope.resumeDefaultSearch(this.workspaceFolder());
    }
    private reacquiredAt = 0;
    /** After the session child ended, subscribe again and re-apply the remembered or automatic
     * scope once the session is used again (at most every 5 s; the child restarts with backoff). */
    private reacquire(): void {
        const now = Date.now();
        if (this.airkctl.state.kind !== 'ready' || now - this.reacquiredAt < 5000) { return; }
        this.reacquiredAt = now;
        void this.windowScope.restore()
            .then(() => this.ensureWorkspaceScope())
            .catch(error => this.output.appendLine(`AIRK: the window scope was not re-applied: ${error instanceof Error ? error.message : String(error)}`));
    }

    async refresh(recheck: boolean): Promise<void> {
        if (recheck) await this.airkctl.check();
        const sequence = ++this.refreshSequence;
        const installation = this.airkctl.installation?.identity;
        const current = () => !this.disposed && sequence === this.refreshSequence && installation === this.airkctl.installation?.identity;
        if (installation !== this.observedInstallation) {
            this.observedInstallation = installation;
            this.rows = [];
            this.windowScope.lost();
        }
        if (this.airkctl.state.kind !== 'ready') {
            if (!waitingForService(this.airkctl.state)) this.rows = [];
            this.windowScope.lost();
            return;
        }
        try {
            const rows = projectRows(await this.airkctl.session.json(['projects']));
            if (!current()) return;
            this.rows = rows;
        } catch (error) {
            if (!current()) return;
            this.rows = [];
            this.output.appendLine('AIRK: projects could not be read: ' + String(error));
        }
        await this.windowScope.restore();
        if (current()) await this.ensureWorkspaceScope();
    }
    dispose(): void {
        this.disposed = true;
        for (const item of this.subscriptions.splice(0)) item.dispose();
        this.windowScope.lost();
    }
}
