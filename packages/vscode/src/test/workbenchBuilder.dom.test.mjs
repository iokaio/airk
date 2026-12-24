// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserHarness, browserSkip } from '../../../ui/test/browserHarness.mjs';
import { builderFooterVisible, captureExpression, checkBuilderAtTwiceZoom, expressionCase, expressionFixtures, suggestionCases } from '../../../ui/test/searchExpressionCases.mjs';
import { expressionExample } from '../../../admin/test/expressionExample.mjs';
import { field, result, workbenchSteps } from '../../../../scripts/ui-review/workbench-steps.mjs';
import { editorPage, held, overflow } from './editorPage.mjs';

test('the dark narrow editor keeps suggestions and the builder keyboard accessible', { skip: browserSkip, timeout: 60_000 }, async t => {
  const browser = await browserHarness();
  let f;
  const old = held(), late = expressionCase('format-terms-and-filters-late'), stale = expressionFixtures(late.id);
  const search = expressionCase('terms-and-filters'), invalid = expressionCase('unsupported-lowercase-not');
  const longestCorrection = expressionCase('unsupported-field'), maximum = expressionCase('parse-maximum');
  const answer = expressionFixtures(search.id, invalid.id, longestCorrection.id, maximum.id, 'format-maximum',
    'format-terms-and-filters', ...suggestionCases);
  t.after(async () => {
    old.release({ status: 'search_expression', reply: late.reply });
    try { await f?.close(); } finally { await browser.close(); }
  });
  f = await editorPage(browser, 'workbench', {
    theme: 'dark', size: { width: 492, height: 820 },
    onAsk(question) { if (question.kind === 'copy') return false; },
    exchange(operation, body) {
      if (operation !== 'airk.search-expression/1') return expressionExample(operation, body);
      if (stale(body)) return old.reply;
      const reply = answer(body);
      return reply && { status: 'search_expression', reply };
    },
  });
  const w = workbenchSteps(f.user, browser), query = field('What to find');
  await w.choose('Payments');
  await w.tab('Find');
  await f.user.choose(field('Input'), 'expression');
  await f.user.type(query, 'settle_batch kind:');
  await f.user.see("document.querySelector('[role=listbox]')");
  await f.user.key('ArrowDown');
  await f.user.key('ArrowDown');
  await f.user.see(`document.querySelector('.ev-suggestions').getBoundingClientRect().width
    === document.querySelector('.ev-ask-row').getBoundingClientRect().width`);
  await captureExpression(browser, 'editor-typing');
  await f.user.key('Tab');
  assert.equal(await browser.evaluate(`(${query}).value`), 'settle_batch kind:reference');

  await f.user.type(query, invalid.request.expr);
  await f.user.key('Enter');
  await w.see(invalid.reply.error.message);
  await captureExpression(browser, 'editor-correction-dark');
  await f.theme('light');
  await captureExpression(browser, 'editor-correction-light');
  await f.theme('dark');
  await f.user.type(query, longestCorrection.request.expr);
  await f.user.key('Enter');
  await w.see(longestCorrection.reply.error.message);
  await captureExpression(browser, 'editor-correction-longest');
  await f.user.type(query, search.request.expr);
  await f.user.key('Enter');
  await w.settled();
  assert.equal((await f.sent('evidence.read').filter(body => body.operation.op === 'search')).length, 1);
  await captureExpression(browser, 'editor-results-dark');
  await f.theme('light');
  await captureExpression(browser, 'editor-results-light');
  await f.theme('dark');
  await f.user.press(result('payouts.rs'));
  await f.user.see("document.querySelector('.ev-code .ev-cited')?.checkVisibility()");
  await captureExpression(browser, 'editor-results-preview-dark');
  await f.theme('light');
  await captureExpression(browser, 'editor-results-preview-light');
  await f.theme('dark');
  await w.press('Back to results');
  await f.user.see("document.querySelector('.ev-results')?.checkVisibility()");

  await w.press('Query builder');
  await f.user.see("document.querySelector('.ev-expression-preview')?.innerText.includes('settle_batch')");
  assert.equal(await f.focused(), 'Words');
  assert.deepEqual(await overflow(browser), []);
  await f.user.see(builderFooterVisible);
  await captureExpression(browser, 'editor-builder-dark');
  await f.theme('light');
  assert.deepEqual(await overflow(browser), []);
  await f.user.see(builderFooterVisible);
  await captureExpression(browser, 'editor-builder-light');
  // Move back from Words to Close, then wrap at the start of the modal to Apply.
  await f.user.key('Tab', { modifiers: 8 });
  assert.equal(await f.focused(), 'Close');
  await f.user.key('Tab', { modifiers: 8 });
  assert.equal(await f.focused(), 'Apply');
  await f.user.key('Tab');
  assert.equal(await f.focused(), 'Close');
  await f.user.type(field('Words'), 'late');
  await f.until(() => f.sent('airk.search-expression/1').some(body => body.op === 'format' && body.fields.query === 'late'));
  assert.equal(await browser.evaluate("document.querySelector('[data-focus=builder-copy]').disabled"), true);
  await f.user.type(field('Words'), 'settle_batch');
  await f.user.see("document.querySelector('.ev-expression-preview')?.innerText.includes('NOT type:tests')");
  old.release({ status: 'search_expression', reply: late.reply });
  await w.press('Copy');
  await w.see('The expression could not be copied');
  assert.equal(await browser.evaluate("document.querySelector('.ev-expression-preview').innerText"), search.reply.expr);
  assert.deepEqual(f.copied, []);
  await f.user.key('Escape');
  assert.equal(await f.focused(), 'Query builder');

  await f.user.press(query);
  await f.user.key('a', { modifiers: 2, commands: ['selectAll'] });
  await browser.call('Input.insertText', { text: maximum.request.expr });
  await f.user.see(`(${query}).value.length === 512`);
  await w.press('Query builder');
  await w.see('512 of 512 bytes');
  assert.equal(await browser.evaluate("document.querySelector('.ev-expression-preview').scrollWidth <= document.querySelector('.ev-expression-preview').clientWidth"), true);
  await captureExpression(browser, 'editor-builder-512');
  await checkBuilderAtTwiceZoom(browser, f.user, 492, 820);
  await f.user.key('Escape');
  assert.deepEqual(await f.errors(), []);
});

test('the Plain filter keeps the footer reachable in a short editor webview', { skip: browserSkip, timeout: 60_000 }, async t => {
  const browser = await browserHarness();
  let f;
  t.after(async () => { try { await f?.close(); } finally { await browser.close(); } });
  f = await editorPage(browser, 'workbench', { size: { width: 340, height: 240 }, scale: 1.5 });
  const w = workbenchSteps(f.user, browser);
  await w.choose('Payments');
  await w.tab('Find');
  await w.press('Filter');
  await f.user.see(`(() => {
    const dialog = document.querySelector('dialog[open]');
    return dialog && [...dialog.querySelectorAll('header button, footer button')].every(button => {
      const { top, bottom } = button.getBoundingClientRect();
      return top >= 0 && bottom <= innerHeight;
    });
  })()`, { patience: 1000 });
  await w.press('Cancel');
  assert.equal(await f.focused(), 'Filter');
});
