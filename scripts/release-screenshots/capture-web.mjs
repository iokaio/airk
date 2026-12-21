// SPDX-License-Identifier: Apache-2.0
// Captures Admin and the Workbench of an installed AIRK in a private Chromium,
// with the fictional payout folder. capture.py starts it with one JSON file:
// signInAirk, fixtureRoot, folder, query, file, forbidden and staging.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { readFile, writeFile } from 'node:fs/promises';
import { dirname, join } from 'node:path';
import { createInterface } from 'node:readline';
import { pathToFileURL } from 'node:url';
import { person } from '../../packages/admin/test/person.mjs';
import { browserHarness } from '../../packages/ui/test/browserHarness.mjs';
import { adminSteps } from '../ui-review/admin-steps.mjs';
import { workbenchSteps } from '../ui-review/workbench-steps.mjs';
import visibleText from './visibleText.cjs';

const { assertPublicText, captureText } = visibleText;
const ENTRY = /^http:\/\/127\.0\.0\.1:[1-9][0-9]*\/admin\/enter\?l=[a-f0-9]{64}$/;
/** The sign-in proof never reaches a file or a message. */
const withoutEntry = value => String(value).replace(/\/admin\/enter\?[^\s"'<>]*/g, '/admin/enter');

/** One sign-in address of the test-support client, which waits until the browser has used it. */
async function withEntry(airk, cwd, use) {
  const client = spawn(airk, ['--test-browser-entry', 'open'], { cwd, stdio: ['ignore', 'pipe', 'ignore'], windowsHide: true });
  const lines = createInterface({ input: client.stdout }), closed = once(client, 'close');
  try {
    const [entry] = await Promise.race([once(lines, 'line', { signal: AbortSignal.timeout(30_000) }), closed.then(() => [])]);
    assert.ok(ENTRY.test(entry ?? ''), 'The test-support client gave no sign-in address');
    await use(entry);
  } finally { lines.close(); client.kill(); await closed; }
}

/** `open` brings the signed-in browser to Admin. */
export async function captureWeb(browser, input, open) {
  const user = person(browser), admin = adminSteps(user), work = workbenchSteps(user, browser), saved = [];
  async function shoot(name) {
    await browser.evaluate('document.fonts.ready.then(() => true)');
    const clean = async () => assertPublicText(await browser.evaluate(`(${captureText})()`), input.forbidden, name, [input.fixtureRoot]);
    await clean();
    const { data } = await browser.call('Page.captureScreenshot', { format: 'png' });
    await clean();
    await writeFile(join(input.staging, name), Buffer.from(data, 'base64'), { flag: 'wx' });
    saved.push(name);
  }
  try {
    await browser.call('Emulation.setDeviceMetricsOverride', { width: 1440, height: 900, deviceScaleFactor: 1, mobile: false });
    await browser.call('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: 'light' }] });
    await open();
    await user.see(`location.pathname !== '/admin/enter'`);
    await admin.page('Admin');
    await user.see(`[...document.querySelectorAll('.card h3')].some(node => node.innerText.startsWith(${JSON.stringify(input.folder)}) && node.innerText.includes('Ready'))`);
    await shoot('airk-admin-web.png');
    await admin.page('Workbench');
    await user.see(`document.querySelector('.ev')`);
    if (await browser.evaluate(`document.querySelector('.ev-where-name strong')?.innerText`) !== input.folder) await work.choose(input.folder);
    await work.find(input.query);
    await work.see(input.file);
    await shoot('airk-workbench-web.png');
    return saved;
  } catch (error) {
    // The run folder is private. It keeps what the page showed.
    const shown = await browser.evaluate('document.body.innerText').catch(cause => `The page could not be read. ${cause.message}`);
    await writeFile(join(dirname(input.staging), 'web-failure.txt'), withoutEntry(shown), { flag: 'wx' });
    throw Error(withoutEntry(error.message));
  }
}

async function main(file) {
  const input = JSON.parse(await readFile(file, 'utf8'));
  input.forbidden = JSON.parse(await readFile(input.forbidden, 'utf8'));
  const browser = await browserHarness();
  try {
    await withEntry(input.signInAirk, input.fixtureRoot, async entry => {
      await captureWeb(browser, input, () => browser.call('Page.navigate', { url: entry }));
    });
  } finally { await browser.close(); }
}
if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) await main(process.argv[2]);
