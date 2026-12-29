// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import test from 'node:test';
import { browserSkip } from '../../ui/test/browserHarness.mjs';
import { auto, folder, group, rule } from './shellFixture.mjs';
import { shellPage } from './shellPageTest.mjs';

const options = { skip: browserSkip, timeout: 90_000, concurrency: false };
const groupSingle = '1 excluded path is no longer there. If it was renamed or moved, its files may now appear in searches of this group.';
const multiple = '2 excluded paths are no longer there. If they were renamed or moved, their files may now be indexed.';
/** The owner approved this sentence for every folder that AIRK cannot follow. */
const cannotTrack = 'AIRK can’t track this folder if you rename or move it. If you do, exclude its new path.';
const report = paths => ({ total: paths.length, truncated: false, paths });

async function picture(page, screen) {
  const directory = process.env.AIRK_F6_PICTURES;
  if (!directory) return;
  const { browser } = page;
  for (const theme of ['light', 'dark']) {
    await browser.call('Emulation.setDeviceMetricsOverride', { width: 1080, height: 800, deviceScaleFactor: 1, mobile: false });
    await browser.evaluate(`document.documentElement.dataset.theme = '${theme}'; document.fonts.ready.then(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))))`);
    const extra = await browser.evaluate("document.querySelector('main').scrollHeight - document.querySelector('main').clientHeight");
    await browser.call('Emulation.setDeviceMetricsOverride', { width: 1080, height: 800 + Math.max(0, extra), deviceScaleFactor: 1, mobile: false });
    const { cssContentSize } = await browser.call('Page.getLayoutMetrics');
    const clip = { x: 0, y: 0, width: cssContentSize.width, height: cssContentSize.height, scale: 1 };
    const { data } = await browser.call('Page.captureScreenshot', { format: 'png', captureBeyondViewport: true, clip });
    await writeFile(join(directory, `${screen}-${theme}.png`), Buffer.from(data, 'base64'));
  }
}

test('missing exclusions stay quiet in Admin and open the existing reviews', options, async t => {
  const library = folder(11, 'Sample library', 'D:\\examples\\library');
  const cache = rule(library, 'cache', 'exclude');
  const extra = { id: 'src_' + '13'.repeat(16), path: 'D:\\examples\\supplement', alias: 'supplement' };
  library.also = [extra];
  const notes = rule({ ...library, root: extra.id }, 'drafts/notes.txt', 'exclude');
  const build = auto(library, 'cache', 5 * 1024 ** 3, 600);
  library.denies = [build, { rule_id: 'deny_' + '2a'.repeat(16), source_root_id: extra.id, kind: 'exact', path: notes.at.path, reason: 'trim' }];
  library.missingExclusions = report([cache.at, notes.at]);
  const reading = group(32, 'Reading group', [rule(library), cache], { missingExclusions: report([cache.at]) });
  const page = await shellPage(t, { state: { folders: [library], groups: [reading], defaults: [] } });

  await page.see(multiple);
  await page.see('Saved exclusions for the 4.0 GB limit');
  await page.see('supplement: drafts/notes.txt');
  await page.gone('is left out because');
  await page.read();
  await picture(page, 'folders');

  await page.press('Open Exclusions');
  await page.see(multiple);
  await page.see('drafts/notes.txt');
  await page.press('Exclude the new path');
  await page.user.see("document.activeElement?.id === 'exclude-path'");
  await picture(page, 'exclusions');
  await page.press('Remove exclusion for drafts/notes.txt');
  await page.see('Review the removed exclusion');
  await page.press('Cancel');

  await page.visit('/admin/manage/groups');
  await page.see(groupSingle);
  await page.see('Reading group');
  await picture(page, 'groups');
  reading.missingExclusions = { ...report([cache.at]), truncated: true };
  await page.visit('/admin/manage/groups');
  await page.see(`At least ${groupSingle} Showing 1 path.`);
  await page.press('Edit locations');
  await page.see('Locations of Reading group');

  delete library.missingExclusions;
  delete reading.missingExclusions;
  await page.visit('/admin/manage/folders');
  await page.see('cache (5.0 GB, 600 files) is left out');
  await page.gone(multiple);
});

