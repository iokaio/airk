// SPDX-License-Identifier: Apache-2.0
// Files that a program wrote by itself, such as logs, as a person meets them in
// Admin. The replies follow the service contract and are written by hand.
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserSkip } from '../../ui/test/browserHarness.mjs';
import { auto, folder, generated, written } from './shellFixture.mjs';
import { held, none, shellPage } from './shellPageTest.mjs';

const options = { skip: browserSkip, timeout: 90_000, concurrency: false };
const hex = (digits, length) => digits.repeat(length / digits.length);
const GIB = 1024 ** 3, MIB = 1024 ** 2, MEASURE = 'catalog.index_setup_measure', DRAFT = 'catalog.index_setup_draft', CHANGE = 'catalog.source_draft';
const limits = { source_bytes: 4 * GIB, files: 100_000 }, fits = { state: 'fits', limits, measured: { source_bytes: 2 * GIB, files: 40_000 } };
const LOGS = { parent: 'runs', name: 'logs' }, WHAT = 'files that a program wrote by itself, such as logs';

/** One folder with logs in 40 runs, and the packages of Python in a second source folder. */
function ledger(state, more = {}) {
  const own = folder(11, 'Ledger', 'D:\\work\\ledger', { files: 4000, ...more });
  own.also = [{ id: 'src_' + hex('12', 32), path: 'E:\\archive', alias: 'archive' }];
  own.generated = generated(state, [written(own, LOGS, 40, 4000, GIB), written({ root: own.also[0].id }, { path: 'env/lib' }, 1, 1000, 512 * MIB, { alias: 'archive', reason: 'python_packages' })]);
  return own;
}
const library = (...folders) => ({ folders, groups: [], defaults: [] });
const change = page => page.sent(CHANGE).at(-1).catalog_source_mutation_draft.selection.change;
const lines = (page, label) => page.browser.evaluate(`[...document.querySelectorAll('section[aria-label=${JSON.stringify(label)}] .lines > li')].map(node => node.innerText.replace(/\\s+/g, ' ').trim())`);
const exclusions = async (t, own, more = {}) => { const page = await shellPage(t, { state: library(own), ...more }); await page.press('Review exclusions'); return page; };

test('the review of a new folder says what is left out, and the person keeps a part or everything', options, async t => {
  const id = { root: 'src_' + hex('77', 32) }, answers = [
    generated('on', [written(id, LOGS, 40, 4000, GIB), written(id, { path: 'calls' }, 1, 60, MIB)], {}),
    generated('on', [written(id, { path: 'calls' }, 1, 60, MIB)], { kept: [{ root: id.root, place: LOGS }] }),
    { rule: 1, state: 'off', kept: [{ root: id.root, place: LOGS }] },
  ];
  const page = await shellPage(t, { path: '/admin/manage/folders#add', state: none(), ask: operation => operation === MEASURE && answers.length ? { status: 'catalog_index_setup_measured', request_digest: hex('0c', 64), size_check: fits, generated_files: answers.shift() } : undefined });
  const asked = () => page.sent(DRAFT).at(-1).catalog_index_setup_draft.selection.generated_files;
  await page.reviewFolder({ path: 'D:\\work\\ledger' });
  await page.see(`AIRK leaves out 4,060 files (1.0 GB) in 41 folders. These are ${WHAT}.`);
  assert.equal(asked(), undefined, 'a new folder needs no choice');
  assert.deepEqual(await lines(page, 'Generated files'), ['logs/ in 40 subfolders of runs 1.0 GB in 4,000 files Keep in the index', 'calls/ 1.0 MB in 60 files Keep in the index']);
  await page.read();
  await page.press('Keep in the index: logs/ in 40 subfolders of runs');
  await page.see('AIRK leaves out 60 files (1.0 MB) in 1 folder.');
  assert.deepEqual(asked(), { on: true, kept: [{ root: null, place: LOGS }] });
  assert.deepEqual((await lines(page, 'Generated files')).at(-1), 'logs/ in every subfolder of runs Leave out again');
  await page.press('Index them all');
  await page.see(`AIRK indexes ${WHAT}, together with all other files.`);
  assert.deepEqual(asked(), { on: false, kept: [{ root: null, place: LOGS }] });
  assert.equal(page.sent('catalog.index_setup_apply').length, 0);
  // The form has the same choice, so that nothing depends on the measurement.
  await page.press('Change');
  await page.see('Kept when you leave them out:');
  await page.press('Do not keep logs/ in every subfolder of runs');
  await page.press('Leave out generated files');
  await page.press('Review folder');
  await page.see(`AIRK leaves out ${WHAT}. It found none.`);
  assert.equal(asked(), undefined);
  await page.press('Approve and index');
  await page.see('ledger is approved');
});

