// SPDX-License-Identifier: Apache-2.0
// The header and the ways into AIRK, as a person meets them: where it opens,
// what stays usable while the service is stopped or the browser is signed out,
// how a CLI opening arrives, and the appearance menu.
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserSkip } from '../../ui/test/browserHarness.mjs';
import { workbenchSteps } from '../../../scripts/ui-review/workbench-steps.mjs';
import { named } from '../../../scripts/ui-review/admin-steps.mjs';
import { evidenceFolders, folder, group, payments, rule } from './shellFixture.mjs';
import { held, installManual, none, shellPage } from './shellPageTest.mjs';

const options = { skip: browserSkip, timeout: 90_000, concurrency: false };
const at = path => `location.pathname === ${JSON.stringify(path)}`;
const QUESTION = named('What to find') + '?.value';
/** A manual with topics of this test. The commands and tools are the released ones. */
await installManual([{ id: 'troubleshooting', title: 'Troubleshooting', text: 'Find out why AIRK does not answer.' }]);

test('without an approved folder, AIRK opens on the step that adds one', options, async t => {
  const page = await shellPage(t, { path: '/admin', state: none() });
  await page.see('Add your first folder');
  await page.user.see(at('/admin/manage/folders'));
  await page.press('Add folder');
  await page.see('Approve a folder');
  await page.read();
});

test('with a folder whose first index is still built, AIRK opens on the Workbench', options, async t => {
  const page = await shellPage(t, { path: '/admin/', state: { ...none(), folders: [folder(11, 'Exporter', 'D:\\work\\exporter', { health: 'first' })] } });
  await page.user.see(at('/admin/workbench'));
  await page.user.see(`document.querySelector('.ev') !== null`);
  assert.equal(await page.browser.evaluate('document.title'), 'Workbench - AIRK');
});

test('a removed folder is no approved folder', options, async t => {
  const page = await shellPage(t, { path: '/admin', state: { ...none(), folders: [folder(11, 'Exporter', 'D:\\work\\exporter', { removed: 'retained' })] } });
  await page.see('Removed folders');
  assert.equal(await page.address(), '/admin/manage/folders');
});

test('an explicit address is respected, and an address of an earlier version leads to Admin', options, async t => {
  const page = await shellPage(t, { path: '/admin/workbench', state: none() });
  await page.user.see(`document.querySelector('.ev') !== null`);
  assert.equal(await page.address(), '/admin/workbench');
  await page.visit('/admin/manage/diagnostics');
  await page.see('Service and diagnostics');
  assert.equal(await page.address(), '/admin/manage/diagnostics');
  await page.visit('/admin/spaces/service/manage/overview');
  await page.see('This page does not exist');
  await page.press('Open Admin');
  await page.see('Add your first folder');
  await page.read();
});

test('the header leads to each page, names it, moves the focus there, and Back returns', options, async t => {
  const page = await shellPage(t);
  await page.see('Indexed folders');
  await page.page('Help');
  await page.see('Common questions');
  assert.deepEqual([await page.address(), await page.browser.evaluate('document.title')], ['/admin/help', 'Help - AIRK']);
  assert.match(await page.focused(), /^AIRK Help \d/);
  await page.page('Admin');
  await page.see('Indexed folders');
  await page.tab('Groups');
  await page.see('Saved groups');
  assert.deepEqual([await page.address(), await page.browser.evaluate('document.title'), await page.focused()], ['/admin/manage/groups', 'Groups - AIRK', 'Saved groups']);
  await page.browser.evaluate('history.back()');
  await page.see('Indexed folders');
  await page.browser.evaluate('history.back()');
  await page.see('Common questions');
});

test('while the service is stopped, Help works and the page continues by itself afterwards', options, async t => {
  const page = await shellPage(t, { stopped: true });
  await page.see('AIRK is not running');
  await page.see('Local service stopped');
  await page.see('airk service start');
  await page.press('Copy');
  assert.deepEqual(await page.copied(), ['airk service start']);
  await page.press('Troubleshooting');
  await page.user.see(at('/admin/help/troubleshooting'));
  await page.see('In a terminal');
  await page.page('Admin');
  await page.see('AIRK is not running');
  await page.read();
  page.state.stopped = false;
  await page.see('Local service running');
  await page.see('D:\\work\\exporter');
});

test('a service that stops during the work leaves the last state on the page and says so', options, async t => {
  const page = await shellPage(t);
  await page.see('The index matches the saved files');
  page.state.stopped = true;
  await page.press('Refresh now', 'Exporter');
  await page.see('AIRK does not answer. What you see may be out of date.');
  await page.see('Local service stopped');
  await page.see('D:\\work\\exporter');
  await page.read();
  page.state.stopped = false;
  await page.gone('AIRK does not answer.');
  await page.see('Local service running');
});

test('a sign-out elsewhere removes everything at the next request and gives the way back', options, async t => {
  const page = await shellPage(t);
  await page.see('The index matches the saved files');
  page.state.signedOut = true;
  await page.press('Refresh now', 'Exporter');
  await page.see('Sign in to AIRK');
  await page.see('airk open admin');
  assert.doesNotMatch(await page.read(), /Exporter|D:\\work|Payments/);
  await page.page('Help');
  await page.see('Common questions');
  await page.page('Workbench');
  await page.see('airk open workbench');
});