for (const view of ['folders', 'groups']) {
  test(`the ${view} page paints before reading missing exclusions in batches of two`, options, async t => {
    const library = folder(11, 'Sample library', 'D:\\examples\\library');
    const excluded = rule(library, 'cache', 'exclude');
    const groups = view === 'groups' ? Array.from({ length: 20 }, (_, i) => group(20 + i, `Reading group ${i}`,
      [rule(library), excluded], { missingExclusions: report([excluded.at]) })) : [];
    const folders = view === 'folders' ? Array.from({ length: 20 }, (_, i) => {
      const own = folder(20 + i, `Sample folder ${i}`, `D:\\examples\\sample-${i}`);
      const missing = rule(own, 'cache', 'exclude').at;
      own.denies = [{ rule_id: 'deny_' + '2a'.repeat(16), source_root_id: own.root, kind: 'subtree', path: 'cache', reason: 'trim' }];
      own.missingExclusions = report([missing]);
      return own;
    }) : [library];
    let active = 0, peak = 0, passed = 0;
    let resume, firstTwo;
    const release = new Promise(resolve => { resume = resolve; });
    const started = new Promise(resolve => { firstTwo = resolve; });
    t.after(() => resume());
    const page = await shellPage(t, {
      path: `/admin/manage/${view}`, state: { folders, groups, defaults: [] },
      async ask(operation, body) {
        const optional = view === 'folders' ? operation === 'catalog.missing_exclusions'
          : operation === 'catalog.page' && body.catalog_page.request.project_id;
        if (!optional) return undefined;
        active++;
        peak = Math.max(peak, active);
        if (peak === 2) firstTwo();
        await release;
        active--;
        passed++;
        return undefined;
      },
    });
    await started;
    await page.see(view === 'folders' ? 'Sample folder 19' : 'Reading group 19');
    if (view === 'folders') await page.see('Ready');
    assert.equal(active, 2);
    resume();
    await page.user.see("document.querySelectorAll('.cards > li > .notice').length === 20");
    assert.equal(peak, 2);
    assert.equal(passed, 20);
  });
}

const count = found => ({ renamed_total: 0, untracked_total: 0, unplaced_total: 0, truncated: false, ...found });
const once = '1 excluded folder was renamed or moved. It stays out of the index.';
const lost = 'AIRK can’t find the excluded folder keys in the restored or replaced folder Sample library. Updates are paused. If the excluded folder moved, exclude its new path before removing the old exclusion.';

const denied = (id, owner, path, kind = 'subtree', reason = 'trim') => ({ rule_id: 'deny_' + id.repeat(16), source_root_id: owner.root, kind, path, reason });
const again = path => `AIRK reads and indexes ${path} again.`, movedTo = to => `AIRK can index this folder under its new name, ${to}.`;
const folderAgain = path => `AIRK can index files at ${path} again. It can also index folders that moved or changed names while excluded. Some may not be listed here.`;
const stillFolder = path => `The folder exclusion still applies at ${path}.`, stillFile = path => `A file at ${path} stays excluded. Files inside a folder there can be indexed.`;
const agents = 'AI agents can then read it too, unless an exception covers it.';
const sizeAgain = 'If the folder is then over the limit again, the update fails and AIRK leaves out subfolders by itself again. To avoid that, choose something else to leave out instead.';
const byId = id => `document.getElementById('${id}')`, labelOf = (page, id) => page.browser.evaluate(`${byId(id)}.getAttribute('aria-label')`);
/** Opens the review with this control and compares all that it says, its action and which exclusion it removes. */
async function openRemoval(page, control, id, said, action = 'Include and index again') {
  await page.user.press(byId(control + id));
  await page.see('Review the removed exclusion');
  const lines = await page.browser.evaluate(`[...document.querySelectorAll('ul.effects > li')].map(line => line.innerText.replace(/\\s+/g, ' ').trim())`);
  assert.deepEqual(lines, [...said, 'AIRK updates the index right away.']);
  assert.equal(await page.browser.evaluate(`document.querySelector('.review .actions button').innerText`), action);
  assert.deepEqual(page.sent('catalog.source_draft').at(-1).catalog_source_mutation_draft.selection.change, { operation: 'unblock_path', rule_id: id });
}
/** The same, and cancels it. */
async function removal(...review) {
  await openRemoval(...review);
  await review[0].press('Cancel');
  await review[0].gone('Review the removed exclusion');
}
const controls = (page, start) => page.browser.evaluate(`[...document.querySelectorAll('button[id^="${start}"]')].filter(button => button.checkVisibility() && !button.disabled).map(button => button.id.slice(${start.length}))`);

