// SPDX-License-Identifier: Apache-2.0
// Runtime captures of the compiled browser and Management pages. Usage replies
// are the reviewed Payments study, served through the existing test hosts.
import assert from 'node:assert/strict';
import { readFile, readdir, writeFile } from 'node:fs/promises';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { person } from '../../packages/admin/test/person.mjs';
import { shellFixture } from '../../packages/admin/test/shellFixture.mjs';
import { example, usageFolders, usagePath, usageRead } from '../../packages/admin/test/usageFixture.mjs';
import { browserHarness } from '../../packages/ui/test/browserHarness.mjs';
import { administration, control, editorPage } from '../../packages/vscode/src/test/editorPage.mjs';

const scenes = [
  { name: 'data', words: '355 calls · 7 failed' },
  { name: 'empty', words: 'No agent calls yet' },
  { name: 'folder', words: '229 calls · 4 failed', press: 'Filter to Exporter' },
  { name: 'unused', words: 'No calls for Work', pick: 'Work' },
  { name: 'partial', words: 'AIRK could not save some counts.' },
  { name: 'error', words: 'AIRK could not read the call counts.' },
];
const sizes = [['wide', 1440], ['narrow', 390]];
const adminAssets = fileURLToPath(new URL('../../crates/airk-cli/admin-assets', import.meta.url));
const manifest = JSON.parse(await readFile(resolve(adminAssets, 'manifest.json'), 'utf8'));
const bundle = Object.fromEntries(await Promise.all(Object.entries(manifest.files).map(async ([name, info]) =>
  [name, { bytes: await readFile(resolve(adminAssets, name)), type: info.content_type }])));

async function shot(browser, destination) {
  const { data } = await browser.call('Page.captureScreenshot', { format: 'png' });
  await writeFile(destination, Buffer.from(data, 'base64'), { flag: 'wx' });
  assert.ok((await readFile(destination)).length > 1000, 'capture has page content');
}

async function prepare(user, scene, host, viewport) {
  const words = text => user.see(`document.body.innerText.replace(/\\s+/g, ' ').includes(${JSON.stringify(text)})`);
  // Summary and warning can arrive before the independent catalog read.
  await user.see("document.querySelector('#usage-folder')?.disabled === false");
  if (scene.name !== 'error') await user.see("document.querySelector('#usage-refresh')?.getAttribute('aria-busy') === 'false'");
  if (['data', 'folder', 'partial', 'unused'].includes(scene.name)) {
    for (const label of ['Exporter', 'Specs', 'Importer']) await user.see(control('Filter to ' + label));
    await user.see("!document.body.innerText.includes('Folder unavailable')");
    await user.see(`(${control('Copy as CSV')})?.disabled === false`);
  }
  if (scene.name === 'unused') await user.press("document.querySelector('label:has(#usage-days-30)')");
  if (scene.press) await user.press(control(scene.press));
  if (scene.pick) {
    await user.type("document.getElementById('usage-folder')", scene.pick);
    await user.key('Enter');
  }
  await words(scene.words);
  if (scene.name === 'partial') await words('3 days available · 19–21 Dec 2026 UTC');
  if (scene.name === 'unused') await words('in the last 30 days');
  if (scene.name === 'error') {
    await words('Check Diagnostics if the problem continues.');
    await user.see(control('Try again'));
  }
  if (scene.name === 'data' && viewport === 'narrow') await user.press(control('Show tools for Codex, Exporter'));
  if (host === 'browser') await words('Local service running');
}

function replyFor(scene, state) {
  switch (scene.name) {
    case 'empty': return usageRead([], { first_day: '2026-12-21' });
    case 'partial': return { ...example(state), first_day: '2026-12-19', incomplete: 'not_saved' };
    case 'error': return { error: { code: 'usage_counts_unavailable', class: 'unavailable', retryable: true }, httpStatus: 503 };
    default: return example(state);
  }
}

async function captureBrowser(browser, scene, viewport, width, theme, output) {
  const state = usageFolders(), reply = replyFor(scene, state);
  const service = await shellFixture({ state, bundle, exchange: operation => operation === 'usage.read' ? reply : undefined });
  try {
    await browser.call('Emulation.setDeviceMetricsOverride', { width, height: 960, deviceScaleFactor: 1, mobile: false });
    await browser.call('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: theme }, { name: 'prefers-reduced-motion', value: 'reduce' }] });
    await browser.call('Page.navigate', { url: service.origin + usagePath });
    await prepare(person(browser), scene, 'browser', viewport);
    await shot(browser, resolve(output, `browser-${scene.name}-${viewport}-${theme}.png`));
  } finally {
    await service.close();
  }
}

async function captureEditor(browser, scene, viewport, width, theme, output) {
  const state = usageFolders(), reply = replyFor(scene, state);
  const editor = await editorPage(browser, 'admin', { size: { width, height: 960 }, theme, path: usagePath, state: administration(state),
    exchange: operation => operation === 'usage.read' ? reply : undefined });
  try {
    await prepare(editor.user, scene, 'editor', viewport);
    assert.deepEqual(await editor.errors(), []);
    await shot(browser, resolve(output, `management-${scene.name}-${viewport}-${theme}.png`));
  } finally {
    await editor.close();
  }
}

const [directory, ...requested] = process.argv.slice(2);
assert.ok(directory, 'Name an empty capture directory');
const output = resolve(directory), selected = requested.length ? scenes.filter(scene => requested.includes(scene.name)) : scenes;
assert.ok(selected.length, 'No such Usage scene');
if (!requested.length) assert.deepEqual(await readdir(output), [], 'Expected an empty capture directory');
const browser = await browserHarness();
try {
  for (const scene of selected) for (const [viewport, width] of sizes) for (const theme of ['light', 'dark']) {
    await captureBrowser(browser, scene, viewport, width, theme, output);
    await captureEditor(browser, scene, viewport, width, theme, output);
    console.log(`${scene.name} ${viewport} ${theme}: browser and Management`);
  }
} finally {
  await browser.close();
}
