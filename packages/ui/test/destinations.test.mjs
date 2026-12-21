// SPDX-License-Identifier: Apache-2.0
// One name for each Management page. Every expected value here is written by hand.
import assert from 'node:assert/strict';
import test from 'node:test';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
const { build } = createRequire(new URL('../../vscode/package.json', import.meta.url))('esbuild');
const root = fileURLToPath(new URL('../../../', import.meta.url));
const bundled = await build({ stdin: { contents: `export * from './packages/ui/src/destinations';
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
    ['Folder defaults', 'workspace-switching'], ['Record settings', 'records'],
    ['Search and evidence', 'search'], ['Review', 'search'],
  ]);
});

test('a page that VS Code Management also has keeps its name there', () => {
  const shared = { indexes: 'Indexes and sources', jobs: 'Jobs and logs', service: 'Service and recovery', agents: 'Agents',
    records: 'Record settings' };
  const screens = Object.fromEntries(actual.MANAGEMENT_SCREENS.map(screen => [screen.id, screen.title]));
  assert.deepEqual(Object.fromEntries(actual.DESTINATIONS.flatMap(entry => entry.vscode ? [[entry.vscode, entry.label]] : [])), shared);
  for (const [id, label] of Object.entries(shared)) assert.equal(screens[id], label);
});
