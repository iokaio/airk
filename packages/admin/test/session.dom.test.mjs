// SPDX-License-Identifier: Apache-2.0
// The end of a browser session, as its tabs show it: a sign-out whose answer
// is lost, one that the service could not save, a session that ends while
// nobody uses the page, and answers that arrive out of order.
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserSkip } from '../../ui/test/browserHarness.mjs';
import { workbenchSteps } from '../../../scripts/ui-review/workbench-steps.mjs';
import { evidenceFolders } from './shellFixture.mjs';
import { held, none, shellPage as openShellPage } from './shellPageTest.mjs';

const options = { skip: browserSkip, timeout: 90_000, concurrency: false };
const shellPage = (t, setup) => openShellPage(t, { ...setup, isolatedBrowser: true });
const FOLDERS = '/admin/manage/folders', DIAGNOSTICS = '/admin/manage/diagnostics', OWN = /Exporter|D:\\work|Payments/;
const signOut = async page => { await page.press('Sign out all browsers'); await page.press('Sign out'); };
const visibility = (page, state) => page.browser.evaluate(`Object.defineProperty(document, 'visibilityState', { value: ${JSON.stringify(state)}, configurable: true }); document.dispatchEvent(new Event('visibilitychange'))`);

test('a sign-out that took effect although its answer was lost ends every tab', options, async t => {
  const page = await shellPage(t, { path: DIAGNOSTICS });
  await page.see('Service and diagnostics');
  const other = await page.tab2(FOLDERS);
  await other.see('The index matches the saved files');
  page.state.signOuts = ['saved, answer lost'];
  await signOut(page);
  await page.see('Sign in to AIRK');
  await other.see('Sign in to AIRK');
  for (const words of [await page.read(), await other.read()]) assert.doesNotMatch(words, OWN);
});

test('while nobody knows whether a sign-out took effect, every tab covers what it shows', options, async t => {
  const gate = held(), page = await shellPage(t, { path: DIAGNOSTICS, ask: (operation, _body, state) => operation === 'service.health' && state.hold ? gate.ask() : undefined });
  await page.see('Service and diagnostics');
  const other = await page.tab2(FOLDERS);
  await other.see('The index matches the saved files');
  Object.assign(page.state, { hold: true, signOuts: ['not received'] });
  await signOut(page);
  await page.see('Checking access');
  await other.see('Checking access');
  for (const words of [await page.read(), await other.read()]) assert.doesNotMatch(words, OWN);
  page.state.hold = false;
  gate.release(undefined);
  await other.see('The index matches the saved files');
  await page.see('AIRK did not confirm the sign-out, and this browser is still signed in. Try again.');
  // The person is where they were, and the next try ends both tabs.
  await page.press('Sign out');
  await page.see('Sign in to AIRK');
  await other.see('Sign in to AIRK');
  assert.equal(page.sent('session.logout').length, 2);
});

test('a sign-out covers the evidence of every tab from the moment it is sent, and ends them although its page was left', options, async t => {
  const gate = held(), health = held();
  const page = await shellPage(t, { path: '/admin/workbench', state: evidenceFolders(), ask: (operation, _body, state) => operation === 'service.health' && state.hold ? health.ask() : undefined });
  const workbench = workbenchSteps(page.user, page.browser), PASSAGE = /submitted_at|settlement/;
  await workbench.choose('Payments');
  await workbench.find('settlement');
  await page.user.see(`document.querySelector('.ev-code') !== null`);
  await page.page('Admin');
  await page.tab('Diagnostics');
  // The other tab starts with the same question and shows its preview.
  const other = await page.tab2('/admin/workbench');
  // Both are on the screen, as in two windows.
  await page.user.see(`window.other.document.querySelector('.ev') !== null`);
  await page.browser.evaluate(`Object.defineProperty(window.other.document, 'visibilityState', { value: 'visible', configurable: true }); window.other.document.dispatchEvent(new window.other.Event('visibilitychange'))`);
  await page.user.see(`window.other.document.querySelector('.ev-code')?.innerText.length > 0`);
  assert.match(await other.read(), PASSAGE);
  page.state.signOutGate = gate.ask();
  await signOut(page);
  await other.see('Checking access');
  await page.page('Help');
  await page.see('Common questions');
  // AIRK has not acted yet, so every check still finds a good session. The cover stays all the same.
  await page.user.see(`(() => { const asked = window.other.performance.getEntriesByType('resource').filter(entry => entry.name.endsWith('service.health') && entry.responseEnd > 0).length; window.askedFirst ??= asked; return asked >= window.askedFirst + 2; })()`);
  await other.see('Checking access');
  assert.doesNotMatch(await other.read(), PASSAGE);
  // From here on only the tab that sent the sign-out can say how it ended.
  page.state.hold = true;
  gate.release();
  await other.see('Sign in to AIRK');
  assert.doesNotMatch(await other.read(), PASSAGE);
  assert.equal(await page.browser.evaluate(`window.other.document.querySelector('.ev-code')`), null);
  await page.page('Admin');
  await page.see('Sign in to AIRK');
  health.release(undefined);
});