test('a renamed excluded folder is shown with its new path and can be included there', options, async t => {
  const library = folder(11, 'Sample library', 'D:\\examples\\library');
  const place = path => rule(library, path, 'exclude').at;
  library.denies = [denied('2a', library, 'drafts'), denied('2b', library, 'private')];
  library.renamed = count({ renamed_total: 1, folders: [{ from: place('drafts'), to: 'archive/old drafts' }] });
  const page = await shellPage(t, { state: { folders: [library], groups: [], defaults: [] } });
  await page.see(once);
  await page.see('drafts is now archive/old drafts');
  await page.gone('no longer there');
  await page.press('Review exclusions');
  await page.see(once);
  await page.press('Remove the exclusion drafts');
  await page.see(`${folderAgain('drafts')} ${movedTo('archive/old drafts')}`);
  await page.gone(again('drafts'));
  await page.press('Cancel');
  await page.press('Remove the exclusion private');
  await page.see(folderAgain('private'));
  await page.gone(again('private'));
  await page.press('Cancel');
});

test('the review of a removed exclusion names every new place of its folders and no other', options, async t => {
  const library = folder(11, 'Sample library', 'D:\\examples\\library');
  const extra = { id: 'src_' + '13'.repeat(16), path: 'D:\\examples\\supplement', alias: 'supplement' }, other = { ...library, root: extra.id };
  library.also = [extra];
  const place = (path, owner = library) => rule(owner, path, 'exclude').at;
  const [first, second, third, last] = library.denies = [denied('2a', library, 'drafts'), denied('2b', other, 'drafts'), denied('2c', library, 'private'), denied('2d', library, 'cache')];
  // One exclusion can remember several folders, and the reply has an entry for each that moved.
  library.renamed = count({ renamed_total: 4, folders: [
    { from: place('drafts'), to: 'work/<b>drafts</b>\u202e' }, { from: place('drafts', other), to: 'elsewhere/drafts' },
    { from: place('private'), to: 'vault/private' }, { from: place('drafts'), to: 'archive/old drafts' },
  ] });
  const page = await shellPage(t, { state: { folders: [library], groups: [], defaults: [] } });
  await page.press('Review exclusions');
  await page.see('4 excluded folders were renamed or moved. They stay out of the index.');
  await removal(page, 'include-', first.rule_id, [folderAgain('drafts'), movedTo('work/<b>drafts</b><U+202E>'), movedTo('archive/old drafts')]);
  await removal(page, 'include-', second.rule_id, [folderAgain('drafts'), movedTo('elsewhere/drafts')]);
  await removal(page, 'include-', third.rule_id, [folderAgain('private'), movedTo('vault/private')]);
  await removal(page, 'include-', last.rule_id, [folderAgain('cache')]);
  assert.deepEqual(page.sent('catalog.apply'), []);
  assert.equal(library.denies.length, 4);
});

