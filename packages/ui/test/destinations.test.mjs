// SPDX-License-Identifier: Apache-2.0
// One name for each Management page. Every expected value here is written by hand.
import assert from 'node:assert/strict';
import test from 'node:test';
import { readFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
const { build } = createRequire(new URL('../../vscode/package.json', import.meta.url))('esbuild');
const root = fileURLToPath(new URL('../../../', import.meta.url));
const bundled = await build({ stdin: { contents: `export * from './packages/ui/src/destinations'; export { MANAGE_VIEWS, browserPath, parseBrowserPath } from './packages/admin/src/browserRoutes';
  export * from './packages/admin/src/browserProjectNavigation';
  export { MANAGEMENT_SCREENS } from './packages/vscode/src/management/contracts';`, resolveDir: root }, bundle: true, write: false, format: 'esm', platform: 'node' });
const actual = await import(`data:text/javascript;base64,${Buffer.from(bundled.outputFiles[0].text).toString('base64')}`);

test('the browser menu has these pages, in this order and under these headings', () => {
  assert.deepEqual(actual.DESTINATIONS.filter(entry => entry.group).map(entry => [entry.group, entry.label, entry.browser]), [
    ['Manage', 'Overview', 'overview'], ['Manage', 'Projects', 'projects'], ['Manage', 'Indexes and sources', 'index-library'],
    ['Manage', 'Jobs and logs', 'activity'], ['Manage', 'Service and recovery', 'service'], ['Manage', 'Agents', 'agents'],
    ['Manage', 'Settings', 'workspace-switching'], ['Open', 'Open Workbench', 'projects'], ['Open', 'Help', 'help'],
  ]);
  // These pages are opened from Settings or from another page.
  assert.deepEqual(actual.DESTINATIONS.filter(entry => !entry.group).map(entry => [entry.label, entry.browser]), [
    ['Folder defaults', 'workspace-switching'], ['Record settings', 'records'], ['Local scoring status', 'scoring'],
    ['Search and evidence', 'search'], ['Review', 'search'],
  ]);
});

test('a page that VS Code Management also has keeps its name there', () => {
  const shared = { indexes: 'Indexes and sources', jobs: 'Jobs and logs', service: 'Service and recovery', agents: 'Agents',
    records: 'Record settings', scoring: 'Local scoring status' };
  const screens = Object.fromEntries(actual.MANAGEMENT_SCREENS.map(screen => [screen.id, screen.title]));
  assert.deepEqual(Object.fromEntries(actual.DESTINATIONS.flatMap(entry => entry.vscode ? [[entry.vscode, entry.label]] : [])), shared);
  for (const [id, label] of Object.entries(shared)) assert.equal(screens[id], label);
});

test('airk open --page names the pages that the browser has', async () => {
  const source = await readFile(new URL('../../../crates/airkctl/src/admin.rs', import.meta.url), 'utf8');
  const command = [.../pub const PAGES: \[&str; \d+\] = \[([^\]]*)\]/.exec(source)[1].matchAll(/"([a-z-]+)"/g)].map(match => match[1]);
  const pages = ['overview', 'index-library', 'activity', 'agents', 'storage', 'recovery', 'service', 'logs', 'usage', 'records', 'scoring', 'search', 'help'];
  assert.deepEqual(command.toSorted(), pages.toSorted());
  // The command has no name for Projects, or for Agent settings, which is a view of Agents.
  assert.deepEqual([...actual.MANAGE_VIEWS].toSorted(), [...pages, 'agent-settings', 'projects'].toSorted());
});

test('the Workbench menu has seven entries, each with its own address in the project', () => {
  const project = 'prj_0123456789abcdef0123456789abcdef';
  const at = path => '/admin/spaces/prj_0123456789abcdef0123456789abcdef/' + path;
  assert.deepEqual(actual.WORKBENCH_DESTINATIONS.map(entry => [entry.label, actual.workbenchPath(project, entry.id)]), [
    ['Search', at('workbench/search')], ['Evidence', at('workbench/evidence')], ['Context', at('workbench/context')],
    ['Activity', at('workbench/activity')], ['Records', at('workbench/records')],
    ['Management', at('manage/overview')], ['Help', at('manage/help')],
  ]);
  for (const view of ['search', 'evidence', 'context', 'activity', 'records']) {
    assert.deepEqual(actual.parseBrowserPath(at('workbench/' + view)), { space: project, area: 'workbench', view });
    assert.equal(actual.browserPath({ space: project, area: 'workbench', view }), at('workbench/' + view));
  }
  // Only a record and a conversation have an address of their own below the page.
  const record = '00112233445566778899aabbccddeeff';
  assert.deepEqual(actual.parseBrowserPath(at('workbench/records/' + record)), { space: project, area: 'workbench', view: 'records', record });
  for (const view of ['search', 'evidence', 'context', 'activity']) assert.equal(actual.parseBrowserPath(at('workbench/' + view + '/' + record)), undefined);
  assert.equal(actual.parseBrowserPath('/admin/spaces/service/workbench/evidence'), undefined);
  assert.equal(actual.parseBrowserPath(at('workbench/briefs')), undefined);
});

test('terminal and graphical Workbenches read their page titles from the same catalog', async () => {
  const titles = JSON.parse(await readFile(new URL('../src/workbench-page-titles.json', import.meta.url), 'utf8'));
  const terminal = await readFile(new URL('../../../crates/airkctl/src/cli/workbench/chat/live.rs', import.meta.url), 'utf8');
  assert.match(terminal, /include_str![\s\S]{0,180}packages\/ui\/src\/workbench-page-titles\.json/);
  assert.deepEqual(actual.WORKBENCH_DESTINATIONS.map(({ id, label }) => [id, label]), Object.entries(titles));
});

test('each address lights one menu entry', () => {
  const project = 'prj_0123456789abcdef0123456789abcdef';
  const lit = path => actual.workbenchDestination(actual.parseBrowserPath('/admin/spaces/' + project + '/' + path));
  assert.deepEqual(['workbench/search', 'workbench/compose', 'workbench/evidence', 'workbench/context', 'workbench/activity', 'workbench/records',
    'manage/overview', 'manage/agents', 'manage/logs', 'manage/agent-settings', 'manage/help'].map(path => [path, lit(path)]), [
    ['workbench/search', 'search'], ['workbench/compose', 'search'], ['workbench/evidence', 'evidence'], ['workbench/context', 'context'],
    ['workbench/activity', 'activity'], ['workbench/records', 'records'], ['manage/overview', 'management'], ['manage/agents', 'activity'],
    ['manage/logs', 'management'], ['manage/agent-settings', 'management'], ['manage/help', 'help'],
  ]);
});
