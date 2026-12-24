// SPDX-License-Identifier: Apache-2.0
//! One AIRK page in a webview: its document, its messages and its questions. The
//! page draws. This side asks the window and sends each answer back once.
import { randomBytes } from 'node:crypto';
import type * as vscode from 'vscode';
import { admitted, record, sessionFor } from './allowed';
import { views } from './assets';
import type { Action, ActiveFile, Ask, HostMessage, InitialPage, ViewName, ViewState } from './protocol';

/** What the window gives to its pages. */
export interface PageHost {
    state(): ViewState;
    preferences(): unknown;
    activeFile(): ActiveFile | null;
    /** An Admin call of the shared pages. It throws the code of a refusal. */
    admin(request: unknown, from: ViewName): Promise<unknown>;
    ask(ask: Ask, signal: AbortSignal): Promise<unknown>;
    act(action: Action): Promise<void>;
    log(line: string): void;
}
export type Surface = Pick<vscode.Webview, 'html' | 'options' | 'onDidReceiveMessage' | 'postMessage'>;

const escape = (text: string): string => text.replace(/[&<>"']/g, character => `&#${character.charCodeAt(0)};`);

/** The complete document. It loads nothing: the script and the style sheet are in it. */
export function document(name: ViewName, initial: InitialPage, nonce = randomBytes(16).toString('base64url')): string {
    const { script, style } = views[name];
    return `<!DOCTYPE html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'nonce-${nonce}'; script-src 'nonce-${nonce}'">
<title>AIRK</title><style nonce="${nonce}">${style}</style></head>
<body class="view-${name}"><div id="app" data-initial="${escape(JSON.stringify(initial))}"></div><script nonce="${nonce}">${script}</script></body></html>`;
}

export class Page implements vscode.Disposable {
    private readonly questions = new Map<number, AbortController>();
    private readonly listener: vscode.Disposable;
    /** Messages for a page whose script does not run yet. */
    private waiting: HostMessage[] | null = [];
    private disposed = false;

    constructor(private readonly name: ViewName, private readonly surface: Surface, private readonly host: PageHost, path = '') {
        surface.options = { enableScripts: true, localResourceRoots: [] };
        this.listener = surface.onDidReceiveMessage(message => this.receive(message));
        surface.html = document(name, { state: host.state(), preferences: host.preferences(), path });
    }
    post(message: HostMessage): void {
        if (this.disposed) { return; }
        if (this.waiting) {
            // The page starts with the current state, and `ready` sends it again.
            if (message.type !== 'state') { this.waiting.push(message); }
            return;
        }
        void this.surface.postMessage(message);
    }

    private receive(value: unknown): void {
        const message = admitted(this.name, value, this.host.state());
        if (!message) { this.refuse(record(value)); return; }
        switch (message.type) {
            case 'ready': {
                // A page that VS Code loaded again starts new questions.
                this.cancelAll();
                const waiting = this.waiting ?? [];
                this.waiting = null;
                this.post({ type: 'state', state: this.host.state() });
                if (this.name === 'workbench') { this.post({ type: 'active', file: this.host.activeFile() }); }
                for (const held of waiting) { this.post(held); }
                return;
            }
            case 'ask': void this.answer(message.id, message.ask); return;
            case 'cancel': this.questions.get(message.id)?.abort(); return;
            case 'do': void this.host.act(message.action).catch(error => this.host.log(`AIRK ${this.name}: ${String(error)}`)); return;
            case 'admin.session': void this.admin(message.requestId, message, session => sessionFor(this.name, session)); return;
            case 'admin.call': void this.admin(message.requestId, message); return;
        }
    }
    /** Nothing runs. Whoever waits for an answer gets one. */
    private refuse(message: Record<string, unknown> | null): void {
        this.host.log(`AIRK ${this.name}: the page sent a message that it may not send.`);
        if (message?.type === 'ask' && Number.isSafeInteger(message.id)) { this.post({ type: 'answer', id: message.id as number, value: null }); }
        else if (message?.type === 'admin.call' && typeof message.requestId === 'string') { this.post({ type: 'admin-result', requestId: message.requestId, result: { refusal: 'admin_ui_invalid_request' } }); }
    }
    private async answer(id: number, ask: Ask): Promise<void> {
        const ended = new AbortController();
        this.questions.get(id)?.abort();
        this.questions.set(id, ended);
        let value: unknown = null;
        try { value = await this.host.ask(ask, ended.signal); }
        catch (error) { this.host.log(`AIRK ${this.name}: ${String(error)}`); }
        if (this.questions.get(id) === ended) { this.questions.delete(id); }
        // An ended question has no reader any more.
        if (!ended.signal.aborted) { this.post({ type: 'answer', id, value }); }
    }
    private async admin(requestId: unknown, request: unknown, shown = (reply: unknown): unknown => reply): Promise<void> {
        if (typeof requestId !== 'string') { return; }
        let result: unknown;
        try { result = shown(await this.host.admin(request, this.name)); }
        catch (error) { result = { refusal: error instanceof Error ? error.message : 'admin_ui_failed' }; }
        this.post({ type: 'admin-result', requestId, result });
    }
    private cancelAll(): void {
        for (const question of this.questions.values()) { question.abort(); }
        this.questions.clear();
    }
    dispose(): void {
        if (this.disposed) { return; }
        this.disposed = true;
        this.cancelAll();
        this.listener.dispose();
    }
}
