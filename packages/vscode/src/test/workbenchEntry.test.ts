// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import Module from 'node:module';
import test from 'node:test';

test('the AIRK icon, walkthrough and status entry open the main editor and the launcher retries a failed open', async () => {
    const manifest = JSON.parse(fs.readFileSync(path.resolve(__dirname, '../../package.json'), 'utf8'));
    const { viewsContainers, views, walkthroughs, viewsWelcome } = manifest.contributes;
    assert.deepEqual(Object.keys(viewsContainers), ['activitybar']);
    assert.deepEqual(viewsContainers.activitybar.map((item: { id: string }) => item.id), ['airk']);
    assert.deepEqual(Object.keys(views), ['airk']);
    assert.deepEqual(views.airk.map((item: { id: string }) => item.id), ['airk.workbenchLauncher']);
    assert.match(viewsWelcome[0].contents, /command:airk\.workbench2\.open/);
    assert.ok(walkthroughs[0].steps.some((item: { description: string }) => item.description.includes('command:airk.workbench2.open')));
    const commands: string[] = [], errors: string[] = [];
    let onVisibility!: (event: { visible: boolean }) => void;
    const launcher = { visible: false, dispose() {}, onDidChangeVisibility(fn: typeof onVisibility) { onVisibility = fn; return { dispose() {} }; } };
    const vscode = { window: { createTreeView: (id: string) => { assert.equal(id, 'airk.workbenchLauncher'); return launcher; },
        showErrorMessage: (message: string) => errors.push(message) }, commands: { executeCommand: (id: string) => commands.push(id) },
        Disposable: { from: (...all: { dispose(): void }[]) => ({ dispose: () => all.forEach(item => item.dispose()) }) } };
    const loader = Module as unknown as { _load: (name: string, ...args: unknown[]) => unknown }, original = loader._load;
    loader._load = (name, ...args) => name === 'vscode' ? vscode : name === './panel' ? {} : original.call(loader, name, ...args);
    let register: typeof import('../workbench/index').registerWorkbenchLauncher;
    try { delete require.cache[require.resolve('../workbench/index')]; register = require('../workbench/index').registerWorkbenchLauncher; }
    finally { loader._load = original; }
    let opens = 0;
    const registration = register(async () => { if (++opens === 1) throw Error('unavailable'); }, { appendLine() {} } as never);
    onVisibility({ visible: false });
    assert.equal(opens, 0);
    launcher.visible = true;
    onVisibility({ visible: true });
    await new Promise(resolve => setImmediate(resolve));
    assert.equal(errors.length, 1);
    assert.deepEqual(commands, []);
    onVisibility({ visible: true });
    await new Promise(resolve => setImmediate(resolve));
    assert.equal(opens, 2);
    assert.deepEqual(commands, ['workbench.action.closeSidebar']);
    registration.dispose();
});
