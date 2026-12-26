// SPDX-License-Identifier: Apache-2.0
// Reproduction and regression tests for 1.10.3 F4 batch 2 Admin issue (#11).
// Every fixture reply and expected string is written by hand.
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserSkip } from '../../ui/test/browserHarness.mjs';
import { folder, group, rule } from './shellFixture.mjs';
import { shellPage } from './shellPageTest.mjs';

const options = { skip: browserSkip, timeout: 90_000, concurrency: false };
const refusal = code => ({ error: { code, class: 'refused', retryable: false }, httpStatus: 409 });

test('#11 browser Admin refreshes on window focus return and shows Needs review', options, async t => {
  const trip = folder(11, 'Trip', 'D:\\work\\trip');
  const subRule = rule(trip, 'sub');
  const visits = group(55, 'Visits', [subRule]);
  const page = await shellPage(t, {
    path: '/admin/manage/groups',
    state: { folders: [trip], groups: [visits], defaults: [] },
  });
  await page.see('Visits');
  assert.doesNotMatch(await page.read(), /Needs review/);

  // Simulate deleting Trip\sub outside the browser: service marks Visits for review and bumps catalog revision.
  visits.review = [{ id: subRule.id, review: 'location_missing' }];
  subRule.review = 'location_missing';
  page.state.revision++;

  // Switching to another OS window and back fires blur then focus without visibilitychange.
  await page.browser.evaluate(`window.dispatchEvent(new Event('blur')); window.dispatchEvent(new Event('focus'));`);
  await page.see('Needs review');
  await page.see('A location of this group changed on the disk, so AIRK does not search the group.');
});

test('#11 stale catalog on Save locations reloads catalog without auto-saving, keeps draft and allows retry', options, async t => {
  const trip = folder(11, 'Trip', 'D:\\work\\trip');
  const subRule = rule(trip, 'sub');
  const visits = group(55, 'Visits', [subRule]);
  let applies = 0;
  const page = await shellPage(t, {
    path: '/admin/manage/groups',
    state: { folders: [trip], groups: [visits], defaults: [] },
    ask(operation, body, state) {
      if (operation === 'catalog.apply' && body.method.catalog_apply.request.operation.operation === 'set_group_rules') {
        applies++;
        if (body.method.catalog_apply.request.expected_catalog_revision !== state.revision) {
          return refusal('catalog_revision_changed');
        }
        // Successful save clears review state.
        visits.review = undefined;
      }
      return undefined;
    },
  });
  await page.see('Visits');
  await page.press('Edit locations');
  await page.see('Locations of Visits');

  // Edit locations in the open Admin editor (add whole folder, remove sub).
  await page.press('Add the whole folder');
  await page.press('Remove sub');

  // Meanwhile the service marked Visits for review and bumped catalog.revision.
  visits.review = [{ id: subRule.id, review: 'location_missing' }];
  page.state.revision++;

  // First save hits catalog_revision_changed: must show failure, NOT auto-save, keep draft, and refresh catalog.
  await page.press('Save locations');
  await page.see('Folders or groups changed in another window, so nothing was saved.');
  await page.see('A location of this group changed on the disk, so AIRK does not search the group.');
  assert.equal(applies, 1, 'must never auto-save after catalog_revision_changed');
  // Draft is preserved: still shows "The whole folder", not reverted to "sub".
  await page.see('The whole folder');

  // Second save sends the refreshed catalog revision and succeeds.
  await page.press('Save locations');
  await page.see('Saved groups');
  assert.equal(applies, 2);
  const sentRevisions = page.sent('catalog.apply').map(call => call.method.catalog_apply.request.expected_catalog_revision);
  assert.deepEqual(sentRevisions, [41, 42]);
});

test('#11 stale catalog when another window changed scopeRevision surfaces overtaken guard without silent overwrite', options, async t => {
  const trip = folder(11, 'Trip', 'D:\\work\\trip');
  const subRule = rule(trip, 'sub');
  const visits = group(55, 'Visits', [subRule], { scopeRevision: 10 });
  let applies = 0;
  const page = await shellPage(t, {
    path: '/admin/manage/groups',
    state: { folders: [trip], groups: [visits], defaults: [] },
    ask(operation, body, state) {
      if (operation === 'catalog.apply') {
        applies++;
        if (body.method.catalog_apply.request.expected_catalog_revision !== state.revision) {
          return refusal('catalog_revision_changed');
        }
      }
      return undefined;
    },
  });
  await page.see('Visits');
  await page.press('Edit locations');
  await page.see('Locations of Visits');
  await page.press('Add the whole folder');

  // Another window saved different locations, bumping both catalog.revision and group.scopeRevision.
  visits.scopeRevision = 11;
  page.state.revision++;

  await page.press('Save locations');
  await page.see('Folders or groups changed in another window, so nothing was saved.');
  await page.see('The saved locations of this group changed after you began. If you save, yours replace them.');
  await page.see('Use the saved locations');
  assert.equal(applies, 1, 'must not silently overwrite another window change');
});

