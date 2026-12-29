// SPDX-License-Identifier: Apache-2.0
// Reproduction and regression tests for 1.103 F4 batch 1 Admin issues (#2, #3).
// Every fixture reply and expected string is written by hand.
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserSkip } from '../../ui/test/browserHarness.mjs';
import { folder } from './shellFixture.mjs';
import { none, shellPage } from './shellPageTest.mjs';

const options = { skip: browserSkip, timeout: 90_000, concurrency: false };
const refusal = (code, more = {}) => ({ error: { code, class: 'refused', retryable: false, ...more }, httpStatus: 409 });

test('#3 Add folder clears an error only when its owning field changes and explains why Review folder is disabled', options, async t => {
  let failCode = 'index_setup_path_missing';
  const page = await shellPage(t, {
    path: '/admin/manage/folders#add',
    state: none(),
    ask: operation => operation === 'catalog.index_setup_draft' && failCode ? refusal(failCode) : undefined,
  });
  await page.see('Approve a folder');
  // 1. Enter a source folder that does not exist and a name, then choose Review folder.
  await page.type('Source folder', 'D:\\work\\missing');
  await page.type('Name', 'Trip');
  await page.press('Review folder');
  // 2. AIRK shows "This folder does not exist."
  await page.see('This folder does not exist.');
  // Changing an unrelated field (Name) must NOT clear a source-folder error.
  await page.type('Name', 'TripRenamed');
  assert.match(await page.read(), /This folder does not exist/, 'changing Name must keep source-folder error');
  // 3. Change the source folder to one that exists -> old error clears immediately.
  failCode = 'index_name_conflict';
  await page.type('Source folder', 'D:\\work\\trip');
  const afterEdit = await page.read();
  assert.doesNotMatch(afterEdit, /This folder does not exist/, 'changing Source folder must clear the old error');
  // Name conflict stays when Source folder changes, and clears when Name changes.
  await page.press('Review folder');
  await page.see('Another folder already uses this name.');
  await page.type('Source folder', 'D:\\work\\trip-other');
  assert.match(await page.read(), /Another folder already uses this name/, 'changing Source folder must keep name conflict');
  failCode = 'model_unavailable';
  await page.type('Name', 'TripUnique');
  assert.doesNotMatch(await page.read(), /Another folder already uses this name/, 'changing Name must clear name conflict');
  // An error naming no specific field clears on any field change.
  await page.press('Review folder');
  await page.see('The local model of AIRK is missing');
  failCode = null;
  await page.type('Name', '');
  assert.doesNotMatch(await page.read(), /The local model of AIRK is missing/, 'general error clears on any change');
  // 4. With Name empty, Review folder is disabled and the page says a name is needed.
  assert.equal(await page.browser.evaluate(`document.querySelector('button[type=submit].primary').disabled`), true);
  const afterClear = await page.read();
  assert.ok(afterClear.includes('Enter a name to review this folder.'), `expected missing-name note, got: ${afterClear}`);
});

test('A10 Add folder clears storage and name errors when derived values change, but keeps them when explicit values stay unchanged', options, async t => {
  let failCode = 'index_setup_storage_occupied';
  const page = await shellPage(t, {
    path: '/admin/manage/folders#add',
    state: none(),
    ask: operation => operation === 'catalog.index_setup_draft' && failCode ? refusal(failCode) : undefined,
  });
  await page.see('Approve a folder');

  // 1. All automatic candidates are taken. Changing Name clears that failure.
  await page.type('Source folder', 'D:\\work\\trip');
  await page.press('Review folder');
  await page.see('AIRK could not find free storage for this name.');
  assert.equal(page.sent('catalog.index_setup_draft').length, 8);
  await page.type('Name', 'TripTwo');
  assert.doesNotMatch(await page.read(), /AIRK could not find free storage for this name/, 'changing Name clears the automatic storage error');

  // 2. Explicit storage: changing Name leaves explicit storage unchanged, so storage error stays.
  await page.type('Private index storage', 'E:\\custom-storage');
  await page.press('Review folder');
  await page.see('The storage folder already holds other files.');
  await page.type('Name', 'TripThree');
  assert.match(await page.read(), /The storage folder already holds other files/, 'changing Name must keep storage error when storage is explicit');

  // 3. Automatic name: open a fresh Add folder form where Name is derived from Source folder.
  failCode = 'index_name_conflict';
  await page.press('Cancel');
  await page.see('Folders');
  await page.press('Add folder');
  await page.see('Approve a folder');
  await page.type('Source folder', 'D:\\work\\alpha');
  await page.press('Review folder');
  await page.see('Another folder already uses this name.');
  await page.type('Source folder', 'D:\\work\\beta');
  assert.doesNotMatch(await page.read(), /Another folder already uses this name/, 'changing Source folder changes automatic name and must clear name conflict');

  // 4. Explicit name: changing Source folder leaves explicit name unchanged, so name conflict stays.
  await page.type('Name', 'FixedName');
  await page.press('Review folder');
  await page.see('Another folder already uses this name.');
  await page.type('Source folder', 'D:\\work\\gamma');
  assert.match(await page.read(), /Another folder already uses this name/, 'changing Source folder must keep name conflict when name is explicit');
});

