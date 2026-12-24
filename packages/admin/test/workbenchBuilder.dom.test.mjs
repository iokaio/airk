// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserSkip } from '../../ui/test/browserHarness.mjs';
import { field } from '../../../scripts/ui-review/workbench-steps.mjs';
import { builderFooterVisible, captureExpression, checkBuilderAtTwiceZoom, expressionCase, expressionFixtures, suggestionCases } from '../../ui/test/searchExpressionCases.mjs';
import { expressionExample } from './expressionExample.mjs';
import { held, workbenchPage } from './workbenchPageTest.mjs';

const options = { skip: browserSkip, timeout: 60_000 }, operationName = 'airk.search-expression/1';
const query = field('What to find'), words = field('Words'), preview = "document.querySelector('.ev-expression-preview')";
const search = expressionCase('terms-and-filters'), rejected = expressionCase('unsupported-lowercase-not');
const builder = expressionCase('format-ordered-filters'), blocked = expressionCase('quoted-language');
const searchBuilder = expressionFixtures(search.id, 'format-terms-and-filters', ...suggestionCases);

test('the combobox uses Core values, Tab inserts only the active option, and Escape dismisses', options, async t => {
  const slow = held(), probe = expressionFixtures('parse-settle-batch-definition');
  const answer = expressionFixtures(rejected.id, search.id, ...suggestionCases);
  const probeReply = expressionCase('parse-settle-batch-definition').reply;
  let closed;
  const page = await workbenchPage(t, { theme: 'dark', exchange(operation, body, call) {
    if (operation !== operationName) return expressionExample(operation, body);
    if (!closed && probe(body)) { closed = call.closed; return slow.ask(); }
    const reply = answer(body);
    return reply && { reply };
  } });
  t.after(() => slow.release({ reply: probeReply }));
  await page.choose('Payments');
  await page.tab('Find');
  await page.user.choose(field('Input'), 'expression');
  await page.user.type(query, 'settle_batch kind:');
  await slow.arrived;
  await page.user.key('Escape');
  await closed;
  slow.release({ reply: probeReply });
  assert.equal(await page.browser.evaluate(`(${query}).getAttribute('aria-expanded')`), 'false');
  await page.user.type(query, 'settle_batch kind:');
  await page.user.see("document.querySelector('[role=listbox]')?.checkVisibility()");
  assert.deepEqual(await page.browser.evaluate("Array.from(document.querySelectorAll('[role=option] code'), n => n.textContent)"), ['definition', 'reference', 'file', 'text']);
  await page.user.key('ArrowDown');
  await page.user.key('ArrowDown');
  assert.equal(await page.browser.evaluate("document.querySelector('[role=option][aria-selected=true] code').textContent"), 'reference');
  assert.ok(await page.browser.evaluate(`document.getElementById((${query}).getAttribute('aria-activedescendant'))`));
  await page.user.see(`document.querySelector('.ev-suggestions').getBoundingClientRect().left
    === document.querySelector('.ev-query').getBoundingClientRect().left`);
  await captureExpression(page.browser, 'browser-typing-dark');
  await page.browser.evaluate("document.documentElement.dataset.theme = 'light'");
  await captureExpression(page.browser, 'browser-typing-light');
  await page.browser.evaluate("document.documentElement.dataset.theme = 'dark'");
  await page.user.key('Tab');
  assert.equal(await page.browser.evaluate(`(${query}).value`), 'settle_batch kind:reference');
  assert.equal(await page.focused(), 'What to find');
  await page.user.type(query, 'settle_batch kind:');
  await page.user.see("document.querySelector('[role=listbox]')");
  await page.user.key('Escape');
  assert.equal(await page.browser.evaluate(`(${query}).getAttribute('aria-expanded')`), 'false');
  await page.user.key('Tab');
  assert.notEqual(await page.focused(), 'What to find');
  assert.equal(page.reads('search').length, 0);
  await page.user.type(query, rejected.request.expr);
  await page.user.key('Enter');
  await page.see(rejected.reply.error.message);
  await captureExpression(page.browser, 'browser-correction-dark');
  await page.user.type(query, search.request.expr);
  await page.user.key('Enter');
  await page.settled();
  await page.user.see("document.querySelector('.ev-code .ev-cited')");
  assert.doesNotMatch(await page.read(), /These filters hide tests/);
  assert.deepEqual(await page.browser.evaluate("Array.from(document.querySelectorAll('.ev-chip-fixed'), node => node.innerText)"),
    ['Exclude Tests', 'Only rust', 'These words', 'Only references']);
  await captureExpression(page.browser, 'browser-results-dark');
});