test('a review that could not look at the folder claims nothing about generated files', options, async t => {
  const page = await shellPage(t, { path: '/admin/manage/folders#add', state: none(), ask: operation => operation === MEASURE ? { status: 'catalog_index_setup_measured', request_digest: hex('0c', 64), size_check: { state: 'unavailable' } } : undefined });
  await page.reviewFolder({ path: 'D:\\work\\ledger' });
  await page.see('AIRK could not measure this folder now');
  await page.see(`AIRK leaves out ${WHAT}. It is not known yet how many there are.`);
  assert.doesNotMatch(await page.read(), /found none/);
});

test('too many places are refused with a way on, and the form still has them', options, async t => {
  const id = { root: 'src_' + hex('77', 32) }, state = none();
  const page = await shellPage(t, { path: '/admin/manage/folders#add', state, ask: (operation, body) => operation === DRAFT && body.catalog_index_setup_draft.selection.generated_files ? { error: { code: 'generated_files_too_many_places', class: 'refused', retryable: false } }
    : operation === MEASURE ? { status: 'catalog_index_setup_measured', request_digest: hex('0c', 64), size_check: fits, generated_files: generated('on', [written(id, LOGS, 40, 4000, GIB)]) } : undefined });
  await page.reviewFolder({ path: 'D:\\work\\ledger' });
  await page.press('Keep in the index: logs/ in 40 subfolders of runs');
  await page.see('AIRK can keep the generated files of at most 64 places, and these do not fit. Keep the folder above several of them, or index all generated files.');
  await page.press('Do not keep logs/ in every subfolder of runs');
  await page.gone('at most 64 places');
});

test('the folder says what is left out, and only suggests it for an older index', options, async t => {
  const plain = folder(22, 'Plain', 'D:\\work\\plain'), older = { ...ledger('suggested'), id: 'idx_' + hex('33', 32), binding: hex('33', 64), name: 'Older' };
  const page = await shellPage(t, { state: library(ledger('on'), older, plain) });
  await page.see('5,000 generated files left out');
  await page.see('5,000 files (1.5 GB) in 41 folders that a program wrote by itself, such as logs: logs/ in 40 subfolders of runs (4,000 files) and @archive: env/lib/ (1,000 files).');
  await page.see('AIRK found 5,000 files (1.5 GB) in 41 folders that a program wrote by itself, such as logs. It can leave them out of the index.');
  assert.equal(await page.browser.evaluate(`document.querySelectorAll('.cards > li > .notice').length`), 1);
  await page.read();
  await page.press('Decide what to do');
  await page.see('They are in the index now, and AIRK can leave them out.');
  await page.press('Leave them out');
  await page.see(`Files that a program wrote by itself, such as logs, leave the index of Older`);
  assert.deepEqual(change(page), { operation: 'choose_generated_files', on: true, kept: [] });
  await page.type('Type Older to confirm', 'Older');
  await page.press('Save and update the index');
  await page.see('AIRK now leaves out generated files and updates the index.');
  await page.see('It says how many there are after the next complete check of this folder.');
});

