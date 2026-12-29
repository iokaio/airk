// SPDX-License-Identifier: Apache-2.0
// A folder over a size limit, as a person meets it in Admin: what AIRK left
// out by itself, and how the person leaves out something else instead. The
// replies follow the service contract and are written by hand.
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserSkip } from '../../ui/test/browserHarness.mjs';
import { named } from '../../../scripts/ui-review/admin-steps.mjs';
import { auto, folder } from './shellFixture.mjs';
import { held, shellPage } from './shellPageTest.mjs';

const options = { skip: browserSkip, timeout: 90_000, concurrency: false };
const hex = (digits, length) => digits.repeat(length / digits.length);
const GIB = 1024 ** 3, MIB = 1024 ** 2, MEASURE = 'catalog.policy_measure', DRAFT = 'catalog.source_draft';
const limits = { source_bytes: 4 * GIB, files: 100_000 };
const measured = size_check => ({ status: 'catalog_policy_measured', request_digest: hex('0c', 64), size_check });
const fits = { state: 'fits', limits, measured: { source_bytes: 2 * GIB, files: 40_000 } };

/** One folder, out of which AIRK left `make(folder)`. */
function library(make, more = {}) {
  const ledger = folder(11, 'Ledger', 'D:\\work\\ledger', { files: 4000, ...more });
  ledger.denies = make(ledger);
  return { folders: [ledger], groups: [], defaults: [] };
}
const runs = own => ['a', 'b', 'c'].map((run, at) => auto(own, `testdata/${run}/logs`, (3 - at) * GIB, 1000));
const open = (t, state, ...answers) => shellPage(t, { state, ask: operation => operation === MEASURE ? answers.shift() : undefined });
const draft = page => page.sent(DRAFT).at(-1).catalog_source_mutation_draft.selection.change;

test('the folder says what AIRK left out, how large it was and which limit it is over', options, async t => {
  const state = library(own => [auto(own, 'testdata', Math.round(5.4 * GIB), 100_600)]);
  state.folders.push(folder(22, 'Runs', 'D:\\work\\runs'), folder(33, 'Many', 'D:\\work\\many'), folder(44, 'Text', 'D:\\work\\text'), folder(55, 'Plain', 'D:\\work\\plain'), folder(66, 'Mixed', 'D:\\work\\mixed'));
  state.folders[1].denies = [...runs(state.folders[1]), auto(state.folders[1], 'media', GIB, 1)];
  const archive = { id: 'src_' + hex('12', 32), path: 'E:\\archive', alias: 'archive' };
  state.folders[2].also = [archive];
  state.folders[2].denies = [auto({ root: archive.id }, 'old', 3 * MIB, 2), ...Array.from({ length: 28 }, (_, at) => auto(state.folders[2], `testdata/run${at}/logs`, 128 * MIB, 1000))];
  state.folders[3].denies = [auto(state.folders[3], 'notes', 512 * MIB, 7, { size: { limit: 'extracted_bytes', allowed: 2 * GIB, measured: 3 * GIB, source_bytes: 512 * MIB, files: 7, extracted_bytes: 2 * GIB } })];
  state.folders[5].denies = ['w', 'x', 'y', 'z'].map((name, at) => auto(state.folders[5], name, (at + 1) * GIB, 10));
  const page = await shellPage(t, { state });
  await page.see('testdata (5.4 GB, 100,600 files) is left out because the folder is over the 4.0 GB limit.');
  await page.see('4 subfolders are left out because the folder is over the 4.0 GB limit: logs in 3 subfolders of testdata (6.0 GB, 3,000 files) and media (1.0 GB, 1 file).');
  // The status names 16 of 29, so the page reads the exclusions of this folder too.
  await page.see('29 subfolders are left out because the folder is over the 4.0 GB limit: logs in 28 subfolders of testdata (3.5 GB, 28,000 files) and @archive/old (3.0 MB, 2 files).');
  await page.see('notes (512 MB, 7 files) is left out because the folder is over the 2.0 GB limit for extracted text.');
  await page.see('4 subfolders are left out because the folder is over the 4.0 GB limit, among them z (4.0 GB, 10 files), y (3.0 GB, 10 files) and x (2.0 GB, 10 files).');
  assert.equal(await page.browser.evaluate(`document.querySelectorAll('.cards > li > .notice').length`), 5);
  await page.read();
  await page.press('Choose what to leave out', 'Runs');
  await page.see('Left out because of the size');
  await page.see('Runs is over the 4.0 GB limit, so AIRK left out these subfolders by itself.');
});

