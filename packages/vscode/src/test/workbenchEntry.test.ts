// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import Module from 'node:module';
import test from 'node:test';

test('the walkthrough completes on setup facts and Search Selection is editor-context only', () => {
    const manifest = JSON.parse(fs.readFileSync(path.resolve(__dirname, '../../package.json'), 'utf8'));
    const walkthrough = manifest.contributes.walkthroughs[0];
    const steps = walkthrough.steps as { title: string; completionEvents: string[]; description: string }[];
    assert.equal(walkthrough.description, 'Install and start AIRK Service, then index a folder and search it from VS Code.');
    assert.deepEqual(steps.map(step => step.title), [
        'Install and start AIRK Service', 'Trust this workspace', 'Add a folder', 'Search it', 'Connect an agent',
    ]);
    assert.deepEqual(steps.map(step => step.description.split('\n').slice(1)), [
        ['[Install AIRK Service](command:airk.downloadService)', '[Start AIRK Service](command:airk.serviceStart)'],
        ['[Manage Workspace Trust](command:airk.manageWorkspaceTrust)', '[Enable Native Execution](command:airk.enableNativeExecution)'],
        ['[Add a folder](command:airk.management2.indexes)'],
        ['[Open Workbench](command:airk.workbench2.open)'],
        ['[Connect Coding Agent…](command:airk.setupAgent)', '[Open Agents](command:airk.management2.agents)'],
    ]);
    assert.match(steps[4].description, /^Optional[.]/);
    assert.deepEqual(steps.map(step => step.completionEvents[0]), [
        'onContext:airk.serviceState == ready',
        'onContext:isWorkspaceTrusted && config.airk.runtime.nativeExecution',
        'onContext:airk.setup.indexed',
        'onContext:airk.setup.searched',
        'onContext:airk.setup.agentConnected',
    ]);
    assert.ok(steps.every(step => step.completionEvents.every(event => !event.startsWith('onCommand:'))));
    assert.ok((manifest.contributes.menus['editor/context'] as { command: string; when?: string }[])
        .some(item => item.command === 'airk.workbench2.searchSelection' && item.when === 'editorHasSelection'));
    assert.ok(!(manifest.contributes.keybindings ?? []).some(
        (item: { command: string }) => item.command === 'airk.workbench2.searchSelection'));
});

test('the untrusted Command Palette has all 28 reviewed AIRK commands', () => {
    const { contributes } = JSON.parse(fs.readFileSync(path.resolve(__dirname, '../../package.json'), 'utf8'));
    const hidden = contributes.menus.commandPalette as { command: string; when: string }[];
    assert.deepEqual(hidden, [{ command: 'airk.workbench2.runRecordRequest', when: 'false' }]);
    const visible = (contributes.commands as { command: string; title: string; category: string; enablement?: string }[])
        .filter(item => item.command !== 'airk.workbench2.runRecordRequest');
    assert.ok(visible.every(item => item.enablement === undefined));
    assert.deepEqual(visible.map(item => item.category + ': ' + item.title).sort(), [
        'AIRK: Show Setup', 'AIRK: Open Workbench', 'AIRK: Open Management', 'AIRK: Open Management in Browser',
        'AIRK: Install AIRK Service', 'AIRK: Start AIRK Service', 'AIRK: Connect / Reconnect Service',
        'AIRK: Check for AIRK Service Again', 'AIRK: AIRK Service Installation Instructions', 'AIRK: Review Setup Attempt',
        'AIRK: Manage Service and Recovery', 'AIRK: Manage Workspace Trust', 'AIRK: Enable Native Execution',
        'AIRK: Show Extension Output', 'AIRK: Manage Indexes and Sources', 'AIRK: Manage Jobs and Logs',
        'AIRK: Choose Folders for This Window', 'AIRK: Review Changes and Agent Facts', 'AIRK: Open Agents',
        'AIRK: Connect Coding Agent…', 'AIRK: Repair Agent Connections…', 'AIRK: VS Code / Copilot MCP Controls',
        'AIRK: Search Selection in Workbench', 'AIRK: Read and Export Workbench Records', 'AIRK: Manage Record Settings',
        'AIRK: Local Scoring Status', 'AIRK: Open Help', 'AIRK: Feedback and Issue Reporting',
    ].sort());
});

