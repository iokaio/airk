// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { EventEmitter } from 'node:events';
import { PassThrough } from 'node:stream';
import { mkdir, mkdtemp, readFile, readdir, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { folder, payments, shellFixture } from '../../packages/admin/test/shellFixture.mjs';
import { browserHarness, browserSkip } from '../../packages/ui/test/browserHarness.mjs';
import { assertCleanFrame, FRAME } from './capture-vscode.mjs';
import { captureWeb, withEntry } from './capture-web.mjs';
import visibleText from './visibleText.cjs';

const options = { skip: browserSkip, timeout: 60_000 };
const PROOF = 'a'.repeat(64);

test('the separate sign-in client uses the bound service state path as one argument', async () => {
  const state = 'D:\\capture run\\state\\service', cwd = 'D:\\payout demo';
  const address = `http://127.0.0.1:32768/admin/enter?l=${PROOF}`;
  const client = new EventEmitter();
  client.stdout = new PassThrough();
  client.kill = () => client.emit('close');
  await withEntry('debug-airk.exe', state, cwd, entry => assert.equal(entry, address), (file, args, options) => {
    assert.equal(file, 'debug-airk.exe');
    assert.deepEqual(args, ['--test-browser-entry', 'open', 'workbench', '--service-runtime-dir', state]);
    assert.deepEqual(options, { cwd, stdio: ['ignore', 'pipe', 'ignore'], windowsHide: true });
    queueMicrotask(() => client.stdout.end(address + '\n'));
    return client;
  });
});

/** The whole app with hand-written replies, one private browser and an empty run folder. */
async function run(t, state) {
  const fixture = await shellFixture({ state }), browser = await browserHarness(), directory = await mkdtemp(join(tmpdir(), 'airk-web-capture-'));
  t.after(async () => { await browser.close(); await fixture.close(); await rm(directory, { recursive: true, force: true }); });
  const staging = join(directory, 'shots');
  await mkdir(staging);
  const input = { fixtureRoot: 'D:\\work\\exporter', folder: 'Exporter', query: 'settlement_date', file: 'csv.rs', forbidden: [], staging };
  return { directory, staging, browser, capture: more => captureWeb(browser, { ...input, ...more }, () => browser.call('Page.navigate', { url: `${fixture.origin}/admin` })) };
}
/** Only the folder that the capture made. */
const shown = () => ({ folders: [folder(11, 'Exporter', 'D:\\work\\exporter')], groups: [], defaults: [] });

test('the captures show the ready folder and its results, at the published size', options, async t => {
  const { staging, capture } = await run(t, shown());
  assert.deepEqual(await capture(), ['airk-admin-web.png', 'airk-workbench-web.png']);
  for (const name of await readdir(staging)) {
    const png = await readFile(join(staging, name));
    assert.equal(png.subarray(0, 8).toString('hex'), '89504e470d0a1a0a');
    assert.deepEqual([png.readUInt32BE(16), png.readUInt32BE(20)], [1440, 810]);
    assert.ok(png.length <= 2_097_152, `${name} is larger than a release allows`);
  }
});

test('a page that shows a local path or another folder is refused, and the run folder keeps what it showed', options, async t => {
  const { directory, staging, capture } = await run(t, payments());
  await assert.rejects(capture(), /airk-admin-web\.png shows another catalog entry or a local path/);
  assert.deepEqual(await readdir(staging), []);
  assert.match(await readFile(join(directory, 'web-failure.txt'), 'utf8'), /Importer/);
});

test('the sign-in proof reaches neither the message nor the run folder', async t => {
  const directory = await mkdtemp(join(tmpdir(), 'airk-web-capture-'));
  t.after(() => rm(directory, { recursive: true, force: true }));
  const address = `http://127.0.0.1:9/admin/enter?l=${PROOF}`;
  const browser = { call: async () => { throw Error(`Cannot open ${address}`); }, evaluate: async () => `Open ${address}` };
  await assert.rejects(captureWeb(browser, { staging: join(directory, 'shots') }, async () => {}), error => /Cannot open/.test(error.message) && !error.stack.includes(PROOF));
  assert.equal(await readFile(join(directory, 'web-failure.txt'), 'utf8'), 'Open http://127.0.0.1:9/admin/enter');
});

test('the capture guard checks text and displayed controls inside the screenshot viewport', {
  skip: browserSkip,
}, async () => {
  const privatePath = 'D:\\Users\\owner\\private';
  const fixturePath = 'C:\\Users\\demo\\payout';
  const browser = await browserHarness();
  try {
    await browser.call('Emulation.setDeviceMetricsOverride', {width:640,height:360,deviceScaleFactor:1,mobile:false});
    const {frameTree} = await browser.call('Page.getFrameTree');
    await browser.call('Page.setDocumentContent', {frameId:frameTree.frame.id,html:`
      <!doctype html><body>
        <p title="${privatePath}" data-source="${privatePath}">Project search</p>
        <details id="details"><summary>Project actions</summary>
          <p>${privatePath}</p><input value="${privatePath}">
        </details>
        <select id="folder">
          <option value="${privatePath}">Selected folder</option><option label="${privatePath}">Hidden option</option>
        </select>
        <input id="query" value="payout" aria-label="${privatePath}">
        <input type="checkbox" value="${privatePath}"><input hidden value="${privatePath}">
        <p style="visibility:hidden">${privatePath}</p>
        <p style="opacity:0">${privatePath}</p>
        <pre style="height:20px;line-height:20px;overflow:hidden">Visible line\n${privatePath}</pre>
        <p id="shown">${fixturePath}</p>
        <div class="notifications-toasts"><div class="notification-toast" hidden>Runtime arguments error</div></div>
        <p style="position:absolute;top:700px">${privatePath}</p>
      </body>`});
    const read = () => browser.evaluate('(' + visibleText.captureText.toString() + ')()');
    const initial = await read();
    for (const shown of ['Project actions', 'Selected folder', 'payout', 'Visible line', fixturePath]) {
      assert.ok(initial.includes(shown), shown);
    }
    assert.ok(!initial.includes(privatePath), JSON.stringify(initial));
    assert.ok(!initial.includes('Hidden option'));
    assert.doesNotThrow(() => visibleText.assertPublicText(initial, [], 'Fixture'));

    for (const [change, restore] of [
      ['document.querySelector("#details").open = true', 'document.querySelector("#details").open = false'],
      ['document.querySelector("#folder").selectedIndex = 1', 'document.querySelector("#folder").selectedIndex = 0'],
      ['document.querySelector("#query").value = ' + JSON.stringify(privatePath), 'document.querySelector("#query").value = "payout"'],
      ['scrollTo(0, 700)', 'scrollTo(0, 0)'],
    ]) {
      await browser.evaluate(change);
      const captured = await read();
      assert.throws(() => visibleText.assertPublicText(captured, [], 'Fixture'), /Capture refused/, change);
      await browser.evaluate(restore);
    }
    const clean = async () => assertCleanFrame(await browser.evaluate(FRAME), initial);
    await clean();
    await browser.evaluate('document.querySelector(".notification-toast").hidden = false');
    await assert.rejects(clean(), /notification/);
  } finally {
    await browser.close();
  }
});
