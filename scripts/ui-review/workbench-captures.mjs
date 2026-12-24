// SPDX-License-Identifier: Apache-2.0
// Captures each designed Workbench view from fixture replies: wide and narrow,
// light and dark. `node workbench-captures.mjs <empty directory> [scene…]`
// These images show the design. They prove nothing about a real service.
import assert from 'node:assert/strict';
import { readdir, writeFile } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { answers, evidenceFixture, everyRead, freshness, freshStorage, never, output, payoutsGroup, paymentsGroup, refusal, without } from '../../packages/admin/test/evidenceFixture.mjs';
import { person } from '../../packages/admin/test/person.mjs';
import { browserHarness, closeFixtureServer } from '../../packages/ui/test/browserHarness.mjs';
import { workbenchSteps } from './workbench-steps.mjs';

const SIZES = [['wide', 1080, 720], ['narrow', 390, 844]], THEMES = ['light', 'dark'];
const find = async s => { await s.choose('Payments'); await s.find('settlement date'); };
const map = async s => { await s.choose('Payments'); await s.map('settlement_date'); };
const spreadsheets = async (s, user) => {
  await find(s);
  await s.press('Filter');
  await user.choose(`document.querySelector('.ev-types select')`, 'only');
  await user.type(`document.querySelector('[aria-label="Only these file types"]')`, '.xlsx');
  await s.press('Apply filters');
  await s.settled();
};

/** The Payouts group with one filter, as the drawing has it. */
const payouts = async (s, user) => {
  await s.choose('Payouts');
  await s.find('PAY-1047');
  await user.choose(`document.querySelector('[data-focus="sort"]')`, 'code_first');
  await s.settled();
  await s.press('Filter');
  await user.type(`document.querySelector('[aria-label="File types to exclude"]')`, '.md');
  await s.press('Apply filters');
  await s.settled();
  await s.see('Edit group');
};
const PAYOUTS = { groups: [paymentsGroup, payoutsGroup] };
/** Find with every match listed. */
const all = async s => { await find(s); await s.more(); await s.see('All results listed'); };
const lost = code => ({ exchange: answers('read', () => refusal(code)) });

