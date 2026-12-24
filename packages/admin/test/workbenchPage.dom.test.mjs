// SPDX-License-Identifier: Apache-2.0
// The Payments investigation in the browser Workbench, as a person does it. The
// replies are written by hand in evidenceFixture.mjs; the expected words are
// those of docs/drastically-simplify.
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserSkip } from '../../ui/test/browserHarness.mjs';
import { button, field, passageDifferences, result, workbenchJourney } from '../../../scripts/ui-review/workbench-steps.mjs';
import { context, everyRead, freshness, ids, revisions } from './evidenceFixture.mjs';
import { workbenchPage } from './workbenchPageTest.mjs';

const options = { skip: browserSkip, timeout: 60_000 }, FOLDERS = ['exporter', 'specs', 'importer'];
const named = name => ({ kind: 'named', name });
const investigation = async (t, more) => { const page = await workbenchPage(t, more); await page.choose('Payments'); await page.find('settlement date'); return page; };

test('the first visit asks where to search and reads no evidence before the user chooses', options, async t => {
  const page = await workbenchPage(t);
  await page.user.see(button('Payments'));
  const text = await page.read();
  for (const name of ['Payments', 'Exporter', 'Specs', 'Importer', 'Work']) assert.ok(text.includes(name), name);
  assert.equal(page.requests.filter(call => call.operation === 'evidence.read').length, 0);
  await page.choose('Payments');
  await page.settled();
  assert.deepEqual(page.reads('overview').map(body => body.base), [named('group:Payments')]);
  const overview = await page.read();
  for (const part of ['Payments · 3 folders', 'Index current · checked just now · 3 folders · 5 sources verified', 'Rust and Python', 'CSV v1', 'PAY-1047', 'No tests ran', 'Start here', 'Exporter produces Importer']) assert.ok(overview.includes(part), part);
});

test('no folder yet leads to Admin, where one is added', options, async t => {
  const page = await workbenchPage(t, { folders: [], groups: [] });
  await page.see('Add your first folder');
  await page.read();
  await page.press('Add folder');
  assert.equal(await page.user.see(`document.querySelector('#path')?.innerText`), '/admin/manage/folders#add');
});

test('Find lists what the service returned, in its order, each with its reason and position', options, async t => {
  const page = await investigation(t);
  const [asked] = page.reads('search');
  assert.deepEqual([asked.base, asked.operation.input.query, asked.operation.input.order, asked.operation.input.limit], [named('group:Payments'), 'settlement date', 'best', 4]);
  assert.equal('refresh' in asked, false);
  assert.deepEqual(await page.rows(), [
    'csv.rs Lines 87–89 src/csv.rs let settlement_date = payout.submitted_at.date(); Exporter , Code · Defines settlement_date',
    'Payments.xlsx Payouts!D18 Settlement date: the date the bank posts the payout. Specs , Documents · Match in worksheet text',
    'Requirements.xlsx Definitions!B27 PAY-1047 · Report the settlement date in UTC. Specs , Documents · Match in worksheet text',
    "test_csv_export.py Line 27 checks/test_csv_export.py assert 'settlement_date' in source Exporter , Tests · Match in text",
  ].map(row => row.replace(' · Match', ' ·Match').replace(' · Defines', ' ·Defines')));
  const text = await page.browser.evaluate(`document.querySelector('.ev').innerText`);
  assert.match(text, /6 matches/);
  assert.match(text, /3 folders searched/);
  assert.match(text, /Index current · checked just now · 4 sources verified/);
  await page.more();
  await page.see('All results listed');
  assert.equal((await page.rows()).length, 6);
  const [, next] = page.reads('search');
  assert.deepEqual([next.operation, next.context], [asked.operation, context(FOLDERS)]);
  assert.match(next.continuation, /^page-4/);
});

test('a preview shows code, cells, paragraphs and slides at their original position', options, async t => {
  const page = await investigation(t);
  const cited = selector => page.browser.evaluate(`[...document.querySelectorAll('.ev-preview ${selector}')].map(node => node.innerText.replace(/\\s+/g, ' ').trim())`);
  await page.user.see(`document.querySelector('.ev-code')`);
  assert.deepEqual(await cited('.ev-code .ev-cited th'), ['Cited line 87', 'Cited line 88', 'Cited line 89']);
  await page.open('Payments.xlsx');
  await page.user.see(`document.querySelector('.ev-sheet')`);
  assert.deepEqual([await cited('.ev-sheet td.ev-cited'), await cited('.ev-sheet thead .ev-accent'), await cited('.ev-sheet tbody th.ev-accent')],
    [['Cited. Settlement date: the date the bank posts the payout.'], ['D'], ['18']]);
  await page.more();
  await page.open('export.docx');
  await page.see('Export rules');
  assert.deepEqual(await cited('.ev-excerpt.ev-cited'), ['Archive copies preserve the approved settlement date.']);
  await page.open('Payout review.pptx');
  await page.see('Not readable here: speaker notes.');
  assert.deepEqual(await cited('.ev-slide h3'), ['Field definitions']);
  assert.match(await page.read(), /Specs \/ slide 4 ?· ?Revision 73be801/);
  // Each file read sends the context of the search back unchanged. The folder that holds the file must not have moved.
  assert.ok(page.reads('read').length >= 4);
  for (const body of page.reads('read')) assert.deepEqual(body.context, context(FOLDERS));
});