test('A4 group rename stops and names both saved and typed names when another window renames the group', options, async t => {
  const trip = folder(11, 'Trip', 'D:\\work\\trip');
  const visits = group(55, 'Visits', [rule(trip)], { definitionRevision: 9 });
  const other = group(56, 'Other', [rule(trip)], { definitionRevision: 4 });
  let applies = 0;
  const page = await shellPage(t, {
    path: '/admin/manage/groups',
    state: { folders: [trip], groups: [visits, other], defaults: [] },
    ask(operation, body, state) {
      if (operation === 'catalog.apply' && body.method.catalog_apply.request.operation.operation === 'rename_project') {
        applies++;
        if (body.method.catalog_apply.request.expected_catalog_revision !== state.revision) {
          return refusal('catalog_revision_changed');
        }
        visits.definitionRevision = (visits.definitionRevision ?? 9) + 1;
      }
      return undefined;
    },
  });
  await page.see('Visits');
  await page.press('More for Visits');
  await page.press('Rename');
  await page.type('Group name', 'Travel');

  // 1. Focus-return path: another window renames Visits -> Journeys.
  visits.name = 'Journeys';
  visits.definitionRevision = 10;
  page.state.revision++;
  await page.browser.evaluate(`window.dispatchEvent(new Event('blur')); window.dispatchEvent(new Event('focus'));`);
  await page.see('Journeys');
  // Typed draft "Travel" is preserved, both names are shown, and Rename stays disabled until the user chooses.
  const inputVal = await page.browser.evaluate(`document.querySelector('input[value]')?.value ?? [...document.querySelectorAll('input')].find(i => i.value === 'Travel')?.value ?? ''`);
  assert.equal(inputVal, 'Travel');
  const conflictText = await page.read();
  assert.ok(conflictText.includes('Journeys') && conflictText.includes('Travel'), `expected both saved and typed names: ${conflictText}`);
  const noticeGap = await page.browser.evaluate(`(() => {
    const row = document.querySelector('.cards > li > .card-row');
    const notice = document.querySelector('.cards > li > .card-row + .notice');
    return row && notice ? notice.getBoundingClientRect().top - row.getBoundingClientRect().bottom : -1;
  })()`);
  assert.ok(noticeGap >= 10, `expected usual gap between rename field row and notice, got ${noticeGap}px`);
  const renameDisabled = await page.browser.evaluate(`[...document.querySelectorAll('form button[type=submit]')].find(b => b.innerText.trim() === 'Rename')?.disabled`);
  assert.equal(renameDisabled, true, 'Rename submit must be disabled while rename conflict is unresolved');
  assert.equal(applies, 0, 'no apply call may be sent on focus-return rename conflict');

  // Typing the saved name hides the rename conflict notice.
  await page.type('Group name', 'Journeys');
  assert.doesNotMatch(await page.read(), /was renamed to .* in another window/);
  await page.type('Group name', 'Travel');
  await page.see('This group was renamed to Journeys in another window. Your draft name is Travel.');

  // Choosing to keep the saved name discards the draft cleanly.
  await page.press('Keep Journeys');
  assert.doesNotMatch(await page.read(), /Travel/);

  // 2. Stale-refusal path: open Rename on Journeys, type Trips, another window renames Journeys -> Outings.
  await page.press('Rename');
  await page.type('Group name', 'Trips');
  visits.name = 'Outings';
  visits.definitionRevision = 11;
  page.state.revision++;
  await page.press('Rename');
  await page.see('Folders or groups changed in another window, so nothing was saved.');
  await page.see('This group was renamed to Outings in another window. Your draft name is Trips.');
  const staleText = await page.read();
  assert.ok(staleText.includes('Outings') && staleText.includes('Trips'), `expected both Outings and Trips: ${staleText}`);
  assert.equal(applies, 1, 'only the single stale attempt may run before the user chooses');
  assert.equal(
    await page.browser.evaluate(`[...document.querySelectorAll('form button[type=submit]')].find(b => b.innerText.trim() === 'Rename')?.disabled`),
    true,
    'Rename submit must stay disabled until user chooses after stale refusal',
  );
  // Explicitly choosing to keep typed draft re-enables Rename and succeeds.
  await page.press('Keep my name');
  await page.press('Rename');
  await page.see('Trips');
  assert.equal(applies, 2);

  // 3. Unrelated catalog revision bump (another group renamed) does not trigger a rename conflict and allows retry.
  await page.press('Rename');
  await page.type('Group name', 'TripsFinal');
  other.name = 'OtherRenamed';
  other.definitionRevision = 5;
  page.state.revision++;
  await page.press('Rename');
  await page.see('Folders or groups changed in another window, so nothing was saved.');
  await page.see('OtherRenamed');
  assert.doesNotMatch(await page.read(), /was renamed to .* in another window/);
  assert.equal(applies, 3);
  await page.press('Rename');
  await page.see('TripsFinal');
  assert.equal(applies, 4);
});