for (const [name, renamed, places] of [
  ['none', undefined, []],
  ['a failed one', 'fails', []],
  ['an empty one', count({}), []],
  ['one without room for a place', count({ renamed_total: 3, truncated: true }), []],
  ['one with a part of the places', count({ renamed_total: 3, truncated: true, folders: ['work/drafts', 'archive/drafts'] }), ['work/drafts', 'archive/drafts']],
]) {
  test(`the review of a removed folder exclusion warns about other places, with this report: ${name}`, options, async t => {
    const library = folder(11, 'Sample library', 'D:\\examples\\library'), own = denied('2a', library, 'drafts'), file = denied('2b', library, 'notes.txt', 'exact');
    const from = rule(library, 'drafts', 'exclude').at, fails = renamed === 'fails';
    library.denies = [own, file];
    if (renamed && !fails) library.renamed = renamed.folders ? { ...renamed, folders: renamed.folders.map(to => ({ from, to })) } : renamed;
    const page = await shellPage(t, { state: { folders: [library], groups: [], defaults: [] },
      ask: operation => fails && operation === 'catalog.missing_exclusions' ? { error: { code: 'internal', class: 'internal', retryable: false }, httpStatus: 500 } : undefined });
    await page.press('Review exclusions');
    if (renamed?.renamed_total) await page.see('At least 3 excluded folders were renamed or moved.');
    await removal(page, 'include-', own.rule_id, [folderAgain('drafts'), ...places.map(movedTo)]);
    await removal(page, 'include-', file.rule_id, [again('notes.txt')]);
  });
}

// A file and a folder can be excluded at one path. Only the folder is followed.
for (const order of ['file first', 'folder first']) {
  const both = (file, own) => order === 'file first' ? [file, own] : [own, file];

  test(`at the same path, only the exclusion of a folder names new places: ${order}`, options, async t => {
    const library = folder(11, 'Sample library', 'D:\\examples\\library', { sharing: { revision: 1, enabled: true, exclusions: [] } }), from = rule(library, 'drafts', 'exclude').at;
    const file = denied('2a', library, 'drafts', 'exact'), own = denied('2b', library, 'drafts');
    library.denies = both(file, own);
    library.renamed = count({ renamed_total: 2, folders: [{ from, to: 'work/drafts' }, { from, to: 'archive/drafts' }] });
    const page = await shellPage(t, { state: { folders: [library], groups: [], defaults: [] } });
    await page.press('Review exclusions');
    await page.see('2 excluded folders were renamed or moved. They stay out of the index.');
    assert.equal(await labelOf(page, 'include-' + file.rule_id), 'Remove file exclusion for drafts');
    assert.equal(await labelOf(page, 'include-' + own.rule_id), 'Remove folder exclusion for drafts');
    await removal(page, 'include-', file.rule_id, [stillFolder('drafts')], 'Remove exclusion');
    await removal(page, 'include-', own.rule_id, [folderAgain('drafts'), movedTo('work/drafts'), movedTo('archive/drafts'), stillFile('drafts'), agents], 'Remove exclusion');
    assert.deepEqual(await controls(page, 'include-'), library.denies.map(rule => rule.rule_id));
    assert.deepEqual(page.sent('catalog.apply'), []);
  });

  test(`at the same path, a missing path offers no guess which exclusion to remove: ${order}`, options, async t => {
    const library = folder(11, 'Sample library', 'D:\\examples\\library'), place = path => rule(library, path, 'exclude').at;
    const file = denied('2a', library, 'drafts', 'exact'), own = denied('2b', library, 'drafts'), single = denied('2c', library, 'cache');
    const fileToo = denied('2d', library, 'build', 'exact'), sized = auto(library, 'build', 5 * 1024 ** 3, 600), alone = auto(library, 'media', 5 * 1024 ** 3, 700);
    library.denies = [...both(file, own), ...both(fileToo, sized), single, alone];
    library.missingExclusions = report(['drafts', 'cache', 'build', 'media'].map(place));
    const page = await shellPage(t, { state: { folders: [library], groups: [], defaults: [] } });
    await page.press('Open Exclusions');
    await page.see('4 excluded paths are no longer there.');
    await page.user.see(byId('remove-missing-' + single.rule_id));
    assert.deepEqual(await controls(page, 'remove-missing-'), [single.rule_id, alone.rule_id]);
    await removal(page, 'remove-missing-', single.rule_id, [folderAgain('cache')]);
    await removal(page, 'remove-missing-', alone.rule_id, [again('media'), sizeAgain]);
    for (const [{ rule_id }, label, ...review] of [
      [file, 'Remove file exclusion for drafts', [stillFolder('drafts')], 'Remove exclusion'],
      [own, 'Remove folder exclusion for drafts', [folderAgain('drafts'), stillFile('drafts')], 'Remove exclusion'],
      [fileToo, 'Remove file exclusion for build', [stillFolder('build')], 'Remove exclusion'],
      [sized, 'Remove folder exclusion for build', [stillFile('build'), sizeAgain], 'Remove exclusion'],
      [single, 'Remove the exclusion cache', [folderAgain('cache')]],
      [alone, 'Remove the exclusion media', [again('media'), sizeAgain]],
    ]) {
      assert.equal(await labelOf(page, 'include-' + rule_id), label);
      await removal(page, 'include-', rule_id, ...review);
    }
    assert.deepEqual((await controls(page, 'include-')).sort(), library.denies.map(rule => rule.rule_id).sort());
    assert.deepEqual(page.sent('catalog.apply'), []);
  });
}

