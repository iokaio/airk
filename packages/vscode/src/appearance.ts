// SPDX-License-Identifier: Apache-2.0
import * as vscode from 'vscode';
import type { AppearanceMode } from './appearanceAssets';

const setting = 'appearance';

export function currentAppearance(): AppearanceMode {
    return vscode.workspace.getConfiguration('airk').get(setting) === 'light' ? 'light' : 'dark';
}

/** The global user setting is authoritative across all extension views. */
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
        if (message.type !== 'appearance.set' || keys !== 2 || (message.mode !== 'dark' && message.mode !== 'light')) return false;
        if (ready) void saveAppearance(message.mode).finally(refresh);
        return true;
    };
    return { receive, refresh, dispose() { ready = false; subscription.dispose(); } };
}

async function saveAppearance(mode: AppearanceMode): Promise<void> {
    try {
        await vscode.workspace.getConfiguration('airk').update(setting, mode, vscode.ConfigurationTarget.Global);
    } catch {
        void vscode.window.showErrorMessage('AIRK could not save the appearance setting.');
    }
}