test('the citations that are previewed are the text that is copied', options, async t => {
  const page = await investigation(t);
  await page.user.check(`[...document.querySelectorAll('.ev-row-check input')][2]`, false);
  await page.press('Preview 3 citations');
  const text = await page.user.see(`document.querySelector('.ev dialog[open] pre')?.innerText`);
  for (const part of ['src/csv.rs:87–89', 'Payments.xlsx · Payouts!D18', 'checks/test_csv_export.py:27', 'Source verified', '**Freshness** The index is current.', '3 selected of 4 listed']) assert.ok(text.includes(part), part);
  assert.doesNotMatch(text, /Requirements\.xlsx/);
  const reads = page.requests.length;
  await page.press('Copy Markdown');
  await page.see('Copied 3 citations to the clipboard');
  assert.deepEqual([(await page.copied()).map(copy => copy.trim()), page.requests.length], [[text.trim()], reads]);
  await page.press('Done');
  assert.equal(await page.focused(), 'Preview 3 citations');
});

test('Map change names the edit site, the requirement, the test and a possible consumer', options, async t => {
  const page = await workbenchPage(t);
  await page.choose('Payments');
  await page.map('settlement_date');
  assert.deepEqual(page.reads('map').map(body => body.operation.input.subject), [{ kind: 'target', target: 'settlement_date' }]);
  const rows = await page.rows(), text = await page.read();
  for (const [index, parts] of [['Edit site', 'csv.rs:87', 'Observed assignment'], ['Requirement', 'Payouts!D18', 'Documented definition'], ['Test', 'test_csv_export.py:27', 'Source check'], ['Possible consumer', 'payout.rs:31', 'Inferred from shared field']].entries()) {
    for (const part of parts) assert.ok(rows[index].includes(part), `${rows[index]} has ${part}`);
  }
  assert.ok(text.includes('No tests ran.'));
  assert.ok(text.includes('No end-to-end test was found. Run an end-to-end test.'));
});

test('the command asks the same question, and Escape gives the focus back', options, async t => {
  const page = await investigation(t);
  await page.press('Copy CLI command');
  const text = await page.user.see(`document.querySelector('.ev dialog[open] pre')?.innerText`);
  assert.match(text, /^airk search /);
  assert.ok(text.includes('settlement date') && text.includes('Payments'));
  await page.press('Copy command');
  await page.see('Copied the command to the clipboard');
  assert.deepEqual(await page.copied(), [text]);
  await page.close();
  assert.equal(await page.focused(), 'Copy CLI command');
});

test('a keyboard alone reaches the tabs, the question, a result and its preview', options, async t => {
  const page = await workbenchPage(t, { size: 'narrow' });
  await page.choose('Payments');
  await page.settled();
  await page.browser.evaluate(`document.querySelector('.ev [role="tab"][aria-selected="true"]').focus()`);
  await page.user.key('ArrowRight');
  await page.user.see(`document.activeElement.innerText === 'Find' && document.activeElement.getAttribute('aria-selected') === 'true'`);
  await page.user.key('Tab');
  assert.equal(await page.focused(), 'What to find');
  for (const letter of 'date') await page.browser.call('Input.insertText', { text: letter });
  await page.user.key('Enter');
  await page.settled();
  await page.user.see(`document.querySelectorAll('.ev-row-open').length === 4`);
  for (let press = 0; press < 12 && !(await page.focused()).startsWith('csv.rs'); press++) await page.user.key('Tab');
  await page.user.key('ArrowDown');
  assert.match(await page.focused(), /^Payments\.xlsx/);
  await page.user.key('Enter');
  await page.user.see(`document.querySelector('.ev-sheet')`);
  // One column: the preview takes the place of the list and the focus moves into it.
  assert.equal(await page.focused(), 'Payments.xlsx');
  assert.equal(await page.browser.evaluate(`document.querySelector('.ev-results')?.checkVisibility() ?? false`), false);
  await page.press('Back to results');
  await page.user.see(`document.querySelector('.ev-results')?.checkVisibility()`);
  assert.match(await page.focused(), /^Payments\.xlsx/);
});

