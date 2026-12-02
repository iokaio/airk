// SPDX-License-Identifier: Apache-2.0
import { spawn } from 'node:child_process';
import { createHash, randomBytes } from 'node:crypto';
import { readFile } from 'node:fs/promises';
import * as vscode from 'vscode';
import * as path from 'node:path';
import { AirkctlSession, type ClientEvent, type SessionImage } from '../airkctl/session';
import { loadSpikeBundle } from './bundleLoader';

export type WorkbenchSpikeConfig = Readonly<{
    airkctlPath: string;
    controlPath: string;
    version: string;
    manifestUrl: string;
    cacheRoot: string;
    eventDeadlineMs?: number;
    onObservation?: (kind: 'api' | 'event', value: Record<string, unknown>) => void | Promise<void>;
}>;
export type WorkbenchSpikeObservation = Readonly<{
    api: Record<string, unknown>;
    event: Record<string, unknown>;
    cache: Readonly<{ cacheHits: number; refreshed: number; files: number }>;
    csp: string;
}>;

type SpikeMessage = { type: string; [key: string]: unknown };
const object = (value: unknown): Record<string, unknown> => value && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : {};

export class WorkbenchSpikeHost implements vscode.Disposable {
    private readonly session: AirkctlSession;
    private readonly panel: vscode.WebviewPanel;
    private readonly disposables: vscode.Disposable[] = [];
    private readonly completion: Promise<WorkbenchSpikeObservation>;
    private resolveCompletion!: (value: WorkbenchSpikeObservation) => void;
    private rejectCompletion!: (error: Error) => void;
    private api?: Record<string, unknown>;
    private event?: Record<string, unknown>;
    private readonly timer: NodeJS.Timeout;
    private readonly csp: string;
    private readonly cache: { cacheHits: number; refreshed: number; files: number };

    private readonly onObservation?: WorkbenchSpikeConfig['onObservation'];

    private constructor(config: WorkbenchSpikeConfig, panel: vscode.WebviewPanel, cache: Awaited<ReturnType<typeof loadSpikeBundle>>, image: SessionImage) {
        this.panel = panel;
        this.onObservation = config.onObservation;
        this.session = new AirkctlSession({ clientVersion: config.version, label: 'Workbench webview delivery spike',
            launch: (image, label) => spawn(image.path, ['--service-runtime-dir', config.controlPath, 'session', '--owner-watch', ...(label ? ['--label', label] : [])], {
                cwd: path.dirname(image.path), windowsHide: true, shell: false, stdio: 'pipe', env: process.env,
            }),
        });
        this.completion = new Promise((resolve, reject) => { this.resolveCompletion = resolve; this.rejectCompletion = reject; });
        this.timer = setTimeout(() => this.rejectCompletion(new Error('Workbench webview spike event deadline exceeded.')), config.eventDeadlineMs ?? 45_000);
        this.cache = { cacheHits: cache.cacheHits, refreshed: cache.refreshed, files: Object.keys(cache.files).length };
        const nonce = randomBytes(24).toString('base64url');
        const script = panel.webview.asWebviewUri(vscode.Uri.file(cache.files['app.js'])).toString();
        const style = panel.webview.asWebviewUri(vscode.Uri.file(cache.files['app.css'])).toString();
        this.csp = `default-src 'none'; style-src ${panel.webview.cspSource}; script-src ${panel.webview.cspSource} 'nonce-${nonce}'; connect-src 'none'; img-src ${panel.webview.cspSource} data:;`;
        panel.webview.options = { enableScripts: true, enableCommandUris: false, localResourceRoots: [vscode.Uri.file(cache.root)] };
        panel.webview.html = `<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><meta http-equiv="Content-Security-Policy" content="${this.csp}"><title>Workbench delivery spike</title><link rel="stylesheet" href="${style}"></head><body><main id="probe">Loading isolated bundle…</main><script nonce="${nonce}" src="${script}"></script></body></html>`;
        this.disposables.push(panel.webview.onDidReceiveMessage(raw => { void this.message(raw).catch(error => this.rejectCompletion(error instanceof Error ? error : new Error(String(error)))); }));
        this.disposables.push(this.session.onEvent(event => this.forwardEvent(event)));
        this.disposables.push(panel.onDidDispose(() => this.dispose(false)));
        this.session.bind(image);
    }

    static async open(config: WorkbenchSpikeConfig): Promise<WorkbenchSpikeHost> {
        const [cache, bytes] = await Promise.all([loadSpikeBundle({ manifestUrl: config.manifestUrl, cacheRoot: config.cacheRoot }), readFile(config.airkctlPath)]);
        const image: SessionImage = { path: config.airkctlPath, version: config.version, sha256: createHash('sha256').update(bytes).digest('hex') };
        const panel = vscode.window.createWebviewPanel('airk.workbenchSpike', 'AIRK Workbench delivery spike', vscode.ViewColumn.One, {});
        return new WorkbenchSpikeHost(config, panel, cache, image);
    }

    readonly observation = async (): Promise<WorkbenchSpikeObservation> => this.completion;
    /** Phase 0 fault injection only: retire the real helper while preserving the panel. */
    endHelperForProbe(): void { this.session.unbind(); }

    private async message(raw: unknown): Promise<void> {
        const message = object(raw) as SpikeMessage;
        if (message.type === 'ready') {
            await this.session.subscribe(['status']);
            await this.panel.webview.postMessage({ type: 'start' });
            return;
        }
        if (message.type === 'api.call') {
            const api = await this.session.control('health');
            await this.panel.webview.postMessage({ type: 'api.result', result: api });
            return;
        }
        if (message.type === 'api.observed') {
            this.api = object(message.result);
            await this.configObservation('api', this.api);
            this.finish();
            return;
        }
        if (message.type === 'event.observed') {
            this.event = object(message.event);
            await this.configObservation('event', this.event);
            this.finish();
        }
    }

    private async configObservation(kind: 'api' | 'event', value: Record<string, unknown>): Promise<void> {
        await this.onObservation?.(kind, value);
    }

    private forwardEvent(event: ClientEvent): void {
        void this.panel.webview.postMessage({ type: 'window.event', event }).then(undefined, (error: unknown) => this.rejectCompletion(error instanceof Error ? error : new Error(String(error))));
    }

    private finish(): void {
        if (!this.api || !this.event) return;
        clearTimeout(this.timer);
        this.resolveCompletion({ api: this.api, event: this.event, cache: this.cache, csp: this.csp });
    }

    dispose(panel = true): void {
        clearTimeout(this.timer);
        this.session.dispose();
        for (const disposable of this.disposables.splice(0)) disposable.dispose();
        if (panel) this.panel.dispose();
    }
}

export const openWorkbenchSpike = WorkbenchSpikeHost.open;