test('a person leaves out one file and a deeper folder instead, after a review that says whether the rest fits', options, async t => {
  const state = library(own => [auto(own, 'testdata', 6 * GIB, 9000), { rule_id: 'rule_' + hex('41', 32), source_root_id: own.root, kind: 'exact', path: 'secret.txt', reason: 'trim' }], { sharing: { revision: 3, enabled: true, exclusions: [] } });
  state.tracking = 'tracked';
  const [testdata] = state.folders[0].denies, gate = held(), page = await open(t, state, gate.ask());
  await page.press('Choose what to leave out');
  await page.see('Excluded by you');
  // What AIRK left out does not stand among the exclusions of the person.
  assert.deepEqual(await page.browser.evaluate(`[...document.querySelectorAll('section[aria-label="What AIRK leaves out of Ledger"] .lines .mono')].map(node => node.innerText.trim())`), ['secret.txt']);
  await page.press('Choose something else than testdata/');
  await page.see('AIRK indexes these again:');
  assert.equal(await page.focused(), 'Choose what to leave out instead');
  assert.equal(await page.browser.evaluate(`${named('Review')}.disabled`), true);
  await page.type('Folder or file to leave out', 'testdata\\raw\\');
  await page.press('Add');
  await page.type('Folder or file to leave out', 'testdata/raw/old');
  await page.press('Add');
  // The folder that is already chosen holds it.
  assert.deepEqual(await page.browser.evaluate(`[...document.querySelectorAll('.chips li')].map(node => node.innerText.trim())`), ['testdata/raw/']);
  await page.browser.evaluate(`(select => { select.value = 'exact'; select.dispatchEvent(new Event('change', { bubbles: true })); })(document.querySelector('.path-form select'))`);
  await page.type('Folder or file to leave out', 'D:\\work\\ledger\\testdata\\big.bin');
  await page.press('Add');
  await page.press('Review');
  await page.see('Measuring this folder…');
  // What a rename means for the only folder is said beside a file too.
  await page.see('If you rename this folder or move it inside Ledger, it stays excluded.');
  // Nothing waits for the measurement, and nothing is saved by it.
  assert.equal(page.sent('catalog.apply').length, 0);
  gate.release(measured(fits));
  await page.see('At most 2.0 GB in 40,000 files.');
  const review = await page.read();
  for (const words of ['Size after this change', 'testdata/', '6.0 GB in 9,000 files', 'testdata/raw/', 'testdata/big.bin', 'AI agents can then read it too', 'Your files stay where they are.']) assert.ok(review.includes(words), words);
  assert.deepEqual(draft(page), { operation: 'replace_size_exclusions', removed: [testdata.rule_id], added: [
    { source_root_id: state.folders[0].root, kind: 'subtree', path: 'testdata/raw' }, { source_root_id: state.folders[0].root, kind: 'exact', path: 'testdata/big.bin' }] });
  const [sent] = page.sent(MEASURE);
  assert.equal(sent.review, hex('0c', 32));
  assert.deepEqual([sent.method.catalog_policy_measure.preview_digest, sent.method.catalog_policy_measure.request.operation.change], [hex('0d', 64), 'replace_size_exclusions']);
  await page.type('Type Ledger to confirm', 'Ledger');
  await page.press('Replace and update the index');
  await page.see('AIRK now leaves out testdata/raw/ and testdata/big.bin and updates the index.');
  await page.gone('Left out because of the size');
  assert.equal(page.sent('catalog.apply').length, 1);
});

test('a choice that is still too large takes more folders into the same review', options, async t => {
  const state = library(runs), page = await open(t, state, measured({ state: 'over', limits, measured: { source_bytes: 6 * GIB, files: 50_000 }, fits_after: true,
    suggested: [{ source: '\\\\?\\D:\\work\\ledger', path: 'testdata/b/logs', source_bytes: 2 * GIB, files: 1000 }], largest: [{ source: '\\\\?\\D:\\work\\ledger', path: 'testdata', source_bytes: 5 * GIB, files: 40_000 }] }), measured(fits));
  await page.press('Choose what to leave out');
  await page.see('logs/ in 3 subfolders of testdata');
  await page.press('Choose something else than logs/ in 3 subfolders of testdata');
  await page.type('Folder or file to leave out', 'testdata/a/logs');
  await page.press('Add');
  await page.press('Review');
  await page.see('This folder is then still too large, so the next update would fail. It holds 6.0 GB in 50,000 files.');
  await page.see('If you leave out nothing more, AIRK leaves them out by itself after that update.');
  await page.press('Leave out and review again');
  await page.see('At most 2.0 GB in 40,000 files.');
  assert.equal(page.sent('catalog.apply').length, 0);
  const root = state.folders[0].root;
  assert.deepEqual(draft(page), { operation: 'replace_size_exclusions', removed: state.folders[0].denies.map(rule => rule.rule_id),
    added: ['a', 'b'].map(run => ({ source_root_id: root, kind: 'subtree', path: `testdata/${run}/logs` })) });
  // Canceling the review keeps the choice, and canceling the choice changes nothing.
  await page.press('Cancel');
  await page.see('Leave out instead');
  assert.equal(await page.browser.evaluate(`document.querySelectorAll('.chips li').length`), 2);
  await page.press('Cancel');
  await page.see('AIRK left out these subfolders by itself');
  assert.equal(state.folders[0].denies.length, 3);
});