test('the builder preserves untouched lists, discards an older format, and reports clipboard refusal', options, async t => {
  const old = held(), late = expressionCase('format-ordered-filters-other'), stale = expressionFixtures(late.id);
  const invalidSuffix = expressionCase('format-invalid-ordered-suffix');
  const answer = expressionFixtures(builder.id, blocked.id, invalidSuffix.id, 'parse-ordered-filters');
  const page = await workbenchPage(t, {
    exchange(operation, body) {
      if (operation !== operationName) return undefined;
      if (stale(body)) return old.ask();
      const reply = answer(body) ?? searchBuilder(body);
      return reply && { reply };
    },
  });
  t.after(() => old.release({ reply: late.reply }));
  await page.choose('Payments');
  await page.tab('Find');
  await page.user.choose(field('Input'), 'expression');
  await page.user.type(query, builder.reply.expr);
  await page.press('Query builder');
  await page.user.see(`(${preview}).innerText === ${JSON.stringify(builder.reply.expr)}`);
  assert.equal(await page.focused(), 'Words');
  assert.equal(await page.browser.evaluate(`(${field('Languages')}).value`), 'C++, rust');
  assert.equal(await page.browser.evaluate(`(${field('File types to exclude')}).value`), '.md');
  await page.see('Also only: .ts, .rs');
  const suffix = field('File types to exclude');
  await page.user.type(suffix, '.MD');
  await page.see(invalidSuffix.reply.error.message);
  assert.equal(await page.browser.evaluate(`(${suffix}).getAttribute('aria-describedby')`), 'ev-builder-error');
  assert.equal(await page.browser.evaluate("document.querySelector('[data-focus=builder-apply]').disabled"), true);
  await page.user.type(suffix, '.md');
  await page.user.see(`(${preview}).innerText === ${JSON.stringify(builder.reply.expr)}`);
  await page.user.type(words, 'other');
  await old.arrived;
  assert.equal(await page.browser.evaluate("document.querySelector('[data-focus=builder-apply]').disabled"), true);
  await page.user.type(words, 'payout');
  await page.user.see(`(${preview}).innerText === ${JSON.stringify(builder.reply.expr)}`);
  old.release({ reply: late.reply });
  await page.browser.evaluate('window.rejectClipboard = true');
  await page.press('Copy');
  await page.see('The expression could not be copied');
  assert.equal(await page.browser.evaluate(`(${preview}).innerText`), builder.reply.expr);
  assert.equal(page.reads('search').length, 0);
  assert.deepEqual(await page.copied(), []);
  await page.browser.evaluate('window.rejectClipboard = false');
  await page.press('Copy');
  await page.see('Expression copied.');
  assert.deepEqual(await page.copied(), [builder.reply.expr]);

  await page.user.key('Escape');
  assert.equal(await page.focused(), 'Query builder');
  await page.user.type(query, search.request.expr);
  await page.press('Query builder');
  await page.user.see(`(${preview}).innerText === ${JSON.stringify(search.reply.expr)}`);
  await page.see('Applies to this search only. The locations stay the same.');
  await page.see('Only the text above is copied. AIRK sends nothing.');
  await captureExpression(page.browser, 'browser-builder-light');
  await page.user.key('Escape');

  await page.user.type(query, blocked.request.expr);
  await page.press('Query builder');
  await page.see('The controls cannot represent');
  assert.equal(await page.browser.evaluate("document.querySelector('[data-focus=builder-apply]').disabled"), true);
  await page.press('Edit expression');
  assert.equal(await page.focused(), 'What to find');
  assert.equal(await page.browser.evaluate(`(${query}).value`), blocked.request.expr);
  await page.press('Query builder');
  await page.see('The controls cannot represent');
  await page.press('Start over');
  assert.equal(await page.browser.evaluate(`(${words}).value`), '');
  await page.user.key('Escape');
  assert.equal(await page.browser.evaluate(`(${query}).value`), blocked.request.expr);

  await page.user.type(query, search.request.expr);
  await page.press('Query builder');
  await page.user.see(`(${preview}).innerText === ${JSON.stringify(search.reply.expr)}`);
  await page.press('Apply');
  await page.settled();
  assert.deepEqual(page.reads('search')[0].operation.input, { ...search.reply.fields, order: 'best', limit: 4, detail: false });
  assert.equal(page.reads('search')[0].continuation, undefined);
});

test('the dark browser builder stacks and scrolls below 720 pixels', options, async t => {
  const page = await workbenchPage(t, {
    size: 'narrow', theme: 'dark',
    exchange(operation, body) {
      if (operation !== operationName) return undefined;
      const reply = searchBuilder(body);
      return reply && { reply };
    },
  });
  await page.choose('Payments');
  await page.tab('Find');
  await page.user.choose(field('Input'), 'expression');
  await page.user.type(query, search.request.expr);
  await page.press('Query builder');
  await page.user.see(`(${preview}).innerText === ${JSON.stringify(search.reply.expr)}`);
  assert.equal(await page.focused(), 'Words');
  assert.equal(await page.browser.evaluate(`getComputedStyle(document.querySelector('.ev')).colorScheme`), 'dark');
  assert.equal(await page.browser.evaluate(`(${preview}).scrollWidth <= (${preview}).clientWidth`), true);
  await page.user.see(builderFooterVisible);
  await captureExpression(page.browser, 'browser-builder-dark');
  await checkBuilderAtTwiceZoom(page.browser, page.user, 390, 844);
  await page.user.key('Escape');
  assert.equal(await page.focused(), 'Query builder');
});

test('the Plain filter keeps its header and footer in view while its fields scroll', options, async t => {
  const page = await workbenchPage(t);
  await page.choose('Payments');
  await page.tab('Find');
  await page.press('Filter');
  await page.browser.call('Emulation.setDeviceMetricsOverride', { width: 340, height: 240, deviceScaleFactor: 1.5, mobile: false });
  await page.user.see(`(() => {
    const dialog = document.querySelector('dialog[open]');
    return dialog && [...dialog.querySelectorAll('header button, footer button')].every(button => {
      const { top, bottom } = button.getBoundingClientRect();
      return top >= 0 && bottom <= innerHeight;
    });
  })()`, { patience: 1000 });
  await page.press('Cancel');
  assert.equal(await page.focused(), 'Filter');
});