for (const [removed, made] of [['File', 'the person'], ['Folder', 'the person'], ['File', 'AIRK'], ['Folder', 'AIRK']]) {
  test(`at the same path, one exclusion is removed and the other stays: ${removed}, folder excluded by ${made}`, options, async t => {
    const library = folder(11, 'Sample library', 'D:\\examples\\library'), file = denied('2a', library, 'drafts', 'exact');
    const own = made === 'AIRK' ? auto(library, 'drafts', 5 * 1024 ** 3, 600) : denied('2b', library, 'drafts');
    library.denies = [file, own];
    const page = await shellPage(t, { state: { folders: [library], groups: [], defaults: [] } });
    const [gone, stays] = removed === 'File' ? [file, own] : [own, file];
    await page.press('Review exclusions');
    await openRemoval(page, 'include-', gone.rule_id, removed === 'File' ? [stillFolder('drafts')]
      : made === 'AIRK' ? [stillFile('drafts'), sizeAgain] : [folderAgain('drafts'), stillFile('drafts')], 'Remove exclusion');
    await page.type('Type Sample library to confirm', 'Sample library');
    await page.press('Remove exclusion');
    await page.see(`${removed} exclusion removed.`);
    await page.gone('is no longer excluded');
    assert.equal(page.sent('catalog.apply').length, 1);
    assert.deepEqual(library.denies, [stays]);
    await page.user.see(`!${byId('include-' + gone.rule_id)}`);
    assert.equal(await labelOf(page, 'include-' + stays.rule_id), 'Remove the exclusion drafts');
  });
}

test('one path in two source folders, or below another one, is no shared path', options, async t => {
  const library = folder(11, 'Sample library', 'D:\\examples\\library');
  const extra = { id: 'src_' + '13'.repeat(16), path: 'D:\\examples\\supplement', alias: 'supplement' }, other = { ...library, root: extra.id };
  library.also = [extra];
  const [own, file, below] = library.denies = [denied('2a', library, 'drafts'), denied('2b', other, 'drafts', 'exact'), denied('2c', library, 'drafts/notes.txt', 'exact')];
  const page = await shellPage(t, { state: { folders: [library], groups: [], defaults: [] } });
  await page.press('Review exclusions');
  for (const [{ rule_id, path }, said] of [[own, folderAgain('drafts')], [file, again('drafts')], [below, again('drafts/notes.txt')]]) {
    await page.user.see(byId('include-' + rule_id));
    assert.equal(await labelOf(page, 'include-' + rule_id), `Remove the exclusion ${path}`);
    await removal(page, 'include-', rule_id, [said]);
  }
});