test('a refused suggestion does not come back', options, async t => {
  const own = ledger('suggested'), page = await shellPage(t, { state: library(own) });
  await page.press('Decide what to do');
  await page.press('Do not suggest this again');
  await page.see('Generated files stay in the index of Ledger. AIRK does not suggest this again.');
  assert.deepEqual(change(page), { operation: 'choose_generated_files', on: false, kept: [] });
  await page.type('Type Ledger to confirm', 'Ledger');
  await page.press('Save and update the index');
  await page.see('These files stay in the index. AIRK does not suggest this again.');
  await page.see('together with all other files. You chose this.');
  await page.press('Folders');
  await page.see('Refresh now');
  await page.gone('AIRK found');
});

test('a kept folder brings back what was too large, and the review measures the folder', options, async t => {
  const own = ledger('on', { sharing: { revision: 3, enabled: true, exclusions: [] } });
  own.choice = { rule: 1, on: true, kept: [{ root: own.root, path: 'old' }] };
  own.generated.kept = [{ root: own.root, place: { path: 'old' } }];
  own.denies = [auto(own, 'runs/a/logs', GIB, 1000), auto(own, 'media', GIB, 10), { rule_id: 'rule_' + hex('41', 32), source_root_id: own.root, kind: 'subtree', path: 'private', reason: 'trim' }];
  const after = generated('on', [written({ root: own.also[0].id }, { path: 'env/lib' }, 1, 1000, 512 * MIB, { alias: 'archive', reason: 'python_packages' })]);
  const page = await exclusions(t, own, { ask: operation => operation === 'catalog.policy_measure' ? { status: 'catalog_policy_measured', request_digest: hex('0c', 64), size_check: fits, generated_files: after } : undefined });
  await page.see(`AIRK leaves out 5,000 files (1.5 GB) in 41 folders. These are ${WHAT}.`);
  // Apart from what the person excluded, and from what was too large.
  assert.deepEqual(await lines(page, 'Generated files'), ['logs/ in 40 subfolders of runs 1.0 GB in 4,000 files Keep in the index', 'archive: env/lib/ Installed Python packages, 512 MB in 1,000 files Keep in the index', 'old/ Leave out again']);
  await page.press('Keep in the index: logs/ in 40 subfolders of runs');
  await page.see('4,000 generated files. This also covers files that come later.');
  await page.see('AIRK left these out because of the size of the folder.');
  await page.see('Generated files left out after this change');
  const review = await page.read();
  for (const words of ['AI agents can then read it too', 'runs/a/logs/', 'Size after this change', 'env/lib/', 'Your files stay where they are.']) assert.ok(review.includes(words), words);
  assert.ok(!review.includes('media/'), 'what is not kept stays out');
  assert.deepEqual(change(page), { operation: 'choose_generated_files', on: true, kept: [{ root: own.root, path: 'old' }, { root: own.root, ...LOGS }] });
  await page.press('Cancel');
  // A folder that the person excluded stays out, and the review says so.
  await page.type('Folder to keep in the index', 'private/logs');
  await page.press('Keep');
  await page.see('You excluded private, so it stays out of the index. Remove that exclusion to index it.');
  await page.press('Cancel');
  await page.press('Leave out again: old/');
  assert.deepEqual(change(page).kept, []);
  await page.type('Type Ledger to confirm', 'Ledger');
  await page.press('Save and update the index');
  await page.see('AIRK no longer keeps old/.');
});

test('a choice of the person counts before the status catches up, and an unreadable answer claims nothing', options, async t => {
  const own = ledger('on');
  own.choice = { rule: 1, on: false, kept: [] };
  const page = await exclusions(t, own);
  await page.see('together with all other files. You chose this.');
  await page.gone('AIRK leaves out 5,000');
  const broken = ledger('on');
  broken.generated.left_out.files = -1;
  const second = await exclusions(t, broken);
  await second.see('Nothing is excluded here.');
  await second.gone('Generated files');
});

