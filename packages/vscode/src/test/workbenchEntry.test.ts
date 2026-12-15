// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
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
    assert.equal(contributes.menus.commandPalette, undefined, 'no contributed command is hidden from the palette');
    const visible = contributes.commands as { command: string; title: string; category: string; enablement?: string }[];
    assert.ok(!visible.some(item => item.command === 'airk.workbench2.runRecordRequest'),
        'the hidden record request duplicated Manage Record Settings and is removed');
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

test('AIRK Settings keeps the reviewed groups, scopes and MCP reconnect hint', () => {
    const { contributes } = JSON.parse(fs.readFileSync(path.resolve(__dirname, '../../package.json'), 'utf8'));
    const groups = contributes.configuration as { title: string; properties: Record<string, { scope: string; markdownDescription?: string }> }[];
    assert.deepEqual(groups.map(({ title, properties }) => [title, Object.entries(properties).map(([key, value]) => [key, value.scope])]), [
        ['AIRK', [['airk.runtime.nativeExecution', 'machine'], ['airk.appearance', 'application']]],
        ['AIRK: Agent connections', [['airk.mcp.responseMode', 'machine'], ['airk.mcp.registrationEnabled', 'machine']]],
    ]);
    assert.match(groups[1].properties['airk.mcp.responseMode'].markdownDescription ?? '', /Reload the MCP connection/);
});

test('the AIRK view is the setup tree and Open Workbench needs no empty-view welcome link', () => {
    const manifest = JSON.parse(fs.readFileSync(path.resolve(__dirname, '../../package.json'), 'utf8'));
    const { viewsContainers, views, walkthroughs, viewsWelcome } = manifest.contributes;
    assert.deepEqual(Object.keys(viewsContainers), ['activitybar']);
    assert.deepEqual(viewsContainers.activitybar.map((item: { id: string }) => item.id), ['airk']);
    assert.deepEqual(Object.keys(views), ['airk']);
    assert.deepEqual(views.airk.map((item: { id: string }) => item.id), ['airk.workbenchLauncher']);
    assert.equal(viewsWelcome, undefined, 'the view always has rows, so a welcome link is never seen');
    assert.ok(walkthroughs[0].steps.some((item: { description: string }) => item.description.includes('command:airk.workbench2.open')));
    const index = fs.readFileSync(path.resolve(__dirname, '../../src/workbench/index.ts'), 'utf8');
    assert.doesNotMatch(index, /createTreeView|runRecordRequest/, 'the setup tree in serviceExtension owns the view');
});
