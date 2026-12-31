// SPDX-License-Identifier: Apache-2.0
// End-to-end browser DOM tests (and optional light/dark screenshot capture) for
// 1.10.3 F7 batch 3 (#21 skipped links, #23 Map change renamed imports, and
// combined omissions rendering for #18/#19/#21).
// Every fixture reply and expected string is written by hand.
import assert from 'node:assert/strict';
import { mkdir } from 'node:fs/promises';
import path from 'node:path';
import test from 'node:test';
import { browserSkip } from '../../ui/test/browserHarness.mjs';
import { at, changed, ids } from './evidenceFixture.mjs';
import { folder } from './shellFixture.mjs';
import { shellPage } from './shellPageTest.mjs';
import { workbenchPage } from './workbenchPageTest.mjs';

const options = { skip: browserSkip, timeout: 90_000, concurrency: false };
const SHOTS_DIR = process.env.AIRK_BATCH3_SHOTS || '';

async function maybeShoot(browser, name) {
  if (!SHOTS_DIR) return;
  await mkdir(SHOTS_DIR, { recursive: true });
  const { writeFile } = await import('node:fs/promises');
  for (const theme of ['light', 'dark']) {
    await browser.call('Emulation.setEmulatedMedia', {
      features: [{ name: 'prefers-color-scheme', value: theme }],
    });
    await browser.evaluate(`document.documentElement.dataset.theme = ${JSON.stringify(theme)}; new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)))`);
    const { data } = await browser.call('Page.captureScreenshot', { format: 'png' });
    await writeFile(path.join(SHOTS_DIR, `${name}-${theme}.png`), Buffer.from(data, 'base64'));
  }
  await browser.call('Emulation.setEmulatedMedia', { features: [] });
  await browser.evaluate(`delete document.documentElement.dataset.theme`);
}

// The lists of what is left out are closed until the reader opens them.
async function openLeftOut(page, folder) {
  await page.browser.evaluate(`(async () => {
    const until = Date.now() + 10000;
    for (;;) {
      const card = [...document.querySelectorAll('.cards > li.card')].find(el => el.querySelector('h3')?.innerText.startsWith('${folder}'));
      const lists = [...(card?.querySelectorAll('.card-omissions details') ?? [])];
      if (lists.length > 0) return lists.forEach(list => { if (!list.open) list.querySelector('summary').click(); });
      if (Date.now() > until) throw new Error('no list of left-out files for ${folder}');
      await new Promise(done => setTimeout(done, 25));
    }
  })()`);
}

test('A warning about what is left out stays in view without a list to open', options, async t => {
  const project = folder(22, 'Ledger', 'D:\\work\\ledger', { files: 7 });
  const page = await shellPage(t, {
    path: '/admin/manage/folders',
    state: { folders: [project], groups: [], defaults: [] },
    ask: (operation, body) => operation !== 'indexes.status' || body.index_id !== project.id ? undefined : {
      result: { structuredContent: {
        schema: 'airk.index.status/3', index_state: 'available', files: 7,
        publication: { token: `airk-r1:${'0e'.repeat(16)}:11:${'22ab90c1'.padEnd(64, '0')}` },
        freshness: { describes: 'folder', state: 'current', checked_unix_ms: Date.now() - 4_000, last_reconciled_unix_ms: Date.now() - 4_000 },
        omissions: { files: 0, formats: [], withheld_folders: ['private/locked'] },
      } },
    },
  });
  await page.see('private/locked');
  assert.equal(await page.browser.evaluate(`document.querySelectorAll('.card-omissions details').length`), 0);
});

test('#21/#18 Admin Folders shows skipped links beside omitted formats and in-use files', options, async t => {
  const project = folder(21, 'Payments', 'D:\\work\\payments', { files: 42, leftOut: 2 });
  const page = await shellPage(t, {
    path: '/admin/manage/folders',
    state: { folders: [project], groups: [], defaults: [] },
    ask: (operation, body) => {
      if (operation === 'indexes.status' && body.index_id === project.id) {
        return {
          result: {
            structuredContent: {
              schema: 'airk.index.status/3',
              index_state: 'available',
              files: 42,
              publication: { token: `airk-r1:${'0e'.repeat(16)}:11:${'21ab90c1'.padEnd(64, '0')}` },
              freshness: {
                describes: 'folder',
                state: 'current',
                checked_unix_ms: Date.now() - 4_000,
                last_reconciled_unix_ms: Date.now() - 4_000,
              },
              omissions: {
                files: 2,
                formats: [
                  { extension: 'txt', files: 1, paths: ['notes-utf16.txt'] },
                  { extension: 'pdf', files: 1, paths: ['spec.pdf'] },
                ],
                skipped_links: {
                  total: 10,
                  directories: 7,
                  files: 3,
                  paths: ['vendor/shared-lib', 'docs/api-link'],
                  truncated: true,
                },
              },
            },
          },
        };
      }
      return undefined;
    },
  });

  await page.see('Payments');
  await page.see('Skipped links');
  const closed = await page.browser.evaluate(`document.querySelector('.cards > li.card .card-omissions').innerText`);
  assert.ok(closed.includes('10 links were skipped'), `the closed row must keep its summary:\n${closed}`);
  assert.ok(closed.includes('Left out of the index'), `the closed row must keep its heading:\n${closed}`);
  for (const name of ['vendor/shared-lib', 'notes-utf16.txt']) assert.ok(!closed.includes(name), `${name} must be hidden until the list is opened:\n${closed}`);
  await maybeShoot(page.browser, 'admin-folders-left-out-closed');
  await openLeftOut(page, 'Payments');
  await page.see('vendor/shared-lib');
  const card = await page.browser.evaluate(`
    [...document.querySelectorAll('.cards > li.card')].find(el => el.innerText.includes('Payments')).innerText
  `);
  assert.ok(card.includes('10 links skipped'), `expected skipped link fact:\n${card}`);
  assert.ok(card.includes('Skipped links'), `expected Skipped links heading:\n${card}`);
  assert.ok(
    card.includes('AIRK does not follow links. 10 links were skipped: 7 to folders, 3 to files.'),
    `expected skipped links summary:\n${card}`,
  );
  assert.ok(card.includes('vendor/shared-lib'), `expected vendor/shared-lib:\n${card}`);
  assert.ok(card.includes('docs/api-link'), `expected docs/api-link:\n${card}`);
  assert.ok(
    card.includes('More links were skipped than this list shows.'),
    `expected truncation note:\n${card}`,
  );
  assert.ok(
    card.includes('Links to files that are indexed here anyway do not affect searches.'),
    `expected same-folder links note:\n${card}`,
  );
  assert.ok(card.includes('notes-utf16.txt'), `expected omitted UTF-16 file:\n${card}`);
  assert.ok(
    card.includes('If these are text files, save them as UTF-8 and refresh so AIRK can index them.'),
    `expected plural UTF-8 tip under 2 files:\n${card}`,
  );

  await maybeShoot(page.browser, 'admin-folders-skipped-links');
});

