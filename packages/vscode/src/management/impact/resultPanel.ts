// SPDX-License-Identifier: Apache-2.0
import * as vscode from 'vscode';
import { randomBytes } from 'node:crypto';
import { resolve } from 'node:path';
import { bindAppearance } from '../../appearance';
import { appearanceHeader, appearanceStyles } from '../../appearanceView';
import { MANAGEMENT_SCREENS } from '../contracts';
import { resultManagementDestinations, resultWorkbenchDestinations, type ResultPage, type ResultState } from './resultData';

const managementRoutes = [
    ['Manage', ['indexes', 'jobs', 'service', 'agents', 'impact']],
    ['Settings', ['workspace', 'records', 'scoring']],
    ['Help', ['help']],
] as const;

function managementHeading(page: string): string {
    if (page === 'impact') return 'Impact and activity';
    if (page === 'agents') return 'Agent connect and repair';
    if (page === 'help') return 'Help';
    return MANAGEMENT_SCREENS.find(screen => screen.id === page)?.title ?? 'Management';
}

function managementRail(page: string): string {
    return managementRoutes.map(([group, routes]) => `<section><span class="wk-eyebrow">${group}</span>${
        routes.map(route => `<button type="button" data-destination="${route}"${route === page ? ' aria-current="page"' : ''}>${route === 'agents' ? 'Agents' : managementHeading(route)}</button>`).join('')
    }</section>`).join('');
}

function managementCommand(destination: string): string | undefined {
    return destination === 'main' ? 'airk.management2.open'
        : managementRoutes.some(([, routes]) => routes.some(route => route === destination))
            ? 'airk.management2.' + destination : undefined;
}


/** This document contains only the owned script and styling. Results cross through postMessage. */
export function resultPanelHtml(nonce: string, script: string, location: ResultPage): string {
    const escaped = script.replaceAll('&', '&amp;').replaceAll('"', '&quot;').replaceAll('<', '&lt;');
    const workbench = location.surface === 'workbench';
    const title = workbench ? 'AIRK Workbench' : 'AIRK Management';
    const heading = workbench ? location.heading ?? location.page : managementHeading(location.page);
    const back = workbench ? 'Back to Workbench' : 'Back to Management';
    return `<!doctype html><html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'nonce-${nonce}'; style-src 'nonce-${nonce}'">
<title>${title}</title>${appearanceStyles(nonce, true)}
<style nonce="${nonce}">
body.airk-surface {font-size:var(--airk-body-size)}
#result {margin:0;padding:0 var(--airk-gap) var(--airk-gap)}
.result-shell .wk-header {grid-template-columns:minmax(0,1fr) auto;align-items:center}
.result-shell .wk-header h1 {grid-row:auto;margin:0;padding:0}
.result-shell .airk-toolbar {justify-content:flex-end}
.result-shell .wk-rail nav button {white-space:normal;overflow-wrap:normal;word-break:normal}
@media (max-width:850px) {
    .result-shell .wk-rail nav section {display:block}
    .result-shell .wk-rail nav button {justify-content:start;padding-inline:6px}
}
@media (max-width:550px) {
    .result-shell .wk-rail nav {display:flex;overflow:auto}
    .result-shell .wk-rail nav section {flex:0 0 auto}
}
#result h1 {font-size:var(--airk-heading-size);margin:var(--airk-gap) 0}
#result :is(h2,h3) {font-size:var(--airk-panel-heading-size);margin:0}
#result :is(p,dl) {margin:var(--airk-gap) 0}
#result section,#result details {background:var(--wk-white);border:1px solid var(--wk-edge);padding:var(--airk-gap);margin-block:var(--airk-gap)}
#result dl > div {display:grid;grid-template-columns:minmax(8rem,1fr) 3fr;min-height:var(--airk-row-height)}
#result dd {margin:0;overflow-wrap:anywhere}
#result table {width:100%;border-collapse:collapse}
#result :is(th,td) {height:var(--airk-row-height);padding:0 var(--airk-gap);text-align:left;border-bottom:1px solid var(--wk-edge);overflow-wrap:anywhere}
#result :is(button,summary) {font:inherit;min-height:var(--airk-control-height);cursor:pointer}
#result button {color:var(--wk-action-ink);background:var(--wk-action);border:1px solid var(--wk-edge);padding:0 var(--airk-gap);margin:var(--airk-gap)}
#result :focus-visible {outline:2px solid var(--wk-focus);outline-offset:1px}
#result pre {white-space:pre-wrap;overflow-wrap:anywhere;font-family:var(--wk-code)}
</style></head><body class="airk-surface" data-airk-appearance="dark">
${appearanceHeader(nonce, title)}
<div class="wk-shell result-shell">
<aside class="wk-rail"><nav id="result-navigation" aria-label="${title} navigation" data-surface="${location.surface}" data-page="${location.page}">${workbench ? '' : managementRail(location.page)}</nav></aside>
<main class="wk-main"><header class="wk-header"><h1>${heading}</h1>
<div class="airk-toolbar" role="toolbar" aria-label="Page actions"><button class="secondary" type="button" data-destination="main">${back}</button></div></header>
<div id="result"></div></main>
</div><script nonce="${nonce}" src="${escaped}"></script></body></html>`;
}

