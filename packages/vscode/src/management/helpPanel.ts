// SPDX-License-Identifier: Apache-2.0
import * as vscode from 'vscode';
import { bindAppearance, currentAppearance } from '../appearance';
import { appearanceAttribute, appearanceHeader, appearanceStyles, type AppearanceMode } from '../appearanceView';
import { randomBytes } from 'node:crypto';
import type { Airkctl } from '../airkctl';
import { AirkctlToolSession, ToolCallError } from '../airkctl/tools';

const TOOL = 'airk_help';
const SELECTORS = new Set(['question', 'topic', 'command', 'tool']);

function helpRequest(input: unknown): { id: number; arguments_: Record<string, unknown> } | undefined {
    if (!input || typeof input !== 'object') return undefined;
    const message = input as Record<string, unknown>;
    if (message.type !== 'read' || typeof message.id !== 'number' || !Number.isSafeInteger(message.id)
        || !message.arguments || typeof message.arguments !== 'object' || Array.isArray(message.arguments)) return undefined;
    const args = message.arguments as Record<string, unknown>;
    const selector = Object.keys(args).filter(key => key !== 'start_line');
    if (selector.length !== 1 || !SELECTORS.has(selector[0])) return undefined;
    const value = args[selector[0]];
    if (typeof value !== 'string' || Buffer.byteLength(value, 'utf8') > 2000) return undefined;
    if ('start_line' in args && (typeof args.start_line !== 'number' || !Number.isSafeInteger(args.start_line)
        || args.start_line < 1)) return undefined;
    return { id: message.id, arguments_: args };
}

export function workbenchHelpHtml(nonce: string, script: string, mode: AppearanceMode = 'dark'): string {
    return `<!doctype html><html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'nonce-${nonce}'; style-src 'nonce-${nonce}'">
<title>AIRK Help</title><style nonce="${nonce}">
#help :is(button,input,select){color:inherit;background:var(--vscode-input-background);border:1px solid var(--vscode-panel-border)}
button,select,input{font:inherit;padding:.35rem;margin:.25rem} button{cursor:pointer} label{display:block}
:focus-visible{outline:2px solid var(--vscode-focusBorder)} a{color:var(--vscode-textLink-foreground)}
section,article{margin-block:1rem;padding:.75rem;border:1px solid var(--vscode-panel-border)}
.bundled-help article{min-block-size:calc(100dvh - 2rem)}
pre{white-space:pre-wrap;overflow-wrap:anywhere} [role="alert"]{color:var(--vscode-errorForeground)}
</style>${appearanceStyles(nonce)}</head><body class="airk-surface airk-simple" ${appearanceAttribute(mode)}>${appearanceHeader(nonce, 'AIRK Help', mode)}<main id="help"></main><script nonce="${nonce}" src="${script}"></script></body></html>`;
}

export class WorkbenchHelpPanel implements vscode.Disposable {
    private panel?: vscode.WebviewPanel;

    constructor(private readonly context: vscode.ExtensionContext, private readonly airkctl: Airkctl) {}

    open(): void {
        if (this.panel) { this.panel.reveal(vscode.ViewColumn.Active); return; }
        const out = vscode.Uri.joinPath(this.context.extensionUri, 'out');
        const panel = vscode.window.createWebviewPanel('airk.management.help', 'Help', vscode.ViewColumn.Active, {
            enableScripts: true, enableCommandUris: false, localResourceRoots: [out], retainContextWhenHidden: true,
        });
        this.panel = panel;
        const nonce = randomBytes(24).toString('base64url');
        const script = panel.webview.asWebviewUri(vscode.Uri.joinPath(out, 'workbenchHelpWebview.js'));
        const transport = new AirkctlToolSession(this.airkctl.session, {});
        const appearance = bindAppearance(panel.webview);
        const visibility = panel.onDidChangeViewState(event => {
            if (event.webviewPanel.visible) appearance.refresh();
        });
        const listener = panel.webview.onDidReceiveMessage((input: unknown) => {
            if (appearance.receive(input)) return;
            if (input === 'ready') { void this.bundled(panel, out); return; }
            const request = helpRequest(input);
            if (request) void this.read(panel, transport, request);
        });
        panel.onDidDispose(() => {
            this.panel = undefined;
            transport.close();
            appearance.dispose();
            visibility.dispose();
            listener.dispose();
        });
        panel.webview.html = workbenchHelpHtml(nonce, script.toString(), currentAppearance());
    }

    private async bundled(panel: vscode.WebviewPanel, out: vscode.Uri): Promise<void> {
        try {
            const bytes = await vscode.workspace.fs.readFile(vscode.Uri.joinPath(out, 'help-manifest.json'));
            const manifest: unknown = JSON.parse(new TextDecoder().decode(bytes));
            if (this.panel === panel) await panel.webview.postMessage({ type: 'manifest', manifest });
        } catch {
            if (this.panel === panel) await panel.webview.postMessage({ type: 'manifest-unavailable' });
        }
    }

    private async read(panel: vscode.WebviewPanel, transport: AirkctlToolSession,
        request: NonNullable<ReturnType<typeof helpRequest>>): Promise<void> {
        let result: { output?: unknown; observation?: unknown; unavailable?: string };
        if (!vscode.workspace.isTrusted
            || vscode.workspace.getConfiguration('airk').inspect<boolean>('runtime.nativeExecution')?.globalValue === false
            || this.airkctl.state.kind !== 'ready') {
            result = { unavailable: 'The local AIRK Service connection is unavailable. Open the bundled guides below.' };
        } else {
            try {
                result = { output: await transport.request('tools/call', { name: TOOL, arguments: request.arguments_ }, 60_000) };
            } catch (error) {
                result = { unavailable: error instanceof Error ? error.message : String(error),
                    observation: error instanceof ToolCallError ? error.result : undefined };
            }
        }
        if (this.panel === panel) await panel.webview.postMessage({ type: 'reply', id: request.id, result });
    }

    dispose(): void { this.panel?.dispose(); }
}
