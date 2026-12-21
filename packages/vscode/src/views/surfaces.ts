// SPDX-License-Identifier: Apache-2.0
//! Where VS Code shows the pages: the folder list in the Activity Bar, Admin in
//! an editor tab and the Workbench in the Secondary Side Bar. The Workbench opens
//! wherever the user has moved its view.
import * as vscode from 'vscode';
import { Page, type PageHost } from './page';
import type { HostMessage, ViewName, WorkbenchRequest } from './protocol';

export const VIEW_IDS = { folders: 'airk.folders', workbench: 'airk.workbench' } as const;
export const ADMIN_PANEL = 'airk.admin';

/** The open views of this window. An update of the extension keeps them and draws them again. */
export type OpenViews = Map<string, vscode.WebviewView | vscode.WebviewPanel>;
const OPEN_VIEWS = Symbol.for('iokaio.airk.openViews');
export function openViewsOf(context: vscode.ExtensionContext): OpenViews {
    return (Reflect.get(context, OPEN_VIEWS) as OpenViews | undefined) ?? new Map();
}

type Shown = { page: Page; listeners: vscode.Disposable[] };

export class Surfaces implements vscode.Disposable {
    private readonly shown = new Map<ViewName, Shown>();
    /** The Workbench question that waits for its view. The last one counts. */
    private waiting?: WorkbenchRequest;
    private readonly registrations: vscode.Disposable[] = [];
    private disposed = false;

    constructor(private readonly host: PageHost, private readonly open: OpenViews, private readonly icon: { light: vscode.Uri; dark: vscode.Uri }) {
        for (const name of ['folders', 'workbench'] as const) {
            const id = VIEW_IDS[name], kept = open.get(id);
            if (kept) { this.view(name, kept as vscode.WebviewView); }
            this.registrations.push(vscode.window.registerWebviewViewProvider(id, { resolveWebviewView: view => this.view(name, view) },
                // The Workbench keeps its question and its place while another view covers it.
                { webviewOptions: { retainContextWhenHidden: name === 'workbench' } }));
        }
        const panel = open.get(ADMIN_PANEL);
        if (panel) { this.admin(panel as vscode.WebviewPanel, ''); }
        this.registrations.push(vscode.window.registerWebviewPanelSerializer(ADMIN_PANEL, {
            deserializeWebviewPanel: async restored => { if (!this.disposed) { this.admin(restored, ''); } },
        }));
    }
    private view(name: 'folders' | 'workbench', view: vscode.WebviewView): void {
        const page = this.attach(name, VIEW_IDS[name], view, '', listeners => {
            listeners.push(view.onDidChangeVisibility(() => { page.post({ type: view.visible ? 'shown' : 'hidden' }); }));
        });
        if (name === 'workbench' && this.waiting) {
            page.post({ type: 'open', request: this.waiting });
            this.waiting = undefined;
        }
    }
    private admin(panel: vscode.WebviewPanel, path: string): void {
        panel.iconPath = this.icon;
        const page = this.attach('admin', ADMIN_PANEL, panel, path, listeners => {
            let visible = panel.visible;
            listeners.push(panel.onDidChangeViewState(() => {
                if (panel.visible !== visible) { page.post({ type: panel.visible ? 'shown' : 'hidden' }); }
                visible = panel.visible;
            }));
        });
    }
    private attach(name: ViewName, id: string, view: vscode.WebviewView | vscode.WebviewPanel, path: string, listen: (listeners: vscode.Disposable[]) => void): Page {
        this.detach(name);
        const page = new Page(name, view.webview, this.host, path), listeners: vscode.Disposable[] = [];
        this.shown.set(name, { page, listeners });
        this.open.set(id, view);
        listeners.push(view.onDidDispose(() => {
            if (this.open.get(id) === view) { this.open.delete(id); }
            if (this.shown.get(name)?.page === page) { this.detach(name); }
        }));
        listen(listeners);
        return page;
    }
    private detach(name: ViewName): void {
        const shown = this.shown.get(name);
        if (!shown) { return; }
        this.shown.delete(name);
        shown.page.dispose();
        for (const listener of shown.listeners) { listener.dispose(); }
    }

    post(message: HostMessage, except?: ViewName): void {
        for (const [name, { page }] of this.shown) { if (name !== except) { page.post(message); } }
    }
    postTo(name: ViewName, message: HostMessage): void { this.shown.get(name)?.page.post(message); }

    /** Admin or Help at one page. The tab that is already open moves there. */
    openAdmin(path: string): void {
        const panel = this.open.get(ADMIN_PANEL) as vscode.WebviewPanel | undefined;
        if (panel && this.shown.has('admin')) {
            panel.reveal(panel.viewColumn);
            if (path !== '') { this.postTo('admin', { type: 'go', path }); }
            return;
        }
        this.admin(vscode.window.createWebviewPanel(ADMIN_PANEL, 'AIRK Admin', vscode.ViewColumn.Active, { enableScripts: true, localResourceRoots: [], retainContextWhenHidden: true }), path);
    }
    closeAdmin(): void { (this.open.get(ADMIN_PANEL) as vscode.WebviewPanel | undefined)?.dispose(); }

    /** The focus command of the view shows it where the user keeps it. */
    async openWorkbench(request?: WorkbenchRequest): Promise<void> {
        const page = this.shown.get('workbench')?.page;
        if (request) { if (page) { page.post({ type: 'open', request }); } else { this.waiting = request; } }
        await vscode.commands.executeCommand(`${VIEW_IDS.workbench}.focus`);
    }
    async showFolders(): Promise<void> { await vscode.commands.executeCommand(`${VIEW_IDS.folders}.focus`); }

    /** The views stay open, so that an updated extension can take them over. */
    dispose(): void {
        this.disposed = true;
        for (const name of [...this.shown.keys()]) { this.detach(name); }
        for (const registration of this.registrations.splice(0)) { registration.dispose(); }
    }
}
