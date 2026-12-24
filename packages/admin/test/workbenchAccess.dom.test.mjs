// SPDX-License-Identifier: Apache-2.0
// What stays on the Workbench page, in its history and in its storage when the
// page is hidden, left, signed out or given to another session. Every reply is
// written by hand, and the test holds the late ones itself.
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserSkip } from '../../ui/test/browserHarness.mjs';
import { answers, refusal } from './evidenceFixture.mjs';
import { field } from '../../../scripts/ui-review/workbench-steps.mjs';
import { held, workbenchPage } from './workbenchPageTest.mjs';

const options = { skip: browserSkip, timeout: 60_000 };
/** Evidence, the names of its files, and the folders and groups of the list. */
const HELD = /submitted_at|bank posts the payout|csv\.rs|\.xlsx|Exporter|Importer|Specs|Payments/, EVIDENCE = /submitted_at|bank posts the payout|csv\.rs|\.xlsx/;
const everything = page => page.browser.evaluate(`document.body.innerHTML + [...document.querySelectorAll('input')].map(node => node.value).join(' ')`);
const stored = page => page.browser.evaluate('JSON.stringify([history.state, { ...sessionStorage }, { ...localStorage }])');
const signOut = page => page.browser.evaluate('window.shell.signOut()');
const visibility = (page, state) => page.browser.evaluate(`Object.defineProperty(document, 'visibilityState', { value: ${JSON.stringify(state)}, configurable: true }); document.dispatchEvent(new Event('visibilitychange'))`);
const investigation = async (t, more) => { const page = await workbenchPage(t, more); await page.choose('Payments'); await page.find('settlement date'); await page.user.see(`document.querySelector('.ev-code')`); return page; };
const count = (page, operation) => page.requests.filter(call => call.operation === operation).length;
const checks = page => page.browser.evaluate(`[...document.querySelectorAll('.ev-row-check input')].map(node => node.checked)`);
const checkRow = (page, index, on) => page.user.check(`document.querySelectorAll('.ev-row-check input')[${index}]`, on);
/** The rows stay in the page while it is hidden. Nobody can see them, read them out, or reach a control of theirs. */
async function covered(page) {
  const { visible, reachable, dialogs, inert, focus } = await page.browser.evaluate(`({
    visible: document.body.innerText,
    reachable: [...document.querySelectorAll('.ev-page :is(button, a, input, select, summary, [tabindex], pre, table)')].filter(node => node.checkVisibility({ visibilityProperty: true })).map(node => node.outerHTML.slice(0, 80)),
    dialogs: document.querySelectorAll('.ev dialog[open]').length, inert: document.querySelector('.ev-page').inert, focus: !!document.activeElement?.closest('.ev-page') })`);
  assert.doesNotMatch(visible, HELD);
  assert.deepEqual([reachable, dialogs, inert, focus], [[], 0, true, false]);
  const { nodes } = await page.browser.call('Accessibility.getFullAXTree');
  assert.doesNotMatch(nodes.filter(node => !node.ignored).map(node => `${node.name?.value ?? ''} ${node.value?.value ?? ''}`).join('\n'), HELD);
}
/** Everything that a person left on the page: its content, the fields, the scroll places and the focus. */
const place = page => page.browser.evaluate(`({ html: document.querySelector('.ev-page').innerHTML.replace(/ open(="")?(?=[ >])/g, ''),
  fields: [...document.querySelectorAll('.ev-page :is(input, select)')].map(node => node.type === 'checkbox' ? node.checked : node.value),
  scroll: [...document.querySelectorAll('.ev-page *')].filter(node => node.scrollTop > 0).map(node => [node.className, node.scrollTop]),
  focus: document.activeElement?.outerHTML.slice(0, 200) ?? null, dialogs: document.querySelectorAll('.ev dialog[open]').length })`);
/** Hides the page, looks that nothing can be reached, and brings it back while `gate` holds the check. */
async function away(page, gate, reply) {
  await visibility(page, 'hidden');
  await covered(page);
  await visibility(page, 'visible');
  await gate.arrived;
  await page.see('Checking access');
  await covered(page);
  gate.release(reply);
}

test('a page that comes back unchanged is as the user left it, after one read', options, async t => {
  let gate = null;
  const page = await workbenchPage(t, { exchange: (operation, body) => gate && operation === 'evidence.read' && body.operation.op !== 'read' ? gate.ask() : undefined });
  await page.choose('Payments');
  await page.find('settlement date');
  await page.press('Filter');
  await page.user.type(field('File types to exclude'), '.md');
  await page.press('Apply filters');
  await page.settled();
  await page.more();
  await page.see('All results listed');
  // One citation of the first page is out, and one of the second page, which starts without any, is in.
  await checkRow(page, 1, false);
  await checkRow(page, 4, true);
  await page.open('Payout review.pptx');
  await page.browser.evaluate(`document.querySelector('.ev-results').scrollTop = 60`);
  await page.user.see(`document.querySelector('.ev-results').scrollTop > 0`);
  // The other end of a relationship is no row of the map, so nothing but the page itself can bring it back.
  await page.map('settlement_date');
  await page.open('Edit site');
  await page.press('Compare with Payments.xlsx · Payouts!D18');
  await page.user.see(`document.querySelector('.ev-sheet')`);
  for (const tab of ['Map change', 'Find']) {
    await page.tab(tab);
    const before = await place(page), asked = count(page, 'evidence.read'), trees = count(page, 'evidence.locations');
    gate = held();
    await away(page, gate);
    await page.user.see(`!document.querySelector('.ev-cover')`);
    gate = null;
    assert.deepEqual(await place(page), before, tab);
    assert.deepEqual([count(page, 'evidence.read'), count(page, 'evidence.locations')], [asked + 1, trees], tab);
  }
  assert.deepEqual(await checks(page), [true, false, true, true, true, false]);
});

