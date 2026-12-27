// SPDX-License-Identifier: Apache-2.0
// What the browser Workbench shows when an answer is slow, partial, empty,
// refused, replaced or lost. Every reply is written by hand. The test holds the
// late ones itself, so nothing here waits for time.
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserSkip } from '../../ui/test/browserHarness.mjs';
import { button, field } from '../../../scripts/ui-review/workbench-steps.mjs';
import { answers, everyRead, freshness, ids, matches, output, refusal, without } from './evidenceFixture.mjs';
import { held, workbenchPage } from './workbenchPageTest.mjs';
import { captureExpression } from '../../ui/test/searchExpressionCases.mjs';

const options = { skip: browserSkip, timeout: 60_000 }, EVIDENCE = /payout\.submitted_at|bank posts the payout/;
/** Evidence, the names of its files and the folders of the list. */
const HELD = /submitted_at|bank posts the payout|csv\.rs|Payments\.xlsx|Exporter|Importer|Specs/;
/** Opens Find on Payments and asks, without waiting for the answer. */
async function asking(t, more, question = 'settlement date') {
  const page = await workbenchPage(t, more);
  await page.choose('Payments');
  await page.settled();
  await page.tab('Find');
  await page.user.type(field('What to find'), question);
  await page.user.key('Enter');
  return page;
}
const shown = page => page.browser.evaluate(`document.querySelector('.ev').innerText`);

test('a slow search says what it does and can be cancelled without losing the question', options, async t => {
  const gate = held(), page = await asking(t, { exchange: answers('search', gate.ask) });
  await gate.arrived;
  await page.see('Searching 3 folders');
  await page.read();
  await page.press('Cancel search');
  await page.see('Search cancelled');
  assert.equal(await page.browser.evaluate(`${field('What to find')}.value`), 'settlement date');
  const [call] = page.requests.filter(({ operation, body }) => operation === 'evidence.read' && body.operation.op === 'search');
  await call.closed;
  gate.release();
});

test('the late answer to an earlier question never replaces the later one', options, async t => {
  const first = held(), page = await asking(t, { exchange: answers('search', body => body.operation.input.query === 'first question' ? first.ask() : undefined) }, 'first question');
  await first.arrived;
  await page.user.type(field('What to find'), 'settlement date');
  await page.user.key('Enter');
  await page.settled();
  const rows = await page.rows();
  assert.equal(rows.length, 4);
  first.release(output(page.reads('search')[0], { results: [{ ...matches[4], text: 'Answer to the first question' }], total: { kind: 'exact', count: 1 } }));
  // Another answer that arrives after the release shows that the page had the time to take the late one.
  await page.more();
  await page.see('All results listed');
  assert.deepEqual((await page.rows()).slice(0, 4), rows);
  assert.doesNotMatch(await shown(page), /Answer to the first question/);
});

test('a partial answer names what was not searched and leads to its index status', options, async t => {
  const gaps = cause => (operation, body) => operation === 'evidence.read' ? without('importer', body, cause, [{ reason: 'time_budget' }]) : undefined;
  const owner = await asking(t, { exchange: gaps({ cause: 'not_indexed' }) });
  await owner.see('Importer has no index yet, so it was not searched.');
  assert.doesNotMatch(await shown(owner), /more gap|time limit ended/);
  // The folders that answered are current. The whole is not, because one of them did not answer.
  await owner.see('Partly searched · Freshness unknown');
  assert.doesNotMatch(await owner.read(), /Index current|All results listed/);
  await owner.press('Index status');
  assert.equal(await owner.user.see(`document.querySelector('#path')?.innerText`), '/admin/manage/folders');
  const other = await asking(t, { exchange: gaps({}) });
  await other.see('Importer could not be read.');
  assert.doesNotMatch(await other.read(), /no index yet|Index status/);
});

