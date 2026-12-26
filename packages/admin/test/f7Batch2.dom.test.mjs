// SPDX-License-Identifier: Apache-2.0
// End-to-end browser DOM tests (and optional light/dark screenshot capture) for
// 1.10.3 F7 batch 2 (#19: files held in use by another program).
// Every fixture reply and expected string is written by hand.
import assert from 'node:assert/strict';
import { mkdir } from 'node:fs/promises';
import path from 'node:path';
import test from 'node:test';
import { browserSkip } from '../../ui/test/browserHarness.mjs';
import { changed, ids } from './evidenceFixture.mjs';
import { folder } from './shellFixture.mjs';
import { shellPage } from './shellPageTest.mjs';
import { workbenchPage } from './workbenchPageTest.mjs';

const options = { skip: browserSkip, timeout: 90_000, concurrency: false };
const SHOTS_DIR = process.env.AIRK_BATCH2_SHOTS || '';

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

test('#19 Admin Folders shows Partial badge, in-use file count, held file names, and automatic retry note', options, async t => {
  const reports = folder(11, 'Finance', 'D:\\work\\finance', { files: 14, leftOut: 0 });
  const page = await shellPage(t, {
    path: '/admin/manage/folders',
    state: { folders: [reports], groups: [], defaults: [] },
    ask: (operation, body) => {
      if (operation === 'indexes.status' && body.index_id === reports.id) {
        return {
          result: {
            structuredContent: {
              schema: 'airk.index.status/3',
              index_state: 'available',
              files: 14,
              publication: { token: `airk-r1:${'0e'.repeat(16)}:9:${'19ab71e2'.padEnd(64, '0')}` },
              freshness: {
                describes: 'folder',
                state: 'unknown',
                reason: 'files_in_use',
                checked_unix_ms: Date.now() - 8_000,
                last_reconciled_unix_ms: Date.now() - 8_000,
              },
              omissions: {
                files: 0,
                formats: [],
                in_use_files: {
                  total: 2,
                  stale: 1,
                  missing: 1,
                  files: [
                    { path: 'Q4-budget.xlsx', stale: true },
                    { path: 'draft-memo.docx', stale: false },
                  ],
                },
              },
            },
          },
        };
      }
      return undefined;
    },
  });

  await page.see('Finance');
  await page.see('Q4-budget.xlsx');
  const card = await page.browser.evaluate(`
    [...document.querySelectorAll('.cards > li.card')].find(el => el.innerText.includes('Finance')).innerText
  `);
  assert.ok(card.includes('Partial'), `expected Partial pill (never unqualified Ready):\n${card}`);
  assert.ok(!/\bReady\b/.test(card), `must not show Ready while files are in use:\n${card}`);
  assert.ok(card.includes('2 files in use'), `expected 2 files in use fact:\n${card}`);
  assert.ok(card.includes('Files in use by another program'), `expected in-use section heading:\n${card}`);
  assert.ok(card.includes('Q4-budget.xlsx'), `expected Q4-budget.xlsx:\n${card}`);
  assert.ok(card.includes('draft-memo.docx'), `expected draft-memo.docx:\n${card}`);
  assert.ok(card.includes('AIRK will retry automatically.'), `expected retry note:\n${card}`);

  await maybeShoot(page.browser, 'admin-folders-in-use');
});

test('#19 Workbench Find, Preview, and Details show file-in-use staleness and coverage gap', options, async t => {
  const page = await workbenchPage(t, {
    exchange: (operation, body) => {
      if (operation === 'evidence.read') {
        const res = changed(body, {
          coverage: 'partial',
          coverage_gaps: [
            { reason: 'files_in_use', index_id: ids.specs, files: 2, stale_files: 1 },
          ],
          index_freshness: 'unknown',
          folders: [{
            index_id: ids.specs,
            describes: 'folder',
            state: 'unknown',
            reason: 'files_in_use',
            checked_unix_ms: Date.now() - 5_000,
            last_reconciled_unix_ms: Date.now() - 5_000,
          }],
        });
        if (!res.reply) return res;
        const out = res.reply.result.output;
        if (body.operation.op === 'search') {
          res.reply.result.output = {
            ...out,
            results: out.results.map(r => (r.at.path === 'Payments.xlsx' ? { ...r, staleness: 'file_in_use' } : r)),
            verification: out.verification.map(v => (
              v.at.path === 'Payments.xlsx' ? { ...v, check: 'file_in_use' } : v
            )),
          };
        } else if (body.operation.op === 'read') {
          res.reply.result.output = { ...out, staleness: 'file_in_use' };
        }
        return res;
      }
      return undefined;
    },
  });

  await page.choose('Specs');
  await page.find('settlement');
  await page.see('Payments.xlsx');
  const resultsText = await page.browser.evaluate('document.body.innerText');
  assert.ok(
    resultsText.includes('File in use; indexed content may be out of date'),
    `expected file-in-use staleness note on Find hit:\n${resultsText}`,
  );
  assert.ok(resultsText.includes('Partly searched'), `expected Partly searched header:\n${resultsText}`);
  await maybeShoot(page.browser, 'workbench-find-in-use');

  // Open Preview for the held workbook: returns kept content with "May be out of date" pill and banner!
  await page.open('Payments.xlsx');
  await page.see('May be out of date');
  const previewText = await page.browser.evaluate('document.body.innerText');
  assert.ok(
    previewText.includes('This file is in use by another program. This is the earlier indexed text and may be out of date.'),
    `expected file-in-use preview notice:\n${previewText}`,
  );
  assert.ok(
    previewText.includes('2 files in Specs are in use by another program (1 file with kept earlier content that may be out of date).'),
    `expected FilesInUse gap in preview:\n${previewText}`,
  );
  await maybeShoot(page.browser, 'workbench-preview-in-use');

  // Open Details to inspect coverage gaps and folder freshness reason.
  await page.press('Details');
  await page.see('some files are in use by another program');
  await maybeShoot(page.browser, 'workbench-details-in-use');
});