test('an exclusion that AIRK made names no new place', options, async t => {
  const library = folder(11, 'Sample library', 'D:\\examples\\library'), place = path => rule(library, path, 'exclude').at;
  // The page does not know the limit of the second one, so it lists it with the exclusions of the person.
  const sized = auto(library, 'build', 5 * 1024 ** 3, 600), unknown = auto(library, 'dist', 5 * 1024 ** 3, 700);
  const shared = auto(library, 'out', 5 * 1024 ** 3, 800), file = denied('2a', library, 'out', 'exact');
  unknown.size.limit = shared.size.limit = 'later';
  library.denies = [sized, unknown, shared, file];
  library.renamed = count({ renamed_total: 2, folders: [{ from: place('build'), to: 'elsewhere' }, { from: place('dist'), to: 'archive/dist' }] });
  const page = await shellPage(t, { state: { folders: [library], groups: [], defaults: [] } });
  await page.press('Review exclusions');
  await page.see('2 excluded folders were renamed or moved. They stay out of the index.');
  await page.see('Everything in it');
  await removal(page, 'include-', unknown.rule_id, [again('dist')]);
  await removal(page, 'include-', sized.rule_id, [again('build'), sizeAgain]);
  await removal(page, 'include-', shared.rule_id, [stillFile('out')], 'Remove exclusion');
  await removal(page, 'include-', file.rule_id, [stillFolder('out')], 'Remove exclusion');
});

test('folders of one name that AIRK left out keep apart which of them shares its path with a file', options, async t => {
  const library = folder(11, 'Sample library', 'D:\\examples\\library', { sharing: { revision: 1, enabled: true, exclusions: [] } });
  const [one, two, file] = library.denies = [auto(library, 'app/build', 5 * 1024 ** 3, 600), auto(library, 'web/build', 5 * 1024 ** 3, 700), denied('2a', library, 'web/build', 'exact')];
  const page = await shellPage(t, { state: { folders: [library], groups: [], defaults: [] } });
  await page.press('Review exclusions');
  await page.press('Show the 2 folders named build');
  await page.user.see(byId('include-' + two.rule_id));
  assert.equal(await labelOf(page, 'include-' + one.rule_id), 'Remove the exclusion app/build');
  assert.equal(await labelOf(page, 'include-' + two.rule_id), 'Remove folder exclusion for web/build');
  assert.equal(await labelOf(page, 'include-' + file.rule_id), 'Remove file exclusion for web/build');
  await removal(page, 'include-', one.rule_id, [again('app/build'), agents, sizeAgain]);
  // The focus goes back to a row that is closed now.
  await page.press('Show the 2 folders named build');
  await removal(page, 'include-', two.rule_id, [stillFile('web/build'), agents, sizeAgain], 'Remove exclusion');
});

test('the review of a removed exclusion shows hidden characters of its path', options, async t => {
  const library = folder(11, 'Sample library', 'D:\\examples\\library'), odd = 'odd\u202e<b>name</b>', shown = 'odd<U+202E><b>name</b>';
  const [own, file, single] = library.denies = [denied('2a', library, odd), denied('2b', library, odd, 'exact'), denied('2c', library, 'file\u202e.txt', 'exact')];
  const page = await shellPage(t, { state: { folders: [library], groups: [], defaults: [] } });
  await page.press('Review exclusions');
  await removal(page, 'include-', own.rule_id, [folderAgain(shown), stillFile(shown)], 'Remove exclusion');
  await removal(page, 'include-', file.rule_id, [stillFolder(shown)], 'Remove exclusion');
  await removal(page, 'include-', single.rule_id, [again('file<U+202E>.txt')]);
  assert.equal(await labelOf(page, 'include-' + own.rule_id), `Remove folder exclusion for ${shown}`);
  assert.equal(await labelOf(page, 'include-' + file.rule_id), `Remove file exclusion for ${shown}`);
});