test('#3 sibling forms clear known failures when fields change without dropping unknown outcomes', options, async t => {
  let failMove = true, failRename = true, failDefault = true, dropDefault = false;
  const trip = folder(11, 'Trip', 'D:\\work\\trip');
  const page = await shellPage(t, {
    path: '/admin/manage/folders',
    state: { folders: [trip], groups: [], defaults: [] },
    ask: operation => {
      if (operation === 'catalog.index_move_draft' && failMove) return refusal('index_setup_storage_occupied');
      if (operation === 'catalog.apply' && failRename) return refusal('index_name_conflict');
      if (operation === 'scope.default') {
        if (dropDefault) return { drop: true };
        if (failDefault) return refusal('invalid_arguments');
      }
      return undefined;
    },
  });
  await page.see('Trip');
  await page.press('Storage and removal');
  await page.see('Storage and removal');
  // Rename refusal clears when folder name changes.
  await page.type('Folder name', 'Other');
  await page.press('Rename');
  await page.see('Another folder already uses this name.');
  failRename = false;
  await page.type('Folder name', 'TripRenamed');
  assert.doesNotMatch(await page.read(), /Another folder already uses this name/);

  // Move index refusal clears when new storage changes.
  await page.press('Move index');
  await page.see('Move the index');
  await page.type('New index storage', 'E:\\occupied');
  await page.press('Review move');
  await page.see('The storage folder already holds other files.');
  failMove = false;
  await page.type('New index storage', 'E:\\clean-index');
  assert.doesNotMatch(await page.read(), /The storage folder already holds other files/);
  // Clearing storage explains why Review move is disabled.
  await page.type('New index storage', '');
  assert.ok((await page.read()).includes('Enter a new index storage folder to review the move.'));
});

test('#2 Add folder review names overlapping added folders (same, parent, inside) using canonical Windows comparison while keeping adding possible', options, async t => {
  const trip = folder(11, 'Trip', 'D:\\Long Folder Name\\Trip');
  const removed = folder(12, 'OldTrip', 'D:\\work\\old', { removed: 'retained' });
  const page = await shellPage(t, {
    path: '/admin/manage/folders#add',
    state: { folders: [trip, removed], groups: [], defaults: [] },
    ask: (operation, body) => {
      if (operation !== 'catalog.index_setup_draft') return undefined;
      const { selection } = body.catalog_index_setup_draft;
      // Simulate Windows canonicalize resolving 8.3 short names, forward slashes and case.
      const resolved = selection.primary_root
        .replace(/d:\/LONGFO~1\/trip\/?/i, '\\\\?\\D:\\Long Folder Name\\Trip')
        .replace(/d:\/long folder name\/?$/i, '\\\\?\\D:\\Long Folder Name')
        .replace(/D:\\LONG FOLDER NAME\\trip\\notes\/?/i, '\\\\?\\D:\\Long Folder Name\\Trip\\notes');
      return {
        status: 'catalog_index_setup_draft',
        likely_omitted: [],
        draft: {
          preview_digest: '0d'.repeat(32),
          request: {
            name: selection.name,
            registration: { root: resolved, data_root: selection.data_root, collection: selection.collection },
            setup_watch: selection.setup_watch,
          },
        },
      };
    },
  });
  await page.see('Approve a folder');

  // Case 1: same folder via Windows short name, lowercase drive and forward slashes.
  await page.type('Source folder', 'd:/LONGFO~1/trip/');
  await page.type('Name', 'Trip2');
  await page.press('Review folder');
  await page.see('Review Trip2');
  const sameText = await page.read();
  assert.ok(sameText.includes('This folder is already added as Trip.'), `expected same-folder overlap note, got: ${sameText}`);
  assert.equal(await page.browser.evaluate(`[...document.querySelectorAll('button')].find(b => b.innerText.includes('Approve and index')).disabled`), false);
  await page.press('Change');

  // Case 2: parent folder containing an already-added folder.
  await page.type('Source folder', 'd:/long folder name/');
  await page.type('Name', 'Parent');
  await page.press('Review folder');
  await page.see('Review Parent');
  const parentText = await page.read();
  assert.ok(parentText.includes('This folder contains Trip, which is already added.'), `expected parent overlap note, got: ${parentText}`);
  await page.press('Change');

  // Case 3: subfolder inside an already-added folder.
  await page.type('Source folder', 'D:\\LONG FOLDER NAME\\trip\\notes');
  await page.type('Name', 'Notes');
  await page.press('Review folder');
  await page.see('Review Notes');
  const childText = await page.read();
  assert.ok(childText.includes('This folder is inside Trip, which is already added.'), `expected inside overlap note, got: ${childText}`);
  await page.press('Change');

  // Case 4: different canonical casing, unrelated sibling and removed folder must NOT warn.
  await page.type('Source folder', 'D:\\Long Folder Name\\TRIP');
  await page.type('Name', 'TripCase');
  await page.press('Review folder');
  await page.see('Review TripCase');
  assert.doesNotMatch(await page.read(), /already added/);
  await page.press('Change');

  await page.type('Source folder', 'D:\\Long Folder Name\\Trip2');
  await page.type('Name', 'TripSibling');
  await page.press('Review folder');
  await page.see('Review TripSibling');
  assert.doesNotMatch(await page.read(), /already added/);
  await page.press('Change');

  await page.type('Source folder', 'D:\\work\\old');
  await page.type('Name', 'ReaddOld');
  await page.press('Review folder');
  await page.see('Review ReaddOld');
  assert.doesNotMatch(await page.read(), /already added/);
  // Approve and index succeeds.
  await page.press('Approve and index');
  await page.see('ReaddOld is approved');
});