test('a sign-out without an answer says so on the return to its page', options, async t => {
  const gate = held(), page = await shellPage(t, { path: DIAGNOSTICS });
  await page.see('Service and diagnostics');
  Object.assign(page.state, { signOutGate: gate.ask(), signOuts: ['not received'] });
  await signOut(page);
  await page.page('Help');
  await page.see('Common questions');
  gate.release();
  await page.page('Admin');
  await page.see('The index matches the saved files');
  await page.tab('Diagnostics');
  await page.see('AIRK did not confirm the sign-out, and this browser is still signed in. Try again.');
  await page.press('Cancel', 'Sign out all browsers');
  await page.gone('AIRK did not confirm the sign-out');
});

test('a sign-out that AIRK could not save ends the session at once and can be saved later', options, async t => {
  const page = await shellPage(t, { path: DIAGNOSTICS });
  await page.see('Service and diagnostics');
  page.state.signOuts = ['unsaved', 'unsaved'];
  await signOut(page);
  await page.see('All browsers are signed out, but AIRK could not save that. After a restart of the service, an old sign-in of another browser could work again.');
  await page.see('airk open diagnostics');
  assert.doesNotMatch(await page.read(), OWN);
  await page.press('Save the sign-out');
  await page.see('AIRK still could not save it.');
  await page.press('Save the sign-out');
  await page.see('The sign-out of all browsers is saved.');
});

test('a sign-out that is not saved says so also when its answer was lost', options, async t => {
  const page = await shellPage(t, { path: DIAGNOSTICS });
  await page.see('Service and diagnostics');
  page.state.signOuts = ['unsaved, answer lost', 'unsaved'];
  await signOut(page);
  await page.see('AIRK could not save that.');
});

test('a session that ends while nobody uses the page clears it, and discards what was typed', options, async t => {
  const page = await shellPage(t, { path: FOLDERS + '#add', state: none() });
  await page.see('Approve a folder');
  await page.type('Source folder', 'D:\\work\\ledger');
  const kept = await page.browser.evaluate(`JSON.stringify([location.href, history.state, { ...localStorage }, { ...sessionStorage }])`);
  assert.doesNotMatch(kept, /ledger/);
  page.state.signedOut = true;
  await page.see('Sign in to AIRK');
  await page.see('What you had typed and not saved was discarded.');
  assert.doesNotMatch(await page.read(), /ledger/);
});

test('the end of the session names a change that AIRK has not answered', options, async t => {
  const gate = held(), page = await shellPage(t, { path: FOLDERS + '#add', state: none(), ask: operation => operation === 'catalog.index_setup_apply' ? gate.ask() : undefined });
  await page.reviewFolder({ path: 'D:\\work\\ledger' });
  await page.press('Approve and index');
  await gate.arrived;
  page.state.signedOut = true;
  await page.see('It is not known whether AIRK finished: adding ledger.');
  gate.release(undefined);
});

test('of two checks of the session, only the newer one counts', options, async t => {
  const late = held(), checks = [];
  const page = await shellPage(t, { ask: (operation, _body, state) => operation === 'service.health' && state.count ? checks.push(1) === 1 ? late.ask() : undefined : undefined });
  await page.see('The index matches the saved files');
  page.state.count = true;
  await visibility(page, 'hidden');
  await visibility(page, 'visible');
  await late.arrived;
  await visibility(page, 'hidden');
  await visibility(page, 'visible');
  await page.user.see(`performance.getEntriesByType('resource').filter(entry => entry.name.endsWith('service.health')).length >= 2`);
  late.release({ error: { code: 'admin_session_required', class: 'refused', retryable: false }, httpStatus: 401 });
  // The next check is a good one too, and nothing of the page went away in between.
  await page.user.see(`performance.getEntriesByType('resource').filter(entry => entry.name.endsWith('service.health')).length >= 4`);
  await page.see('The index matches the saved files');
  assert.ok(checks.length >= 3);
});

