// SPDX-License-Identifier: Apache-2.0
// Setup readiness rows (R1 to R12). Every expected row and sentence is written by hand.
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import test from 'node:test';
import { fileURLToPath } from 'node:url';

const require = createRequire(new URL('../../admin/package.json', import.meta.url));
const { build } = require('esbuild');
const input = fileURLToPath(new URL('../src/setupReadiness.ts', import.meta.url));

let loaded;
async function load() {
  if (!loaded) {
    const bundled = await build({ entryPoints: [input], bundle: true, write: false, format: 'esm', platform: 'node' });
    loaded = await import(
      'data:text/javascript;base64,' + Buffer.from(bundled.outputFiles[0].contents).toString('base64'));
  }
  return loaded;
}

const byId = (rows, id) => rows.find(row => row.id === id);

test('setupReadiness lists applicable rows in order and marks every unread fact not_known', async () => {
  const { setupReadiness } = await load();
  const browser = setupReadiness({ host: 'browser' });
  assert.deepEqual(browser.map(row => [row.id, row.label, row.optional, row.state]), [
    ['R1', 'AIRK Service is installed', false, 'not_known'],
    ['R2', 'AIRK Service is running', false, 'not_known'],
    ['R5', 'A folder is indexed', false, 'not_known'],
    ['R6', 'Text search is ready', false, 'not_known'],
    ['R7', 'Meaning-based search is ready', true, 'not_known'],
    ['R8', 'The folder belongs to a project that Workbench and agents can search', false, 'not_known'],
    ['R9', 'An agent is installed and signed in', true, 'not_known'],
    ['R10', 'Your agent can reach AIRK', true, 'not_known'],
    ['R11', 'Browser chat helper is running', true, 'not_known'],
    ['R12', 'Local scoring model is verified', true, 'not_known'],
  ]);
  const vscode = setupReadiness({ host: 'vscode' });
  assert.deepEqual(vscode.map(row => [row.id, row.label, row.optional, row.state]), [
    ['R1', 'AIRK Service is installed', false, 'not_known'],
    ['R2', 'AIRK Service is running', false, 'not_known'],
    ['R3', 'This workspace is trusted', false, 'not_known'],
    ['R4', 'Native execution is on', false, 'not_known'],
    ['R5', 'A folder is indexed', false, 'not_known'],
    ['R6', 'Text search is ready', false, 'not_known'],
    ['R7', 'Meaning-based search is ready', true, 'not_known'],
    ['R8', 'The folder belongs to a project that Workbench and agents can search', false, 'not_known'],
    ['R9', 'An agent is installed and signed in', true, 'not_known'],
    ['R10', 'Your agent can reach AIRK', true, 'not_known'],
    ['R12', 'Local scoring model is verified', true, 'not_known'],
  ]);
  for (const row of [...browser, ...vscode]) {
    assert.equal(typeof row.sentence, 'string');
    assert.ok(row.sentence.length > 0, row.id + ' has a sentence');
  }
});

test('fresh install, stopped service and untrusted window report the first unmet required step', async () => {
  const { setupReadiness, firstUnmet } = await load();

  const fresh = setupReadiness({
    host: 'browser', installed: true, serviceRunning: true, indexCount: 0, projectHasIndex: false,
  });
  assert.equal(byId(fresh, 'R1').state, 'done');
  assert.equal(byId(fresh, 'R2').state, 'done');
  assert.equal(byId(fresh, 'R5').state, 'next');
  assert.deepEqual(byId(fresh, 'R5').action, { label: 'Add a folder' });
  assert.equal(byId(fresh, 'R6').state, 'not_known');
  // There is no folder to make searchable yet, so this step has no button.
  assert.equal(byId(fresh, 'R8').state, 'waiting');
  assert.equal(byId(fresh, 'R8').action, undefined);
  assert.equal(byId(fresh, 'R9').state, 'not_known');
  assert.equal(firstUnmet(fresh)?.id, 'R5');

  const stoppedBrowser = setupReadiness({ host: 'browser', installed: true, serviceRunning: false });
  assert.equal(byId(stoppedBrowser, 'R2').state, 'next');
  assert.deepEqual(byId(stoppedBrowser, 'R2').action, { label: 'Copy command', command: 'airk service start' });
  assert.equal(byId(stoppedBrowser, 'R5').state, 'not_known');
  assert.equal(firstUnmet(stoppedBrowser)?.id, 'R2');

  const stoppedVscode = setupReadiness({
    host: 'vscode', installed: true, serviceRunning: false, workspaceTrusted: true, nativeExecution: true,
  });
  assert.equal(byId(stoppedVscode, 'R2').state, 'next');
  assert.deepEqual(byId(stoppedVscode, 'R2').action, { label: 'Start AIRK Service' });
  assert.equal(firstUnmet(stoppedVscode)?.id, 'R2');

  const untrusted = setupReadiness({
    host: 'vscode', installed: true, serviceRunning: true, workspaceTrusted: false, nativeExecution: false,
  });
  assert.equal(byId(untrusted, 'R3').state, 'next');
  assert.deepEqual(byId(untrusted, 'R3').action, { label: 'Manage Workspace Trust' });
  assert.equal(byId(untrusted, 'R4').state, 'next');
  assert.deepEqual(byId(untrusted, 'R4').action, { label: 'Enable Native Execution' });
  assert.equal(firstUnmet(untrusted)?.id, 'R3');
});

