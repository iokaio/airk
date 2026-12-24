// SPDX-License-Identifier: Apache-2.0
// The Workbench in the side bar, in Chromium, with the shipped document and
// styles. Every reply of the service is written by hand.
import assert from 'node:assert/strict';
import { mkdir, mkdtemp, readFile, realpath, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { after, test } from 'node:test';
import { answers, at, changed, cite, context, ids, never, output, read, refusal, relationships, revisions } from '../../../admin/test/evidenceFixture.mjs';
import { browserHarness, browserSkip } from '../../../ui/test/browserHarness.mjs';
import { captureExpression } from '../../../ui/test/searchExpressionCases.mjs';
import { editorSteps } from '../../../../scripts/ui-review/editor-steps.mjs';
import { button, field, workbenchSteps } from '../../../../scripts/ui-review/workbench-steps.mjs';
import { control, editorPage, held, INTERNAL, investigation, originals, overflow, RUNNING } from './editorPage.mjs';

const options = { skip: browserSkip }, SIDE = { width: 340, height: 720 }, NEXT = '2d'.repeat(16);
const AWAY = { service: { kind: 'stopped', sentence: 'The AIRK service is stopped.', starting: false } };
let shared;
after(async () => { await (await shared)?.close(); });
async function workbench(t, more = {}) {
  const browser = await (shared ??= browserHarness()), f = await editorPage(browser, 'workbench', { size: SIDE, ...more });
  t.after(async () => { try { assert.deepEqual(await f.errors(), []); assert.doesNotMatch(await f.text(), INTERNAL); } finally { await f.close(); } });
  return { f, browser, w: workbenchSteps(f.user, browser), rows: () => browser.evaluate(`[...document.querySelectorAll('.ev-row-open')].map(row => row.innerText.replace(/\\s+/g, ' ').trim())`) };
}
/** The user reads four results at a time. */
const FOUR = { preferences: { per_page_find: 4, per_page_map: 4, shell: 'powershell' } };
/** Find in the Payments group, with its six results. */
async function found(t, more) {
  const page = await workbench(t, more);
  await page.w.choose('Payments');
  await page.w.find('settlement date');
  assert.equal((await page.rows()).length, more?.preferences ? 4 : 6);
  return page;
}
const from = (more = {}) => ({ type: 'open', request: { kind: 'source', source: { path: 'D:\\work\\exporter\\src\\csv.rs', name: 'csv.rs', line: 87, symbol: 'settlement_date', unsaved: false, ...more } } });
const reads = (f, op) => f.sent('evidence.read').filter(body => body.operation.op === op);
const styled = (browser, selector, name) => browser.evaluate(`getComputedStyle(document.querySelector(${JSON.stringify(selector)})).getPropertyValue(${JSON.stringify(name)})`);

test('the first visit offers folders and groups and reads no evidence', options, async t => {
  const { f, w } = await workbench(t);
  await f.says('Start with one folder or a saved group');
  assert.deepEqual(f.sent('evidence.read'), []);
  await w.choose('Payments');
  await w.settled();
  await w.see('Rust and Python');
  assert.deepEqual(f.sent('evidence.read')[0].base, { kind: 'named', name: 'group:Payments' });
});

test('a keyboard alone goes from the tabs to a result, its preview and back', options, async t => {
  const { f, w, browser, rows } = await workbench(t);
  await w.choose('Payments');
  await w.settled();
  await browser.evaluate(`document.querySelector('[role="tab"][aria-selected="true"]').focus()`);
  await f.user.key('ArrowRight');
  await f.user.see(`document.activeElement.innerText === 'Find' && document.activeElement.getAttribute('aria-selected') === 'true'`);
  await f.user.key('Tab');
  assert.equal(await f.focused(), 'What to find');
  for (const letter of 'date') await f.user.key(letter);
  await f.user.key('Enter');
  await w.settled();
  await f.user.see(`document.querySelectorAll('.ev-row-open').length === 6`);
  const [first, second] = await rows();
  for (let press = 0; press < 12 && await f.focused() !== first; press++) await f.user.key('Tab');
  await f.user.key('ArrowDown');
  assert.equal(await f.focused(), second);
  await f.user.key('Enter');
  await f.user.see(`document.querySelector('.ev-sheet')`);
  assert.equal(await f.focused(), 'Payments.xlsx');
  await w.press('Back to results');
  await f.user.see(`document.querySelector('.ev-results')?.checkVisibility()`);
  assert.equal(await f.focused(), second);
});

test('no page runs out of a narrow side bar, also at twice the zoom', options, async t => {
  const { f, w, browser } = await workbench(t, { size: { width: 300, height: 640 } });
  // At 200 % a side bar of 480 pixels gives the page 240.
  const fits = async where => {
    for (const [width, height] of [[300, 640], [240, 320]]) {
      await browser.call('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: width === 240 ? 2 : 1, mobile: false });
      assert.deepEqual(await overflow(browser), [], `${where} at ${width}`);
    }
    await browser.call('Emulation.setDeviceMetricsOverride', { width: 300, height: 640, deviceScaleFactor: 1, mobile: false });
  };
  await f.says('Start with one folder');
  await fits('first visit');
  await w.choose('Payments'); await w.settled();
  await fits('Overview');
  await w.find('settlement date');
  await fits('Find');
  await w.press('Filter'); await w.see('Filter results');
  await fits('Filter');
  await w.close();
  await w.open('Payments.xlsx');
  await fits('a sheet');
  await w.press('Back to results');
  await w.open('csv.rs');
  await fits('code');
  await w.map('settlement_date');
  await fits('Map change');
  await f.user.press(`document.querySelector('[data-focus="citations"]')`);
  await w.see('Only the text above is copied');
  await fits('citations');
  await w.close();
  await w.where();
  await fits('Where to search');
});

test('VS Code preformat defaults do not paint chips on the passage', options, async t => {
  const { f, w, browser } = await found(t, { size: { width: 900, height: 720 } });
  await w.open('csv.rs');
  await f.user.see(`document.querySelector('.ev-code .ev-cited code')`);
  const lines = await browser.evaluate(`[...document.querySelectorAll('.ev-code td > code')].map(line => {
    const css = getComputedStyle(line);
    return { text: line.textContent, background: css.backgroundColor, padding: css.padding,
      radius: css.borderRadius, inheritsColour: css.color === getComputedStyle(line.parentElement).color };
  })`);
  assert.ok(lines.some(line => line.text.trim()));
  for (const { text, ...style } of lines) {
    assert.deepEqual(style, { background: 'rgba(0, 0, 0, 0)', padding: '0px', radius: '0px', inheritsColour: true }, text);
  }
});

test('a high contrast theme marks the tab, the open row and the cited lines without colour alone', options, async t => {
  const { f, w, browser } = await found(t, { theme: 'contrast', size: { width: 900, height: 720 } });
  await w.open('csv.rs');
  await f.user.see(`document.querySelector('.ev-code .ev-cited')`);
  assert.equal(await browser.evaluate(`document.documentElement.dataset.theme`), 'dark');
  assert.equal(await styled(browser, '[role="tab"][aria-selected="true"]', 'outline-style'), 'solid');
  assert.equal(await styled(browser, '[role="tab"][aria-selected="false"]', 'outline-style'), 'none');
  assert.equal(await styled(browser, '.ev-row-current', 'outline-style'), 'solid');
  assert.match(await styled(browser, '.ev-code .ev-cited > td', 'text-decoration-line'), /underline/);
  await f.theme('contrast-light');
  await f.user.see(`document.documentElement.dataset.theme === 'light' && document.documentElement.dataset.contrast === ''`);
  assert.equal(await styled(browser, 'body', 'background-color'), 'rgb(255, 255, 255)');
});

test('the page follows the theme of the editor until the user chooses one, and high contrast wins', options, async t => {
  const { f, browser } = await workbench(t), theme = value => f.user.see(`document.documentElement.dataset.theme === '${value}'`);
  await theme('dark');
  await f.theme('light');
  await theme('light');
  await f.user.press(control('Appearance: Follow editor'));
  await f.user.see(`document.activeElement?.innerText === 'Follow editor' && document.activeElement.getAttribute('aria-checked') === 'true'`);
  await f.user.key('End');
  await f.user.key('Enter');
  await theme('dark');
  await f.theme('contrast-light');
  await theme('light');
  await f.theme('light');
  await theme('dark');
  assert.deepEqual(f.actions.filter(action => action.kind === 'appearance'), [{ kind: 'appearance', value: 'dark' }]);
  assert.deepEqual(await browser.evaluate(`[localStorage.length, sessionStorage.length, document.cookie]`), [0, 0, '']);
});

test('the Workbench header keeps every action available even before connecting', options, async t => {
  const { f, browser } = await workbench(t, { view: AWAY, size: { width: 240, height: 320 } });
  await f.says('AIRK Workbench');
  assert.deepEqual(await browser.evaluate(`[...document.querySelectorAll('button[aria-haspopup=menu]')].map(button => button.title)`), ['Appearance', 'More actions']);
  await f.user.press(control('More actions'));
  const labels = ['Open Admin', 'Open Help', 'Report a problem', 'Join the community', 'Show Log'];
  assert.deepEqual(await browser.evaluate(`[...document.querySelectorAll('[role=menuitem]')].map(node => node.innerText)`), labels);
  await f.user.key('End');
  await f.user.key('Enter');
  assert.equal(await f.focused(), 'More actions');
  for (const label of labels.slice(0, 4)) {
    await f.user.key('Enter');
    await f.user.press(control(label));
  }
  await f.until(() => f.actions.length === labels.length);
  assert.deepEqual(f.actions, [
    { kind: 'setup-log' }, { kind: 'admin', path: '/admin/manage/folders' }, { kind: 'admin', path: '/admin/help' },
    { kind: 'admin', path: '/admin/help/report-a-problem' }, { kind: 'admin', path: '/admin/help/join-the-community' },
  ]);
});

test('a command that opens the view at the same time is not lost', options, async t => {
  const { f } = await workbench(t, { early: [{ type: 'appearance-menu' }] });
  await f.user.see(`document.activeElement?.innerText === 'Follow editor' && document.activeElement.getAttribute('role') === 'menuitemradio'`);
});

test('the choice of the browser is neither read nor changed', options, async t => {
  const browser = await (shared ??= browserHarness());
  const { identifier } = await browser.call('Page.addScriptToEvaluateOnNewDocument', { source: `localStorage.setItem('airk.appearance', 'light'); localStorage.setItem('airk.theme', 'light');` });
  t.after(() => browser.call('Page.removeScriptToEvaluateOnNewDocument', { identifier }));
  const { f } = await workbench(t, { view: { appearance: 'dark' }, theme: 'light' });
  await f.user.see(`document.documentElement.dataset.theme === 'dark'`);
  assert.deepEqual(await browser.evaluate(`Object.entries(localStorage).sort()`), [['airk.appearance', 'light'], ['airk.theme', 'light']]);
});

test('the late answer to an earlier question never replaces the later one', options, async t => {
  const first = held();
  const { f, w, rows } = await workbench(t, { ...FOUR, exchange: answers('search', body => body.operation.input.query === 'first question' ? first.reply : undefined) });
  await w.choose('Payments');
  await w.tab('Find');
  await f.user.type(field('What to find'), 'first question');
  await f.user.key('Enter');
  await f.user.see(`document.querySelector('[aria-label="Results"]')?.getAttribute('aria-busy') === 'true'`);
  await w.find('settlement date');
  const kept = await rows();
  assert.equal(kept.length, 4);
  const [early] = f.calls.filter(call => call.body.operation?.input.query === 'first question');
  assert.equal(early.signal.aborted, true, 'the session was told to stop the earlier read');
  const late = read({ base: { kind: 'named', name: 'group:Payments' }, operation: { op: 'search', input: { query: 'first question', filters: {} } } });
  first.release({ status: 'evidence_read', reply: { ...late, result: { op: 'search', output: { results: [{ ...late.result.output.results[0], text: 'Answer to the first question' }], total: { kind: 'exact', count: 1 } } } } });
  await w.more();
  await w.see('All results listed');
  assert.deepEqual((await rows()).slice(0, 4), kept);
  assert.doesNotMatch(await f.text(), /Answer to the first question/);
});

test('a read that the service is briefly too busy for is sent again unchanged, and at most five times', options, async t => {
  const busy = (code, more) => refusal(code, { retryable: true, retryAfterMs: 20, ...more }), asked = [];
  const { f, w, rows } = await workbench(t, { exchange: answers('search', body => {
    asked.push(body);
    if (body.operation.input.query === 'never') return busy('selection_busy');
    return asked.length === 1 ? busy('publication_busy') : asked.length === 2 ? busy('selection_busy') : undefined;
  }) });
  await w.choose('Payments');
  await w.find('settlement date');
  assert.equal((await rows()).length, 6);
  assert.equal(asked.length, 3);
  assert.deepEqual([asked[1], asked[2]], [asked[0], asked[0]]);
  asked.length = 0;
  await f.user.type(field('What to find'), 'never');
  await f.user.key('Enter');
  await f.until(() => asked.length === 6);
  await w.see('The service says that this can pass');
  assert.equal(asked.length, 6, 'the first read and five repeats');
});

test('a busy refusal without a wait, or one that is final, is shown at once', options, async t => {
  let asked = 0;
  const { f, w } = await workbench(t, { exchange: answers('search', body => { asked++; return body.operation.input.query === 'final' ? refusal('publication_busy', { retryAfterMs: 20 }) : refusal('publication_busy', { retryable: true }); }) });
  await w.choose('Payments');
  await w.tab('Find');
  for (const [index, query] of ['no wait', 'final'].entries()) {
    await f.user.type(field('What to find'), query);
    await f.user.key('Enter');
    await f.until(() => asked === index + 1);
    await w.settled();
    assert.equal(asked, index + 1);
  }
});

test('evidence that the user may no longer read leaves the page', options, async t => {
  const { f, w } = await found(t, { ...FOUR, exchange: answers('search', body => body.continuation ? refusal('scoped_read_unavailable') : undefined) });
  await w.open('Payments.xlsx');
  await w.press('Back to results');
  await w.more();
  await w.see('These locations are no longer available');
  assert.doesNotMatch(await f.text(), /bank posts|submitted_at|Payments\.xlsx/);
  assert.equal(await f.user.see(`document.querySelectorAll('.ev-row-open').length === 0`), true);
});

test('while the service is away the results stay and say so, and another service starts without them', options, async t => {
  const { f, w } = await found(t);
  await f.says('checked just now');
  f.change(AWAY);
  await f.says('AIRK does not answer. What you see may be out of date.');
  await f.says('csv.rs');
  // The line about the index names the time of the last check.
  await f.says('Last check');
  assert.doesNotMatch(await f.text(), /checked just now/);
  await f.user.press(control('Start service'));
  await f.until(() => f.actions.at(-1)?.kind === 'start');
  f.change({ service: { ...RUNNING, instance: NEXT } });
  await f.user.see(`!document.body.innerText.includes('AIRK does not answer')`);
  await w.see('Start with one folder or a saved group');
  assert.doesNotMatch(await f.text(), /submitted_at|bank posts|csv\.rs/);
  // The typed question stays, and the page asks it again when the user says where.
  await w.tab('Find');
  assert.equal(await f.user.see(`(${field('What to find')}).value`), 'settlement date');
});

test('a hidden view holds no evidence on the page, and shows it again only after AIRK answered', options, async t => {
  let gate = null;
  const { f, w, rows } = await found(t, { exchange: operation => operation === 'evidence.read' ? gate?.reply : undefined });
  await w.open('Payments.xlsx');
  f.page.post({ type: 'hidden' });
  await w.see('Checking access…');
  assert.doesNotMatch(await f.text(), /bank posts|submitted_at|Payments\.xlsx/);
  // The service answers late. Until then the view shows nothing of the earlier answer.
  gate = held();
  f.page.post({ type: 'shown' });
  const before = f.calls.length;
  await f.until(() => f.calls.slice(before - 1).some(call => call.operation === 'evidence.read'));
  assert.doesNotMatch(await f.text(), /bank posts|submitted_at|Payments\.xlsx/);
  const { release } = gate;
  gate = null;
  release(undefined);
  await f.user.see(`document.querySelector('.ev-sheet')?.checkVisibility()`);
  assert.equal((await rows()).length, 6);
});

test('a view that was hidden before AIRK answered reads nothing until the user returns', options, async t => {
  const earlier = await found(t), kept = await earlier.f.kept();
  const { f, rows } = await workbench(t, { kept, view: { service: { kind: 'checking', sentence: 'AIRK is checked.', starting: false } } });
  await f.says('Checking AIRK');
  f.page.post({ type: 'hidden' });
  f.change({ service: RUNNING });
  await f.says('Checking access…');
  // A page that thinks it is in sight reads its folders and then its question, in fewer than ten exchanges.
  for (let exchange = 0; exchange < 40; exchange++) await f.user.see('true');
  assert.deepEqual(f.sent('evidence.read'), []);
  f.page.post({ type: 'shown' });
  await f.user.see(`document.querySelectorAll('.ev-row-open').length === 6`);
  assert.equal((await rows()).length, 6);
});

test('a window that may no longer run AIRK shows no evidence, and starts again without it', options, async t => {
  const { f, w } = await found(t);
  f.change({ service: { kind: 'gated', gate: 'native_execution_disabled', sentence: 'Native execution is off.', starting: false } });
  await f.says('Native execution is off');
  assert.doesNotMatch(await f.text(), /submitted_at|bank posts|csv\.rs/);
  assert.doesNotMatch(JSON.stringify(await f.kept()), /settlement/);
  f.change({ service: RUNNING });
  await w.see('Start with one folder or a saved group');
  assert.doesNotMatch(await f.text(), /submitted_at|bank posts|csv\.rs/);
});

test('Where to search offers the folder of the open file, and says that its changes are not searched', options, async t => {
  const { f, w, browser } = await found(t);
  f.page.post({ type: 'active', file: { path: 'D:\\work\\exporter\\src\\csv.rs', unsaved: true } });
  await w.where();
  await w.see('This folder');
  await f.user.see(control('This repository'));
  await w.see('This file has unsaved changes. AIRK searches the indexed copy, not the unsaved text.');
  await w.close();
  f.page.post({ type: 'active', file: { path: 'D:\\other\\notes.md', unsaved: false } });
  await w.where();
  assert.equal(await browser.evaluate(`!!(${control('This folder')})`), false);
});

test('Map change from a selection names the file, the symbol and an unsaved buffer, and the results name the revision', options, async t => {
  const { f, w } = await workbench(t);
  await f.says('Start with one folder');
  f.page.post(from({ unsaved: true }));
  await w.settled();
  await w.see('settlement_date from csv.rs:87. This file has unsaved changes. The results cover the saved index, so lines can differ.');
  await w.see('Edit site');
  // The revision is the one that answered, where the page shows its results.
  assert.deepEqual(f.sent('indexes.status'), []);
  const [body] = reads(f, 'map');
  assert.deepEqual(body.base, { kind: 'named', name: 'folder:Exporter' });
  assert.deepEqual(body.operation.input.subject, { kind: 'target', target: 'settlement_date' });
  assert.equal(await f.user.see(`document.querySelector('[role="tab"][aria-selected="true"]').innerText`), 'Map change');
});

test('Map change without a symbol asks for the line, and a file outside the folders maps nothing', options, async t => {
  const { f, w } = await workbench(t);
  await f.says('Start with one folder');
  f.page.post(from({ symbol: null, line: 12 }));
  await w.settled();
  await w.see('From csv.rs:12.');
  assert.deepEqual(reads(f, 'map').map(body => body.operation.input.subject), [{ kind: 'target', target: 'src/csv.rs:12' }]);
  f.page.post(from({ path: 'E:\\notes\\todo.md', name: 'todo.md' }));
  await w.see('todo.md is not in an approved folder. Add its folder in Admin, then map the change.');
  assert.equal(reads(f, 'map').length, 1);
});

test('a name with two definitions shows each of them, and the note keeps the place where the user started', options, async t => {
  const one = relationships[0], twin = { kind: 'symbol', at: at('importer', 'src/payout.rs'), location: { Lines: { start: 12, end: 14 } }, name: 'settlement_date' };
  const second = { ...one, subject: twin, citations: [cite('importer', 'src/payout.rs', twin.location)], target_citations: [], target: { state: 'unresolved', written: 'row[1]' } };
  const { f, w, rows } = await workbench(t, { exchange: answers('map', body => output(body, {
    targets: [one.subject, twin], relationships: [one, second], total: { kind: 'exact', count: 2 }, missing: [{ gap: 'ambiguous', evidence: 'unique_definition', check: 'qualify_target' }] })) });
  await f.says('Start with one folder');
  f.page.post(from());
  await w.settled();
  await w.see('settlement_date from csv.rs:87.');
  await w.see('More than one definition fits');
  const shown = await rows();
  assert.equal(shown.length, 2);
  assert.match(shown[0], /csv\.rs/); assert.match(shown[1], /payout\.rs/);
  assert.deepEqual(reads(f, 'map').map(body => body.operation.input.subject), [{ kind: 'target', target: 'settlement_date' }], 'the line is not bound to one of them');
});

test('a later selection replaces one whose folder is still looked up', options, async t => {
  let slow = null;
  const { f, w } = await workbench(t, { exchange: operation => operation === 'catalog.page' && slow && !slow.taken ? (slow.taken = true, slow.reply) : undefined });
  await f.says('Start with one folder');
  slow = held();
  f.page.post(from());
  await f.until(() => slow.taken);
  f.page.post(from({ path: 'D:\\work\\payments\\notes.md', name: 'notes.md', line: 3, symbol: null }));
  await w.see('From notes.md:3.');
  slow.release(undefined);
  await w.find('settlement date');
  await w.tab('Map change');
  await w.settled();
  assert.deepEqual(reads(f, 'map').map(body => body.base.name), ['folder:Specs']);
});

test('a selection waits while AIRK starts and is mapped when it answers', options, async t => {
  const { f, w } = await workbench(t, { view: AWAY });
  await f.says('The local service is stopped');
  f.page.post(from());
  assert.deepEqual(f.calls, []);
  f.change({ service: RUNNING });
  await w.see('settlement_date from csv.rs:87');
  await w.see('Edit site');
});

test('copy, original, preferences and Admin go to the window, and the copy is the text that was shown', options, async t => {
  const { f, w, browser } = await found(t);
  await f.user.press(`document.querySelector('[data-focus="citations"]')`);
  const shown = await f.user.see(`document.querySelector('dialog[open] pre')?.innerText`);
  await w.press('Copy Markdown');
  await f.until(() => f.copied.length);
  assert.equal(f.copied[0].trim(), shown.trim());
  await w.close();
  await w.open('Payments.xlsx');
  await w.press('Open original');
  await f.until(() => !(!f.asks.some(ask => ask.kind === 'open-original')));
  const [search] = reads(f, 'search');
  // The place, and the publications that the page shows. The page sends no path of this computer.
  assert.deepEqual(f.asks.find(ask => ask.kind === 'open-original'), { kind: 'open-original', at: at('specs', 'Payments.xlsx'), location: { WorksheetRow: { sheet: 'Payouts', row: 18 } },
    shown: { base: search.base, locations: search.locations, context: context(['exporter', 'specs', 'importer'], search) } });
  await w.press('Back to results');
  await f.user.choose(field('Per page'), '4');
  await w.settled();
  await f.until(() => !(!f.actions.some(action => action.kind === 'preferences')));
  assert.deepEqual(await browser.evaluate(`[localStorage.length, sessionStorage.length]`), [0, 0]);
});

test('what VS Code keeps for the view holds the question and no evidence, and a new page asks it again', options, async t => {
  const { f, w } = await found(t);
  const kept = await f.user.see(`JSON.stringify(window.editorState).includes('settlement date') && window.editorState`);
  assert.doesNotMatch(JSON.stringify(kept), /bank posts|submitted_at|PAY-1047/);
  await w.settled();
  await f.close();
  const again = await workbench(t, { kept });
  await again.w.settled();
  await again.w.see('csv.rs');
  assert.equal(await again.browser.evaluate(`document.querySelector('[role="tab"][aria-selected="true"]').innerText`), 'Find');
  assert.deepEqual(reads(again.f, 'search').map(body => body.operation.input.query), ['settlement date']);
});

test('a read that never ends can be stopped, and the page stays usable', options, async t => {
  const { f, w } = await workbench(t, { exchange: answers('search', () => never()) });
  await w.choose('Payments');
  await w.tab('Find');
  await f.user.type(field('What to find'), 'settlement date');
  await f.user.key('Enter');
  await f.user.press(button('Cancel search'));
  await w.settled();
  assert.equal(await f.user.see(`(${field('What to find')}).value`), 'settlement date');
  assert.equal(f.calls.at(-1).signal.aborted, true);
});

// ---- The end of the access ----
const GONE = /submitted_at|bank posts|csv\.rs/;
test('a session that ends on the same process takes nothing away', options, async t => {
  const { f, w, rows } = await found(t), before = await rows();
  f.endSession();
  // The next thing that needs the session is refused, and the page opens another one by itself.
  f.page.post({ type: 'changed' });
  await f.says('AIRK does not answer. What you see may be out of date.');
  assert.deepEqual(await rows(), before);
  await f.user.see(`!document.body.innerText.includes('AIRK does not answer')`);
  await f.says('checked just now');
  assert.doesNotMatch(await f.text(), /[Ll]ast check/);
  assert.deepEqual(await rows(), before);
  await w.open('csv.rs');
  await w.press('Open original');
  await f.until(() => f.asks.some(ask => ask.kind === 'open-original'));
});

for (const [name, reply] of [
  ['the read', { status: 'evidence_read_failed', error: { code: 'service_restarted', message: 'The service was restarted.', retryable: true } }],
  ['the control method', { status: 'failure', code: 'service_restarted' }], ['a new instance', { status: 'failure', code: 'service_instance_changed' }],
]) {
  test(`a restart that ${name} reports ends the evidence before AIRK is found again`, options, async t => {
    const { f, w } = await found(t, { ...FOUR, exchange: answers('search', body => body.continuation ? reply : undefined) });
    await w.open('csv.rs');
    await w.press('Open original');
    await f.until(() => f.asks.some(ask => ask.kind === 'open-original'));
    const asked = () => f.asks.filter(ask => ask.kind === 'copy' || ask.kind === 'open-original').length, before = asked();
    await w.press('Back to results');
    await w.more();
    // The window still names the old process, and nothing of its evidence can be copied or opened.
    await f.says('Connecting to AIRK');
    assert.doesNotMatch(await f.text(), GONE);
    assert.equal(await f.user.see(`document.querySelectorAll('.ev-row-open, [data-focus="citations"], [data-focus="open-original"], dialog[open]').length === 0`), true);
    assert.equal(asked(), before);
    assert.deepEqual(f.log, [reply.code ?? reply.error.code]);
    f.change({ service: { ...RUNNING, instance: NEXT } });
    await w.see('Start with one folder or a saved group');
    assert.doesNotMatch(await f.text(), GONE);
  });
}

for (const [name, end, words] of [
  ['another service', f => f.page.post({ type: 'restarted' }), 'Connecting to AIRK'],
  ['a gate', f => f.change({ service: { kind: 'gated', gate: 'workspace_untrusted', sentence: 'The workspace is not trusted.', starting: false } }), 'Trust this workspace'],
]) {
  test(`${name} while an original is about to open ends the evidence, and the late answer changes nothing`, options, async t => {
    const slow = held(), { f, w } = await found(t, { onAsk: ask => ask.kind === 'open-original' ? slow.reply : undefined });
    await w.open('csv.rs');
    await w.press('Open original');
    await f.until(() => f.asks.some(ask => ask.kind === 'open-original'));
    end(f);
    await f.says(words);
    slow.release({ opened: false, reason: 'You may no longer read this source.', access: 'withdrawn' });
    // The answer arrives, and the page reads nothing for it.
    const reads = f.calls.length;
    for (let look = 0; look < 5; look++) await f.user.see('true');
    assert.equal(f.calls.length, reads);
    assert.doesNotMatch(await f.text(), /no longer read|submitted_at|bank posts|csv\.rs/);
  });
}
test('access that the service withdraws while an original is about to open leaves the page', options, async t => {
  let withdrawn = false;
  const { f, w } = await found(t, { exchange: answers('search', () => withdrawn ? refusal('scoped_read_unavailable') : undefined),
    onAsk: ask => ask.kind === 'open-original' ? (withdrawn = true, { opened: false, reason: 'You may no longer read this source.', access: 'withdrawn' }) : undefined });
  await w.open('csv.rs');
  await w.press('Open original');
  await w.see('These locations are no longer available');
  assert.doesNotMatch(await f.text(), GONE);
});
test('access that ends in one part of the folder list ends everything at once, while another part never answers', options, async t => {
  let withdrawn = false;
  const slow = held(), { f, w } = await found(t, { onAsk: ask => ask.kind === 'open-original' ? slow.reply : undefined,
    exchange: (operation, body) => withdrawn && operation === 'catalog.page' ? { projects: refusal('scoped_read_unavailable'), memberships: never() }[body.catalog_page.request.kind] : undefined });
  await w.open('csv.rs');
  await w.press('Open original');
  await f.until(() => f.asks.some(ask => ask.kind === 'open-original'));
  withdrawn = true;
  f.page.post({ type: 'changed' });
  await w.see('These locations are no longer available');
  assert.doesNotMatch(await f.text(), GONE);
  // The original began under the access that ended, so its late answer changes nothing.
  slow.release({ opened: false, reason: 'You may no longer read this source.', access: 'withdrawn' });
  const calls = f.calls.length;
  for (let look = 0; look < 5; look++) await f.user.see('true');
  assert.equal(f.calls.length, calls);
});
test('access that ends while Map change looks for the folder takes the earlier evidence away', options, async t => {
  let withdrawn = false;
  const { f, w } = await found(t, { exchange: (operation, body) => withdrawn && (operation === 'evidence.read' || operation === 'catalog.page' && body.catalog_page.request.kind === 'projects') ? refusal('scoped_read_unavailable') : undefined });
  withdrawn = true;
  f.page.post(from());
  await w.see('These locations are no longer available');
  assert.doesNotMatch(await f.text(), GONE);
  assert.deepEqual(reads(f, 'map'), []);
});
test('a search leads to the indexed passage and to the same lines of the original, and to no other place', options, async t => {
  const top = await realpath(await mkdtemp(join(tmpdir(), 'airk-locator-'))), file = join(top, 'src', 'csv.rs');
  t.after(() => rm(top, { recursive: true, force: true }));
  /** The passage as it was planted. Neither the page nor the fixture of the service is asked for it. */
  const PLANTED = ['    let settlement_date = payout.submitted_at.date();', '    row.push(payout.id.to_string());', '    row.push(payout.submitted_at.date().to_string());'], START = 87;
  await mkdir(dirname(file));
  await writeFile(file, [...Array.from({ length: START - 1 }, (_, line) => `// Line ${line + 1}.`), ...PLANTED, '// The rest.', ''].join('\n'));
  const { editor, onAsk } = originals(), service = investigation();
  let elsewhere = false;
  const { f, w } = await found(t, { state: service, onAsk, exchange(operation, body) {
    if (operation === 'catalog.page' && body.catalog_page.request.kind === 'sources') {
      const listed = service.answer(operation, body, service);
      for (const { value } of listed.page.items) if (value.id === at('exporter', '').source_root_id) value.canonical_path = top;
      return listed;
    }
    if (operation === 'evidence.read' && body.operation.op === 'read' && elsewhere) {
      const reply = structuredClone(read(body, service)), { output: shown } = reply.result;
      shown.at = shown.citation.at = at('exporter', 'src/other.rs');
      return { status: 'evidence_read', reply };
    }
  } });
  await w.open('csv.rs');
  // It also proves that a passage one line further down is noticed.
  await w.passage({ folder: 'Exporter', path: 'src/csv.rs', revision: revisions.exporter, start: START, lines: PLANTED });
  await w.press('Open original');
  await f.until(() => editor.opened.length === 1);
  const [{ path, options: { selection } }] = editor.opened, lines = (await readFile(path, 'utf8')).split('\n');
  assert.deepEqual([path, selection.start.line + 1, lines.slice(selection.start.line, selection.end.line + 1)], [file, START, PLANTED]);
  // The service answers for another file. The window opens nothing, and the page says so.
  elsewhere = true;
  await w.press('Open original');
  await f.says('AIRK answered for another source, so it did not open the original.');
  assert.deepEqual([editor.opened.length, editor.external.length, editor.messages.length], [1, 0, 0]);
});

test('an original that does not open says why, and the evidence stays', options, async t => {
  const { f, w } = await found(t, { onAsk: ask => ask.kind === 'open-original' ? { opened: false, reason: 'The original is not there. It may have been moved, renamed or deleted.' } : undefined });
  await w.open('csv.rs');
  await w.press('Open original');
  await f.says('The original is not there.');
  await w.press('Back to results');
  await f.says('bank posts');
});

test('at twice the zoom in high contrast a keyboard asks, reads and returns, and each focus can be seen', options, async t => {
  // A side bar of 480 pixels at 200 % gives the page 240 pixels, each drawn with two.
  const { f, w, browser, rows } = await workbench(t, { size: { width: 240, height: 360 }, scale: 2, theme: 'contrast' });
  await w.choose('Payments');
  await w.settled();
  const visible = async where => {
    const mark = await browser.evaluate(`(() => { const node = document.activeElement, style = getComputedStyle(node), { left, right, top, bottom, width } = node.getBoundingClientRect();
      const box = node.closest('label, .ev-field, .ev-search') ?? node, around = getComputedStyle(box);
      return { name: node.tagName, inside: width > 0 && left >= -1 && right <= innerWidth + 1 && top >= -1 && bottom <= innerHeight + 1, marked: style.outlineStyle !== 'none' && parseFloat(style.outlineWidth) >= 1 || around.outlineStyle !== 'none' && parseFloat(around.outlineWidth) >= 1 }; })()`);
    assert.deepEqual(mark, { ...mark, inside: true, marked: true }, where);
  };
  await browser.evaluate(`document.querySelector('[role="tab"][aria-selected="true"]').focus()`);
  await f.user.key('ArrowRight');
  await f.user.see(`document.activeElement.innerText === 'Find' && document.activeElement.getAttribute('aria-selected') === 'true'`);
  await visible('the tab');
  await f.user.key('Tab');
  assert.equal(await f.focused(), 'What to find');
  await visible('the question');
  for (const letter of 'date') await f.user.key(letter);
  await f.user.key('Enter');
  await w.settled();
  await f.user.see(`document.querySelectorAll('.ev-row-open').length === 6`);
  assert.deepEqual(await overflow(browser), []);
  const [first] = await rows();
  for (let press = 0; press < 14 && await f.focused() !== first; press++) { await f.user.key('Tab'); await visible('step ' + press); }
  assert.equal(await f.focused(), first);
  await f.user.key('Enter');
  await f.user.see(`document.querySelector('.ev-code')`);
  assert.deepEqual(await overflow(browser), []);
  for (let press = 0; press < 40 && await f.focused() !== 'Back to results'; press++) await f.user.key('Tab');
  await visible('the way back');
  await f.user.key('Enter');
  await f.user.see(`document.querySelector('.ev-results')?.checkVisibility()`);
  assert.equal(await f.focused(), first);
  await visible('the row after the preview');
});

test('the steps of the journeys read this page as the CLI answers, and notice every difference', options, async t => {
  /** The folder list that Open original reads in the session of the page, as editor-journey.mjs does. */
  const LIST = { v: 1, type: 'admin.call', requestId: 'journey', epoch: 1, operation: 'catalog.page', payload: { body: { catalog_page: { request: { kind: 'indexes', index_id: null, project_id: null, after: null, expected_catalog_revision: null, limit: 32, max_bytes: 49152 } } } } }, lists = [];
  /** A map of one folder cites this folder only. The shared fixture also names the other end in another one. */
  const native = body => {
    const reply = read(body, f.service), { output: found } = reply.result, held = new Set(reply.status.members.map(member => member.index_id));
    return { ...reply, result: { ...reply.result, output: { ...found, relationships: found.relationships.map(row => ({ ...row, target_citations: row.target_citations.filter(citation => held.has(citation.at.index_id)) })) } } };
  };
  const { f, w, browser } = await workbench(t, { size: { width: 480, height: 800 }, exchange: (operation, body) => operation === 'evidence.read' && body.operation.op === 'map' ? { status: 'evidence_read', reply: native(body) } : undefined,
    async onAsk({ kind }, _signal, admin) { if (kind === 'open-original') lists.push(JSON.parse((await admin(LIST)).reply.body).ok); } }), page = { ...f, browser };
  /** The original as it was indexed. Its cited lines are the ones of the fixture's excerpt. */
  const PASSAGE = `${'\n'.repeat(86)}    let settlement_date = payout.submitted_at.date();\n    row.push(payout.id.to_string());\n    row.push(payout.submitted_at.date().to_string());\n`;
  const JOURNEY = { scope: 'group:Payments', question: 'settlement date', target: 'settlement_date', folder: 'Exporter', source: 'src/csv.rs', line: 87, symbol: 'settlement_date' };
  /** The CLI prints the parts of one native reply beside each other. `change` alters what it says. */
  const cli = (change = reply => reply) => async (command, subject, name, scope) => {
    if (command === 'folder') return { folder: { sources: [{ id: at(name.toLowerCase(), '').source_root_id, owner: true, aliases: [], canonical_path: `D:\\work\\${name.toLowerCase()}` }] } };
    const operation = command === 'search' ? { op: 'search', input: { query: subject, match: 'terms', order: 'best', limit: 8 } } : { op: 'map', input: { subject: { kind: 'target', target: subject }, order: 'best', limit: 4 } };
    const { status, result } = (command === 'map' ? native : body => read(body, f.service))({ base: { kind: 'named', name: scope }, operation });
    return change({ ...status, ...result.output });
  };
  const answer = await editorSteps(cli(), JOURNEY).investigate(page), { lines, file, citation } = await editorSteps(cli(), JOURNEY).original(page, answer, async () => PASSAGE);
  await f.until(() => f.asks.at(-1).kind === 'open-original');
  await f.until(() => lists.length === 1);
  assert.deepEqual(lists, [true]);
  assert.deepEqual([file, lines], ['D:\\work\\exporter\\src\\csv.rs', { start: 87, end: 89 }]);
  assert.deepEqual([f.asks.at(-1).at, f.asks.at(-1).location], [citation.at, citation.location]);
  const steps = editorSteps(cli(), JOURNEY), { results } = answer, [first, second, ...more] = results;
  await steps.list(page, answer);
  const listed = change => steps.list(page, { ...answer, results: change }), OTHER = /the same places in the same order/;
  await assert.rejects(listed([second, first, ...more]), OTHER);
  await assert.rejects(listed(results.slice(1)), OTHER);
  await assert.rejects(listed(results.map(row => row.citation?.location.Lines ? { ...row, citation: { ...row.citation, location: { Lines: { start: 88, end: 88 } } } } : row)), OTHER);
  await assert.rejects(listed([{ ...first, at: { ...first.at, index_id: at('importer', '').index_id } }, second, ...more]), OTHER, 'the same file in another folder');
  // The same folders and revisions, each with the revision of another folder.
  const [one, two, ...rest] = answer.members, swapped = [{ ...one, revision: two.revision }, { ...two, revision: one.revision }, ...rest];
  await steps.details(page, answer);
  await assert.rejects(steps.details(page, { ...answer, members: swapped }), /the revision of each folder/);
  await w.close();
  const CITED = /the source, the folder and the revision/, recited = change => ({ ...answer, results: [{ ...first, citation: { ...first.citation, ...change } }, second, ...more] });
  await steps.cited(page, answer);
  await assert.rejects(steps.cited(page, recited({ revision: two.revision })), CITED);
  await w.close();
  // The same path in an added source root of the same folder.
  const added = { id: 'src_' + '9'.repeat(32), owner: false, aliases: ['rules'], canonical_path: 'D:\\rules' };
  const twoRoots = async (command, show, name, scope) => { const reply = await cli()(command, show, name, scope); return command === 'folder' && name === 'Exporter' ? { folder: { sources: [...reply.folder.sources, added] } } : reply; };
  await assert.rejects(editorSteps(twoRoots, JOURNEY).cited(page, recited({ at: { ...first.at, source_root_id: added.id } })), CITED);
  await w.close();
  f.page.post(from());
  await steps.mapped(page, { unsaved: false });
  await assert.rejects(editorSteps(cli(reply => ({ ...reply, relationships: [] })), JOURNEY).mapped(page, { unsaved: false }), /maps nothing/);
  const maps = change => editorSteps(cli(reply => ({ ...reply, relationships: change(reply.relationships) })), JOURNEY).mapped(page, { unsaved: false }), ROLE = /the same roles and places in the same order/;
  await assert.rejects(maps(rows => rows.slice(1)), ROLE);
  await assert.rejects(maps(([row, ...others]) => [{ ...row, role: 'requirement' }, ...others]), ROLE, 'another role at the same place');
  await assert.rejects(maps(([row, ...others]) => [{ ...row, citations: [{ ...row.citations[0], revision: two.revision }] }, ...others]), CITED);
  await w.close();
  // Another process answers. The page keeps the words of the question and nothing else.
  await w.tab('Find');
  f.change({ service: { ...RUNNING, instance: NEXT } });
  await f.user.see(`document.querySelector('.ev-row') === null`);
  await steps.again(page);
  await steps.list(page, answer);
});

test('coverage gaps stay in Details in the editor webview', options, async t => {
  const coverage_gaps = [{ reason: 'unsupported_format', index_id: ids.exporter, files: 267 }, { reason: 'size_budget' }];
  const { f, browser, w } = await found(t, { size: { width: 900, height: 720 }, exchange(operation, body) {
    if (operation === 'evidence.read' && body.operation.op === 'search') return changed(body, { coverage: 'partial', coverage_gaps });
  } });
  await f.says('Partly searched');
  await captureExpression(browser, 'editor-results-dark');
  assert.doesNotMatch(await f.text(), /267 files|The size limit ended|more gaps?/);
  await w.press('Details');
  await f.says('267 files in Exporter have formats that AIRK does not read.');
  await f.says('The size limit ended the read before everything was examined.');
  await f.user.key('Escape');
  await f.user.see("!document.querySelector('dialog[open]')");
});
