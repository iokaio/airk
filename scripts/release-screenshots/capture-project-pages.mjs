// SPDX-License-Identifier: Apache-2.0
// Capture the sealed browser UI against a local fictional project, without native state.
import { readFile, writeFile } from 'node:fs/promises';
import { resolve, join, sep } from 'node:path';
import { pathToFileURL } from 'node:url';
import { browserHarness } from '../../packages/ui/test/browserHarness.mjs';
import { projectBase, projectName, projectShellFixture } from '../../packages/admin/test/projectShellFixture.mjs';
import visibleText from './visibleText.cjs';

const [directory, mode, assetsDirectory, ...extra] = process.argv.slice(2);
const overviewOnly = mode === '--overview-only';
const comparison = mode === '--assets-dir' && assetsDirectory;
if (!directory || extra.length || (mode && !overviewOnly && !comparison) || (overviewOnly && assetsDirectory)) {
  throw Error('Usage: node capture-project-pages.mjs <existing-output-directory> [--overview-only | --assets-dir <sealed-assets>]');
}
const assets = comparison ? pathToFileURL(resolve(assetsDirectory) + sep)
  : new URL('../../crates/airk-cli/admin-assets/', import.meta.url);
const manifest = JSON.parse(await readFile(new URL('manifest.json', assets), 'utf8'));
const files = Object.fromEntries(Object.entries(manifest.files).map(([name, entry]) =>
  [name, { type: entry.content_type, path: new URL(name, assets) }]));
const views = [
  ['manage/overview', 'overview', projectName],
  ['manage/agents', 'agents', 'Agent sessions'],
  ['manage/logs', 'logs', 'Recent service logs'],
  ['manage/agent-settings', 'policy', 'Refresh policy'],
  ['manage/help', 'help', 'Report a problem'],
  ['workbench/search', 'search', 'Passages find code and text by words or meaning.'],
  ['workbench/records', 'records', 'Browse project records'],
  ['workbench/compose', 'conversation', 'Preview outgoing turn'],
];
const compatibility = [
  ['manage/index-library', 'manage-index-library', 'These pages cover every project.'],
  ['manage/activity', 'manage-activity', 'These pages cover every project.'],
  ['manage/storage', 'manage-storage', 'These pages cover every project.'],
  ['manage/recovery', 'manage-recovery', 'These pages cover every project.'],
  ['manage/service', 'manage-service', 'These pages cover every project.'],
  ['manage/usage', 'manage-usage', 'These pages cover every project.'],
  ['manage/search', 'manage-search', projectName],
];
const captures = overviewOnly ? views.slice(0, 1) : [...views, ...compatibility];
const fixture = await projectShellFixture(files);
let browser;
try {
  browser = await browserHarness();
  await browser.call('Emulation.setDeviceMetricsOverride', { width: 1440, height: 1000, deviceScaleFactor: 1, mobile: false });
  await browser.call('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: 'light' }] });
  for (const [route, name, ready] of captures) {
    const url = fixture.origin + projectBase + '/' + route;
    await browser.call('Page.navigate', { url });
    if (route === 'manage/overview') {
      await browser.observed(
        'location.href === ' + JSON.stringify(url) +
        ' && [...document.querySelectorAll(' + JSON.stringify('[aria-label="Folders in this project"] h2') + ')].some(' +
        'heading => heading.textContent.trim() === ' + JSON.stringify(projectName) + ' && heading.getClientRects().length > 0)');
    } else {
      await browser.observed('document.body.innerText.includes(' + JSON.stringify(ready) + ')');
    }
    await browser.evaluate('document.fonts.ready.then(() => true)');
    const visible = await browser.evaluate('(' + visibleText.captureText.toString() + ')()');
    visibleText.assertPublicText(visible, [], route);
    if (overviewOnly && !await browser.evaluate('!!document.querySelector(".wk-shell .wk-main .wk-card")')) {
      throw Error('The fixture overview has not loaded the shared Workbench shell.');
    }
    const { data } = await browser.call('Page.captureScreenshot', { format: 'png' });
    const output = join(resolve(directory), overviewOnly ? 'airk-admin-web.png' : name + '.png');
    await writeFile(output, Buffer.from(data, 'base64'), { flag: 'wx' });
    console.log(output);
  }
} finally {
  try { await browser?.close(); } finally { await fixture.close(); }
}