test('the filter chip removes a filter without a warning above the results', options, async t => {
  const page = await investigation(t);
  await page.press('Filter');
  await page.user.choose(field('File types'), 'only');
  await page.user.type(field('Only these file types'), '.xlsx');
  await page.press('Apply filters');
  await page.settled();
  assert.doesNotMatch(await page.read(), /This filter hides code, tests and documents/);
  assert.deepEqual(page.reads('search').at(-1).operation.input.filters, { extensions: ['.xlsx'] });
  assert.equal((await page.rows()).length, 2);
  await page.press('Remove the filter Only .xlsx');
  await page.settled();
  await page.user.see(`document.querySelectorAll('.ev-row-open').length === 4`);
  assert.deepEqual(page.reads('search').at(-1).operation.input.filters, {});
  assert.equal(await page.focused(), 'Filter');
});

test('an order and a page size ask the service again', options, async t => {
  const page = await investigation(t);
  await page.user.choose(field('Sort by'), 'path');
  await page.settled();
  await page.user.pick(field('Per page'), '20');
  await page.settled();
  // This control left the page while the list was loading. It has the focus again.
  await page.user.see(`document.activeElement === ${field('Per page')}`);
  const { order, limit } = page.reads('search').at(-1).operation.input;
  assert.deepEqual([order, limit], ['path', 20]);
});

test('locations and exclusions are chosen in the tree and kept as a group', options, async t => {
  const page = await workbenchPage(t);
  await page.choose('Work');
  await page.settled();
  await page.where();
  for (const name of ['Open apps', 'Open specs', 'Open Payments']) await page.press(name);
  await page.place('payments-api', 'repository');
  await page.place('Payments', 'subtree');
  await page.place('Drafts', 'exclude');
  await page.read();
  await page.user.check(field('Save as group'));
  await page.user.type(field('Group name'), 'Payouts');
  await page.press('Save and apply');
  await page.user.see(`document.querySelector('.ev-where-name strong')?.innerText === 'Payouts'`);
  const [apply] = page.requests.filter(call => call.operation === 'catalog.apply'), { name, rules } = apply.body.method.catalog_apply.request.operation;
  assert.equal(name, 'Payouts');
  assert.deepEqual(rules.map(rule => [rule.at.path, rule.mode]).sort(), [['apps/payments-api', 'repository'], ['specs/Payments', 'subtree'], ['specs/Payments/Drafts', 'exclude']]);
  await page.settled();
  assert.deepEqual(page.reads('overview').at(-1).base, named('group:Payouts'));
  assert.match(await page.focused(), /Payouts/);
});

test('Help and back restores the investigation after access was checked again', options, async t => {
  const page = await investigation(t);
  await page.more();
  await page.see('All results listed');
  await page.open('export.docx');
  await page.see('Export rules');
  const before = page.reads('search').length;
  await page.press('Help');
  assert.match(await page.user.see(`document.querySelector('#path')?.innerText`), /^\/admin\/help/);
  const kept = await page.browser.evaluate(`JSON.stringify([history.state, { ...sessionStorage }, { ...localStorage }])`);
  assert.doesNotMatch(kept, /submitted_at|Archive copies|csv\.rs|\.docx|\.xlsx|page-\d|src_|Lines|WorksheetRow/, 'the kept view holds no evidence, no path of a result and no page token');
  await page.browser.evaluate('history.back()');
  await page.see('Export rules');
  await page.settled();
  assert.equal((await page.rows()).length, 6);
  const [first, second] = page.reads('search').slice(before);
  assert.deepEqual([first.context, first.continuation, second.context], [context(FOLDERS), undefined, context(FOLDERS)]);
  assert.match(second.continuation, /^page-4/);
  assert.equal(await page.browser.evaluate(`${field('What to find')}.value`), 'settlement date');
});

test('the briefing is previewed before it is copied', options, async t => {
  const page = await workbenchPage(t, { exchange: everyRead(freshness('changes_detected', { changes: 3 })) });
  await page.choose('Payments');
  await page.settled();
  await page.see('3 changes detected · Exporter');
  await page.press('Copy briefing');
  const text = await page.user.see(`document.querySelector('.ev dialog[open] pre')?.innerText`);
  for (const part of ['## Project briefing: Payments · 3 folders', 'Exporter, Specs and Importer', 'Files changed after indexing.', 'Exporter: Language: Rust. Observed. `src/csv.rs:87–89`', 'Not settled', 'No tests ran.']) assert.ok(text.includes(part), part);
  assert.doesNotMatch(text, /airk-r1|idx_/);
  assert.ok(Buffer.byteLength(text) <= 4096);
  await page.press('Copy Markdown');
  await page.see('Copied the briefing to the clipboard');
  assert.deepEqual((await page.copied()).map(copy => copy.trim()), [text.trim()]);
  await page.press('Done');
  assert.equal(await page.focused(), 'Copy briefing');
});

