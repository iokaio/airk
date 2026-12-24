// SPDX-License-Identifier: Apache-2.0
// Captures Admin and the Workbench of an installed AIRK in a private Chromium,
// with the fictional payout folder. capture.py starts it with one JSON file:
// signInAirk, serviceState, fixtureRoots, folders, query, file, forbidden and staging.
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
import { button, workbenchSteps } from '../ui-review/workbench-steps.mjs';
import visibleText from './visibleText.cjs';

const { assertPublicText, captureText } = visibleText;
const ENTRY = /^http:\/\/127\.0\.0\.1:[1-9][0-9]*\/admin\/enter\?l=[a-f0-9]{64}$/;
/** The sign-in proof never reaches a file or a message. */
const withoutEntry = value => String(value).replace(/\/admin\/enter\?[^\s"'<>]*/g, '/admin/enter');

/** One sign-in address of the test-support client, which waits until the browser has used it. */
export async function withEntry(airk, state, cwd, use, launch = spawn) {
  const args = ['--test-browser-entry', 'open', 'workbench', '--service-runtime-dir', state];
  const client = launch(airk, args, { cwd, stdio: ['ignore', 'pipe', 'ignore'], windowsHide: true });
  const lines = createInterface({ input: client.stdout }), closed = once(client, 'close');
  try {
    const [entry] = await Promise.race([once(lines, 'line', { signal: AbortSignal.timeout(30_000) }), closed.then(() => [])]);
    assert.ok(ENTRY.test(entry ?? ''), 'The test-support client gave no sign-in address');
    await use(entry);
  } finally { lines.close(); client.kill(); await closed; }
}

/** Move the pointer off cards and controls before the picture is taken. */
export async function parkPointer(browser) {
  const spot = await browser.evaluate(`(() => {
    const candidates = [{ x: 2, y: innerHeight - 2 }, { x: innerWidth - 2, y: innerHeight - 2 }, { x: 2, y: 2 }];
    return candidates.find(({ x, y }) => {
      const element = document.elementFromPoint(x, y);
      return element && !element.closest('a, button, input, select, [role="button"], .card, .ev-row');
    });
  })()`);
  assert.ok(spot, 'No empty edge of the screen for the pointer');
  await browser.call('Input.dispatchMouseEvent', { type: 'mouseMoved', ...spot });
}

export async function capturePng(browser, input, name) {
  await browser.evaluate('document.fonts.ready.then(() => true)');
  await parkPointer(browser);
  const clean = async () => assertPublicText(await browser.evaluate(`(${captureText})()`), input.forbidden, name, input.fixtureRoots ?? [input.fixtureRoot]);
  await clean();
  const { data } = await browser.call('Page.captureScreenshot', { format: 'png', captureBeyondViewport: false });
  await clean();
  await writeFile(join(input.staging, name), Buffer.from(data, 'base64'), { flag: 'wx' });
}
/** A single-folder library can choose itself while the catalog is loading. */
export async function captureWorkbenchQuery(browser, user, input) {
  const work = workbenchSteps(user, browser);
  const scope = input.scope ?? input.folder, folderLabel = JSON.stringify(scope);
  const selected = `document.querySelector('.ev-where-name strong')?.innerText === ${folderLabel}`;
  const option = `(${button(scope)} ?? ${button(scope + ' · Indexed folder')})`;
  await user.see(`(${selected}) || ${option}`);
  if (!await browser.evaluate(selected)) {
    await user.press(option);
    await user.see(selected);
  }
  await work.find(input.query);
  await work.see(input.file);
  if (input.previewResult) {
    await work.open(input.file);
    await work.shownPassage();
    if (input.fullPage) {
      const view = await browser.evaluate(`({
        rows: document.querySelectorAll('.ev-row-open').length,
        lines: document.querySelectorAll('.ev-code tr').length,
        freshness: document.querySelector('.ev')?.innerText.match(/Index current|Freshness unknown|Changes detected/)?.[0]
      })`);
      assert.ok(view.rows >= 8 && view.lines >= 15 && view.lines <= 25 && view.freshness?.includes('Index current'),
        'Expected a full first result page, 15–25 preview lines and a current index: ' + JSON.stringify(view));
    }
  }
}

/** Enter Admin from the signed-in browser. */
export async function captureWeb(browser, input, open) {
  const user = person(browser), admin = adminSteps(user), saved = [];
  try {
    await browser.call('Emulation.setDeviceMetricsOverride', { width: 1440, height: 810, deviceScaleFactor: 1, mobile: false });
    await browser.call('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: 'dark' }] });
    await open();
    await user.see(`location.pathname !== '/admin/enter'`);
    await admin.page('Admin');
    await admin.appearance('Dark');
    for (const folder of input.folders ?? [{ name: input.folder }]) {
      await user.see(`[...document.querySelectorAll('.card h3')].some(node => node.innerText.startsWith(${JSON.stringify(folder.name)}) && node.innerText.includes('Ready'))`);
    }
    for (const folder of input.folders ?? []) {
      const actions = 'document.querySelector(' + JSON.stringify('[aria-label="Actions for ' + folder.name + '"]') + ')';
      const expanded = await browser.evaluate(`${actions}?.getAttribute('aria-expanded') === 'true'`);
      if (expanded !== folder.share) await user.press(actions);
    }
    if (input.folders?.some(folder => folder.share)) await admin.see('All local MCP clients');
    await capturePng(browser, input, 'airk-admin-web.png');
    saved.push('airk-admin-web.png');
    await admin.page('Workbench');
    await captureWorkbenchQuery(browser, user, input);
    await capturePng(browser, input, 'airk-workbench-web.png');
    saved.push('airk-workbench-web.png');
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
    await withEntry(input.signInAirk, input.serviceState, input.fixtureRoots[0], async entry => {
      await captureWeb(browser, input, () => browser.call('Page.navigate', { url: entry }));
    });
  } finally { await browser.close(); }
}
if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) await main(process.argv[2]);
