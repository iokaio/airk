// SPDX-License-Identifier: Apache-2.0
import * as vscode from 'vscode';

const setting = 'appearance';

function currentAppearance(): 'airk' | 'vscode' {
    return vscode.workspace.getConfiguration('airk').get(setting) === 'vscode' ? 'vscode' : 'airk';
}

/** The VS Code setting is authoritative across all webviews in the window. */
export function bindAppearance(webview: Pick<vscode.Webview, 'postMessage'>) {
    let ready = false;
    const refresh = () => {
        if (ready) void webview.postMessage({ type: 'appearance.state', mode: currentAppearance() });
    };
    const subscription = vscode.workspace.onDidChangeConfiguration(event => {
        if (event.affectsConfiguration('airk.appearance')) refresh();
    });
    const receive = (input: unknown): boolean => {
        if (!input || typeof input !== 'object' || Array.isArray(input)) return false;
        const message = input as Record<string, unknown>;
        const keys = Object.keys(message).length;
        if (message.type === 'appearance.ready' && keys === 1) {
            ready = true;
            refresh();
            return true;
        }
        if (message.type !== 'appearance.set' || keys !== 2 || (message.mode !== 'airk' && message.mode !== 'vscode')) return false;
        if (ready) void saveAppearance(message.mode).finally(refresh);
        return true;
    };
    return { receive, refresh, dispose() { ready = false; subscription.dispose(); } };
}

async function saveAppearance(mode: 'airk' | 'vscode'): Promise<void> {
    const target = vscode.workspace.workspaceFile || vscode.workspace.workspaceFolders?.length
        ? vscode.ConfigurationTarget.Workspace : vscode.ConfigurationTarget.Global;
    try {
        await vscode.workspace.getConfiguration('airk').update(setting, mode, target);
    } catch {
        void vscode.window.showErrorMessage('AIRK could not save the appearance setting.');
    }
}