test('#21 Add Folder review shows skipped links in likely left out', options, async t => {
  const page = await shellPage(t, {
    path: '/admin/manage/folders',
    state: { folders: [], groups: [], defaults: [] },
    ask: (operation, body) => {
      if (operation === 'catalog.index_setup_draft') {
        const { selection } = body.catalog_index_setup_draft;
        return {
          status: 'catalog_index_setup_draft',
          likely_omitted: {
            state: 'complete',
            files: 0,
            formats: [],
            skipped_links: 3,
          },
          draft: {
            preview_digest: 'aa'.repeat(32),
            request: {
              name: selection.name,
              registration: {
                root: selection.primary_root,
                data_root: selection.data_root,
                collection: selection.collection,
              },
              setup_watch: selection.setup_watch,
            },
          },
        };
      }
      return undefined;
    },
  });

  await page.press('Add folder');
  await page.see('Approve a folder');
  await page.type('Source folder', 'D:\\work\\monorepo');
  await page.type('Name', 'Monorepo');
  await page.press('Review folder');
  await page.see('Review Monorepo');
  await page.see('AIRK does not follow links and will skip 3 of them.');
  const body = await page.read();
  assert.ok(
    body.includes('None found by name. AIRK checks the contents while it indexes. AIRK does not follow links and will skip 3 of them.'),
    `expected skipped links preview text:\n${body}`,
  );

  await maybeShoot(page.browser, 'admin-add-folder-skipped-links');
});

test('#23 Workbench Map change shows renamed import note, At least total, and coverage gap', options, async t => {
  const page = await workbenchPage(t, {
    exchange: (operation, body) => {
      if (operation === 'evidence.read' && body.operation.op === 'map') {
        const res = changed(body, {
          coverage: 'partial',
          coverage_gaps: [
            { reason: 'renamed_import', index_id: ids.exporter },
          ],
        });
        if (!res.reply) return res;
        const out = res.reply.result.output;
        res.reply.result.output = {
          ...out,
          total: { kind: 'at_least', count: out.relationships.length },
          missing: [
            {
              gap: 'no_supporting_evidence',
              evidence: 'renamed_import',
              check: 'read_source',
              renamed_import: {
                at: at('exporter', 'src/use1.py'),
                line: 1,
              },
            },
          ],
        };
        return res;
      }
      return undefined;
    },
  });

  await page.choose('Payments');
  await page.map('settlement_date');
  await page.see('imports this name, or may import it, under another name');
  await page.see('csv.rs');
  const mapText = await page.browser.evaluate('document.body.innerText');
  assert.ok(
    mapText.includes('At least'),
    `expected At least total on Map change:\n${mapText}`,
  );
  assert.ok(
    mapText.includes('A file imports this name, or may import it, under another name or with a require call. AIRK does not follow those uses. See Exporter:src/use1.py, line 1.'),
    `expected renamed_import missing note with folder and site:\n${mapText}`,
  );
  assert.ok(
    mapText.includes('Partly searched'),
    `expected Partly searched coverage badge:\n${mapText}`,
  );

  await maybeShoot(page.browser, 'workbench-map-renamed-import');
});

test('#21 Workbench Find and Details show skipped links coverage gap', options, async t => {
  const page = await workbenchPage(t, {
    exchange: (operation, body) => {
      if (operation === 'evidence.read') {
        return changed(body, {
          coverage: 'partial',
          coverage_gaps: [
            { reason: 'skipped_links', index_id: ids.specs, links: 4, directories: 2 },
          ],
        });
      }
      return undefined;
    },
  });

  await page.choose('Specs');
  await page.find('settlement');
  await page.see('Partly searched');
  await page.open('Payments.xlsx');
  await page.see('AIRK does not follow links.');
  const body = await page.browser.evaluate('document.body.innerText');
  assert.ok(
    body.includes('AIRK does not follow links. 4 links in Specs were skipped, 2 of them to folders.'),
    `expected skipped_links coverage gap text:\n${body}`,
  );

  await maybeShoot(page.browser, 'workbench-find-skipped-links');
});
