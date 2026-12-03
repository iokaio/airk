// SPDX-License-Identifier: Apache-2.0
import * as vscode from 'vscode';
import type { Airkctl } from '../airkctl';
import type { AirkctlExplorerHost } from '../airkctl/features/explorerHost';
import { WorkbenchSearchPanel } from './panel';

export interface WorkbenchVscodeRegistration extends vscode.Disposable {
    openFeedback(): Promise<void>;
}

export function registerWorkbenchVscode(context: vscode.ExtensionContext, host: AirkctlExplorerHost, airkctl: Airkctl, output: vscode.OutputChannel): WorkbenchVscodeRegistration {
    const panel = new WorkbenchSearchPanel(context, { host, session: airkctl.session, output });
    const open = () => panel.open();
    const searchSelection = async () => {
        const editor = vscode.window.activeTextEditor;
        const selected = editor?.document.getText(editor.selection).replace(/\s+/g, ' ').trim().slice(0, 4096);
        await panel.open(selected || undefined);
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
            const reply = await airkctl.oneShotJson(['workbench', 'records', 'owner'], { input: request });
            const document = await vscode.workspace.openTextDocument({
                language: 'json', content: JSON.stringify(reply, null, 2),
            });
            await vscode.window.showTextDocument(document);
        } catch (error) {
            await vscode.window.showErrorMessage(error instanceof Error ? error.message : 'The Workbench record operation failed.');
        }
    };
    const disposable = vscode.Disposable.from(panel,
        vscode.commands.registerCommand('airk.workbench2.runRecordRequest', runRecordRequest),
        vscode.commands.registerCommand('airk.workbench2.open', open),
        vscode.commands.registerCommand('airk.workbench2.searchSelection', searchSelection),
        vscode.commands.registerCommand('airk.feedback', () => panel.openFeedback()));
    return Object.assign(disposable, { openFeedback: () => panel.openFeedback() });
}