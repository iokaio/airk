// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import test from 'node:test';
import { fakeVscode, withVscode } from './fakeVscode';

function fixture() {
    const vscode = fakeVscode();
    return { vscode, ...withVscode(vscode, () => require('../appearance') as typeof import('../appearance')) };
}

test('AIRK follows the editor until the user chooses, and ignores values of an earlier version', () => {
    const { vscode, currentAppearance } = fixture();
    assert.equal(currentAppearance(), 'editor');
    for (const [stored, expected] of [['light', 'light'], ['dark', 'dark'], ['editor', 'editor'], ['airk', 'editor'], ['vscode', 'editor'], [7, 'editor']] as const) {
        vscode.settings.set('airk.appearance', stored);
        assert.equal(currentAppearance(), expected);
    }
});

test('a choice is a user setting, and following the editor removes it', async () => {
    const { vscode, saveAppearance } = fixture();
    await saveAppearance('light');
    await saveAppearance('editor');
    assert.deepEqual(vscode.writes, [{ key: 'airk.appearance', value: 'light', target: 1 }, { key: 'airk.appearance', value: undefined, target: 1 }]);
    assert.equal(vscode.settings.has('airk.appearance'), false);
});

test('a setting that cannot be saved is reported and changes nothing', async () => {
    const { vscode, saveAppearance, currentAppearance } = fixture();
    vscode.refuseSettings = true;
    await saveAppearance('dark');
    assert.deepEqual(vscode.messages, [{ kind: 'error', text: 'AIRK could not save the appearance setting.', choices: [] }]);
    assert.equal(currentAppearance(), 'editor');
});