test('the AIRK entry opens the editor and reports a corrective action for the launcher failure', async () => {
    const manifest = JSON.parse(fs.readFileSync(path.resolve(__dirname, '../../package.json'), 'utf8'));
    const { viewsContainers, views, walkthroughs, viewsWelcome } = manifest.contributes;
    assert.deepEqual(Object.keys(viewsContainers), ['activitybar']);
    assert.deepEqual(viewsContainers.activitybar.map((item: { id: string }) => item.id), ['airk']);
    assert.deepEqual(Object.keys(views), ['airk']);
    assert.deepEqual(views.airk.map((item: { id: string }) => item.id), ['airk.workbenchLauncher']);
    assert.match(viewsWelcome[0].contents, /command:airk\.workbench2\.open/);
    assert.ok(walkthroughs[0].steps.some((item: { description: string }) => item.description.includes('command:airk.workbench2.open')));
    const commands: unknown[][] = [], errors: [string, string][] = [];
    let accept = true;
    let onVisibility!: (event: { visible: boolean }) => void;
    const launcher = { visible: false, dispose() {}, onDidChangeVisibility(fn: typeof onVisibility) { onVisibility = fn; return { dispose() {} }; } };
    const vscode = { window: { createTreeView: (id: string) => { assert.equal(id, 'airk.workbenchLauncher'); return launcher; },
        showErrorMessage: (message: string, action: string) => { errors.push([message, action]); return accept ? action : undefined; } },
        commands: { executeCommand: (...args: unknown[]) => commands.push(args) },
        Disposable: { from: (...all: { dispose(): void }[]) => ({ dispose: () => all.forEach(item => item.dispose()) }) } };
    const loader = Module as unknown as { _load: (name: string, ...args: unknown[]) => unknown }, original = loader._load;
    loader._load = (name, ...args) => name === 'vscode' ? vscode : name === './panel' ? {} : original.call(loader, name, ...args);
    let register: typeof import('../workbench/index').registerWorkbenchLauncher;
    try { delete require.cache[require.resolve('../workbench/index')]; register = require('../workbench/index').registerWorkbenchLauncher; }
    finally { loader._load = original; }
    let opens = 0;
    let failure: Error | undefined = Error('private launcher diagnostic');
    let state: import('../airkctl/states').AirkctlState = { kind: 'stopped', version: '1.9.0', explicitlyStopped: true };
    const logs: string[] = [];
    const registration = register(async () => { opens++; if (failure) throw failure; },
        { appendLine: (line: string) => logs.push(line) } as never, () => state);
    onVisibility({ visible: false });
    assert.equal(opens, 0);
    launcher.visible = true;
    onVisibility({ visible: true });
    await new Promise(resolve => setImmediate(resolve));
    assert.deepEqual(errors, [['AIRK: AIRK Service is stopped. Open Service and recovery to start it.', 'Open Service and recovery']]);
    assert.deepEqual(commands, [['airk.management2.service']]);
    assert.match(logs[0], /private launcher diagnostic/);

    state = { kind: 'gated', reason: 'workspace_untrusted' };
    accept = false;
    onVisibility({ visible: true });
    await new Promise(resolve => setImmediate(resolve));
    assert.deepEqual(errors.at(-1), [
        'AIRK: Workbench needs a trusted workspace to use AIRK Service. Review the trust settings for this workspace.',
        'Manage Workspace Trust',
    ]);
    assert.equal(commands.length, 1, 'dismissing guidance does not change workspace trust');

    state = { kind: 'ready', version: '1.9.0', capabilities: [], disabled: [], signature: 'signed' };
    accept = true;
    onVisibility({ visible: true });
    await new Promise(resolve => setImmediate(resolve));
    assert.deepEqual(errors.at(-1), [
        'AIRK: VS Code could not open the AIRK Workbench editor. Reload this window and open Workbench again.', 'Reload Window',
    ]);
    assert.deepEqual(commands.at(-1), ['workbench.action.reloadWindow']);
    failure = undefined;
    onVisibility({ visible: true });
    await new Promise(resolve => setImmediate(resolve));
    assert.equal(opens, 4);
    assert.deepEqual(commands.at(-1), ['workbench.action.closeSidebar']);
    registration.dispose();
});
