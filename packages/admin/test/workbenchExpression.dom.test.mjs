// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserSkip } from '../../ui/test/browserHarness.mjs';
import { field } from '../../../scripts/ui-review/workbench-steps.mjs';
import { held, workbenchPage } from './workbenchPageTest.mjs';

const expressionOp = 'airk.search-expression/1';
const input = field('What to find'), mode = field('Input');
const invalid = '"é🙂" not type:tests', corrected = '"é🙂" NOT type:tests';
const query = 'settlement date';
const parsed = { expr: '"settlement date" match:terms', bytes: 29, fields: { query, match: 'terms', kind: null, filters: {} } };

test('Find corrects a UTF-8 span without searching and ignores a superseded parse', { skip: browserSkip, timeout: 60_000 }, async t => {
  const old = held();
  const page = await workbenchPage(t, {
    exchange(operation, body) {
      if (operation !== expressionOp) return undefined;
      assert.equal(body.op, 'parse');
      if (body.expr === invalid) return { reply: { error: { code: 'operator_case', message: 'Use uppercase NOT', start: 9, end: 12, replacement: 'NOT' } } };
      if (body.expr === corrected) return old.ask();
      assert.equal(body.expr, parsed.expr);
      return { reply: parsed };
    },
  });
  await page.choose('Payments');
  await page.tab('Find');
  assert.equal(await page.browser.evaluate(`(${mode}).value`), 'plain');
  await page.user.type(input, 'my plain draft');
  await page.user.choose(mode, 'expression');
  await page.user.type(input, invalid);
  await page.user.key('Enter');
  await page.see('Use uppercase NOT');
  assert.deepEqual(await page.browser.evaluate(`[document.activeElement === (${input}), (${input}).selectionStart, (${input}).selectionEnd]`), [true, 6, 9]);
  assert.equal(page.reads('search').length, 0);
  await page.press('Replace with NOT');
  assert.equal(await page.browser.evaluate(`(${input}).value`), corrected);
  assert.equal(page.requests.filter(call => call.operation === expressionOp).length, 1);
  await page.user.key('Enter');
  await old.arrived;
  await page.user.type(input, parsed.expr);
  await page.user.key('Enter');
  await page.settled();
  old.release({ reply: { expr: corrected, bytes: 23, fields: { query: 'late', match: 'phrase', kind: null, filters: { exclude_categories: ['tests'] } } } });
  await page.more();
  await page.see('All results listed');
  const [first, next] = page.reads('search');
  assert.deepEqual(first.operation, { op: 'search', input: { ...parsed.fields, order: 'best', limit: 4, detail: false } });
  assert.deepEqual(next.operation, first.operation);
  assert.ok(next.continuation);
  assert.equal(await page.browser.evaluate("document.querySelectorAll('.ev-chip-fixed').length"), 2);
  await page.press('Copy CLI command');
  await page.press('Copy command');
  assert.match((await page.copied())[0], /settlement date/);
  await page.press('Done');
  await page.press('Help');
  await page.browser.call('Page.getNavigationHistory').then(({ currentIndex, entries }) => page.browser.call('Page.navigateToHistoryEntry', { entryId: entries[currentIndex - 1].id }));
  await page.user.see(`(${mode})?.value === 'expression' && (${input})?.value === ${JSON.stringify(parsed.expr)}`);
  await page.see('All results listed');
  assert.equal(await page.browser.evaluate(`sessionStorage.getItem('airk-workbench-view')?.includes(${JSON.stringify(parsed.expr)})`), false);
  await page.user.choose(mode, 'plain');
  assert.equal(await page.browser.evaluate(`(${input}).value`), 'my plain draft');
  assert.equal((await page.rows()).length, 0);
});
