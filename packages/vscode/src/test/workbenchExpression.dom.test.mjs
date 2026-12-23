// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserHarness, browserSkip } from '../../../ui/test/browserHarness.mjs';
import { expressionCase, expressionFields, expressionFixtures, suggestionCases } from '../../../ui/test/searchExpressionCases.mjs';
import { field, result, workbenchSteps } from '../../../../scripts/ui-review/workbench-steps.mjs';
import { editorPage, RUNNING } from './editorPage.mjs';

test('the narrow editor restores its private expression view and clears it at sign-out', { skip: browserSkip, timeout: 60_000 }, async t => {
  const browser = await browserHarness();
  let f;
  t.after(async () => { try { await f?.close(); } finally { await browser.close(); } });
  const { request: { expr }, reply: { fields } } = expressionCase('parse-settlement-terms');
  const invalid = expressionCase('format-invalid-suffix');
  const answer = expressionFixtures('parse-settlement-terms', 'format-settlement-terms', invalid.id, ...suggestionCases);
  const options = {
    theme: 'dark', size: { width: 492, height: 820 }, preferences: { per_page_find: 4, per_page_map: 4, shell: 'powershell' },
    exchange(operation, body) {
      if (operation !== 'airk.search-expression/1') return undefined;
      const reply = answer(body);
      return reply && { status: 'search_expression', reply };
    },
  };
  f = await editorPage(browser, 'workbench', options);
  const w = workbenchSteps(f.user, browser), input = field('What to find'), mode = field('Input');
  await w.choose('Payments');
  await w.tab('Find');
  await f.user.type(input, 'my plain editor draft');
  await f.user.choose(mode, 'expression');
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
  assert.ok(f.sent('airk.search-expression/1').some(body => body.op === 'parse' && body.expr === expr));
  const draft = 'unsubmitted editor text';
  await f.user.type(input, draft);
  const kept = await f.user.see(`window.editorState?.find.expression?.draft === ${JSON.stringify(draft)} && window.editorState`);
  assert.deepEqual(kept.find.expression, { mode: 'expression', draft, fields });
  assert.equal(kept.positions.find.pages, 2);
  assert.deepEqual(await f.errors(), []);
  await f.close();

  f = await editorPage(browser, 'workbench', { ...options, kept });
  await f.user.see(`(${mode})?.value === 'expression' && (${input})?.value === ${JSON.stringify(draft)}`);
  await f.says('All results listed');
  assert.deepEqual(f.sent('evidence.read').filter(body => body.operation.op === 'search').map(body => body.operation.input),
    [1, 2].map(() => ({ ...fields, order: 'best', limit: 4, detail: false })));
  f.change({ service: { kind: 'gated', gate: 'native_execution_disabled', sentence: 'Native execution is off.', starting: false } });
  await f.says('Native execution is off');
  assert.equal(await f.kept(), null);
  f.change({ service: RUNNING });
  await f.says('Start with one folder or a saved group');
  assert.doesNotMatch(await f.text(), /unsubmitted editor text/);
  await f.close();

  const damaged = structuredClone(kept);
  damaged.find.expression.fields = expressionFields(invalid.request.fields);
  f = await editorPage(browser, 'workbench', { ...options, kept: damaged });
  await f.user.see(`(${mode})?.value === 'plain' && (${input})?.value === 'my plain editor draft'`);
  assert.deepEqual(f.sent('airk.search-expression/1'), [{ op: 'format', fields: damaged.find.expression.fields }]);
  assert.equal(f.sent('evidence.read').filter(body => body.operation.op === 'search').length, 0);
  assert.equal(await f.user.see("document.querySelector('.ev-where-name strong')?.innerText"), 'Payments');
  assert.deepEqual(await f.errors(), []);
});