test('an exclusion inside a folder that AIRK left out offers the replacement', options, async t => {
  const state = library(own => [auto(own, 'testdata', 6 * GIB, 9000)]), page = await open(t, state);
  await page.press('Choose what to leave out');
  await page.type('Folder or file to exclude', 'testdata/raw');
  await page.press('Exclude');
  await page.see('AIRK already leaves out all of testdata/ because of the size. Here you can leave out only a part of it.');
  assert.equal(page.sent(DRAFT).length, 0);
  await page.press('Review');
  await page.see('Review what to leave out');
  assert.deepEqual(draft(page).added, [{ source_root_id: state.folders[0].root, kind: 'subtree', path: 'testdata/raw' }]);
});

test('single folders of one name can be opened, and the folder that holds them all can be left out', options, async t => {
  const state = library(runs), page = await open(t, state);
  await page.press('Choose what to leave out');
  await page.press('Show the 3 folders named logs');
  await page.press('Choose something else than testdata/b/logs');
  await page.see('AIRK indexes these again:');
  const list = await page.browser.evaluate(`document.querySelector('.lines').innerText`);
  assert.match(list, /testdata\/b\/logs\//);
  assert.doesNotMatch(list, /testdata\/a/);
  await page.press('Cancel');
  await page.press('Show the 3 folders named logs');
  await page.press('Leave out all of testdata');
  await page.see('This takes the place of 3 subfolders in it that AIRK left out because of the size.');
  assert.deepEqual(draft(page), { operation: 'trim_path', source_root_id: state.folders[0].root, kind: 'subtree', path: 'testdata' });
  await page.see('At most 2.0 GB in 40,000 files.');
  await page.type('Type Ledger to confirm', 'Ledger');
  await page.press('Exclude and update the index');
  await page.gone('Left out because of the size');
});

test('taking an automatic exclusion back warns that AIRK leaves subfolders out again', options, async t => {
  const state = library(own => [auto(own, 'testdata', 6 * GIB, 9000)]), page = await open(t, state, measured({ state: 'over', limits, measured: { source_bytes: 8 * GIB, files: 50_000 }, fits_after: true,
    suggested: [{ source: '\\\\?\\D:\\work\\ledger', path: 'testdata', source_bytes: 6 * GIB, files: 9000 }], largest: [] }));
  await page.press('Choose what to leave out');
  await page.press('Remove the exclusion testdata');
  await page.see('If the folder is then over the limit again, the update fails and AIRK leaves out subfolders by itself again.');
  await page.see('After that update AIRK leaves out by itself:');
  assert.equal(await page.browser.evaluate(`document.querySelectorAll('.size-check input').length`), 0);
  assert.deepEqual(draft(page), { operation: 'unblock_path', rule_id: state.folders[0].denies[0].rule_id });
  await page.read();
});

test('two source folders keep their names, and a path is looked for in the one that is replaced', options, async t => {
  const second = { id: 'src_' + hex('12', 32), path: 'E:\\archive', alias: 'archive' };
  const state = library(own => [auto(own, 'media', GIB, 1), auto({ root: second.id }, 'media', 5 * GIB, 2)], { also: [second] });
  const page = await open(t, state, measured({ state: 'over', limits, measured: { source_bytes: 6 * GIB, files: 50_000 }, fits_after: true,
    suggested: [{ source: '\\\\?\\E:\\archive', path: 'video', source_bytes: 3 * GIB, files: 1 }], largest: [] }));
  await page.see('2 subfolders are left out because the folder is over the 4.0 GB limit: @archive/media (5.0 GB, 2 files) and media (1.0 GB, 1 file).');
  await page.press('Choose what to leave out');
  await page.press('Choose something else than archive: media/');
  await page.type('Folder or file to leave out', 'media/raw');
  await page.press('Add');
  await page.see('archive: media/raw/');
  await page.press('Review');
  await page.see('archive: video/');
  assert.deepEqual(draft(page).removed, [state.folders[0].denies[1].rule_id]);
  assert.deepEqual(draft(page).added, [{ source_root_id: second.id, kind: 'subtree', path: 'media/raw' }]);
  await page.press('Leave out and review again');
  await page.user.see(`${JSON.stringify(1)} && document.querySelector('.effects').innerText.includes('archive: video/')`);
  assert.deepEqual(draft(page).added.map(own => [own.source_root_id, own.path]), [[second.id, 'media/raw'], [second.id, 'video']]);
});

test('a folder that AIRK cannot make small enough says so, and an exclusion there is measured', options, async t => {
  const state = library(() => [], { health: 'oversized' });
  state.folders.push(folder(22, 'Plain', 'D:\\work\\plain'));
  const page = await open(t, state, measured(fits));
  await page.see('The folder is over a size limit, and AIRK could not bring it within the limit by leaving out subfolders. Exclude some of it, then refresh.');
  await page.row('Ledger', 'Review exclusions');
  await page.see('Nothing is excluded here.');
  await page.type('Folder or file to exclude', 'media');
  await page.press('Exclude');
  await page.see('At most 2.0 GB in 40,000 files.');
  await page.press('Cancel');
  await page.press('Folders');
  // An index within its limits is not measured.
  await page.row('Plain', 'Review exclusions');
  await page.type('Folder or file to exclude', 'media');
  await page.press('Exclude');
  await page.see('Review the new exclusion');
  assert.equal(page.sent(MEASURE).length, 1);
});
