// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserSkip } from '../../ui/test/browserHarness.mjs';
import { folder as fixtureFolder } from './shellFixture.mjs';
import { held, shellPage } from './shellPageTest.mjs';
import { count, example, usageFolders, usagePath, usageRead } from './usageFixture.mjs';

const options = { skip: browserSkip, timeout: 90_000 };
const control = label => `[...document.querySelectorAll('.usage :is(button,a,input)')].find(node => node.checkVisibility() && (node.getAttribute('aria-label') ?? node.textContent.trim()) === ${JSON.stringify(label)})`;
const field = "document.getElementById('usage-folder')";
const setWidth = (browser, width) => browser.call('Emulation.setDeviceMetricsOverride', { width, height: 960, deviceScaleFactor: 1, mobile: false });

test('Usage shows independent totals, disclosures and complete CSV in both layouts', options, async t => {
  const state = usageFolders(), result = example(state);
  const page = await shellPage(t, { path: usagePath, state, ask: operation => operation === 'usage.read' ? result : undefined });
  await setWidth(page.browser, 1440);
  await page.see('355 calls · 7 failed');
  assert.deepEqual(page.sent('usage.read'), [{}]);
  assert.equal(await page.address(), usagePath);
  assert.equal(await page.browser.evaluate("document.querySelectorAll('.usage-agent-row').length"), 4);
  await page.user.see("document.querySelectorAll('.usage-folder-row').length === 9");
  await page.user.press(control('Show 3 failures by tool for Codex, Exporter'));
  await page.see('Failed by tool');
  await page.user.press(control('Hide 3 failures by tool for Codex, Exporter'));
  await page.press('Collapse all');
  await page.press('Copy as CSV');
  await page.see('Copied');
  const [csv] = await page.copied();
  const lines = csv.trimEnd().split('\r\n');
  assert.equal(lines[0], 'From UTC,Through UTC,Scope,Agent,Folder,Tool,Calls,Failed,Counts may be incomplete');
  assert.equal(lines.length, 79);
  assert.ok(lines.includes('2026-12-15,2026-12-21,Agent total,Codex,,Search,81,3,No'));
  assert.ok(lines.includes('2026-12-15,2026-12-21,Folder,Other,Removed folder,Help,0,0,No'));
  assert.doesNotMatch(csv, /idx_|Private retired name|D:\\work/);
  await page.press('Expand all');
  await setWidth(page.browser, 390);
  await page.user.press(control('Show tools for Codex, Exporter'));
  const toolData = await page.browser.evaluate(`[...document.querySelectorAll('.usage-compact.usage-details')].map(row => [...row.cells].slice(-2).map(cell => cell.textContent))`);
  assert.deepEqual(toolData, [['10','0'],['60','2'],['40','1'],['12','0'],['17','0'],['0','0']]);
  const layout = await page.browser.evaluate(`(() => {
    const label = (${control('Filter to Exporter')}).lastElementChild;
    const parent = label.closest('tr');
    const textBounds = node => {
      const range = document.createRange();
      range.selectNodeContents(node);
      return range.getBoundingClientRect();
    };
    const numbers = row => [...row.cells].slice(-2).map(cell => textBounds(cell).right);
    const folderLeft = label.getBoundingClientRect().left;
    const rows = [...document.querySelectorAll('.usage-compact.usage-details')];
    return {
      folderLeft,
      starts: rows.map(row => textBounds(row.cells[0].lastChild).left),
      ends: rows.map(numbers),
      parentEnds: numbers(parent),
    };
  })()`);
  for (const left of layout.starts) assert.ok(left > layout.folderLeft, `tool starts at ${left}, folder at ${layout.folderLeft}`);
  for (const ends of layout.ends) assert.deepEqual(ends, layout.parentEnds);
  await page.user.press(control('Hide tools for Codex, Exporter'));
  await page.user.press(control('Filter to Exporter'));
  await page.see('229 calls · 4 failed');
  assert.equal(await page.browser.evaluate("document.activeElement.id"), 'usage-folder');
  await page.press('Copy as CSV');
  await page.user.see('window.copied.length === 2');
  const [, filtered] = await page.copied();
  assert.equal(filtered.trimEnd().split('\r\n').length, 19);
  assert.doesNotMatch(filtered, /Agent total|Importer|Specs/);
  await page.press('Clear filter');
  await page.see('355 calls · 7 failed');
  await page.user.see("document.activeElement.getAttribute('aria-label') === 'Filter to Exporter'");
  for (const width of [1240, 1024, 720, 390, 300, 240]) {
    await setWidth(page.browser, width);
    assert.ok(await page.browser.evaluate("document.querySelector('main').scrollWidth <= innerWidth"), `overflow at ${width}`);
  }
});

