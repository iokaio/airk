// SPDX-License-Identifier: Apache-2.0
// The size of a folder under review, as a person meets it in Admin. The
// replies follow the SizeCheck contract of airk-core and are written by hand.
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserSkip } from '../../ui/test/browserHarness.mjs';
import { named } from '../../../scripts/ui-review/admin-steps.mjs';
import { held, none, shellPage } from './shellPageTest.mjs';

const options = { skip: browserSkip, timeout: 90_000, concurrency: false };
const hex = (digits, length) => digits.repeat(length / digits.length);
const REVIEW = hex('0c', 32), DIGEST = hex('0d', 64), GIB = 1024 ** 3, MIB = 1024 ** 2;
const limits = { source_bytes: 5 * GIB, files: 100_000 };
const own = (path, source_bytes, files) => ({ source: 'D:\\work\\ledger', path, source_bytes, files });
const measured = size_check => ({ status: 'catalog_index_setup_measured', request_digest: hex('0c', 64), size_check });
const small = measured({ state: 'fits', limits, measured: { source_bytes: 512 * MIB, files: 9000 } });
const over = measured({ state: 'over', limits, measured: { source_bytes: 8 * GIB, files: 60_000 }, suggested: [own('data', 4 * GIB, 30_000)], fits_after: true,
  largest: [own('data', 4 * GIB, 30_000), own('images', 2 * GIB, 20_000), own('docs', 512 * MIB, 4000)] });
const MEASURE = 'catalog.index_setup_measure', DRAFT = 'catalog.index_setup_draft', UNKNOWN = 'it is not known whether this folder fits';

/** Opens the review of one new folder. `answers` are given to the measurements in order. */
async function reviewed(t, ...answers) {
  const page = await shellPage(t, { path: '/admin/manage/folders#add', state: none(), ask: operation => operation === MEASURE ? answers.shift() : undefined });
  await page.reviewFolder({ path: 'D:\\work\\ledger' });
  return page;
}
const checked = (page, name) => page.browser.evaluate(`${named(name)}.checked`);
const excluded = page => page.sent(DRAFT).at(-1).catalog_index_setup_draft.selection.exclusions;

test('a folder that fits says so for the measured size, and names the limit that is checked later', options, async t => {
  const page = await reviewed(t, small);
  await page.see('At most 512 MB in 9,000 files.');
  await page.see('AIRK indexes at most 5.0 GB and 100,000 files from one folder.');
  await page.see('It checks that limit only while it indexes.');
  assert.deepEqual(page.sent(MEASURE), [{ review: REVIEW, method: { catalog_index_setup_measure: { draft: { preview_digest: DIGEST, request: { name: 'ledger',
    registration: { root: 'D:\\work\\ledger', data_root: 'C:\\Users\\Public\\airk\\ledger', collection: 'ledger' }, setup_watch: true } } } } }]);
  await page.read();
  await page.press('Approve and index');
  await page.see('ledger is approved');
});

test('a folder that is too large offers subfolders to leave out, and the person changes the choice before anything is saved', options, async t => {
  const page = await reviewed(t, over, small);
  await page.see('This folder is too large, so indexing it would fail. It holds 8.0 GB in 60,000 files.');
  await page.see('4.0 GB in 30,000 files');
  await page.see('AIRK has marked a choice that is enough. If you leave out nothing, the first indexing stops, and AIRK then tries to leave out enough subfolders by itself.');
  assert.deepEqual([await checked(page, 'data/'), await checked(page, 'images/'), await checked(page, 'docs/')], [true, false, false]);
  await page.see('Without it, 4.0 GB in 30,000 files stay. This is within these limits.');
  await page.press('data/');
  await page.see('No subfolder is chosen.');
  assert.equal(await page.browser.evaluate(`${named('Leave out and review again')}.disabled`), true);
  await page.press('images/');
  await page.see('Without it, 6.0 GB in 40,000 files stay. This is still too large.');
  await page.press('docs/');
  await page.see('Without them, 5.5 GB in 36,000 files stay. This is still too large.');
  await page.press('data/');
  await page.press('docs/');
  await page.see('Without them, 2.0 GB in 10,000 files stay. This is within these limits.');
  await page.read();
  assert.equal(page.sent(DRAFT).length, 1);
  await page.press('Leave out and review again');
  await page.see('At most 512 MB in 9,000 files.');
  assert.deepEqual(excluded(page), [{ root: null, kind: 'subtree', path: 'data' }, { root: null, kind: 'subtree', path: 'images' }]);
  assert.equal(page.sent('catalog.index_setup_apply').length, 0);
  const review = await page.read();
  for (const words of ['data/', 'images/']) assert.ok(review.includes(words), words);
  // The choice is an ordinary exclusion of the draft, so the person can take it back.
  await page.press('Change');
  await page.press('Edit exclusions');
  await page.press('Remove images');
  await page.press('Review folder');
  await page.see('Approve and index');
  assert.deepEqual(excluded(page), [{ root: null, kind: 'subtree', path: 'data' }]);
});

test('a subfolder that is enough is offered even when it is not among the largest, and a kept exclusion stays', options, async t => {
  const page = await shellPage(t, { path: '/admin/manage/folders#add', state: none(), ask: operation => operation !== MEASURE ? undefined
    : measured({ state: 'over', limits, measured: { source_bytes: 5 * GIB + 1, files: 10 }, suggested: [own('notes', 1024, 1)], fits_after: true, largest: [own('data', 4 * GIB, 5)] }) });
  await page.reviewFolder({ path: 'D:\\work\\ledger', exclude: ['build/output', 'notes/old'] });
  await page.see('1.0 KB in 1 file');
  assert.deepEqual([await checked(page, 'data/'), await checked(page, 'notes/')], [false, true]);
  await page.press('Leave out and review again');
  await page.user.see(`document.querySelector('.summary').innerText.includes('notes/')`);
  // What lies in the folder that is now left out needs no exclusion of its own.
  assert.deepEqual(excluded(page), [{ root: null, kind: 'subtree', path: 'build/output' }, { root: null, kind: 'subtree', path: 'notes' }]);
});

