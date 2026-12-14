// SPDX-License-Identifier: Apache-2.0
import * as vscode from 'vscode';
import type { AirkctlState } from './airkctl/states';
import { guidance } from './airkctl/status/guidance';

interface SidebarState {
    readonly state: AirkctlState;
    onDidChangeState(listener: (state: AirkctlState) => void): vscode.Disposable;
}

function setupSidebarItem(label: string, command?: string, icon?: string): vscode.TreeItem {
    return {
        label,
        ...(icon ? { iconPath: new vscode.ThemeIcon(icon) } : {}),
        ...(command ? { command: { title: label, command } } : {}),
    } as vscode.TreeItem;
}

export function registerSetupSidebar(source: SidebarState, stateMessage: (state: AirkctlState) => string): vscode.Disposable {
    const changed = new vscode.EventEmitter<void>();
    const provider: vscode.TreeDataProvider<vscode.TreeItem> = {
        onDidChangeTreeData: changed.event,
        getTreeItem: item => item,
        getChildren: () => {
            const state = source.state;
            const action = guidance(state).actions[0];
            return [
                setupSidebarItem(stateMessage(state).replace(/\.$/, ''), action, state.kind === 'ready' ? 'check' : 'circle-outline'),
                setupSidebarItem('Open Workbench', 'airk.workbench2.open', 'search'),
                setupSidebarItem('Open Management', 'airk.management2.open', 'settings-gear'),
                setupSidebarItem('Help', 'airk.management2.help', 'question'),
                setupSidebarItem('Recent projects', undefined, 'history'),
            ];
        },
    };
    const view = vscode.window.createTreeView('airk.workbenchLauncher', { treeDataProvider: provider });
    const state = source.onDidChangeState(() => changed.fire());
    return vscode.Disposable.from(state, changed, view);
}
