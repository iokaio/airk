// SPDX-License-Identifier: Apache-2.0
import * as vscode from 'vscode';
import { visit } from 'jsonc-parser';
import type { ProjectDispositionRequest } from '../generated/i2';
import type { Airkctl } from '../airkctl';
import type { AirkctlExplorerHost } from '../airkctl/features/explorerHost';
import { WorkbenchSearchPanel, type WorkbenchSearchDependencies } from './panel';
import { chooseWorkbenchExport } from './export';
import { AirkctlToolSession } from '../airkctl/tools';
import { normalizeSelection } from './evidenceReads';

export interface WorkbenchVscodeRegistration extends vscode.Disposable {
    open(query?: string): Promise<void>;
    openFeedback(): Promise<void>;
    addScreenEvidence(origin: import('../generated/i2').ScreenContextOrigin, text: string, label: string): Promise<void>;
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
            const transport = new AirkctlToolSession(airkctl.session, { window: true }, {
                windowReadScope: () => host.windowScope.retryScope(),
                windowReadFailed: code => host.windowScope.refused(code),
            });
            const request = { name: 'read_work', arguments: { ...args, response_mode: 'full' } };
            try {
                const response = await transport.request('tools/call', request, 90_000);
                if (current()) await chooseWorkbenchExport(airkctl, 'records', [{ request, response }], current);
            } finally { transport.close(); }
        } catch (error) {
            await vscode.window.showErrorMessage(error instanceof Error ? error.message : 'The Workbench record export failed.');
        }
    };
    const disposable = vscode.Disposable.from(panel,
        vscode.commands.registerCommand('airk.workbench2.exportRecords', exportRecords),
        vscode.commands.registerCommand('airk.workbench2.runRecordRequest', runRecordRequest),
        vscode.commands.registerCommand('airk.workbench2.open', open),
        vscode.commands.registerCommand('airk.workbench2.searchSelection', searchSelection),
        vscode.commands.registerCommand('airk.feedback', () => panel.openFeedback()));
    return Object.assign(disposable, {
        open: (query?: string) => panel.open(query),
        openFeedback: () => panel.openFeedback(),
        addScreenEvidence: panel.addScreenEvidence.bind(panel),
    });
}