test('Typing filters only picker choices and sharing returns to the same Usage selection', options, async t => {
  const state = usageFolders(), result = example(state);
  const page = await shellPage(t, { path: usagePath, state, ask: operation => operation === 'usage.read' ? result : undefined });
  await page.see('355 calls · 7 failed');
  await page.user.type(field, 'not-a-folder');
  await page.see('No matching folders.');
  await page.see('355 calls · 7 failed');
  await page.press('Clear search');
  await page.user.type(field, 'work');
  await page.user.key('Enter');
  await page.see('No calls for Work');
  await page.press('Review sharing');
  await page.see('Any local program');
  await page.user.see("document.activeElement.getAttribute('aria-label') === 'Work is available to AI agents'");
  await page.press('Back to Usage');
  await page.see('No calls for Work');
  await page.user.see("document.activeElement.id === 'usage-review-sharing'");
  await page.user.press(field);
  await page.user.key('Escape');
  await page.see('No calls for Work');
  assert.equal(await page.address(), usagePath);
  state.folders.find(folder => folder.name === 'Work').removed = 'purging';
  await page.press('Review sharing');
  await page.see('This folder was removed.');
  assert.equal(await page.browser.evaluate("document.querySelectorAll('[role=switch]').length"), 0);
  await page.press('Back to Usage');
  await page.see('Counts for this folder are no longer available.');
});

test('Loading, read failure, retries and incomplete empty states keep precise coverage', options, async t => {
  const pending = held();
  let result = pending.reply;
  const page = await shellPage(t, { path: usagePath, state: usageFolders(), ask: operation => operation === 'usage.read' ? result === pending.reply ? pending.ask() : result : undefined });
  await pending.arrived;
  await page.see('Reading call counts…');
  await page.gone('Copy as CSV');
  result = { error: { code: 'service_request_outcome_unknown', class: 'unavailable', retryable: false }, httpStatus: 503 };
  pending.release({ error: { code: 'usage_counts_unavailable', class: 'unavailable', retryable: true }, httpStatus: 503 });
  await page.see('The counts file is busy or could not be opened. Check Diagnostics if the problem continues.');
  await page.user.see("document.querySelector('#usage-refresh') === null");
  await page.gone('Service and recovery');
  await page.press('Try again');
  await page.see('AIRK could not read the call counts. Check Diagnostics if the problem continues.');
  await page.gone('This change may already have taken effect');
  result = usageRead([], { first_day: '2026-12-19' });
  await page.press('Try again');
  await page.see('3 days available · 19–21 Dec 2026 UTC');
  await page.see('No agent calls yet');
  await page.user.see("document.activeElement.id === 'usage-heading'");
  result = usageRead([], { incomplete: 'other_version' });
  await page.press('Refresh');
  await page.see('The counts file belongs to another version of AIRK.');
  await page.gone('No agent calls yet');
  await page.gone('Copy as CSV');
});

test('UTC midnight refreshes the snapshot and sign-out clears the visible counts', options, async t => {
  const first = usageRead([count('codex', 'search', 3, 1)]);
  const next = usageRead([count('codex', 'search', 4, 1)], { last_day: '2026-12-22' });
  let result = first;
  const page = await shellPage(t, { path: usagePath, state: usageFolders(),
    before: "window.testNow = Date.parse('2026-12-21T23:00:00Z'); Date.now = () => window.testNow;",
    ask: operation => operation === 'usage.read' ? result : undefined });
  await page.see('3 calls · 1 failed');
  await page.see('15–21 Dec 2026 UTC');
  const waiting = held();
  result = waiting.reply;
  await page.browser.evaluate("window.testNow += 7200000; document.dispatchEvent(new Event('visibilitychange')); true");
  await page.see('Refreshing call counts…');
  await page.see('15–21 Dec 2026 UTC');
  await page.user.see(`${control('Copy as CSV')}.disabled === true`);
  result = next;
  waiting.release(next);
  await page.see('4 calls · 1 failed');
  await page.see('16–22 Dec 2026 UTC');
  page.state.signedOut = true;
  await page.press('Refresh');
  await page.see('Sign in to AIRK');
  await page.gone('4 calls · 1 failed');
  await page.gone('Copy as CSV');
});

