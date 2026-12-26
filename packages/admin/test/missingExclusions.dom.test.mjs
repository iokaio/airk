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
