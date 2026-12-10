// SPDX-License-Identifier: Apache-2.0
import * as vscode from 'vscode';
import { visit } from 'jsonc-parser';
import type { ProjectDispositionRequest } from '../generated/i2';
import type { Airkctl } from '../airkctl';
import type { AirkctlExplorerHost } from '../airkctl/features/explorerHost';
import { WorkbenchSearchPanel, type WorkbenchSearchDependencies } from './panel';
import { chooseWorkbenchExport } from './export';
import { AirkctlToolSession, ToolCallError } from '../airkctl/tools';
import { evidencePayload, normalizeSelection } from './evidenceReads';

export interface WorkbenchVscodeRegistration extends vscode.Disposable {
    isOpen(): boolean;
    open(query?: string): Promise<void>;
    openFeedback(): Promise<void>;
    addScreenEvidence(origin: import('../generated/i2').ScreenContextOrigin, text: string, label: string): Promise<void>;
}

function reportRecordsRefusal(code: string, message: unknown, retryable: unknown, retryAfterMs?: unknown): void {
    let guidance = 'Review the request before running it again.';
    if (retryable === true) {
        guidance = typeof retryAfterMs === 'number'
            ? `Retry after ${retryAfterMs} ms.`
            : 'Retry the Records request.';
    } else if (['scoped_read_unavailable', 'window_scope_not_granted', 'catalog_revision_changed'].includes(code)) {
        guidance = 'Review or reselect the Records scope in Search scope, then run the request again.';
    }
    const detail = typeof message === 'string' && message ? ` ${message}` : '';
    void vscode.window.showErrorMessage(`Records request refused (${code}).${detail} ${guidance}`);
}

