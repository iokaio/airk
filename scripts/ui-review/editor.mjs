// SPDX-License-Identifier: Apache-2.0
// A private development-host window exercises the real AIRK command contributions.
import assert from 'node:assert/strict';
import { mkdir, mkdtemp, readFile, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import uiHelpers from '../editor-ui.cjs';
import unattended from '../integrated-suite/unattended-editor.cjs';
import { launchWindowsBrowserJob } from '../../packages/ui/test/windowsBrowserJob.mjs';

const [editor, output, fixtureFolder] = process.argv.slice(2);
const scratch = path.resolve('temp/wb-final-ui-review');
assert.equal(path.dirname(path.resolve(output)), scratch);
const folder = await mkdtemp(path.join(scratch, 'editor-'));
const profile = path.join(folder, 'profile');
const user = path.join(profile, 'User');
await mkdir(user, { recursive: true });
await writeFile(path.join(user, 'settings.json'), JSON.stringify({
  ...unattended.trustSettings(),
  'airk.runtime.nativeExecution': false,
  'update.mode': 'none',
  'telemetry.telemetryLevel': 'off',
  'extensions.autoUpdate': false,
  'extensions.autoCheckUpdates': false,
  'workbench.startupEditor': 'none',
  'chat.disableAIFeatures': true,
}));
const args = [...unattended.trustArguments(), '--new-window', '--user-data-dir', profile, '--extensions-dir', path.join(folder, 'extensions'),
  '--shared-data-dir', path.join(folder, 'shared'), '--extensionDevelopmentPath=' + path.resolve('artifacts/ui-review-editor/stage'),
  '--remote-debugging-port=0', '--remote-debugging-address=127.0.0.1', '--skip-welcome', '--skip-release-notes',
  '--disable-updates', '--disable-telemetry'];
// Open the reviewed fixture file in this window.
args.push(path.join(fixtureFolder, 'api', 'policy.md'));
const limits = Date.now() + 70000;
Object.assign(process.env, uiHelpers.privateClientEnvironment(process.env, path.join(folder, 'client-home')));
const job = launchWindowsBrowserJob(editor, args, {});
let ui;
async function wait(fn, label) {
  while (Date.now() < limits) {
    if (ui) await unattended.checkBlockingDialog(ui, label);
    const value = await fn();
    if (value) return value;
    await pause(100);
  }
  throw new Error('Private editor deadline waiting for ' + label);
}
try {
  const endpoint = await wait(() => readFile(path.join(profile, 'DevToolsActivePort'), 'utf8')
    .catch(error => { if (error.code !== 'ENOENT') throw error; }), 'renderer');
  const port = Number(endpoint.split(/\r?\n/)[0]);
  assert.ok(Number.isSafeInteger(port) && port > 0 && port < 65536);
  ui = await uiHelpers.editorUi(port, limits);
  const host = await wait(() => ui.workbench('document.title'), 'workbench');
  const call = (name, args) => host.client.call(name, args);
  async function key(code, key, vk) {
    for (const type of ['keyDown', 'keyUp']) {
      await call('Input.dispatchKeyEvent', { type, code, key, windowsVirtualKeyCode: vk });
    }
  }
  async function openCommand(command, marker, name) {
    // An open Workbench webview owns its keyboard events. Invoke host commands from the active editor tab.
    const activeTab = '.tabs-container .tab.active';
    const tabHost = await wait(() => ui.document('!!document.querySelector(' + JSON.stringify(activeTab) + ')', 'true', 'page'), 'active editor tab');
    await tabHost.client.evaluate(tabHost.context, 'document.querySelector(' + JSON.stringify(activeTab) + ').focus()');
    assert.ok(await tabHost.client.evaluate(tabHost.context, 'document.activeElement.matches(' + JSON.stringify(activeTab) + ')'));
    await key('F1', 'F1', 112);
    await wait(async () => (await ui.workbench("!!document.querySelector('.quick-input-widget input:focus')"))?.value, 'command field');
    await call('Input.insertText', { text: command });
    const exact = JSON.stringify(command);
    await wait(async () => (await ui.workbench("Array.from(document.querySelectorAll('.quick-input-list .monaco-list-row')).some(r=>r.textContent.includes(" + exact + "))"))?.value, command);
    await key('Enter', 'Enter', 13);
    await wait(() => ui.document(marker, 'document.title'), name);
    const shot = await call('Page.captureScreenshot', { format: 'png' });
    const display = await ui.document(marker, 'document.body.innerText');
    const chrome = await ui.workbench('document.body.innerText');
    await writeFile(path.join(output, 'raw', name + '-public-display.txt'), display.value + '\n' + chrome.value);
    await writeFile(path.join(output, name + '.png'), Buffer.from(shot.data, 'base64'));
  }
  await openCommand('AIRK: Open Workbench (v2)', '!!document.querySelector("#query")', 'vscode-workbench');
  await openCommand('AIRK: Open Management (v2)', '!!document.querySelector("#navigation")', 'vscode-management');
} finally {
  ui?.close();
  await job.drain(true);
}
