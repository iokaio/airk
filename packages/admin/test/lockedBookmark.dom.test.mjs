// SPDX-License-Identifier: Apache-2.0
// Use the exact body and CSP emitted by the Rust locked-bookmark test.
import assert from 'node:assert/strict';
import { once } from 'node:events';
import { createServer } from 'node:http';
import { readFile, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import test from 'node:test';
import { browserHarness, browserSkip, closeFixtureServer } from '../../ui/test/browserHarness.mjs';
import { person } from './person.mjs';

const receipt = process.env.AIRK_SCR08_LOCKED_BOOKMARK_RECEIPT;
const status = 'document.getElementById("copy-status")?.textContent';

test('the native bookmark switches appearance and reports both copy outcomes', {
  skip: browserSkip || (!receipt && 'Run the native locked-bookmark fixture first'), timeout: 60_000,
}, async t => {
  const lines = (await readFile(receipt, 'utf8')).split(/\r?\n/);
  const read = marker => {
    const line = lines.find(value => value.startsWith(marker));
    assert.ok(line, marker);
    return line.slice(marker.length);
  };
  const html = read('LOCKED_BOOKMARK_HTML ');
  const csp = read('LOCKED_BOOKMARK_CSP ');
  const server = createServer((request, response) => {
    if (request.url !== '/locked-fixture') return response.writeHead(404).end();
    response.writeHead(401, { 'Content-Type': 'text/html; charset=utf-8', 'Content-Security-Policy': csp }).end(html);
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  const origin = 'http://127.0.0.1:' + server.address().port;
  let browser;
  try {
    browser = await browserHarness();
    const user = person(browser);
    await browser.call('Page.navigate', { url: origin + '/locked-fixture' });
    await user.see('document.querySelector("h1")?.textContent === "Open AIRK Management"');
    const displayed = await browser.evaluate('document.getElementById("open-command").textContent');
    assert.equal(displayed, 'airk open --path /admin/spaces/service/manage/index-library');
    await user.see('document.documentElement.dataset.airkAppearance === "dark"');
    await user.see('document.querySelector(".wk-brand i")?.getBoundingClientRect().width === 24');
    await user.see('document.querySelector("#appearance .airk-appearance-track")?.getBoundingClientRect().width === 26');
    await browser.evaluate(`Object.defineProperty(navigator, 'clipboard', { configurable: true, value: {
      async writeText(text) { if (window.refuseClipboard) throw Error('permission denied'); window.fixtureCopied = text; }
    } })`);
    await user.press('document.getElementById("copy-open")');
    await user.see(status + ' === "Copied"');
    assert.equal(await browser.evaluate('window.fixtureCopied'), displayed);
    await browser.evaluate('window.refuseClipboard = true');
    await user.press('document.getElementById("copy-open")');
    await user.see(status + '?.includes("copy the selected text")');
    assert.equal(await browser.evaluate('window.getSelection().toString()'), displayed);
    const directory = process.env.AIRK_SCR08_BUILT_CAPTURES;
    for (const theme of ['dark', 'light']) {
      if (theme === 'light') await user.press('document.getElementById("appearance")');
      await user.see('getComputedStyle(document.documentElement).colorScheme === ' + JSON.stringify(theme));
      assert.equal(await browser.evaluate('document.getElementById("appearance").getAttribute("aria-checked")'), String(theme === 'dark'));
      if (directory) {
        await browser.call('Emulation.setDeviceMetricsOverride', { width: 1280, height: 820, deviceScaleFactor: 1, mobile: false });
        const screenshot = await browser.call('Page.captureScreenshot', { format: 'png' });
        await writeFile(join(directory, 'native-401-' + theme + '.png'), Buffer.from(screenshot.data, 'base64'), { flag: 'wx' });
      }
    }
    assert.equal(await browser.evaluate('localStorage.getItem("airk.appearance")'), 'light');
  } finally {
    try {
      await browser?.close();
      if (browser) t.diagnostic(JSON.stringify({ closed: browser.observation.browser_close_acknowledged,
        profileRemoved: browser.observation.profile_removed }));
    } finally { await closeFixtureServer(server); }
  }
});