test('an open citations dialog closes while access is checked, and is there again after it', options, async t => {
  const gate = held(), page = await investigation(t, { exchange: answers('search', body => body.context ? gate.ask() : undefined) });
  await page.press('Preview 4 citations');
  const text = await page.user.see(`document.querySelector('.ev dialog[open] pre')?.innerText`);
  await page.browser.evaluate(`document.querySelector('.ev dialog[open] pre').scrollTop = 30`);
  const before = await place(page);
  await away(page, gate);
  assert.equal(await page.user.see(`document.querySelector('.ev dialog[open] pre')?.innerText`), text);
  assert.deepEqual(await place(page), before);
  await page.press('Copy Markdown');
  await page.see('Copied 4 citations to the clipboard');
  assert.deepEqual((await page.copied()).map(copy => copy.trim()), [text.trim()]);
});

test('the citations dialog does not come back when access is refused or the index changed', options, async t => {
  for (const [reply, title] of [[refusal('scoped_read_unavailable'), 'These locations are no longer available'],
    [refusal('read_context_changed', { details: { kind: 'changed', what: 'publication' } }), 'The index changed while this page was away, so AIRK read it again.']]) {
    let refused = false;
    const page = await investigation(t, { exchange: answers('search', body => body.context && refused ? reply : undefined) });
    await page.press('Preview 4 citations');
    await page.user.see(`document.querySelector('.ev dialog[open] pre')`);
    await visibility(page, 'hidden');
    refused = true;
    await visibility(page, 'visible');
    await page.see(title);
    assert.equal(await page.browser.evaluate(`document.querySelector('.ev dialog')`), null);
    if (reply.error.code === 'scoped_read_unavailable') assert.doesNotMatch(await everything(page), HELD); else await page.user.see(`document.querySelectorAll('.ev-row-open').length === 4`);
    assert.deepEqual(await page.copied(), []);
    await page.read();
  }
});

test('a service that does not answer the check keeps the page covered until Try again', options, async t => {
  let stopped = false;
  const page = await investigation(t, { exchange: answers('search', body => body.context && stopped ? { drop: true } : undefined) }), before = await page.rows();
  await visibility(page, 'hidden');
  stopped = true;
  await visibility(page, 'visible');
  await page.see('The service did not answer');
  await covered(page);
  stopped = false;
  await page.press('Try again');
  await page.user.see(`!document.querySelector('.ev-cover')`);
  assert.deepEqual(await page.rows(), before);
});

test('the choice of locations survives a hidden page, and its tree is read again before it is seen', options, async t => {
  let gate = null;
  const page = await workbenchPage(t, { exchange: operation => gate && operation === 'evidence.locations' ? gate.ask() : undefined });
  await page.choose('Work');
  await page.settled();
  await page.where();
  await page.press('Open apps');
  await page.place('payments-api', 'repository');
  await page.browser.evaluate(`document.querySelector('.ev').scrollTop = 40`);
  const before = await place(page), trees = count(page, 'evidence.locations');
  await visibility(page, 'hidden');
  await covered(page);
  assert.doesNotMatch(await page.browser.evaluate('document.body.innerText'), /payments-api|archive/);
  gate = held();
  await visibility(page, 'visible');
  await gate.arrived;
  // The results have their answer. The tree waits for its own.
  await covered(page);
  gate.release(undefined);
  gate = null;
  await page.user.see(`!document.querySelector('.ev-cover')`);
  assert.deepEqual([await place(page), count(page, 'evidence.locations')], [before, trees + 2]);
  await page.apply();
  await page.settled();
  assert.deepEqual(page.reads('overview').at(-1).locations.include.map(arm => [arm.at.path, arm.mode]), [['apps/payments-api', 'repository']]);
});

test('results that may be seen again do not bring back the tree of a folder that is gone', options, async t => {
  let gone = false;
  const page = await investigation(t, { exchange: (operation, body) => gone && operation === 'evidence.locations' && body.base.name === 'folder:Work' ? refusal('scoped_read_unavailable') : undefined });
  await page.where();
  await page.user.choose(`document.querySelector('[data-focus="where-base"]')`, 'folder:Work');
  await page.press('Open apps');
  await page.see('payments-api');
  await visibility(page, 'hidden');
  gone = true;
  await visibility(page, 'visible');
  await page.see('These locations are no longer available');
  assert.doesNotMatch(await everything(page), /payments-api|submitted_at|csv\.rs/);
  await page.read();
});