export class HostResultPanel {
    private readonly panel: vscode.WebviewPanel;
    private state: ResultState;
    private ready = false;
    private disposed = false;

    constructor(title: string, pending: string, private readonly current: () => boolean, location: ResultPage) {
        this.state = { title, pending, phase: 'loading' };
        const out = vscode.Uri.file(resolve(__dirname, '../..'));
        this.panel = vscode.window.createWebviewPanel('airk.management.result', title, vscode.ViewColumn.Active, {
            enableScripts: true, enableCommandUris: false, localResourceRoots: [out], retainContextWhenHidden: true,
        });
        const appearance = bindAppearance(this.panel.webview);
        const listener = this.panel.webview.onDidReceiveMessage((input: unknown) => {
            if (appearance.receive(input)) return;
            if (input === 'result.ready') {
                this.ready = true;
                this.postState();
            } else if (input && typeof input === 'object' && 'type' in input && input.type === 'result.navigate'
                && 'destination' in input && typeof input.destination === 'string') {
                const destination = input.destination;
                const management = Object.entries(resultManagementDestinations).find(([label]) => label === destination)?.[1];
                const command = location.surface === 'management' ? managementCommand(destination)
                    : destination === 'main' ? 'airk.workbench2.open'
                    : management ? managementCommand(management)
                    : resultWorkbenchDestinations.some(page => page === destination) ? 'airk.workbench2.open' : undefined;
                if (command) void vscode.commands.executeCommand(command, destination).then(() => this.close(),
                    () => vscode.window.showErrorMessage('AIRK could not open the selected page.'));
            } else if (input === 'result.copy') {
                void this.copy();
            } else if (input === 'result.export') {
                void this.export();
            }
        });
        const visibility = this.panel.onDidChangeViewState(({ webviewPanel }) => {
            if (webviewPanel.visible) {
                appearance.refresh();
                this.postState();
            }
        });
        this.panel.onDidDispose(() => {
            this.disposed = true;
            appearance.dispose();
            listener.dispose();
            visibility.dispose();
        });
        const nonce = randomBytes(24).toString('base64url');
        const script = this.panel.webview.asWebviewUri(vscode.Uri.joinPath(out, 'resultPanelWebview.js'));
        this.panel.webview.html = resultPanelHtml(nonce, script.toString(), location);
    }

    show(state: ResultState): void {
        if (this.disposed) return;
        this.panel.title = state.title;
        this.state = state;
        this.postState();
    }

    close(): void {
        if (!this.disposed) this.panel.dispose();
    }

    private postState(): void {
        if (!this.ready || this.disposed) return;
        const state = this.current() ? this.state : {
            phase: 'error', title: this.state.title, pending: this.state.pending,
            diagnostic: { code: 'window_scope_not_granted' }, dispatch: 'read',
        };
        void this.panel.webview.postMessage({ type: 'result.state', state });
    }

    private technical() {
        return !this.disposed && this.current() && 'technical' in this.state ? this.state.technical : undefined;
    }

    private async copy(): Promise<void> {
        const technical = this.technical();
        let ok = false;
        try {
            if (technical) {
                const text = JSON.stringify(technical.value, null, 2) + '\n';
                if (Buffer.byteLength(text, 'utf8') <= 1024 * 1024) {
                    await vscode.env.clipboard.writeText(text);
                    ok = true;
                }
            }
        } catch {
            ok = false;
        }
        if (!this.disposed) await this.panel.webview.postMessage({ type: 'result.copy.reply', ok });
    }

    private async export(): Promise<void> {
        const technical = this.technical();
        if (!technical) return;
        try {
            const target = await vscode.window.showSaveDialog({ title: 'Save technical details', filters: { JSON: ['json'] } });
            if (!target || technical !== this.technical()) return;
            await vscode.workspace.fs.writeFile(target, new TextEncoder().encode(JSON.stringify(technical.value, null, 2) + '\n'));
        } catch {
            void vscode.window.showErrorMessage('AIRK could not save the result. Choose a writable destination and try again.');
        }
    }
}
