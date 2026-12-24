// SPDX-License-Identifier: Apache-2.0
//! The appearance setting of AIRK in VS Code. It applies to every window of this
//! user and is kept apart from the browser's choice.
import * as vscode from 'vscode';
import { APPEARANCES, type Appearance } from './views/protocol';

export function appearanceOf(value: unknown): Appearance {
    return APPEARANCES.find(item => item === value) ?? 'editor';
}
export function currentAppearance(): Appearance {
    return appearanceOf(vscode.workspace.getConfiguration('airk').get('appearance'));
}
export async function saveAppearance(value: Appearance): Promise<void> {
    try {
        await vscode.workspace.getConfiguration('airk').update('appearance', value === 'editor' ? undefined : value, vscode.ConfigurationTarget.Global);
    } catch {
        void vscode.window.showErrorMessage('AIRK could not save the appearance setting.');
    }
}