test('the Workbench of another tab clears when the browser signs out there', options, async t => {
  const page = await shellPage(t, { path: '/admin/workbench' }), workbench = workbenchSteps(page.user, page.browser);
  await workbench.choose('Payments');
  await workbench.find('settlement');
  await page.browser.evaluate(`new BroadcastChannel('airk-browser-sign-out').postMessage({ kind: 'signed_out', startedAt: Date.now() + 1 })`);
  await page.see('Sign in to AIRK');
  assert.doesNotMatch(await page.read(), /settlement|Payments|Exporter/i);
  assert.equal(await page.browser.evaluate(`document.querySelector('.ev')`), null);
});

const visibility = (page, state) => page.browser.evaluate(`Object.defineProperty(document, 'visibilityState', { value: ${JSON.stringify(state)}, configurable: true }); document.dispatchEvent(new Event('visibilitychange'))`);
const ROWS = `[...document.querySelectorAll('.ev-row')].map(row => row.innerText)`;
const KEPT = `sessionStorage.getItem('airk-workbench-view')`;
test('a Workbench that nobody looks at shows no evidence, and checks its access on the return', options, async t => {
  const page = await shellPage(t, { path: '/admin/workbench', state: evidenceFolders() }), workbench = workbenchSteps(page.user, page.browser);
  await workbench.choose('Payments');
  await workbench.find('settlement');
  const rows = await page.user.see(`${ROWS}.length > 0 && ${ROWS}`);
  await visibility(page, 'hidden');
  // The page keeps the evidence for the return, where nobody can see it, read it out or reach it.
  const hidden = await page.read();
  assert.match(hidden, /Checking access/);
  for (const row of rows) assert.ok(!hidden.includes(row.split('\n')[0]), row);
  assert.equal(await page.browser.evaluate(`document.querySelector('.ev-page').inert && [...document.querySelectorAll('.ev-row')].every(row => !row.checkVisibility({ visibilityProperty: true }))`), true);
  await visibility(page, 'visible');
  await page.gone('Checking access');
  assert.deepEqual(await page.browser.evaluate(ROWS), rows);
  // The browser may keep the whole page for Back.
  await page.browser.evaluate(`window.dispatchEvent(new PageTransitionEvent('pagehide', { persisted: true }))`);
  assert.equal(await page.browser.evaluate(`document.querySelectorAll('.ev-row').length`), 0);
  await page.browser.evaluate(`window.dispatchEvent(new PageTransitionEvent('pageshow', { persisted: true }))`);
  assert.deepEqual(await page.user.see(`${ROWS}.length === ${rows.length} && !document.querySelector('.ev-page').inert && ${ROWS}`), rows);
});

test('a sign-out forgets the question of the Workbench, also while another page is open', options, async t => {
  // No folder is being indexed, so the press is the first request after the sign-out.
  const state = evidenceFolders();
  for (const item of state.folders) item.health = 'ready';
  const page = await shellPage(t, { path: '/admin/workbench', state }), workbench = workbenchSteps(page.user, page.browser);
  await workbench.choose('Payments');
  await workbench.find('settlement');
  await page.page('Admin');
  await page.see('Indexed folders');
  assert.match(await page.browser.evaluate(KEPT), /settlement/);
  await page.user.see(`[...document.querySelectorAll('.card h3 .pill')].filter(pill => pill.innerText === 'Ready').length === 3`);
  page.state.signedOut = true;
  await page.press('Refresh now', 'Exporter');
  await page.see('Sign in to AIRK');
  assert.equal(await page.browser.evaluate(KEPT), null);
});

test('a page that opens without a session forgets the question of the one before', options, async t => {
  const page = await shellPage(t, { path: '/admin/workbench', state: evidenceFolders() }), workbench = workbenchSteps(page.user, page.browser);
  await workbench.choose('Payments');
  await workbench.find('settlement');
  page.state.signedOut = true;
  await page.browser.call('Page.reload');
  await page.see('Sign in to AIRK');
  assert.equal(await page.browser.evaluate(KEPT), null);
});

test('a restarted service keeps the question and reads the evidence again', options, async t => {
  const page = await shellPage(t, { path: '/admin/workbench', state: evidenceFolders() }), workbench = workbenchSteps(page.user, page.browser);
  await workbench.choose('Payments');
  await workbench.find('settlement');
  const rows = await page.user.see(`${ROWS}.length > 0 && ${ROWS}`), reads = page.sent('evidence.read').length;
  page.state.stopped = true;
  await page.type('What to find', 'settlement date');
  await page.user.key('Enter');
  await page.see('Local service stopped');
  page.state.stopped = false;
  page.state.instance = '7'.repeat(32);
  await page.see('Local service running');
  await page.gone('Checking access');
  await page.user.see(`(${QUESTION})?.startsWith('settlement')`);
  await page.user.see(`document.querySelectorAll('.ev-row').length === ${rows.length}`);
  assert.ok(page.sent('evidence.read').length > reads);
});