const POLICY = 'catalog.policy_status', KEEP_LOGS = 'Keep in the index: logs/ in 40 subfolders of runs';
const refused = code => ({ error: { code, class: 'refused', retryable: false }, httpStatus: 409 });
/** Which of the buttons that change something can be pressed. */
const enabled = page => page.browser.evaluate(`[...document.querySelectorAll('main .card button')].filter(node => !node.disabled && !/^(Try again|How ignore)/.test(node.innerText.trim())).map(node => (node.getAttribute('aria-label') ?? node.innerText).trim())`);

test('a choice of another window is never replaced by an older list', options, async t => {
  const own = ledger('on'), reads = [];
  own.denies = [auto(own, 'media', GIB, 10), { rule_id: 'rule_' + hex('41', 32), source_root_id: own.root, kind: 'subtree', path: 'private', reason: 'trim' }];
  const page = await exclusions(t, own, { ask: operation => operation === POLICY ? reads.shift()?.ask() : operation === CHANGE && page.state.revision !== 41 && !own.seen ? refused('catalog_revision_changed') : undefined });
  await page.see('private');
  // Another window keeps a folder. This page does not know it yet.
  own.choice = { rule: 1, on: true, kept: [{ root: own.root, path: 'calls' }] };
  page.state.revision++;
  const first = held(), second = held();
  reads.push(first, second);
  await page.press(KEEP_LOGS);
  await page.see('Folders or groups changed in another window, so nothing was saved.');
  await first.arrived;
  assert.deepEqual(await enabled(page), [], 'nothing starts from the old list while the new one is on its way');
  first.release(refused('registry_busy'));
  await page.press('Try again');
  await second.arrived;
  assert.deepEqual(await enabled(page), []);
  second.release(refused('registry_busy'));
  await page.see('Try again');
  assert.deepEqual(await enabled(page), [], 'nor after it did not arrive');
  assert.equal(page.sent(CHANGE).length, 1);
  own.seen = true;
  await page.press('Try again');
  await page.see('calls/');
  await page.type('Folder to keep in the index', 'runs/one');
  await page.press('Keep');
  await page.see('This also covers files that come later.');
  assert.deepEqual(change(page).kept, [{ root: own.root, path: 'calls' }, { root: own.root, path: 'runs/one' }]);
});

test('a typed folder waits until the exclusions are read', options, async t => {
  const own = ledger('on'), read = held(), reads = [read];
  own.choice = { rule: 1, on: true, kept: [{ root: own.root, path: 'calls' }] };
  const page = await exclusions(t, own, { ask: operation => operation === POLICY ? reads.shift()?.ask() : undefined });
  const typed = field => page.browser.evaluate(`document.getElementById('${field}').value`);
  const tryBoth = async () => {
    for (const [field, label] of [['keep-path', 'Folder to keep in the index'], ['exclude-path', 'Folder or file to exclude']]) {
      await page.type(label, 'runs/one');
      await page.user.key('Enter');
      assert.equal(await typed(field), 'runs/one', 'what is typed stays');
    }
    assert.deepEqual(await enabled(page), []);
    assert.equal(page.sent(CHANGE).length, 0);
  };
  await read.arrived;
  await tryBoth();
  read.release(refused('registry_busy'));
  await page.see('Try again');
  await tryBoth();
  await page.press('Try again');
  await page.see('calls/');
  await page.press('Keep');
  await page.see('This also covers files that come later.');
  assert.deepEqual(change(page), { operation: 'choose_generated_files', on: true, kept: [{ root: own.root, path: 'calls' }, { root: own.root, path: 'runs/one' }] });
});

test('a saved choice that the page cannot read is never replaced', options, async t => {
  const own = ledger('on');
  own.choice = { rule: 1, on: true, kept: [{ root: own.root, path: 7 }] };
  const page = await exclusions(t, own);
  await page.see('Nothing is excluded here.');
  await page.gone('Generated files');
});
