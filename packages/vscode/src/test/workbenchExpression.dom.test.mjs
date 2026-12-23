// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserHarness, browserSkip } from '../../../ui/test/browserHarness.mjs';
import { field, result, workbenchSteps } from '../../../../scripts/ui-review/workbench-steps.mjs';
import { editorPage } from './editorPage.mjs';

test('the narrow editor carries the decoded search through the session and Back', { skip: browserSkip, timeout: 60_000 }, async t => {
  const browser = await browserHarness();
  let f;
  t.after(async () => { try { await f?.close(); } finally { await browser.close(); } });
  const expr = '"settlement date" match:terms', fields = { query: 'settlement date', match: 'terms', kind: null, filters: {} };
  f = await editorPage(browser, 'workbench', {
    theme: 'dark', size: { width: 492, height: 820 }, preferences: { per_page_find: 4, per_page_map: 4, shell: 'powershell' },
    exchange(operation, body) {
      if (operation !== 'airk.search-expression/1') return undefined;
      assert.deepEqual(body, { op: 'parse', expr });
      return { status: 'search_expression', reply: { expr, fields, bytes: 29 } };
    },
  });
  const w = workbenchSteps(f.user, browser);
  await w.choose('Payments');
  await w.tab('Find');
  await f.user.choose(field('Input'), 'expression');
  await f.user.type(field('What to find'), expr);
  await f.user.key('Enter');
  await w.settled();
  assert.deepEqual(f.sent('evidence.read').filter(body => body.operation.op === 'search')[0].operation.input,
    { ...fields, order: 'best', limit: 4, detail: false });
  await f.user.press(result('Payments.xlsx'));
  await f.user.see("document.querySelector('.ev-sheet')?.checkVisibility()");
  await w.press('Back to results');
  await f.user.see("document.querySelector('.ev-results')?.checkVisibility()");
  assert.match(await f.focused(), /Payments\.xlsx/);
  await w.more();
  await w.see('All results listed');
  assert.equal(f.sent('airk.search-expression/1').length, 1);
  assert.equal(await browser.evaluate(`JSON.stringify(window.editorState).includes(${JSON.stringify(expr)})`), false);
  assert.deepEqual(await f.errors(), []);
});