/** `study` names the drawing in docs/drastically-simplify. An empty one has no drawing. */
export const SCENES = [
  { name: 'first-visit', study: '', run: async (s, user) => { await user.see(`document.querySelector('.ev-message')`); await s.see('Choose where to search'); } },
  { name: 'no-folder', study: '', options: { folders: [], groups: [] }, run: s => s.see('Add your first folder') },
  { name: 'overview', study: 'browser-overview', run: async s => { await s.choose('Payments'); await s.settled(); await s.see('Start here'); } },
  { name: 'overview-changes', study: 'browser-changes', options: { exchange: everyRead(freshness('changes_detected', { changes: 3 })) }, run: async s => { await s.choose('Payments'); await s.see('3 changes detected'); } },
  { name: 'overview-not-served', study: '', options: { exchange: answers('overview', () => ({ httpStatus: 400, error: { code: 'admin_malformed_request', class: 'invalid', retryable: false } })) },
    run: async s => { await s.choose('Payments'); await s.see('Overview is not yet available'); } },
  { name: 'briefing', study: 'console-brief', run: async s => { await s.choose('Payments'); await s.settled(); await s.press('Copy briefing'); await s.see('Project briefing'); } },
  { name: 'locations', study: 'browser-locations', run: async (s, user) => {
    await s.choose('Work'); await s.settled(); await s.where(); await s.press('Open apps'); await s.press('Open specs'); await s.press('Open Payments');
    await s.place('payments-api', 'repository'); await s.place('payments-api-old', 'exclude'); await s.place('Payments', 'subtree'); await s.place('Drafts', 'exclude');
    await user.check(`document.querySelector('[data-focus="save-as"]')`); await user.type(`document.querySelector('[data-focus="group-name"]')`, 'Payouts'); } },
  // The top of the page, with its title, the base and the filter. In one column the scene above has scrolled past it.
  { name: 'locations-top', study: 'browser-locations', run: async (s, user) => {
    await s.choose('Work'); await s.settled(); await s.where(); await s.press('Open apps'); await s.place('payments-api', 'repository');
    await user.see(`(document.querySelector('.ev').scrollTop = 0, document.querySelector('#ev-where-title').checkVisibility())`); } },
  { name: 'find', study: '', run: async (s, user, wide) => { await find(s); if (wide) await user.see(`document.querySelector('.ev-code')`); } },
  { name: 'find-spreadsheets', study: 'browser-find', run: async (s, user, wide) => { await spreadsheets(s, user); if (wide) await user.see(`document.querySelector('.ev-sheet')`); } },
  { name: 'saved-group', study: 'browser-payouts', options: PAYOUTS, run: async (s, user, wide) => { await payouts(s, user); if (wide) await user.see(`document.querySelector('.ev-code')`); } },
  { name: 'review-refresh', study: '', options: PAYOUTS, run: async (s, user) => { await payouts(s, user); await s.press('Review refresh'); await s.see('A refresh updates the whole folder.'); } },
  { name: 'filter', study: 'filter', run: async s => { await find(s); await s.press('Filter'); await s.see('Filter results'); } },
  { name: 'categories', study: 'categories', run: async (s, user) => { await find(s); await user.choose(`document.querySelector('[data-focus="sort"]')`, 'category'); await s.settled(); await user.see(`document.querySelector('.ev-group')`); } },
  { name: 'loading', study: 'loading', options: { exchange: answers('search', never) }, run: async (s, user) => { await s.choose('Payments'); await s.tab('Find'); await user.type(`document.querySelector('[data-focus="query"]')`, 'settlement date'); await user.key('Enter'); await s.see('Cancel search'); } },
  { name: 'partial', study: 'partial', options: { exchange: (operation, body) => operation === 'evidence.read' ? without('importer', body, { cause: 'not_indexed' }, [{ reason: 'time_budget' }]) : undefined },
    run: async s => { await find(s); await s.see('Importer has no index yet'); } },
  { name: 'empty', study: 'empty-results', options: { exchange: answers('search', body => output(body, { results: [], total: { kind: 'exact', count: 0 } }, { continuation: undefined })) },
    run: async s => { await find(s); await s.see('No matches'); } },
  { name: 'expired', study: 'expired', options: { exchange: answers('search', body => body.continuation ? refusal('stale_continuation') : undefined) },
    run: async s => { await find(s); await s.more(); await s.see('Load current results'); } },
  { name: 'access-ended', study: '', options: { exchange: answers('search', body => body.continuation ? refusal('scoped_read_unavailable') : undefined) },
    run: async s => { await find(s); await s.more(); await s.see('no longer available'); } },
  { name: 'freshness-unknown', study: 'unknown', options: { exchange: everyRead(freshness('unknown', { reason: 'watch_gap' })) }, run: async s => { await map(s); await s.see('Freshness unknown'); } },
  { name: 'refreshing', study: 'refreshing', options: { exchange: operation => operation === 'jobs.get' ? never() : undefined }, run: async s => { await map(s); await s.press('Refresh'); await s.see('Refreshing'); } },
  { name: 'service-away', study: 'stopped', options: { exchange: answers('read', body => body.operation.input.path === 'Payments.xlsx' ? { drop: true } : undefined) },
    run: async s => { await map(s); await s.open('Requirement'); await s.see('Last check'); } },
  { name: 'side-bar', study: '', sizes: [['240', 240, 640], ['300', 300, 640]], themes: [...THEMES, 'contrast'], run: map },
  { name: 'service-stopped', study: 'stopped', options: { exchange: answers('search', () => ({ drop: true })) }, run: async s => { await find(s); await s.see('The service did not answer'); } },
  { name: 'map', study: 'browser-workbench', run: async (s, user, wide) => { await map(s); if (wide) await user.see(`document.querySelector('.ev-code')`); } },
  { name: 'worksheet', study: 'browser-sheet', run: async s => { await map(s); await s.open('Requirement'); await s.see('Payouts'); } },
  { name: 'document', study: 'document', run: async s => { await all(s); await s.open('export.docx'); await s.see('Export rules'); } },
  { name: 'document-changed', study: 'document', options: lost('stale'), run: async s => { await all(s); await s.open('export.docx'); await s.see('Saved file changed'); } },
  { name: 'slide', study: 'slide', run: async s => { await all(s); await s.open('Payout review.pptx'); await s.see('Field definitions'); } },
  { name: 'slide-unavailable', study: 'slide', options: lost('source_missing'), run: async s => { await all(s); await s.open('Payout review.pptx'); await s.see('Original unavailable'); } },
  { name: 'citations', study: 'citations', run: async (s, user) => { await map(s); await user.press(`document.querySelector('[data-focus="citations"]')`); await s.see('Only the text above is copied'); } },
  { name: 'citations-copied', study: 'copied', run: async (s, user) => { await map(s); await user.press(`document.querySelector('[data-focus="citations"]')`); await s.press('Copy Markdown'); await s.see('to the clipboard'); } },
  { name: 'command', study: 'console', run: async s => { await find(s); await s.press('Copy CLI command'); await s.see('airk search'); } },
  { name: 'details', study: '', run: async s => { await find(s); await s.press('Details'); await s.see('About this answer'); } },
];