test('an index still building and an index in no project report waiting and next states accurately', async () => {
  const { setupReadiness, firstUnmet } = await load();

  const building = setupReadiness({
    host: 'browser', installed: true, serviceRunning: true, indexCount: 1,
    textReady: 'building', textFilesDone: 312, textFilesTotal: 1040,
    vectorsReady: 'building', projectHasIndex: true,
  });
  assert.equal(byId(building, 'R5').state, 'done');
  assert.equal(byId(building, 'R6').state, 'waiting');
  assert.equal(byId(building, 'R6').sentence, 'Reading files 312 of 1,040.');
  assert.deepEqual(byId(building, 'R6').action, { label: 'View progress' });
  assert.equal(byId(building, 'R7').state, 'waiting');
  assert.equal(byId(building, 'R7').sentence, 'Meaning-based search improves when vector building finishes.');
  assert.equal(byId(building, 'R7').action, undefined);
  assert.equal(firstUnmet(building)?.id, 'R6');

  const stopped = setupReadiness({ host: 'browser', installed: true, serviceRunning: true, indexCount: 1, textReady: 'failed', projectHasIndex: true });
  assert.equal(byId(stopped, 'R6').state, 'next');
  assert.equal(byId(stopped, 'R6').sentence, 'Indexing stopped before text search was ready. Open the job to see why.');
  assert.deepEqual(byId(stopped, 'R6').action, { label: 'View progress' });

  const noProject = setupReadiness({
    host: 'browser', installed: true, serviceRunning: true, indexCount: 1, textReady: 'ready', projectHasIndex: false,
  });
  assert.equal(byId(noProject, 'R6').state, 'done');
  assert.equal(byId(noProject, 'R8').state, 'next');
  assert.deepEqual(byId(noProject, 'R8').action, { label: 'Make this folder searchable' });
  assert.equal(firstUnmet(noProject)?.id, 'R8');

  const noWindowScope = setupReadiness({
    host: 'vscode', installed: true, serviceRunning: true, workspaceTrusted: true, nativeExecution: true,
    indexCount: 1, textReady: 'ready', projectHasIndex: true, windowScopeReady: false,
  });
  assert.equal(byId(noWindowScope, 'R8').state, 'next');
  assert.deepEqual(byId(noWindowScope, 'R8').action, { label: 'Choose folders for this window' });
  assert.equal(firstUnmet(noWindowScope)?.id, 'R8');
  assert.equal(byId(noWindowScope, 'R8').sentence, 'This folder is indexed. Choose it for this window to search it.');

  const unknownScope = setupReadiness({
    host: 'vscode', installed: true, serviceRunning: true, workspaceTrusted: true, nativeExecution: true,
    indexCount: 1, textReady: 'ready', projectHasIndex: true,
  });
  assert.equal(firstUnmet(unknownScope)?.id, 'R8');
  assert.equal(byId(unknownScope, 'R8').sentence, 'AIRK has not checked the folders this window can search yet.');
  assert.equal(byId(unknownScope, 'R8').action, undefined);

  const folderUnindexed = setupReadiness({ host: 'vscode', indexCount: 0 });
  assert.equal(byId(folderUnindexed, 'R5').sentence, 'This folder is not indexed.');
  assert.deepEqual(byId(folderUnindexed, 'R5').action, { label: 'Add this folder' });
});

test('search is never blocked on vectors, agents, helper or scoring, and ready installs settle all rows', async () => {
  const { setupReadiness, firstUnmet } = await load();
  const projectId = 'prj_0123456789abcdef0123456789abcdef';

  const searchReady = setupReadiness({
    host: 'browser', projectId, installed: true, serviceRunning: true, indexCount: 2,
    textReady: 'ready', vectorsReady: 'building', projectHasIndex: true,
    agentReady: 'not_signed_in', agentStatusLabel: 'Not signed in. Run `claude auth login`.',
    helperRunning: false, scoringVerified: false,
  });
  for (const id of ['R1', 'R2', 'R5', 'R6', 'R8']) assert.equal(byId(searchReady, id).state, 'done', id);
  assert.equal(byId(searchReady, 'R7').state, 'waiting');
  assert.equal(byId(searchReady, 'R9').state, 'next');
  assert.deepEqual(byId(searchReady, 'R9').action, { label: 'Copy command', command: 'claude auth login' });
  assert.equal(byId(searchReady, 'R10').state, 'not_known');
  assert.equal(byId(searchReady, 'R11').state, 'next');
  assert.deepEqual(byId(searchReady, 'R11').action, {
    label: 'Copy command', command: 'airk workbench --web --project ' + projectId,
  });
  assert.equal(byId(searchReady, 'R12').state, 'next');
  assert.equal(byId(searchReady, 'R12').action, undefined);
  assert.equal(firstUnmet(searchReady), undefined);
  assert.equal(firstUnmet(searchReady, ['R11', 'R9'])?.id, 'R11');

  const allDone = setupReadiness({
    host: 'browser', projectId, installed: true, serviceRunning: true, indexCount: 2,
    textReady: 'ready', vectorsReady: 'ready', projectHasIndex: true,
    agentReady: 'ready', agentConnected: true, helperRunning: true, scoringVerified: true,
  });
  for (const row of allDone) assert.equal(row.state, 'done', row.id);
  assert.equal(firstUnmet(allDone), undefined);
});