test('Sorting a large view keeps groups intact and the longer period keeps UTC dates', options, async t => {
  const state = { folders: [], groups: [], defaults: [] };
  for (let index = 10; index < 50; index++) state.folders.push(fixtureFolder(index,
    index === 49 ? 'Unbroken' + 'x'.repeat(112) : 'Folder ' + index, 'D:\\fixture\\folder-' + index));
  const agents = ['codex', 'claude_code', 'cursor', 'cline', 'roo', 'gemini', 'junie', 'unknown', 'grok', 'antigravity'];
  const rows = agents.flatMap((agent, index) => [
    count(agent, 'search', 40 + index, index),
    ...state.folders.map(item => count(agent, 'search', 1, 0, item)),
  ]);
  const result = usageRead(rows, { first_day: '2026-12-15', last_day: '2027-01-02', periods: [
    { days: 7, rows: [], folders_left_out: 0 }, { days: 30, rows, folders_left_out: 0 },
  ] });
  const page = await shellPage(t, { path: usagePath, state, ask: operation => operation === 'usage.read' ? result : undefined });
  await page.see('No agent calls in the last 7 days');
  await page.press('Show 30 days');
  await page.see('19 days available · 15 Dec 2026–2 Jan 2027 UTC');
  await page.see('445 calls · 45 failed');
  assert.equal(await page.browser.evaluate("document.querySelectorAll('.usage-folder-row').length"), 0);
  await page.press('Expand all');
  assert.equal(await page.browser.evaluate("document.querySelectorAll('.usage-folder-row').length"), 400);
  await page.user.press("document.getElementById('usage-sort-name')");
  await page.user.see("document.querySelector('.usage-agent-row .usage-name').textContent === 'Antigravity'");
  await page.user.press("document.getElementById('usage-sort-name')");
  await page.user.see("document.querySelector('.usage-agent-row .usage-name').textContent === 'Roo Code'");
  await setWidth(page.browser, 390);
  const lastFolder = "[...document.querySelectorAll('.usage-filter-link')].at(-1)";
  await page.browser.evaluate(`(${lastFolder}).focus(); true`);
  await page.user.key('Tab');
  await page.user.see(`document.activeElement === (${lastFolder}).closest('tr').querySelector('.usage-tools button')`);
  await page.user.see(`(() => {
    const main = document.querySelector('main'), panel = main.getBoundingClientRect();
    const head = document.querySelector('.usage-table thead th').getBoundingClientRect();
    const agent = [...document.querySelectorAll('.usage-agent-row .usage-name')].at(-1).getBoundingClientRect();
    return main.scrollTop > 0 && document.scrollingElement.scrollHeight === innerHeight
      && document.querySelector('.bar').getBoundingClientRect().top === 0
      && head.top >= panel.top && head.bottom <= panel.bottom
      && agent.top >= head.bottom - 1 && agent.bottom <= panel.bottom;
  })()`);
  await page.user.key('Tab', { modifiers: 8 });
  await page.user.see(`document.activeElement === (${lastFolder})`);
  await page.browser.evaluate("document.getElementById('usage-heading').focus(); true");
  await page.user.see("document.querySelector('main').scrollTop < 200");
  await setWidth(page.browser, 240);
  assert.equal(await page.browser.evaluate("document.querySelectorAll('.usage-folder-row').length"), 400);
  assert.ok(await page.browser.evaluate("document.querySelector('main').scrollWidth <= innerWidth"));
  await page.user.type(field, 'Unbroken');
  await page.user.key('Enter');
  await page.see('10 calls · 0 failed');
  await page.user.see("document.querySelector('.usage-selected')?.textContent.length === 120");
});

