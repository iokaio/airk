// SPDX-License-Identifier: Apache-2.0
import * as vscode from 'vscode';
import type { AirkctlSession } from '../airkctl/session';
import type { AirkctlExplorerHost } from '../airkctl/features/explorerHost';
import { WorkbenchSearchPanel } from './panel';

export function registerWorkbenchVscode(context: vscode.ExtensionContext, host: AirkctlExplorerHost, session: AirkctlSession, output: vscode.OutputChannel): vscode.Disposable {
    const panel = new WorkbenchSearchPanel(context, { host, session, output });
    const open = () => panel.open();
    const searchSelection = async () => {
        const editor = vscode.window.activeTextEditor;
        const selected = editor?.document.getText(editor.selection).replace(/\s+/g, ' ').trim().slice(0, 4096);
        await panel.open(selected || undefined);
    };
    return vscode.Disposable.from(panel,
        vscode.commands.registerCommand('airk.workbench2.open', open),
        vscode.commands.registerCommand('airk.workbench2.searchSelection', searchSelection));
}