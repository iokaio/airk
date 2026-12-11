// SPDX-License-Identifier: Apache-2.0
import * as vscode from 'vscode';
import { randomBytes } from 'node:crypto';
import { resolve } from 'node:path';
import { bindAppearance } from '../../appearance';
import { appearanceHeader, appearanceStyles } from '../../appearanceView';
import type { ResultState } from './resultData';

/** This document contains only the owned script and styling. Results cross through postMessage. */
export function resultPanelHtml(nonce: string, script: string): string {
    const escaped = script.replaceAll('&', '&amp;').replaceAll('"', '&quot;').replaceAll('<', '&lt;');
    return `<!doctype html><html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'nonce-${nonce}'; style-src 'nonce-${nonce}'">
<title>AIRK Management</title>${appearanceStyles(nonce)}
<style nonce="${nonce}">
body.airk-surface {font-size:var(--airk-body-size)}
#result {margin:0;padding:0 var(--airk-gap) var(--airk-gap)}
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
${appearanceHeader(nonce, 'AIRK Management')}<main id="result"></main><script nonce="${nonce}" src="${escaped}"></script></body></html>`;
}

export class HostResultPanel {
    private readonly panel: vscode.WebviewPanel;
    private state: ResultState;
    private ready = false;
    private disposed = false;

    constructor(title: string, pending: string, private readonly current: () => boolean) {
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
        this.panel.webview.html = resultPanelHtml(nonce, script.toString());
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