test('a change in one tab shows in the other, and a state that cannot be read again says how old it is', options, async t => {
  const page = await shellPage(t, { ask: (operation, _body, state) => operation === 'catalog.page' && state.unreadable ? { error: { code: 'service_busy', class: 'refused', retryable: true }, httpStatus: 409 } : undefined });
  await page.see('The index matches the saved files');
  const other = await page.tab2(FOLDERS);
  await other.see('The index matches the saved files');
  await page.row('Exporter', 'Storage and removal');
  await page.type('Folder name', 'Statements');
  await page.press('Rename');
  await page.see('The folder is now called Statements.');
  await other.see('Statements');
  // Agents may have lost access meanwhile, so the page does not call the last answer the present state.
  await page.press('Folders', 'Location');
  await page.see('Available to AI agents');
  page.state.unreadable = true;
  await visibility(page, 'hidden');
  await visibility(page, 'visible');
  // The state counts as old at once, and still when AIRK has refused to give a newer one.
  await page.see('Try again');
  await page.see('Last checked at');
  assert.equal(await page.browser.evaluate(`document.querySelectorAll('.card h3 .pill:not(.quiet)').length`), 0);
  await page.read();
  page.state.unreadable = false;
  await page.press('Try again');
  await page.gone('Last checked at');
});

test('a page that comes back is called old at once, also while AIRK does not say how it is', options, async t => {
  const gate = held(), refused = { error: { code: 'service_busy', class: 'refused', retryable: true }, httpStatus: 503 }, coloured = `document.querySelectorAll('.card h3 .pill:not(.quiet), .health .pill:not(.quiet)').length`;
  const page = await shellPage(t, { ask: (operation, _body, state) => operation === 'service.health' && state.hold ? gate.ask() : undefined });
  await page.see('The index matches the saved files');
  assert.ok(await page.browser.evaluate(coloured) > 0);
  page.state.hold = true;
  await visibility(page, 'hidden');
  await visibility(page, 'visible');
  await gate.arrived;
  await page.see('Last checked at');
  assert.equal(await page.browser.evaluate(coloured), 0);
  gate.release(refused);
  await page.user.see(`performance.getEntriesByType('resource').filter(entry => entry.name.endsWith('service.health') && entry.responseEnd > 0).length >= 2`);
  await page.see('Last checked at');
  await page.row('Exporter', 'Manage exceptions');
  await page.see('All clients');
  assert.equal(await page.browser.evaluate(coloured), 0);
  // The next check that AIRK answers brings the state up to date.
  page.state.hold = false;
  await page.gone('Last checked at');
  assert.ok(await page.browser.evaluate(coloured) > 0);
});

test('a review that is refused after the session ended leaves nothing behind for the next one', options, async t => {
  const gate = held(), page = await shellPage(t, { path: FOLDERS + '#add', state: none(), ask: operation => operation === 'catalog.index_setup_draft' ? gate.ask() : undefined });
  await page.see('Approve a folder');
  await page.type('Source folder', 'D:\\work\\ledger');
  await page.press('Review folder');
  await gate.arrived;
  const ends = async () => { page.state.signedOut = true; await visibility(page, 'visible'); await page.see('Sign in to AIRK'); };
  await ends();
  await page.see('What you had typed and not saved was discarded.');
  gate.release({ error: { code: 'index_name_conflict', class: 'refused', retryable: false }, httpStatus: 409 });
  await page.user.see(`performance.getEntriesByType('resource').some(entry => entry.name.endsWith('catalog.index_setup_draft') && entry.responseEnd > 0)`);
  // The browser brings the same page back after a new sign-in.
  page.state.signedOut = false;
  await page.browser.evaluate(`window.dispatchEvent(new PageTransitionEvent('pageshow', { persisted: true }))`);
  await page.see('Approve a folder');
  assert.equal(await page.browser.evaluate(`document.querySelector('input.mono').value`), '');
  await ends();
  assert.doesNotMatch(await page.read(), /What you had typed/);
});