test('a folder without an index says so when it is the only one', options, async t => {
  // The service answers with no member and an empty selection, because it had nothing to read.
  const page = await workbenchPage(t, { groups: [], folders: ['importer'], exchange: (operation, body) => operation === 'evidence.read' ? without('importer', body, { cause: 'not_indexed' }) : undefined });
  // One folder needs no choice. The page starts with it.
  await page.settled();
  await page.find('settlement date');
  await page.see('Importer has no index yet, so it was not searched.');
  await page.see('Nothing was searched');
  assert.doesNotMatch(await page.read(), /Index current|All results listed|A folder|Searched|matches|0 folders|so far/);
  const { reply } = without('importer', page.reads('search').at(-1), { cause: 'not_indexed' });
  assert.deepEqual([reply.status.members, reply.status.selection, reply.result.output.results], [[], { include: [] }, []]);
  await page.press('Details');
  await page.user.see(`[...document.querySelectorAll('.ev dialog dt')].find(node => node.innerText === 'Searched')?.nextElementSibling.innerText === 'Nothing'`);
  await page.see('Importer has no index yet, so it was not searched.');
  await page.read();
});

test('no match says where AIRK looked, and a filter that hides every match says that instead', options, async t => {
  const none = filtered => answers('search', body => output(body, { results: [], total: { kind: 'exact', count: 0 }, filtered }, { continuation: undefined }));
  const page = await asking(t, { exchange: none({ hid_every_match: false }) });
  await page.see('No matches');
  await page.see('Searched Exporter, Specs and Importer.');
  await page.press('Edit locations');
  await page.see('Where to search');
  const hidden = await asking(t, { exchange: none({ hid_every_match: true, hidden: ['code'] }) });
  await hidden.see('No matches with these filters');
  await hidden.see('Matches exist outside them.');
  assert.doesNotMatch(await shown(hidden), /filters? hide code/);
  await hidden.read();
});

test('a pending save waits for an explicit retry', options, async t => {
  let saving = true;
  const page = await asking(t, {
    exchange: answers('search', () => saving ? refusal('catalog_admission_pending', { retryable: true, retryAfterMs: 1 }) : undefined),
  });
  await page.see('AIRK is saving a change to your folders or access');
  await page.read();
  assert.equal(page.reads('search').length, 1);
  saving = false;
  await page.press('Try again');
  await page.settled();
  assert.equal(page.reads('search').length, 2);
  assert.equal((await page.rows()).length, 4);
});

test('a service that does not answer keeps the question, and Try again asks it', options, async t => {
  let stopped = true;
  const page = await asking(t, { exchange: answers('search', () => stopped ? { drop: true } : undefined) });
  await page.see('The service did not answer');
  await page.see('airk service start');
  await page.read();
  stopped = false;
  await page.press('Try again');
  await page.user.see(`document.querySelectorAll('.ev-row-open').length === 4`);
});

for (const [name, last, title] of [
  ['revoked access', refusal('scoped_read_unavailable'), 'These locations are no longer available'],
  ['an explicit interruption', refusal('read_interrupted', { retryable: true }), 'The read was interrupted'],
  ['an answer that the service cut off', { cut: true }, 'The read was interrupted'],
  ['a session that ended in another tab', { httpStatus: 401, error: { code: 'admin_session_ended', class: 'unauthenticated', retryable: false } }, null],
  ['a refusal of the session that nobody can read', { unreadable: 401 }, null],
]) {
  test(`${name} removes the results, the preview and the citations`, options, async t => {
    const page = await asking(t, { exchange: answers('search', body => body.continuation ? last : undefined) });
    await page.user.see(`document.querySelector('.ev-code')`);
    assert.match(await shown(page), EVIDENCE);
    await page.more();
    if (title === null) {
      // Either the shell puts its own page in the place of the Workbench, or the Workbench says that the session ended.
      await page.user.see(`/signed out/i.test(document.body.innerText)`);
      assert.doesNotMatch(await page.browser.evaluate('document.body.innerHTML + JSON.stringify([history.state, { ...sessionStorage }])'), HELD);
      return;
    }
    await page.see(title);
    assert.doesNotMatch(await page.browser.evaluate('document.body.innerHTML'), HELD);
    assert.equal(await page.browser.evaluate(`document.querySelectorAll('.ev-preview, .ev-row, .ev dialog').length`), 0);
    assert.equal(await page.browser.evaluate(`${field('What to find')}.value`), 'settlement date');
    await page.read();
  });
}

