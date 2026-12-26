// SPDX-License-Identifier: Apache-2.0
// Reproduction and regression tests for 1.10.3 F7 batch 1 (#20 and #18 without new reply fields).
// Every fixture reply and expected string is written by hand.
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserSkip } from '../../ui/test/browserHarness.mjs';
import { at, ids } from './evidenceFixture.mjs';
import { folder } from './shellFixture.mjs';
import { shellPage } from './shellPageTest.mjs';
import { workbenchPage } from './workbenchPageTest.mjs';

const options = { skip: browserSkip, timeout: 90_000, concurrency: false };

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

test('#20 Copy location shows normal Windows and UNC paths without \\\\?\\ while keeping Volume paths whole', options, async t => {
  const volumeRoot = '\\\\?\\Volume{01234567-89ab-cdef-0123-456789abcdef}\\importer';
  const page = await workbenchPage(t, {
    exchange: (operation, body) => {
      if (operation !== 'catalog.page' || body.catalog_page?.request?.kind !== 'sources') return undefined;
      const index = body.catalog_page.request.index_id;
      const byIndex = {
        [ids.exporter]: '\\\\?\\D:\\work\\exporter',
        [ids.specs]: '\\\\?\\unc\\fileserver\\share\\payments',
        [ids.importer]: volumeRoot,
      };
      const canonical_path = byIndex[index];
      if (!canonical_path) return undefined;
      const rootId = index === ids.exporter ? at('exporter', '').source_root_id
        : index === ids.specs ? at('specs', '').source_root_id
        : at('importer', '').source_root_id;
      return {
        status: 'catalog_page',
        page: {
          namespace: '07'.repeat(16),
          revision: 41,
          items: [{ kind: 'source', value: { id: rootId, index_id: index, canonical_path, owner: true, enabled: true, aliases: [] } }],
          continuation: null,
        },
        capabilities: {},
      };
    },
  });
  await page.choose('Payments');
  await page.find('settlement date');
  // 1. Drive path: \\?\D:\work\exporter -> D:\work\exporter\src\csv.rs:87
  await page.open('csv.rs');
  await page.press('Copy location');
  await page.user.see('window.copied.length === 1');
  assert.equal((await page.copied())[0], 'D:\\work\\exporter\\src\\csv.rs:87');

  // 2. Network UNC path with lowercase \\?\unc\: -> \\fileserver\share\payments\Payments.xlsx (Payouts!D18)
  await page.open('Payments.xlsx');
  await page.press('Copy location');
  await page.user.see('window.copied.length === 2');
  assert.equal((await page.copied())[1], '\\\\fileserver\\share\\payments\\Payments.xlsx (Payouts!D18)');

  // 3. Volume GUID path stays whole (from Map change, where importer's tests/payout.rs appears):
  await page.map('settlement_date');
  await page.open('payout.rs');
  await page.press('Copy location');
  await page.user.see('window.copied.length === 3');
  assert.equal((await page.copied())[2], `${volumeRoot}\\tests\\payout.rs:31`);
});