export function registerWorkbenchVscode(context: vscode.ExtensionContext, host: AirkctlExplorerHost, airkctl: Airkctl, output: vscode.OutputChannel,
    focusIndex?: WorkbenchSearchDependencies['focusIndex']): WorkbenchVscodeRegistration {
    const panel = new WorkbenchSearchPanel(context, { host, session: airkctl.session, output, focusIndex,
        exportEvidence: (pages, current) => chooseWorkbenchExport(airkctl, 'evidence', pages, current) });
    const open = () => panel.open();
    const searchSelection = async () => {
        const editor = vscode.window.activeTextEditor;
        const selected = editor?.document.getText(editor.selection) ?? '';
        const query = normalizeSelection(selected);
        if (selected.trim() && !query) {
            await vscode.window.showWarningMessage('Select a search query of up to 4,096 UTF-8 bytes.');
            return;
        }
        await panel.open(query, editor?.document.uri);
    };
    const runRecordRequest = async () => {
        const request = vscode.window.activeTextEditor?.document.getText();
        if (!request || Buffer.byteLength(request, 'utf8') > 32 * 1024) {
            await vscode.window.showErrorMessage('Open a Workbench record request as JSON (up to 32 KiB).');
            return;
        }
        if (await vscode.window.showWarningMessage(
            'Run the Workbench record request in the active editor using your local AIRK installation?',
            { modal: true },
            'Run request',
        ) !== 'Run request') { return; }
        try {
            const saved = JSON.parse(request);
            let reply: unknown;
            if (saved?.action === 'project_disposition') {
                if (!host.trusted() || !host.windowScope.identity()) throw Error('Select a trusted Workbench window scope first.');
                const keys: Set<string>[] = [];
                visit(request, {
                    onObjectBegin() { keys.push(new Set()); },
                    onObjectProperty(name) {
                        const current = keys[keys.length - 1];
                        if (current.has(name)) throw Error('Record requests must use unique JSON keys.');
                        current.add(name);
                    },
                    onObjectEnd() { keys.pop(); },
                });
                if (Object.keys(saved).some(key => !['action','project','request'].includes(key)))
                    throw Error('The native editor supplies its window grant.');
                const scope = host.windowScope.identity();
                reply = await airkctl.session.projectDisposition(saved.project, saved.request as ProjectDispositionRequest);
                if (!host.trusted() || host.windowScope.identity() !== scope) return;
            } else {
                reply = await airkctl.oneShotJson(['records', 'owner'], { input: request });
            }
            const document = await vscode.workspace.openTextDocument({
                language: 'json', content: JSON.stringify(reply, null, 2),
            });
            await vscode.window.showTextDocument(document);
        } catch (error) {
            await vscode.window.showErrorMessage(error instanceof Error ? error.message : 'The Workbench record operation failed.');
        }
    };
    const exportRecords = async () => {
        try {
            const text = vscode.window.activeTextEditor?.document.getText();
            if (!text || Buffer.byteLength(text, 'utf8') > 32 * 1024) throw Error('Open bounded read_work arguments as JSON.');
            const args: unknown = JSON.parse(text);
            if (!args || typeof args !== 'object' || Array.isArray(args)) throw Error('Expected one read_work arguments object.');
            const selection = host.windowScope.identity();
            const current = () => !!selection && host.trusted() && host.windowScope.identity() === selection;
            if (!current()) throw Error('The Workbench record scope is unavailable.');
            let scopeRefusal: string | undefined;
            const transport = new AirkctlToolSession(airkctl.session, { window: true }, {
                windowReadScope: () => host.windowScope.retryScope(),
                windowReadFailed: code => { scopeRefusal = code; },
            });
            const request = { name: 'read_work', arguments: args as Record<string, unknown> };
            try {
                const response = await transport.request('tools/call', request, 90_000);
                if (!current()) return;
                const body = evidencePayload(response);
                const failure = evidencePayload(body?.error);
                if (typeof failure?.code === 'string') {
                    reportRecordsRefusal(failure.code, failure.message, failure.retryable, failure.retry_after_ms);
                    return;
                }
                const result = evidencePayload(body?.result);
                if (result?.reason === 'cursor_expired') {
                    reportRecordsRefusal(result.reason, 'Start again from the first page with the current scope and filters.', false);
                    return;
                }
                if (result?.reason === 'byte_limit') {
                    const required = typeof result.required_bytes === 'number' ? ` to at least ${result.required_bytes} bytes` : '';
                    reportRecordsRefusal(result.reason, `Increase max_bytes${required} before retrying.`, false);
                    return;
                }
                await chooseWorkbenchExport(airkctl, 'records', [{ request, response }], current);
            } catch (error) {
                if (!current()) {
                    reportRecordsRefusal('window_scope_not_granted', 'The Workbench record scope changed during the request.', false);
                    return;
                }
                if (!(error instanceof ToolCallError)) throw error;
                const native = error.result?.error;
                const refusal = native ?? error;
                reportRecordsRefusal(refusal.code, refusal.message, refusal.retryable, native?.retry_after_ms);
            } finally {
                transport.close();
                if (scopeRefusal && current()) host.windowScope.refused(scopeRefusal);
            }
        } catch (error) {
            void vscode.window.showErrorMessage(error instanceof Error ? error.message : 'The Workbench record export failed.');
        }
    };
    const disposable = vscode.Disposable.from(panel,
        vscode.commands.registerCommand('airk.workbench2.exportRecords', exportRecords),
        vscode.commands.registerCommand('airk.workbench2.runRecordRequest', runRecordRequest),
        vscode.commands.registerCommand('airk.workbench2.open', open),
        vscode.commands.registerCommand('airk.workbench2.searchSelection', searchSelection),
        vscode.commands.registerCommand('airk.feedback', () => panel.openFeedback()));
    return Object.assign(disposable, {
        isOpen: () => panel.isOpen(),
        open: (query?: string) => panel.open(query),
        openFeedback: () => panel.openFeedback(),
        addScreenEvidence: panel.addScreenEvidence.bind(panel),
    });
}

/** VS Code requires a view for an Activity Bar container. Its only action opens the editor. */
export function registerWorkbenchLauncher(open: () => Promise<void>, output: vscode.OutputChannel): vscode.Disposable {
    const launcher = vscode.window.createTreeView<vscode.TreeItem>('airk.workbenchLauncher', {
        treeDataProvider: { getChildren: () => [], getTreeItem: item => item },
    });
    const launch = async () => {
        if (!launcher.visible) return;
        try {
            await open();
            if (launcher.visible) await vscode.commands.executeCommand('workbench.action.closeSidebar');
        } catch (error) {
            output.appendLine('AIRK Workbench could not open: ' + (error instanceof Error ? error.message : String(error)));
            void vscode.window.showErrorMessage('AIRK Workbench could not open. Use Open Workbench to retry.');
        }
    };
    const subscription = launcher.onDidChangeVisibility(event => { if (event.visible) void launch(); });
    if (launcher.visible) void launch();
    return vscode.Disposable.from(subscription, launcher);
}
