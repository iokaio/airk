// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import test from 'node:test';
import { example, usageFolders, usagePath } from '../../../admin/test/usageFixture.mjs';
import { browserHarness, browserSkip } from '../../../ui/test/browserHarness.mjs';
import { administration, control, editorPage, held } from './editorPage.mjs';

test('Management requests the same Usage read and copies the same rows through the editor host', { skip: browserSkip, timeout: 60_000 }, async t => {
  const browser = await browserHarness();
  let page;
  t.after(async () => { try { await page?.close(); } finally { await browser.close(); } });
  const state = usageFolders(), result = example(state), pending = held();
  let indexesPending = true;
  page = await editorPage(browser, 'admin', {
    size: { width: 390, height: 960 }, path: usagePath, state: administration(state),
    exchange: (operation, body) => operation === 'usage.read' ? result
      : indexesPending && operation === 'catalog.page' && body.catalog_page.request.kind === 'indexes' ? pending.reply : undefined,
  });
  await page.says('355 calls · 7 failed');
  assert.deepEqual(page.sent('usage.read'), [{}]);
  await page.says('Reading folders…');
  assert.doesNotMatch(await page.text(), /Folder unavailable|Copy as CSV/);
  indexesPending = false;
  pending.release(page.service.answer('catalog.page', page.sent('catalog.page')[0], page.service));
  await page.user.see(control('Filter to Exporter'));
  await page.user.see(`(${control('Copy as CSV')})?.disabled === false`);
  await page.user.press(control('Show tools for Codex, Exporter'));
  const exported = await browser.evaluate(`[...document.querySelectorAll('.usage-compact.usage-details')].map(row => [...row.cells].slice(-2).map(cell => cell.textContent))`);
  assert.deepEqual(exported, [['10','0'],['60','2'],['40','1'],['12','0'],['17','0'],['0','0']]);
  await page.user.press(control('Copy as CSV'));
  await page.says('Copied');
  const [csv] = page.copied;
  assert.equal(csv.trimEnd().split('\r\n').length, 79);
  assert.ok(csv.includes('2026-12-15,2026-12-21,Agent total,Codex,,Search,81,3,No\r\n'));
  await page.user.press(control('Filter to Exporter'));
  await page.says('229 calls · 4 failed');
  await page.user.press(control('Review sharing'));
  await page.user.see("document.activeElement.getAttribute('aria-label') === 'Exporter is available to AI agents'");
  assert.deepEqual(await page.kept(), { path: '/admin/manage/folders', view: { name: 'list' } });
  await page.user.press(control('Back to Usage'));
  await page.says('229 calls · 4 failed');
  assert.deepEqual(await page.errors(), []);
});