for (const [name, code, title] of [['a replaced index', 'stale_continuation', 'The index changed'], ['an expired page', 'continuation_invalid', 'This list of results expired']]) {
  test(`${name} keeps the listed results, marked, until the user loads the current ones`, options, async t => {
    let ended = true;
    const page = await asking(t, { exchange: answers('search', body => body.continuation && ended ? refusal(code) : undefined) });
    await page.more();
    await page.see(title);
    assert.equal((await page.rows()).length, 4);
    assert.equal(await page.browser.evaluate(`!!(${button('More results')})`), false);
    await page.read();
    ended = false;
    const before = page.reads('search').length;
    await page.press('Load current results');
    await page.settled();
    await page.user.see(button('More results'));
    const again = page.reads('search').slice(before);
    assert.deepEqual([again.length, again[0].continuation, again[0].context], [1, undefined, undefined]);
  });
}

test('a view that the service does not serve yet says so, and Find still works', options, async t => {
  const page = await workbenchPage(t, { exchange: (operation, body) => operation === 'evidence.read' && ['overview', 'map'].includes(body.operation.op)
    ? { httpStatus: 400, error: { code: 'admin_malformed_request', class: 'invalid', retryable: false } } : undefined });
  await page.choose('Payments');
  await page.see('Overview is not yet available');
  await page.read();
  await page.map('settlement_date');
  await page.see('Map change is not yet available');
  await page.find('settlement date');
  await page.user.see(`document.querySelectorAll('.ev-row-open').length === 4`);
});

test('freshness is told as the service gave it, with the folder that limits it', options, async t => {
  const unknown = await asking(t, { exchange: everyRead(freshness('unknown', { reason: 'watch_gap' })) });
  await unknown.see('Freshness unknown');
  await unknown.press('Details');
  await unknown.see('About this answer');
  for (const name of ['Exporter', 'Specs', 'Importer']) assert.ok((await shown(unknown)).includes(name));
  await unknown.close();
  assert.equal(await unknown.focused(), 'Details');
  const some = await asking(t, { exchange: everyRead(freshness('changes_detected')) });
  await some.see('Changes detected · Exporter');
  assert.doesNotMatch(await some.read(), /\d+ changes? detected/);
});

test('a refresh keeps the earlier results in view and then reads the new ones', options, async t => {
  const gate = held(), page = await asking(t, { exchange: operation => operation === 'jobs.get' ? gate.ask() : undefined });
  await page.user.see(`document.querySelectorAll('.ev-row-open').length === 4`);
  const before = page.reads('search').length;
  await page.press('Refresh');
  await page.see('Refreshing · Showing earlier results');
  await gate.arrived;
  assert.equal((await page.rows()).length, 4);
  gate.release();
  await page.user.see(`!document.querySelector('.ev-freshness progress')`);
  await page.settled();
  assert.equal(page.reads('search').length, before + 1);
  assert.deepEqual(page.requests.filter(call => call.operation === 'jobs.enqueue').map(call => call.body.enqueue.kind), ['index', 'index', 'index']);
});

test('a location that more than one folder holds offers the folders and keeps the question', options, async t => {
  const page = await workbenchPage(t, {
    opening: { base: { kind: 'named', name: 'group:Payments' }, locations: { include: [{ at: { path: 'src' }, mode: 'subtree' }] }, search: { query: 'settlement date', match: 'terms', kind: null, filters: {}, order: 'best', limit: 8, detail: false } },
  });
  await page.see('More than one folder holds this path');
  await page.press('Exporter');
  // Only `src` in Exporter is searched, which holds one of the matches.
  await page.user.see(`document.querySelectorAll('.ev-row-open').length === 1`);
  const { base, locations, operation } = page.reads('search').at(-1);
  assert.deepEqual([base, locations, operation.input.query], [{ kind: 'named', name: 'group:Payments' }, { include: [{ at: { path: 'src', folder: 'Exporter' }, mode: 'subtree' }] }, 'settlement date']);
});

test('a preview that fails leaves the results, and a stopped preview can be asked again', options, async t => {
  let ready = false;
  const page = await asking(t, { exchange: answers('read', () => ready ? undefined : refusal('index_unavailable', { retryable: true })) });
  await page.user.see(`document.querySelector('.ev-preview .ev-inline-problem')`);
  assert.equal((await page.rows()).length, 4);
  await page.read();
  ready = true;
  await page.open('Payments.xlsx');
  await page.user.see(`document.querySelector('.ev-sheet')`);
});