test('A4 revision bumps without a rename leave no notice and send the new revision; folder real rename shows the notice', options, async t => {
  // 1. Group description edit raises definitionRevision (9 -> 10) with same name: no notice, Rename enabled, 1 call with revision 10.
  {
    const trip = folder(11, 'Trip', 'D:\\work\\trip');
    const visits = group(55, 'Visits', [rule(trip)], { definitionRevision: 9 });
    const marker = group(56, 'Marker', [rule(trip)], { definitionRevision: 4 });
    const sent = [];
    const page = await shellPage(t, {
      path: '/admin/manage/groups',
      state: { folders: [trip], groups: [visits, marker], defaults: [] },
      ask(operation, body) {
        if (operation === 'catalog.apply' && body.method.catalog_apply.request.operation.operation === 'rename_project') {
          sent.push(body.method.catalog_apply.request.operation.expected_definition_revision);
        }
        return undefined;
      },
    });
    await page.see('Visits');
    await page.press('More for Visits');
    await page.press('Rename');
    await page.type('Group name', 'Travel');
    visits.definitionRevision = 10;
    marker.name = 'MarkerUpdated';
    page.state.revision++;
    await page.browser.evaluate(`window.dispatchEvent(new Event('blur')); window.dispatchEvent(new Event('focus'));`);
    await page.see('MarkerUpdated');
    assert.doesNotMatch(await page.read(), /was renamed to .* in another window/);
    assert.equal(
      await page.browser.evaluate(`[...document.querySelectorAll('form button[type=submit]')].find(b => b.innerText.trim() === 'Rename')?.disabled`),
      false,
      'Rename must stay enabled when only definitionRevision bumped',
    );
    await page.press('Rename');
    await page.see('Travel');
    assert.deepEqual(sent, [10]);
  }

  // 2. Folder storage move raises definitionRevision (5 -> 6) with same name: no notice, Rename enabled, 1 call with revision 6;
  //    then a real folder rename in another window shows the conflict notice in Storage.tsx.
  {
    const trip = folder(11, 'Trip', 'D:\\work\\trip', { definitionRevision: 5 });
    const sent = [];
    const page = await shellPage(t, {
      path: '/admin/manage/folders',
      state: { folders: [trip], groups: [], defaults: [] },
      ask(operation, body) {
        if (operation === 'catalog.apply' && body.method.catalog_apply.request.operation.operation === 'rename_index') {
          sent.push(body.method.catalog_apply.request.operation.expected_definition_revision);
          trip.definitionRevision = (trip.definitionRevision ?? 5) + 1;
        }
        return undefined;
      },
    });
    await page.see('Trip');
    await page.press('Storage and removal');
    await page.see('Storage and removal');
    await page.type('Folder name', 'TripRenamed');
    // Storage move raises definitionRevision 5 -> 6 without renaming.
    trip.storage = 'E:\\airk\\trip-moved';
    trip.definitionRevision = 6;
    page.state.revision++;
    await page.browser.evaluate(`window.dispatchEvent(new Event('blur')); window.dispatchEvent(new Event('focus'));`);
    await page.see('E:\\airk\\trip-moved');
    assert.doesNotMatch(await page.read(), /was renamed to .* in another window/);
    assert.equal(
      await page.browser.evaluate(`[...document.querySelectorAll('form button[type=submit]')].find(b => b.innerText.trim() === 'Rename')?.disabled`),
      false,
      'Folder Rename must stay enabled after storage move',
    );
    await page.press('Rename');
    await page.see('The folder is now called TripRenamed.');
    assert.deepEqual(sent, [6]);

    // Real folder rename in another window shows the conflict notice and hides it if typed name matches saved name.
    await page.type('Folder name', 'TripDraft');
    trip.name = 'TripOtherWindow';
    trip.definitionRevision = 8;
    page.state.revision++;
    await page.browser.evaluate(`window.dispatchEvent(new Event('blur')); window.dispatchEvent(new Event('focus'));`);
    await page.see('This folder was renamed to TripOtherWindow in another window. Your draft name is TripDraft.');
    assert.equal(
      await page.browser.evaluate(`[...document.querySelectorAll('form button[type=submit]')].find(b => b.innerText.trim() === 'Rename')?.disabled`),
      true,
    );
    await page.type('Folder name', 'TripOtherWindow');
    assert.doesNotMatch(await page.read(), /was renamed to .* in another window/);
  }
});