test('a Workbench that missed the sign-out clears at its next refused search', options, async t => {
  const page = await shellPage(t, { path: '/admin/workbench' }), workbench = workbenchSteps(page.user, page.browser);
  await workbench.choose('Payments');
  await workbench.find('settlement');
  page.state.signedOut = true;
  await page.type('What to find', 'ledger');
  await page.user.key('Enter');
  await page.see('Sign in to AIRK');
  assert.doesNotMatch(await page.read(), /settlement|ledger|Payments/i);
});

const NAME = '0a'.repeat(16);
test('a search of the terminal opens once, and its name leaves the address first', options, async t => {
  const gate = held(), opening = { base: { kind: 'named', name: 'group:Payments' }, locations: {}, search: { query: 'settlement', match: 'exact', kind: null, filters: {}, order: 'best', limit: 8, detail: false } };
  const page = await shellPage(t, { path: `/admin/workbench#open=${NAME}`, opening, ask: operation => operation === 'service.health' ? gate.ask() : undefined });
  await gate.arrived;
  assert.equal(await page.address(), '/admin/workbench');
  gate.release(undefined);
  await page.user.see(`(${QUESTION}) === 'settlement'`);
  assert.deepEqual(page.sent('session.opening'), [{ open: NAME }]);
  await page.visit('/admin/workbench');
  await page.user.see(`document.querySelector('.ev') !== null`);
  assert.equal(page.sent('session.opening').length, 1);
});

test('the name of a terminal search that expired opens the Workbench as it was', options, async t => {
  const page = await shellPage(t, { path: `/admin/workbench#open=${NAME}`, opening: null });
  await page.user.see(`document.querySelector('.ev') !== null`);
  assert.equal(await page.address(), '/admin/workbench');
  assert.equal(page.sent('session.opening').length, 1);
});


test('the appearance follows the system until a person chooses, works by keyboard and is kept', options, async t => {
  const page = await shellPage(t, { media: [{ name: 'prefers-color-scheme', value: 'dark' }] });
  await page.see('Indexed folders');
  const background = () => page.browser.evaluate('getComputedStyle(document.body).backgroundColor'), dark = await background();
  await page.browser.evaluate(`document.querySelector('.appearance > button').focus()`);
  await page.user.key('Enter');
  await page.see('Applies to AIRK in this browser. High contrast takes priority.');
  assert.equal(await page.focused(), 'Follow system');
  await page.user.key('ArrowDown');
  assert.equal(await page.focused(), 'Light');
  await page.user.key('Enter');
  await page.user.see(`document.documentElement.dataset.theme === 'light'`);
  assert.equal(await page.focused(), 'Appearance: Light');
  assert.notEqual(await background(), dark);
  await page.visit('/admin/help');
  await page.see('Common questions');
  assert.equal(await page.browser.evaluate('document.documentElement.dataset.theme'), 'light');
  await page.appearance('Follow system');
  assert.equal(await background(), dark);
  assert.equal(await page.browser.evaluate(`localStorage.getItem('airk.appearance')`), null);
});

test('high contrast of the system has priority over the chosen appearance', options, async t => {
  const page = await shellPage(t, { media: [{ name: 'forced-colors', value: 'active' }, { name: 'prefers-color-scheme', value: 'dark' }] });
  await page.see('Indexed folders');
  const colours = () => page.browser.evaluate(`(() => { const probe = document.body.appendChild(document.createElement('i')); probe.style.cssText = 'background:Canvas;forced-color-adjust:none';
    const canvas = getComputedStyle(probe).backgroundColor; probe.remove(); return [canvas, getComputedStyle(document.body).backgroundColor, getComputedStyle(document.querySelector('.card')).backgroundColor]; })()`);
  for (const name of ['Dark', 'Light']) {
    await page.appearance(name);
    const [canvas, ...shown] = await colours();
    for (const colour of shown) assert.ok(colour === canvas || colour === 'rgba(0, 0, 0, 0)', `${name}: ${colour} instead of ${canvas}`);
  }
  await page.browser.evaluate(`localStorage.removeItem('airk.appearance')`);
});

test('the shared shell appearance menu stays reachable in a short scaled window', options, async t => {
  const page = await shellPage(t, { path: '/admin/help' });
  await page.browser.call('Emulation.setDeviceMetricsOverride', { width: 330, height: 145, deviceScaleFactor: 1.5, mobile: false });
  await page.user.press("document.querySelector('.appearance > button')");
  assert.ok(await page.user.see(`(() => {
    const menu = document.querySelector('.appearance .menu');
    const { top, left, bottom, right } = menu.getBoundingClientRect();
    return top >= 0 && left >= 0 && bottom <= innerHeight && right <= innerWidth;
  })()`, { patience: 1000 }));
  await page.user.key('End');
  await page.user.key('Enter');
  await page.user.see("!document.querySelector('.appearance .menu') && document.activeElement.matches('.appearance > button')");
});