test('#18 Admin Folders names omitted non-UTF-8 text and extensionless files with UTF-8 advice, omits it for PDF/images, and Add folder review is honest', options, async t => {
  const alpha = folder(11, 'Alpha', 'D:\\work\\alpha', { files: 1, leftOut: 2 });
  const notes = folder(22, 'Notes', 'D:\\work\\notes', { files: 2, leftOut: 1 });
  const scans = folder(33, 'Scans', 'D:\\work\\scans', { files: 3, leftOut: 2 });
  const page = await shellPage(t, {
    path: '/admin/manage/folders',
    state: { folders: [alpha, notes, scans], groups: [], defaults: [] },
    ask: (operation, body) => {
      if (operation === 'indexes.status') {
        if (body.index_id === alpha.id) {
          return {
            result: {
              structuredContent: {
                schema: 'airk.index.status/3',
                index_state: 'available',
                files: 1,
                publication: { token: `airk-r1:${'0e'.repeat(16)}:7:${'11ab71e2'.padEnd(64, '0')}` },
                freshness: { state: 'current', checked_unix_ms: Date.now() - 10_000 },
                omissions: {
                  files: 2,
                  formats: [
                    { extension: 'txt', files: 2, paths: ['ansi.txt', 'utf16.txt'] },
                  ],
                },
              },
            },
          };
        }
        if (body.index_id === notes.id) {
          return {
            result: {
              structuredContent: {
                schema: 'airk.index.status/3',
                index_state: 'available',
                files: 2,
                publication: { token: `airk-r1:${'0e'.repeat(16)}:7:${'22ab71e2'.padEnd(64, '0')}` },
                freshness: { state: 'current', checked_unix_ms: Date.now() - 10_000 },
                omissions: {
                  files: 1,
                  formats: [
                    { extension: '', files: 1, paths: ['README'] },
                  ],
                },
              },
            },
          };
        }
        if (body.index_id === scans.id) {
          return {
            result: {
              structuredContent: {
                schema: 'airk.index.status/3',
                index_state: 'available',
                files: 3,
                publication: { token: `airk-r1:${'0e'.repeat(16)}:7:${'33ab71e2'.padEnd(64, '0')}` },
                freshness: { state: 'current', checked_unix_ms: Date.now() - 10_000 },
                omissions: {
                  files: 2,
                  formats: [
                    { extension: 'pdf', files: 1, paths: ['manual.pdf'] },
                    { extension: 'png', files: 1, paths: ['logo.png'] },
                  ],
                },
              },
            },
          };
        }
      }
      if (operation === 'catalog.index_setup_draft') {
        const { selection } = body.catalog_index_setup_draft;
        return {
          status: 'catalog_index_setup_draft',
          likely_omitted: { state: 'complete', files: 0, formats: [] },
          draft: {
            preview_digest: '0d'.repeat(32),
            request: {
              name: selection.name,
              registration: { root: `\\\\?\\${selection.primary_root}`, data_root: selection.data_root, collection: selection.collection },
              setup_watch: selection.setup_watch,
            },
          },
        };
      }
      return undefined;
    },
  });

  // 1. First card (Alpha) is open by default: names ansi.txt and utf16.txt, gives UTF-8 advice, does not claim .txt is unsupported.
  await page.see('Alpha');
  await openLeftOut(page, 'Alpha');
  await page.see('ansi.txt');
  const alphaCard = await page.browser.evaluate(`
    [...document.querySelectorAll('.cards > li.card')].find(el => el.innerText.includes('Alpha')).innerText
  `);
  assert.ok(alphaCard.includes('utf16.txt'), `expected utf16.txt in Alpha card:\n${alphaCard}`);
  assert.match(alphaCard, /save .*UTF-8/i, `expected UTF-8 advice for .txt omissions:\n${alphaCard}`);
  assert.doesNotMatch(alphaCard, /cannot read as text/i, `must not read as if AIRK does not support .txt:\n${alphaCard}`);

  // 2. Expand Notes (single file without extension): UTF-8 advice starts with "If this is a text file".
  await page.browser.evaluate(`document.querySelector('button[aria-label="Actions for Notes"]').click()`);
  await openLeftOut(page, 'Notes');
  await page.see('README');
  const notesCard = await page.browser.evaluate(`
    [...document.querySelectorAll('.cards > li.card')].find(el => el.innerText.includes('Notes')).innerText
  `);
  assert.ok(notesCard.includes('If this is a text file, save it as UTF-8'), `expected 'If this is a text file' advice in Notes card:\n${notesCard}`);

  // 3. Expand Scans (only .pdf and .png): names manual.pdf and logo.png and MUST NOT advise saving as UTF-8.
  await page.browser.evaluate(`document.querySelector('button[aria-label="Actions for Scans"]').click()`);
  await openLeftOut(page, 'Scans');
  await page.see('manual.pdf');
  const scansCard = await page.browser.evaluate(`
    [...document.querySelectorAll('.cards > li.card')].find(el => el.innerText.includes('Scans')).innerText
  `);
  assert.ok(scansCard.includes('logo.png'), `expected logo.png in Scans card:\n${scansCard}`);
  assert.doesNotMatch(scansCard, /UTF-8/i, `must not advise saving PDF/PNG as UTF-8:\n${scansCard}`);

  // 4. Add folder review with 0 likely_omitted must say "None found by name. AIRK checks the contents while it indexes."
  await page.press('Add folder');
  await page.see('Approve a folder');
  await page.type('Source folder', 'D:\\work\\fresh');
  await page.type('Name', 'Fresh');
  await page.press('Review folder');
  await page.see('Review Fresh');
  const reviewText = await page.read();
  assert.doesNotMatch(reviewText, /Probably none/i, `Add folder review must not promise Probably none:\n${reviewText}`);
  assert.ok(reviewText.includes('None found by name. AIRK checks the contents while it indexes.'),
    `expected exact Add folder preview sentence:\n${reviewText}`);
});

test('#20 Diagnostics Storage shows normal Windows and UNC paths without \\\\?\\ while keeping Volume paths whole', options, async t => {
  const volumeLogs = '\\\\?\\Volume{01234567-89ab-cdef-0123-456789abcdef}\\airk\\logs';
  const page = await shellPage(t, {
    path: '/admin/manage/diagnostics',
    state: { folders: [], groups: [], defaults: [] },
    ask: (operation) => {
      if (operation === 'storage.inventory') {
        return {
          status: 'storage_inventory',
          inventory: {
            locations: [
              { kind: 'program', path: '\\\\?\\C:\\Program Files\\AIRK', bytes: 1024, files: 10, complete: true },
              { kind: 'data', path: '\\\\?\\unc\\fileserver\\share\\airk-data', bytes: 2048, files: 20, complete: true },
              { kind: 'logs', path: volumeLogs, bytes: 512, files: 2, complete: true },
            ],
          },
        };
      }
      return undefined;
    },
  });
  await page.press('Show what AIRK stores');
  await page.see('C:\\Program Files\\AIRK');
  const text = await page.read();
  assert.ok(text.includes('C:\\Program Files\\AIRK'), `expected normal drive path in Diagnostics Storage:\n${text}`);
  assert.ok(text.includes('\\\\fileserver\\share\\airk-data'), `expected normal UNC path in Diagnostics Storage:\n${text}`);
  assert.ok(text.includes(volumeLogs), `expected Volume GUID path to stay whole in Diagnostics Storage:\n${text}`);
  assert.ok(!text.includes('\\\\?\\C:\\'), `must not show \\\\?\\C:\\ in Diagnostics Storage:\n${text}`);
  assert.ok(!text.includes('\\\\?\\unc\\'), `must not show \\\\?\\unc\\ in Diagnostics Storage:\n${text}`);
});