test('after sign-out Back and Forward show no evidence, and the browser keeps none', options, async t => {
  const page = await investigation(t);
  await page.press('Help');
  await page.user.see(`document.querySelector('#path')`);
  await signOut(page);
  await page.user.see(`document.querySelector('#sign-in')`);
  const reads = page.requests.length;
  for (const [move, path] of [['back', '/admin/workbench'], ['forward', '/admin/help'], ['back', '/admin/workbench']]) {
    await page.browser.evaluate(`history.${move}()`);
    await page.user.see(`location.pathname.startsWith(${JSON.stringify(path)}) && document.querySelector('#sign-in')`);
    assert.doesNotMatch(await everything(page), HELD);
    assert.doesNotMatch(await stored(page), /submitted_at|csv\.rs|\.xlsx|settlement date|page-\d|Lines|WorksheetRow/);
  }
  assert.equal(page.requests.length, reads);
  // Another session starts without the question and the results of the earlier one.
  await page.user.press(`document.querySelector('#sign-in')`);
  await page.see('Payments');
  assert.equal(page.requests.slice(reads).filter(call => call.operation === 'evidence.read').length, 0);
});

test('another session in the place of this one starts with the first visit', options, async t => {
  const page = await investigation(t), reads = page.requests.filter(call => call.operation === 'evidence.read').length;
  await page.browser.evaluate('window.shell.replaceSession()');
  await page.user.see(`!document.querySelector('.ev-row')`);
  await page.see('Specs');
  assert.doesNotMatch(await everything(page), /submitted_at|bank posts the payout|csv\.rs|\.xlsx/);
  assert.equal(page.requests.filter(call => call.operation === 'evidence.read').length, reads);
  assert.doesNotMatch(await stored(page), /submitted_at|csv\.rs|\.xlsx|page-\d/);
});

test('a page that the browser put away holds no evidence, and reads the kept view again when it returns', options, async t => {
  const gates = [];
  let holding = false;
  const page = await investigation(t, { exchange: answers('search', body => { if (!holding || !body.context) return undefined; const gate = held(); gates.push(gate); return gate.ask(); }) });
  await page.more();
  await page.see('All results listed');
  await checkRow(page, 5, true);
  holding = true;
  await page.browser.evaluate(`dispatchEvent(new PageTransitionEvent('pagehide', { persisted: true }))`);
  assert.doesNotMatch(await everything(page), EVIDENCE);
  await page.browser.evaluate(`dispatchEvent(new PageTransitionEvent('pageshow', { persisted: true }))`);
  await page.see('Searching 3 folders');
  assert.doesNotMatch(await everything(page), EVIDENCE);
  gates[0].release();
  await page.user.see(`document.querySelectorAll('.ev-row-open').length === 4`);
  while (gates.length < 2) await page.see('Loading more');
  gates[1].release();
  await page.see('All results listed');
  assert.deepEqual(await checks(page), [true, true, true, true, false, true]);
});

test('a return says which pages could not be read again', options, async t => {
  let lost = false;
  const page = await investigation(t, { exchange: answers('search', body => body.continuation && lost ? { drop: true } : undefined) });
  await page.more();
  await page.see('All results listed');
  await checkRow(page, 5, true);
  await page.press('Help');
  await page.user.see(`document.querySelector('#path')`);
  lost = true;
  await page.browser.evaluate('history.back()');
  await page.see('Only 1 of 2 pages could be read again. Citations that you chose on the other pages are no longer checked.');
  assert.equal((await page.rows()).length, 4);
  await page.read();
});

test('a copy that waits for the clipboard reports nothing after the session ended', options, async t => {
  const page = await investigation(t);
  await page.browser.evaluate(`navigator.clipboard.writeText = () => new Promise(done => { window.finishCopy = done; })`);
  await page.press('Preview 4 citations');
  await page.press('Copy Markdown');
  await page.user.see('window.finishCopy');
  await signOut(page);
  await page.browser.evaluate('window.finishCopy()');
  await page.user.see(`document.querySelector('#sign-in')`);
  assert.doesNotMatch(await everything(page), /Copied|csv\.rs|Payments/);
});

test('a group that Admin adds appears in the list, and the results stay', options, async t => {
  const page = await investigation(t), reads = page.requests.filter(call => call.operation === 'evidence.read').length;
  page.state.groups.push({ ...page.state.groups[0], id: 'prj_' + '4e'.repeat(16), name: 'Payouts' });
  await page.browser.evaluate('window.shell.scopesChanged()');
  await page.where();
  await page.user.see(`[...document.querySelectorAll('.ev-where option')].some(option => option.value === 'group:Payouts')`);
  await page.close();
  assert.equal((await page.rows()).length, 4);
  assert.equal(page.requests.filter(call => call.operation === 'evidence.read').length, reads);
});