test('Folder catalog can settle or retry independently of counts', options, async t => {
  const state = usageFolders(), result = example(state), pending = held();
  let indexes = pending.reply;
  const page = await shellPage(t, { path: usagePath, state, ask: (operation, body) => {
    if (operation === 'usage.read') return result;
    if (operation === 'catalog.page' && body.catalog_page.request.kind === 'indexes') {
      return indexes === pending.reply ? pending.ask() : indexes;
    }
  } });
  await pending.arrived;
  await page.see('355 calls · 7 failed');
  await page.see('Reading folders…');
  await page.gone('Folder unavailable');
  await page.gone('Copy as CSV');
  assert.equal(await page.browser.evaluate(`${field}.disabled`), true);
  pending.release({ error: { code: 'registry_busy', class: 'unavailable', retryable: true }, httpStatus: 503 });
  await page.see('Folder unavailable');
  await page.gone('Reading folders…');
  indexes = undefined;
  await page.press('Try again');
  await page.user.see(control('Filter to Exporter'));
  await page.user.see(`(${control('Copy as CSV')})?.disabled === false`);
  await page.user.see(`${field}.disabled === false`);
  await page.gone('Folder unavailable');
  await page.see('Removed folder');

  await page.user.press(control('Filter to Exporter'));
  await page.see('229 calls · 4 failed');
  const catalogCalls = page.sent('catalog.page').length;
  indexes = { error: { code: 'registry_busy', class: 'unavailable', retryable: true }, httpStatus: 503 };
  await page.press('Review sharing');
  await page.see('AIRK is already handling other work.');
  assert.equal(page.sent('catalog.page').length, catalogCalls + 1);
  assert.equal(await page.browser.evaluate("document.querySelectorAll('main [role=alert]').length"), 1);
});

test('CSV marks omitted folder rows without marking independent agent totals', options, async t => {
  const state = usageFolders(), result = example(state);
  result.periods[0].folders_left_out = 5;
  const page = await shellPage(t, { path: usagePath, state, ask: operation => operation === 'usage.read' ? result : undefined });
  await page.see('5 agent–folder rows are outside this view’s limit.');
  await page.press('Copy as CSV');
  await page.user.see('window.copied.length === 1');
  const [csv] = await page.copied();
  const data = csv.trimEnd().split('\r\n').slice(1);
  assert.ok(data.filter(line => line.includes(',Agent total,')).every(line => line.endsWith(',No')));
  assert.ok(data.filter(line => line.includes(',Folder,')).every(line => line.endsWith(',Yes')));
  assert.ok(data.includes('2026-12-15,2026-12-21,Folder,Codex,Exporter,Search,60,2,Yes'));
  await page.user.press(control('Filter to Exporter'));
  await page.see('This folder’s counts may be low.');
  await page.press('Copy as CSV');
  await page.user.see('window.copied.length === 2');
  const [, filtered] = await page.copied();
  assert.equal(filtered.trimEnd().split('\r\n').length, 19);
  assert.ok(filtered.trimEnd().split('\r\n').slice(1).every(line => line.endsWith(',Yes')));
});

test('One call to multiple folders and one folderless call retain their own scopes', options, async t => {
  const state = usageFolders();
  const [one, two, three] = state.folders;
  two.name = one.name;
  const quote = '="quarter", total';
  three.name = quote;
  const rows = [
    count('unknown', 'search', 1, 1), count('unknown', 'airk_help', 1),
    ...[one, two, three].map(folder => count('unknown', 'search', 1, 1, folder)),
  ];
  const result = usageRead(rows, { incomplete: 'not_saved' });
  const page = await shellPage(t, { path: usagePath, state, ask: operation => operation === 'usage.read' ? result : undefined });
  await page.see('2 calls · 1 failed');
  await page.see('Other');
  await page.see('AIRK could not save some counts.');
  await page.see('Exporter (1)');
  await page.see('Exporter (2)');
  await page.press('Copy as CSV');
  await page.see('Copied');
  const [csv] = await page.copied();
  assert.ok(csv.includes('Folder,Other,"\'=""quarter"", total",Search,1,1,Yes'));
  for (const label of ['Exporter (1)', 'Exporter (2)', quote]) {
    await page.user.press(control('Filter to ' + label));
    await page.see('1 call · 1 failed');
    await page.press('Clear filter');
    await page.see('2 calls · 1 failed');
  }
});

test('the Usage picker keeps its list inside a short viewport and leaves focus in the field', options, async t => {
  const state = usageFolders(), result = example(state);
  const page = await shellPage(t, { path: usagePath, state, ask: operation => operation === 'usage.read' ? result : undefined });
  await page.see('355 calls · 7 failed');
  await page.browser.call('Emulation.setDeviceMetricsOverride', { width: 440, height: 320, deviceScaleFactor: 1.5, mobile: false });
  await page.user.press(field);
  await page.user.see(`(() => {
    const popup = document.querySelector('.usage-picker-popover');
    const { top, left, bottom, right } = popup.getBoundingClientRect();
    return top >= 0 && left >= 0 && bottom <= innerHeight && right <= innerWidth;
  })()`, { patience: 1000 });
  await page.user.key('ArrowDown');
  await page.user.key('Enter');
  await page.user.see(`!document.querySelector('.usage-picker-popover') && document.activeElement === ${field}`);
});
