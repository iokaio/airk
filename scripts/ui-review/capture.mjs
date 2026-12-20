// SPDX-License-Identifier: Apache-2.0
// Run only while the Rust fixture owns the service, its project and its temporary paths.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdir, mkdtemp, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { observeWorkbenchPage } from './web-diagnosis.mjs';
import { projectFixtureLabels } from './projection.mjs';
import { browserHarness } from '../../packages/ui/test/browserHarness.mjs';
import { person } from '../../packages/admin/test/person.mjs';

const [project, client, control, folder, catalogRoot] = process.argv.slice(2);
const entry = new URL(process.env.AIRK_UI_REVIEW_ENTRY);
assert.equal(entry.hostname, '127.0.0.1');
assert.match(project, /^prj_[a-f0-9]{32}$/);
if (process.env.AIRK_UI_REVIEW_HOST_CONTROLS === '1') {
  delete process.env.AIRK_UI_REVIEW_ENTRY;
  const { runHostControlFixture } = await import('./host-control-fixture.mjs');
  await runHostControlFixture({ project, client, control, folder, entry });
  process.exit(0);
}
if (process.env.AIRK_UI_REVIEW_BROWSER_GATE === '1') {
  const { runGateFixture } = await import('../integrated-suite/browser-gate-fixture.mjs');
  await runGateFixture({project,client,control,folder,entry});
  process.exit(0);
}
const scratch = path.resolve('temp/wb-final-ui-review');
await mkdir(scratch, { recursive: true });
const output = await mkdtemp(path.join(scratch, 'captures-'));
const raw = path.join(output, 'raw');
await mkdir(raw);
const roots = [{ directory: path.resolve(catalogRoot), label: 'fixture' },
  { directory: path.dirname(path.resolve(control)), label: 'installation' }];
const browser = await browserHarness();

async function capture(name, ready) {
  await browser.observed(ready).catch(async error => { throw Error('Not ready for ' + name + '. The page shows: ' + (await browser.evaluate('location.pathname + " " + document.body.innerText')).slice(0, 3000), { cause: error }); });
  await browser.evaluate('document.fonts.ready.then(() => true)');
  if (name === 'web-search-results' || name === 'web-composer') await observeWorkbenchPage(browser, raw, name);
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

async function chooseAppearance(mode) {
  const control = 'document.querySelector("button.airk-appearance-toggle[role=switch]")';
  const checked = JSON.stringify(String(mode === 'dark'));
  await browser.observed(control + ' && !' + control + '.disabled');
  const changed = await browser.evaluate('(() => { const button = ' + control +
    '; if (button.getAttribute("aria-checked") === ' + checked + ') return false; button.click(); return true; })()');
  await browser.observed(control + '?.getAttribute("aria-checked") === ' + checked +
    ' && document.body.dataset.airkAppearance === ' + JSON.stringify(mode) +
    (changed ? ' && localStorage.getItem("airk.appearance") === ' + JSON.stringify(mode) : ''));
}

async function captureAdminDestinations() {
  const base = '/admin/spaces/' + project + '/workbench/';
  const projectLink = target => 'document.querySelector(' + JSON.stringify('a[href="' + base + target + '"]') + ')';
  await visit('/admin/spaces/service/manage/indexes', 'admin-index-library', projectLink('indexes'));
  const surface = () => browser.evaluate(`(() => {
    const card = document.querySelector('.admin-projects').closest('section');
    const colors = [card, card.querySelector('a')].map(node => {
      const style = getComputedStyle(node);
      return [style.color, style.backgroundColor];
    });
    return colors;
  })()`);
  await chooseAppearance('light');
  const light = await surface();
  try {
    await chooseAppearance('dark');
    const dark = await surface();
    assert.notEqual(dark[0][1], light[0][1], 'The project card follows the saved AIRK appearance');
    for (const [text, background] of [...light, ...dark]) assert.notEqual(text, background, 'Text and surface colors must differ');
  } finally {
    await chooseAppearance('light');
  }
}

async function captureAdminLibraryAndHelp() {
  await visit('/admin/spaces/service/manage/help', 'admin-help', 'document.querySelector(".help-search input[type=search]")');
}

async function searchFixture(query = 'wb_probe') {
  const field = 'document.querySelector(\'form[role=search] input[type=search]\')';
  await browser.evaluate(field + '.focus()');
  await browser.call('Input.insertText', { text: query });
  await browser.observed(field + '.value === ' + JSON.stringify(query));
  await browser.evaluate(field + '.form.requestSubmit()');
  await browser.observed('document.querySelector(\'ul[aria-label="Search results"], .wk-work [role=alert]\')');
  const result = await browser.evaluate('document.querySelector(\'ul[aria-label="Search results"]\')?.parentElement.innerText || document.querySelector(".wk-work [role=alert]").innerText');
  assert.ok(result.includes(query), 'Expected an indexed fixture result, got ' + result);
}

async function captureBrowserReview() {
  const projectRoute = '/admin/spaces/' + project;
  await captureAdminLibraryAndHelp();
  await visit(projectRoute + '/workbench/search', 'web-search', 'document.querySelector(\'form[role=search] input[type=search]\')');
  await searchFixture();
  await capture('web-search-results', 'document.querySelector(\'ul[aria-label="Search results"]\')');
  // This address opens Search with the conversation beside it. This run has no helper, so the conversation says how to start one.
}

const adminOnly = process.env.AIRK_UI_REVIEW_ADMIN_DESTINATIONS === '1';
try {
  await browser.call('Page.enable');
  await browser.call('Network.enable');
  await browser.call('Emulation.setDeviceMetricsOverride', { width: 1520, height: 1000, deviceScaleFactor: 1, mobile: false });
  await browser.call('Page.navigate', { url: entry.href });
  if (adminOnly) {
    await chooseAppearance('light');
    await captureAdminLibraryAndHelp();
    await captureAdminDestinations();
  } else await captureBrowserReview();
} finally {
  await browser.close();
}
const env = { ...process.env };
delete env.AIRK_UI_REVIEW_ENTRY;

if (!adminOnly) {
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
}
const audit = spawnSync(path.join(process.env.SystemRoot, 'System32/WindowsPowerShell/v1.0/powershell.exe'),
  ['-NoProfile', '-NonInteractive', '-File', 'scripts/ui-review/audit.ps1', '-CaptureDirectory', output, ...(adminOnly ? ['-AdminDestinations'] : [])],
  { env, encoding: 'utf8', windowsHide: true, timeout: 30000 });
if (audit.error) throw audit.error;
await writeFile(path.join(raw, 'audit.log'), audit.stdout + audit.stderr);
assert.equal(audit.status, 0, 'Public capture privacy audit failed. See the private audit log.');
console.log('Completed review captures in ' + output);