test('folders that AIRK cannot follow or find each have their own note', options, async t => {
  const library = folder(11, 'Sample library', 'D:\\examples\\library'), place = path => rule(library, path, 'exclude').at;
  library.denies = [{ rule_id: 'deny_' + '2a'.repeat(16), source_root_id: library.root, kind: 'subtree', path: 'keys', reason: 'trim' }];
  library.renamed = count({ renamed_total: 3, folders: [{ from: place('a'), to: 'b' }], untracked_total: 2, untracked: [place('one'), place('two')], unplaced_total: 1, unplaced: [place('keys')], truncated: true });
  const page = await shellPage(t, { state: { folders: [library], groups: [], defaults: [] } });
  await page.see('At least 3 excluded folders were renamed or moved. They stay out of the index. Showing 1 path.');
  await page.see('AIRK can’t track these excluded folders if you rename or move them. Exclude their new paths if you do.');
  await page.see(lost);
  library.renamed = count({ untracked_total: 1, untracked: [place('one')] });
  await page.visit('/admin/manage/folders');
  await page.see('AIRK can’t track this excluded folder if you rename or move it. Exclude its new path if you do.');
  await page.gone('renamed or moved.');
});

test('a paused folder always says why, however many excluded paths are missing', options, async t => {
  const library = folder(11, 'Sample library', 'D:\\examples\\library', { health: 'replaced' }), place = path => rule(library, path, 'exclude').at;
  const advice = 'The folder at this path is not the one you approved. Remove it and add the right one.';
  library.denies = [{ rule_id: 'deny_' + '2a'.repeat(16), source_root_id: library.root, kind: 'subtree', path: 'keys', reason: 'trim' }];
  library.missingExclusions = { total: 130, truncated: true, paths: Array.from({ length: 127 }, (_, n) => place(`gone-${n}`)) };
  library.renamed = count({ unplaced_total: 1, unplaced: [place('keys')] });
  const page = await shellPage(t, { state: { folders: [library], groups: [], defaults: [] } });
  await page.see(lost);
  await page.see('At least 130 excluded paths are no longer there.');
  await page.gone(advice);
  // A reply that has no room for the name takes nothing away.
  library.renamed = count({ unplaced_total: 1, truncated: true });
  await page.visit('/admin/manage/folders');
  await page.see('At least 130 excluded paths are no longer there.');
  await page.see(advice);
  await page.gone('Showing 0 paths.');
});

for (const [tracking, path, sentence] of [
  ['tracked', 'docs', 'If you rename this folder or move it inside Sample library, it stays excluded.'],
  ['not_there', 'docs', 'This folder doesn’t exist yet. AIRK excludes this path and will remember the folder when it first finds it here.'],
  ['no_creation_time', 'docs', cannotTrack],
]) {
  test(`the review of an excluded folder says what a rename means: ${tracking}`, options, async t => {
    const library = folder(11, 'Sample library', 'D:\\examples\\library');
    const page = await shellPage(t, { state: { folders: [library], groups: [], defaults: [], tracking } });
    await page.press('Review exclusions');
    await page.type('Folder or file to exclude', path);
    await page.press('Exclude');
    await page.see('Review the new exclusion');
    await page.see(sentence);
    await page.press('Cancel');
  });
}

for (const [code, message] of [
  ['excluded_folder_changed', 'This folder changed after you opened the review. Nothing changed in AIRK. Choose the folder again.'],
  ['change_review_expired', 'This review is too old, so nothing was changed. Review the change again.'],
]) {
  test(`a refused exclusion says what to do: ${code}`, options, async t => {
    const library = folder(11, 'Sample library', 'D:\\examples\\library');
    const page = await shellPage(t, { state: { folders: [library], groups: [], defaults: [] },
      ask: operation => operation === 'catalog.apply' ? { error: { code, class: 'refused', retryable: false }, httpStatus: 409 } : undefined });
    await page.press('Review exclusions');
    await page.type('Folder or file to exclude', 'docs');
    await page.press('Exclude');
    await page.see('Review the new exclusion');
    await page.type('Type Sample library to confirm', 'Sample library');
    await page.press('Exclude and update the index');
    await page.see(message);
    assert.equal(library.denies.length, 0);
  });
}