test('measuring can be stopped, never blocks the approval, and a late answer changes nothing', options, async t => {
  const gate = held(), page = await reviewed(t, gate.ask(), small);
  await page.see('Measuring this folder…');
  assert.equal(await page.browser.evaluate(`${named('Approve and index')}.disabled`), false);
  await page.press('Stop measuring');
  await page.see('You stopped the measurement, so ' + UNKNOWN);
  gate.release(over);
  await page.press('Measure again');
  await page.see('At most 512 MB in 9,000 files.');
  assert.equal(page.sent(MEASURE).length, 2);
  assert.ok(!(await page.read()).includes('too large'));
});

test('stopping the measurement ends its request, so that the service stops reading', options, async t => {
  let closed; const ended = new Promise(resolve => { closed = resolve; });
  const gate = held(), page = await shellPage(t, { path: '/admin/manage/folders#add', state: none(), ask: operation => operation === MEASURE ? gate.ask() : undefined });
  page.server.on('request', (request, reply) => { if (request.url.endsWith(MEASURE)) reply.on('close', closed); });
  await page.reviewFolder({ path: 'D:\\work\\ledger' });
  await gate.arrived;
  await page.press('Stop measuring');
  await ended;
});

test('a measurement that ran out of time names upper bounds and never says that the folder fits', options, async t => {
  const page = await reviewed(t, measured({ state: 'incomplete', limits, measured: { source_bytes: 7 * GIB, files: 110_000 }, largest: [own('data', 6 * GIB, 95_000), own('images', 256 * MIB, 8000)] }),
    measured({ state: 'incomplete', limits }));
  await page.see('AIRK did not finish measuring in time, so ' + UNKNOWN + '. It holds up to 7.0 GB in 110,000 files.');
  await page.see('up to 6.0 GB in 95,000 files');
  assert.deepEqual([await checked(page, 'data/'), await checked(page, 'images/')], [false, false]);
  await page.press('images/');
  await page.see('Without it, up to 6.8 GB in 102,000 files stay. This can still be too large.');
  await page.press('Measure again');
  await page.user.see(`!document.querySelector('.size-check input')`);
  await page.see(UNKNOWN);
  assert.ok(!(await page.read()).includes('up to'));
});

const gone = name => `${named(name)}.disabled`;

test('subfolders of one name share a line, and what lies in a chosen folder is not counted twice', options, async t => {
  const logs = ['a', 'b', 'c'].map(run => own(`data/${run}/logs`, GIB, 1000));
  const page = await reviewed(t, measured({ state: 'over', limits, measured: { source_bytes: 8 * GIB, files: 60_000 }, suggested: logs, fits_after: true, largest: [own('data', 5 * GIB, 30_000)] }), small);
  await page.see('logs/ in 3 subfolders of data');
  await page.see('3.0 GB in 3,000 files');
  await page.see('Without them, 5.0 GB in 57,000 files stay. This is within these limits.');
  assert.equal(await checked(page, 'logs/ in 3 subfolders of data'), true);
  // The person opens the line and takes one of them back.
  await page.press('Show the 3 folders named logs');
  await page.press('data/b/logs/');
  await page.see('Without them, 6.0 GB in 58,000 files stay. This is still too large.');
  assert.equal(await page.browser.evaluate(`${named('logs/ in 3 subfolders of data')}.indeterminate`), true);
  await page.press('data/');
  await page.see('Without it, 3.0 GB in 30,000 files stay. This is within these limits.');
  assert.deepEqual([await page.browser.evaluate(gone('data/b/logs/')), await page.browser.evaluate(gone('logs/ in 3 subfolders of data'))], [true, true]);
  await page.see('in a chosen folder');
  await page.press('Leave out and review again');
  await page.see('At most 512 MB in 9,000 files.');
  assert.deepEqual(excluded(page), [{ root: null, kind: 'subtree', path: 'data' }]);
});

test('a folder that no choice of subfolders makes small enough is not given one', options, async t => {
  const page = await reviewed(t, measured({ state: 'over', limits, measured: { source_bytes: 9 * GIB, files: 12 }, suggested: [], fits_after: false, largest: [own('data', GIB, 4)] }));
  await page.see('Leaving out subfolders is not enough here.');
  await page.see('1.0 GB in 4 files');
  assert.equal(await page.browser.evaluate(`document.querySelectorAll('.size-check input').length`), 0);
  await page.read();
});

test('an unavailable, refused or unreadable measurement claims nothing', options, async t => {
  const refused = { error: { code: 'service_unavailable', class: 'unavailable', retryable: true }, httpStatus: 503 };
  const page = await reviewed(t, measured({ state: 'unavailable' }), refused, measured({ state: 'fits', limits }), small);
  await page.see('AIRK could not measure this folder now, so it is not known whether it fits.');
  await page.press('Measure again');
  await page.press('Try again');
  await page.see('this page cannot read');
  assert.ok(!(await page.read()).includes('At most'));
  await page.press('Try again');
  await page.see('At most 512 MB in 9,000 files.');
});
