// SPDX-License-Identifier: Apache-2.0
// Run only while the Rust fixture owns the service, its project and its temporary paths.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdir, mkdtemp, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { projectFixtureLabels } from './projection.mjs';
import { browserHarness } from '../../packages/ui/test/browserHarness.mjs';

const [project, client, control, folder, catalogRoot] = process.argv.slice(2);
const entry = new URL(process.env.AIRK_UI_REVIEW_ENTRY);
assert.equal(entry.hostname, '127.0.0.1');
assert.match(project, /^prj_[a-f0-9]{32}$/);
const scratch = path.resolve('temp/wb-final-ui-review');
await mkdir(scratch, { recursive: true });
const output = await mkdtemp(path.join(scratch, 'captures-'));
const raw = path.join(output, 'raw');
await mkdir(raw);
const roots = [{ directory: path.resolve(catalogRoot), label: 'fixture' },
  { directory: path.dirname(path.resolve(control)), label: 'installation' }];
const browser = await browserHarness();

async function capture(name, ready) {
  await browser.observed(ready);
  await browser.evaluate('document.fonts.ready.then(() => true)');
  const original = await browser.call('Page.captureScreenshot', { format: 'png' });
  await writeFile(path.join(raw, name + '.png'), Buffer.from(original.data, 'base64'));
  const projectLabels = '(' + projectFixtureLabels.toString() + ')(' + JSON.stringify(roots) + ')';
  const displayed = await browser.evaluate(projectLabels);
  await writeFile(path.join(raw, name + '-public-display.txt'), displayed);
  await browser.evaluate('new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done)))');
  const shot = await browser.call('Page.captureScreenshot', { format: 'png' });
  await writeFile(path.join(output, name + '.png'), Buffer.from(shot.data, 'base64'));
}

async function visit(route, name, ready) {
  await browser.call('Page.navigate', { url: entry.origin + route });
  await browser.observed('location.pathname === ' + JSON.stringify(route));
  await capture(name, ready);
}

try {
  await browser.call('Emulation.setDeviceMetricsOverride', { width: 1520, height: 1000, deviceScaleFactor: 1, mobile: false });
  await browser.call('Page.navigate', { url: entry.href });
  await capture('admin-index-library', "document.querySelector('a[href*=\"/workbench/search\"]')");
  const projectRoute = '/admin/spaces/' + project;
  await visit('/admin/spaces/service/manage/help', 'admin-help', 'document.querySelector(".service-help input[type=search]")');
  await visit(projectRoute + '/workbench/search', 'web-search', 'document.querySelector("#wb-query")');
  await browser.evaluate('document.querySelector("#wb-query").focus()');
  await browser.call('Input.insertText', { text: 'wb_probe' });
  await browser.observed('document.querySelector("#wb-query").value === "wb_probe"');
  await browser.evaluate('document.querySelector("#wb-query").form.requestSubmit()');
  await browser.observed('document.querySelector("#wb-results, .wb-search [role=alert]")');
  const result = await browser.evaluate('document.querySelector("#wb-results")?.parentElement.innerText || document.querySelector(".wb-search [role=alert]").innerText');
  assert.match(result, /wb_probe/, 'Expected an indexed fixture result, got ' + result);
  await capture('web-search-results', 'document.querySelector("#wb-results")');
  await visit(projectRoute + '/workbench/compose', 'web-composer', 'document.querySelector("[data-help-action=prepare-turn]")');
  await visit(projectRoute + '/workbench/records', 'web-records', 'document.querySelector("#project-records")');
} finally {
  await browser.close();
}
const env = { ...process.env };
delete env.AIRK_UI_REVIEW_ENTRY;
const editorHome = await mkdtemp(path.join(scratch, 'editor-home-'));
const { privateEditorEnvironment, privateClientEnvironment } = (await import('../editor-ui.cjs')).default;
const privateEnv = privateClientEnvironment(privateEditorEnvironment(env), editorHome);
const ide = spawnSync(process.execPath, ['scripts/ui-review/editor.mjs', process.env.AIRK_UI_REVIEW_EDITOR, output, folder], {
  env: privateEnv, windowsHide: true, timeout: 95000, stdio: 'inherit',
});
const terminal = spawnSync('python', ['-B', 'scripts/ui-review/console.py', client, control, folder, output, catalogRoot], {
  env, windowsHide: true, timeout: 120000, stdio: 'inherit',
});
if (terminal.error) throw terminal.error;
assert.equal(terminal.status, 0, 'Windows console capture failed');

if (ide.error) throw ide.error;
assert.equal(ide.status, 0, 'VS Code capture failed');
const audit = spawnSync(path.join(env.SystemRoot, 'System32/WindowsPowerShell/v1.0/powershell.exe'),
  ['-NoProfile', '-NonInteractive', '-File', 'scripts/ui-review/audit.ps1', '-CaptureDirectory', output],
  { env, encoding: 'utf8', windowsHide: true, timeout: 30000 });
if (audit.error) throw audit.error;
await writeFile(path.join(raw, 'audit.log'), audit.stdout + audit.stderr);
assert.equal(audit.status, 0, 'Public capture privacy audit failed. See the private audit log.');
console.log('Completed review captures in ' + output);