/** The lines of a list under review, each with the sentence below it if it has one. */
const lines = (page, selector) => page.browser.evaluate(`[...document.querySelectorAll(${JSON.stringify(selector)})].map(node => node.innerText.replace(/\\s+/g, ' ').trim())`);

test('a review of several folders says which ones AIRK cannot track before anything is sent', options, async t => {
  const library = folder(11, 'Sample library', 'D:\\examples\\library'), extra = { id: 'src_' + '13'.repeat(16), path: 'D:\\examples\\supplement', alias: 'supplement' };
  library.also = [extra];
  library.denies = [auto(library, 'cache', 5 * 1024 ** 3, 600)];
  const at = (source_root_id, path) => ({ index_id: library.id, source_root_id, path }), hidden = 'a\u202eb';
  const state = { folders: [library], groups: [], defaults: [], untracked: [at(extra.id, 'old'), at(library.root, hidden)], spelled: { OLD: 'old' } };
  const page = await shellPage(t, { state });
  await page.press('Review exclusions');
  await page.press('Choose something else than cache/');
  const add = async (path, kind = 'subtree') => {
    await page.browser.evaluate(`(select => { select.value = ${JSON.stringify(kind)}; select.dispatchEvent(new Event('change', { bubbles: true })); })(document.querySelector('.path-form select'))`);
    await page.type('Folder or file to leave out', path);
    await page.press('Add');
  };
  // Windows finds this folder in any spelling.
  await add('D:\\examples\\supplement\\OLD');
  await add('old');
  await add('notes.txt', 'exact');
  await add('later');
  await add(hidden);
  await page.press('Review');
  await page.see('These stay out of the index instead:');
  assert.deepEqual(await lines(page, '.effects .plain:has(.mono) > li:not(:has(li))').then(all => all.filter(line => !line.includes('GB'))),
    [`supplement: old/ ${cannotTrack}`, 'old/', 'notes.txt', 'later/', `a<U+202E>b/ ${cannotTrack}`]);
  assert.equal(page.sent('catalog.apply').length, 0);
  await picture(page, 'untracked-several');

  // A list that names nothing here says nothing, and one folder keeps its own sentence.
  delete state.untracked;
  await page.press('Cancel');
  await page.press('Review');
  await page.see('These stay out of the index instead:');
  await page.gone('AIRK can’t track');
});

test('the review of a new folder says which exclusions AIRK cannot track before it is approved', options, async t => {
  const root = 'D:\\work\\ledger', hidden = 'a\u202eb', state = { folders: [], groups: [], defaults: [] };
  // The source folder of the second one is not under review.
  state.untracked = [{ source: root, path: 'drafts' }, { source: 'D:\\work\\other', path: 'later' }, { source: root, path: hidden }];
  const page = await shellPage(t, { path: '/admin/manage/folders#add', state });
  await page.type('Source folder', root);
  await page.press('Edit exclusions');
  for (const path of ['drafts', 'later', hidden]) {
    await page.type('Folder or file to exclude', path);
    await page.press('Exclude');
  }
  await page.press('Done');
  await page.press('Review folder');
  await page.see('Approve and index');
  const told = () => lines(page, '.summary dd .line');
  assert.deepEqual(await told(), [`drafts/ ${cannotTrack}`, 'later/', `a<U+202E>b/ ${cannotTrack}`]);
  assert.equal(page.sent('catalog.index_setup_apply').length, 0);
  await picture(page, 'untracked-new-folder');

  await page.press('Change');
  await page.press('Edit exclusions');
  for (const path of ['later', hidden]) await page.press(`Remove ${path}`);
  await page.press('Review folder');
  await page.see('Approve and index');
  assert.deepEqual(await told(), [`drafts/ ${cannotTrack}`]);

  delete state.untracked;
  await page.press('Change');
  await page.press('Review folder');
  await page.see('Approve and index');
  assert.deepEqual(await told(), ['drafts/']);
});
