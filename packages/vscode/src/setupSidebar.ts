// SPDX-License-Identifier: Apache-2.0
import * as vscode from 'vscode';
import type { AirkctlState } from './airkctl/states';

interface SetupStatus {
    readonly state: AirkctlState;
    readonly starting: boolean;
    readonly action: string | undefined;
    readonly message: string;
}

function setupSidebarItem(label: string, command?: string, icon?: string): vscode.TreeItem {
    return {
        label,
        ...(icon ? { iconPath: new vscode.ThemeIcon(icon) } : {}),
        ...(command ? { command: { title: label, command } } : {}),
    } as vscode.TreeItem;
}

export function registerSetupSidebar(current: () => SetupStatus, onDidChange: vscode.Event<void>): vscode.Disposable {
    const provider: vscode.TreeDataProvider<vscode.TreeItem> = {
        onDidChangeTreeData: onDidChange,
        getTreeItem: item => item,
        getChildren: () => {
            const { state, starting, action, message } = current();
            const service = starting ? 'AIRK Service is starting'
                : state.kind === 'stopped' ? 'AIRK Service is not running' : message.replace(/[.]$/, '');
            const status = setupSidebarItem(service, starting || state.kind === 'ready' ? undefined : action,
                starting ? 'sync~spin' : state.kind === 'ready' ? 'check' : 'circle-outline');
            const recent = setupSidebarItem('Recent projects', undefined, 'history');
            if (state.kind !== 'ready') recent.description = 'Recent projects appear when AIRK Service is running.';
            return [
                status,
                setupSidebarItem('Open Workbench', 'airk.workbench2.open', 'search'),
                setupSidebarItem('Open Management', 'airk.management2.open', 'settings-gear'),
                setupSidebarItem('Help', 'airk.management2.help', 'question'),
                recent,
            ];
        },
    };
    return vscode.window.createTreeView('airk.workbenchLauncher', { treeDataProvider: provider });
}