test('the question of the command line opens at once', options, async t => {
  const page = await workbenchPage(t, { opening: { base: named('folder:Exporter'), target: { kind: 'target', target: 'settlement_date' } } });
  await page.settled();
  await page.user.see(`document.querySelector('.ev [role="tab"][aria-selected="true"]')?.innerText === 'Map change'`);
  assert.deepEqual(page.reads('map').map(body => [body.base, body.operation.input.subject]), [[named('folder:Exporter'), { kind: 'target', target: 'settlement_date' }]]);
  // Only the chosen folder is mapped, so the consumer in Importer is not in it.
  await page.user.see(result('Edit site'));
  assert.doesNotMatch(await page.read(), /Possible consumer/);
});

test('high contrast marks the tab, the open row and the cited lines without colour alone', options, async t => {
  const page = await investigation(t, { media: [{ name: 'forced-colors', value: 'active' }] });
  await page.user.see(`document.querySelector('.ev-code .ev-cited')`);
  const shape = (selector, name) => page.browser.evaluate(`getComputedStyle(document.querySelector(${JSON.stringify(selector)})).getPropertyValue(${JSON.stringify(name)})`);
  assert.equal(await page.browser.evaluate(`matchMedia('(forced-colors: active)').matches`), true);
  assert.equal(await shape(`.ev-tabs [aria-selected="true"]`, 'border-top-width'), '2px');
  assert.notEqual(await shape(`.ev-tabs [aria-selected="false"]`, 'border-top-width'), '2px');
  assert.equal(await shape('.ev-row-current', 'border-top-width'), '2px');
  assert.match(await shape('.ev-code .ev-cited td', 'text-decoration-line'), /underline/);
  await page.user.key('Tab');
  assert.equal(await page.browser.evaluate(`getComputedStyle(document.activeElement).outlineStyle !== 'none' || getComputedStyle(document.activeElement.closest('.ev-query') ?? document.activeElement).outlineStyle !== 'none'`), true);
});

/** The cited lines as the file has them, written here by hand. */
const PASSAGE = { folder: 'Exporter', path: 'src/csv.rs', revision: revisions.exporter, start: 87, lines: [
  '    let settlement_date = payout.submitted_at.date();', '    row.push(payout.id.to_string());', '    row.push(payout.submitted_at.date().to_string());'] };

test('the journey that is shared with the real service checks the cited passage and a location that is taken out', options, async t => {
  const page = await workbenchPage(t);
  const seen = await workbenchJourney(page.user, page.browser, { scope: 'Payments', question: 'settlement date', target: 'settlement_date', file: 'csv.rs', passage: PASSAGE, exclude: { location: 'src', gone: 'csv.rs' } });
  assert.equal(seen.passage.lines.length, 3);
  assert.ok(seen.find.includes('csv.rs') && !seen.excluded.includes('csv.rs'));
  assert.deepEqual(page.reads('search').at(-1).locations, { exclude: [{ path: 'src', folder: 'Exporter' }] });
  assert.match(seen.command, /^airk search /);
  assert.match(seen.map, /Edit site/);
  assert.ok(seen.returned.includes('Excluded src'));
});

test('a passage with a wrong folder, path, revision, line or text does not pass', () => {
  const shown = { folder: 'Exporter', path: 'src/csv.rs', revision: revisions.exporter, shortRevision: 'Revision 8ab71e2', lines: PASSAGE.lines.map((line, index) => [87 + index, line]) };
  assert.deepEqual(passageDifferences(shown, PASSAGE), []);
  for (const wrong of [{ folder: 'Specs' }, { path: 'csv.rs' }, { revision: revisions.specs }, { start: 86 }, { lines: PASSAGE.lines.slice(1) }, { lines: [...PASSAGE.lines, ''] }, { lines: PASSAGE.lines.toReversed() }]) {
    assert.notDeepEqual(passageDifferences(shown, { ...PASSAGE, ...wrong }), [], JSON.stringify(wrong));
  }
});

test('Map keeps its filtered roles out of the results warnings', options, async t => {
  const page = await workbenchPage(t);
  await page.choose('Payments');
  await page.settled();
  await page.map('settlement_date');
  await page.press('Filter');
  await page.press('Code only');
  await page.press('Apply filters');
  await page.settled();
  assert.ok((await page.rows()).length > 0);
  assert.deepEqual(page.reads('map').at(-1).operation.input.filters.categories, ['code', 'tests']);
  assert.doesNotMatch(await page.read(), /filters? hides? /);
});