async function main([directory, ...wanted]) {
  assert.ok(directory, 'Name an empty directory for the captures');
  const output = resolve(directory), scenes = SCENES.filter(scene => wanted.length === 0 || wanted.includes(scene.name));
  if (wanted.length === 0) assert.deepEqual(await readdir(output), [], 'The directory for the captures must be empty');
  assert.ok(scenes.length, 'No such scene');
  const browser = await browserHarness(), failed = [];
  try {
    for (const scene of scenes) {
      for (const [size, width, height] of scene.sizes ?? SIZES) {
        // Each size starts with a fresh service, so nothing is remembered from the other one.
        const fixture = await evidenceFixture(scene.options);
        // The drawings show four results on a page, and a clipboard of the page itself so that a capture never touches the user's own.
        const { identifier } = await browser.call('Page.addScriptToEvaluateOnNewDocument', { source: `${freshStorage()}
          if (!localStorage.getItem('airk-workbench-preferences')) localStorage.setItem('airk-workbench-preferences', '{"per_page_find":4}');
          Object.defineProperty(navigator, 'clipboard', { value: { writeText: async () => {} } });` });
        try {
          await browser.call('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false });
          await browser.call('Page.navigate', { url: fixture.url });
          const user = person(browser);
          try { await scene.run(workbenchSteps(user, browser), user, size === 'wide'); } catch (error) { failed.push(`${scene.name} ${size}: ${error.message.slice(0, 900)}`); }
          for (const theme of scene.themes ?? THEMES) {
            await browser.call('Emulation.setEmulatedMedia', { features: [{ name: 'forced-colors', value: theme === 'contrast' ? 'active' : 'none' }] });
            await browser.evaluate(`document.documentElement.dataset.theme = ${JSON.stringify(theme === 'contrast' ? 'dark' : theme)}; document.fonts.ready.then(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))))`);
            const { data } = await browser.call('Page.captureScreenshot', { format: 'png' });
            await writeFile(join(output, `${scene.name}-${size}-${theme}.png`), Buffer.from(data, 'base64'));
          }
        } finally { await browser.call('Page.removeScriptToEvaluateOnNewDocument', { identifier }); await closeFixtureServer(fixture.server); }
      }
    }
  } finally { await browser.close(); }
  if (failed.length) { console.error(failed.join('\n\n')); process.exitCode = 1; }
  else console.log(`${scenes.length} scenes, ${scenes.reduce((sum, scene) => sum + (scene.sizes ?? SIZES).length * (scene.themes ?? THEMES).length, 0)} captures in ${output}`);
}
if (process.argv[1] && import.meta.url.endsWith('/' + process.argv[1].replace(/\\/g, '/').split('/').pop())) await main(process.argv.slice(2));