test('a page that was hidden checks access before it shows the evidence again', options, async t => {
  const gate = held(), page = await asking(t, { exchange: answers('search', body => body.context ? gate.ask() : undefined) });
  await page.user.see(`document.querySelectorAll('.ev-row-open').length === 4`);
  const visibility = state => page.browser.evaluate(`Object.defineProperty(document, 'visibilityState', { value: ${JSON.stringify(state)}, configurable: true }); document.dispatchEvent(new Event('visibilitychange'))`);
  await visibility('hidden');
  await visibility('visible');
  await gate.arrived;
  await page.see('Checking access');
  assert.doesNotMatch(await shown(page), EVIDENCE);
  gate.release(refusal('scoped_read_unavailable'));
  await page.see('These locations are no longer available');
  assert.doesNotMatch(await shown(page), EVIDENCE);
});

test('while the service is away the line gives the time of the last check, and the results stay', options, async t => {
  let stopped = false;
  const page = await asking(t, { exchange: answers('read', body => stopped ? { drop: true } : undefined) });
  await page.see('Index current · checked just now');
  const line = () => page.browser.evaluate(`({ text: document.querySelector('.ev-freshness p').innerText, green: getComputedStyle(document.querySelector('.ev-freshness .ev-state-dot')).backgroundColor === getComputedStyle(document.querySelector('.ev-primary')).backgroundColor })`);
  const before = await page.rows(), reads = page.requests.length;
  assert.equal((await line()).green, true);
  // A host says it, for example when its own connection ended.
  await page.browser.evaluate('window.shell.serviceAway(true)');
  const time = await page.browser.evaluate(`new Date(Date.now() - 40_000).toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit' })`), { text, green } = await line();
  assert.match(text, /^Last check .*Index current/);
  assert.ok(text.includes(time.slice(0, 3)) && !text.includes('just now'), text);
  assert.deepEqual([green, await page.rows(), page.requests.length], [false, before, reads]);
  await page.press('Details');
  await page.see('AIRK does not answer now. This is from its last check.');
  await page.close();
  await page.browser.evaluate('window.shell.serviceAway(false)');
  await page.see('Index current · checked just now');
  // The page itself says it when a request of its own gets no answer, and takes it back with the next answer.
  stopped = true;
  await page.open('Payments.xlsx');
  await page.user.see(`document.querySelector('.ev-freshness p').innerText.startsWith('Last check')`);
  assert.deepEqual([(await line()).green, await page.rows()], [false, before]);
  await page.read();
  stopped = false;
  await page.open('csv.rs');
  await page.see('Index current · checked just now');
});

test('a refresh whose answer was lost is told as unknown', options, async t => {
  const folders = new Set(), page = await asking(t, { exchange: (operation, body) => {
    if (operation !== 'jobs.enqueue') return undefined;
    folders.add(body.enqueue.project);
    // The first folder that is asked for never gets an answer.
    return folders.size === 1 ? { drop: true } : undefined;
  } });
  await page.press('Refresh');
  await page.user.see(`document.querySelector('.ev-notice[role="alert"]')`);
  const text = await page.read();
  assert.ok(text.includes('Exporter: the answer was lost, so it is not known whether the refresh ran.'), text);
  assert.doesNotMatch(text, /from the earlier index/);
});

test('coverage details keep the unsupported-format and size gaps off Overview, Find and Map', options, async t => {
  const gaps = [{ reason: 'unsupported_format', index_id: ids.exporter, files: 267 }, { reason: 'size_budget' }];
  const warning = /267 files|The size limit ended|more gaps?|Part of the selected locations was not examined/;
  const page = await asking(t, { exchange: everyRead({ coverage: 'partial', coverage_gaps: gaps }) });
  await page.settled();
  await page.see('Partly searched');
  await captureExpression(page.browser, 'browser-results-dark');
  assert.doesNotMatch(await shown(page), warning);
  await page.press('Details');
  await page.see('267 files in Exporter have formats that AIRK does not read.');
  await page.see('The size limit ended the read before everything was examined.');
  await page.user.key('Escape');

  await page.tab('Overview');
  await page.settled();
  assert.doesNotMatch(await shown(page), warning);
  await page.map('settlement_date');
  await page.settled();
  assert.doesNotMatch(await shown(page), warning);
});
