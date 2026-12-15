// SPDX-License-Identifier: Apache-2.0
import * as vscode from 'vscode';
import { bindAppearance, currentAppearance } from '../appearance';
import { appearanceAttribute, appearanceHeader, appearanceStyles, type AppearanceMode } from '../appearanceView';
import { randomBytes } from 'node:crypto';
import type { Airkctl } from '../airkctl';
import { roleReviews } from '../workbench/recordIntents';
import { AirkctlToolSession, ToolCallError } from '../airkctl/tools';

const TOOL = 'airk_help';
const COMMANDS = {
    indexes: 'airk.management2.indexes', workbench: 'airk.workbench2.open',
    agents: 'airk.management2.agents', jobs: 'airk.management2.jobs', service: 'airk.management2.service',
    workspace: 'airk.management2.workspace', records: 'airk.management2.records',
    trust: 'workbench.trust.manage', management: 'airk.management2.open', report: 'airk.feedback',
};

function helpCommand(input: unknown): string | undefined {
    if (!input || typeof input !== 'object') return undefined;
    const message = input as Record<string, unknown>;
    if (message.type !== 'navigate' || Object.keys(message).length !== 2
        || typeof message.action !== 'string' || !Object.hasOwn(COMMANDS, message.action)) return undefined;
    return COMMANDS[message.action as keyof typeof COMMANDS];
}

function helpRequest(input: unknown): { id: number; arguments_: Record<string, unknown> } | undefined {
    if (!input || typeof input !== 'object') return undefined;
    const message = input as Record<string, unknown>;
    if (message.type !== 'read' || typeof message.id !== 'number' || !Number.isSafeInteger(message.id)
        || !message.arguments || typeof message.arguments !== 'object' || Array.isArray(message.arguments)) return undefined;
    const args = message.arguments as Record<string, unknown>;
    const keys = Object.keys(args);
    if (keys.length === 1 && typeof args.question === 'string'
        && Buffer.byteLength(args.question, 'utf8') <= 500 && args.question.trim()) {
        return { id: message.id, arguments_: args };
    }
    if (typeof args.topic !== 'string' || !/^[a-z][a-z0-9-]{0,63}$/.test(args.topic)
        || ['commands', 'tools', 'topics'].includes(args.topic)
        || keys.some(key => key !== 'topic' && key !== 'start_line')) return undefined;
    if ('start_line' in args && (typeof args.start_line !== 'number' || !Number.isSafeInteger(args.start_line)
        || args.start_line < 1)) return undefined;
    return { id: message.id, arguments_: args };
}

export function dispatchHelpRead(input: unknown, read: (request: NonNullable<ReturnType<typeof helpRequest>>) => void,
    reject: (reply: { type: 'reply'; id: number; result: { unavailable: true } }) => void): void {
    if (!input || typeof input !== 'object') return;
    const message = input as Record<string, unknown>;
    if (message.type !== 'read' || typeof message.id !== 'number') return;
    const request = helpRequest(input);
    if (request) read(request);
    else reject({ type: 'reply', id: message.id, result: { unavailable: true } });
}

export function workbenchHelpHtml(nonce: string, script: string, mode: AppearanceMode = 'dark'): string {
    return `<!doctype html><html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'nonce-${nonce}'; style-src 'nonce-${nonce}'">
<title>AIRK Help</title>${appearanceStyles(nonce)}</head><body class="airk-surface airk-simple" ${appearanceAttribute(mode)}>${appearanceHeader(nonce, 'AIRK Help', mode)}<main id="help" class="airk-help-host"></main><script nonce="${nonce}" src="${script}"></script></body></html>`;
}

export class WorkbenchHelpPanel implements vscode.Disposable {
    private panel?: vscode.WebviewPanel;

    constructor(private readonly context: vscode.ExtensionContext, private readonly airkctl: Airkctl) {}

    open(guide?: unknown): void {
        const requested = typeof guide === 'string' && /^workbench-(architect|developer|qa|writer)$/.test(guide) ? guide : undefined;
        const out = vscode.Uri.joinPath(this.context.extensionUri, 'out');
        if (this.panel) {
            this.panel.reveal(vscode.ViewColumn.Active);
            void this.panel.webview.postMessage(requested ? { type: 'guide', guide: requested } : { type: 'home' });
            void this.bundled(this.panel, out);
            return;
        }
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
            if (input === 'ready') {
                if (requested) void panel.webview.postMessage({ type: 'guide', guide: requested });
                void this.bundled(panel, out);
                return;
            }
            const message = input && typeof input === 'object' ? input as Record<string, unknown> : {};
            const workbench = message.action === 'search' ? 'Search' : roleReviews.find(review => review === message.action);
            if (message.type === 'navigate' && Object.keys(message).length === 2 && workbench) {
                void vscode.commands.executeCommand('airk.workbench2.open', workbench);
                return;
            }
            const command = helpCommand(input);
            if (command) {
                void vscode.commands.executeCommand(command).then(undefined, () => {
                    void vscode.window.showErrorMessage('AIRK couldn’t open that view. Open it from the Command Palette.');
                });
                return;
            }
            dispatchHelpRead(input, request => { void this.read(panel, transport, request); },
                reply => { void panel.webview.postMessage(reply); });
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
        const nativeAvailable = this.canRead();
        try {
            const bytes = await vscode.workspace.fs.readFile(vscode.Uri.joinPath(out, 'help-manifest.json'));
            const manifest: unknown = JSON.parse(new TextDecoder().decode(bytes));
            if (this.panel === panel) await panel.webview.postMessage({ type: 'manifest', manifest, nativeAvailable });
        } catch {
            if (this.panel === panel) await panel.webview.postMessage({ type: 'manifest-unavailable', nativeAvailable });
        }
    }

    private async read(panel: vscode.WebviewPanel, transport: AirkctlToolSession,
        request: NonNullable<ReturnType<typeof helpRequest>>): Promise<void> {
        let result: { output?: unknown; unavailable?: boolean };
        if (!this.canRead()) {
            result = { unavailable: true };
        } else {
            try {
                result = { output: await transport.request('tools/call', { name: TOOL, arguments: request.arguments_ }, 60_000) };
            } catch (error) {
                result = error instanceof ToolCallError ? { output: error.result } : { unavailable: true };
            }
        }
        if (this.panel === panel) await panel.webview.postMessage({ type: 'reply', id: request.id, result });
    }

    private canRead(): boolean {
        return vscode.workspace.isTrusted
            && vscode.workspace.getConfiguration('airk').inspect<boolean>('runtime.nativeExecution')?.globalValue !== false
            && this.airkctl.state.kind === 'ready';
    }

    dispose(): void { this.panel?.dispose(); }
}
