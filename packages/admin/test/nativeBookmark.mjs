// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { browserHarness } from '../../ui/test/browserHarness.mjs';

const input = [];
for await (const chunk of process.stdin) input.push(chunk);
const { bookmark, entry, calls } = JSON.parse(Buffer.concat(input));
const project = new URL(bookmark).pathname.split('/')[3];
const target = `/admin/api/v1/spaces/${project}/call/`;
const browser = await browserHarness();
try {
  await browser.call('Page.navigate', { url: bookmark });
  await browser.observed('document.body.textContent.includes("airk open --path")');

  // CDP performs navigation only. Chromium handles the proof redirect, cookie,
  // Origin and Fetch Metadata itself. The proof stays in stdin and browser memory.
  await browser.call('Page.navigate', { url: entry });
  const authenticated = `location.href === ${JSON.stringify(bookmark)} && document.querySelector('script[src^="/admin/assets/app."]') !== null`;
  await browser.observed(authenticated);
  assert.equal(await browser.evaluate('document.cookie'), '');
  await browser.call('Page.reload', { ignoreCache: true });
  await browser.observed(authenticated);

  for (const { operation, request, expected } of calls) {
    const result = await browser.evaluate(`(async () => {
      const response = await fetch(${JSON.stringify(target + operation)}, {
        method: 'POST',
        headers: {'Content-Type': 'application/json', 'X-AIRK-Request': '1'},
        body: ${JSON.stringify(JSON.stringify(request))}
      });
      return {status: response.status, body: await response.json()};
    })()`);
    assert.deepEqual(result, { status: 200, body: expected }, operation);
  }
} finally {
  await browser.close();
}
assert.equal(browser.observation.browser_close_acknowledged, true);
assert.equal(browser.observation.profile_removed, true);
console.log('Chromium reopened the real bookmark and matched both full native responses.');
