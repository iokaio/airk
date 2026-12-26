// SPDX-License-Identifier: Apache-2.0
// Captures each designed view of AIRK in VS Code from fixture replies, in the
// size of its side bar or editor tab: dark, light and high contrast.
// `node editor-captures.mjs <directory> [scene…]`, after `npm run compile` in
// packages/vscode. The images show the pages without the frame of VS Code.
// They show the design and prove nothing about a real service.
import assert from 'node:assert/strict';
import { mkdir, writeFile } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { answers, changed, everyRead, freshness, ids, never, output, refusal, status } from '../../packages/admin/test/evidenceFixture.mjs';
import { group, payments, rule } from '../../packages/admin/test/shellFixture.mjs';
import { browserHarness } from '../../packages/ui/test/browserHarness.mjs';
import { administration, control, editorPage, investigation, SET_UP } from '../../packages/vscode/src/test/editorPage.mjs';
import { inLedger, keeping, leftOut, logs, looked, oversized, SIZES_FOUND } from './admin-captures.mjs';
import { adminSteps } from './admin-steps.mjs';
import { field, workbenchSteps } from './workbench-steps.mjs';

const BAR = { width: 240, height: 640 }, TAB = { width: 842, height: 640 }, SIDE = { width: 450, height: 640 }, NARROW = { width: 300, height: 640 };
const THEMES = ['dark', 'light', 'contrast'];
const LOCATIONS = { program: 'C:\\Users\\Public\\airk\\program', data: 'C:\\Users\\Public\\airk\\data', state: 'C:\\Users\\Public\\airk\\state', cache: 'C:\\Users\\Public\\airk\\cache', logs: 'C:\\Users\\Public\\airk\\logs' };
const review = (action, more = {}) => ({ state: 'reviewed', action, packageVersion: '1.9.201', locations: LOCATIONS, installed: null, damage: null, blockers: [], needsAcknowledgement: false, summary: '', ...more });
const pair = version => ({ version, program: LOCATIONS.program, service: `${LOCATIONS.program}\\airksvc.exe`, cli: `${LOCATIONS.program}\\airk.exe`, shortcut: { name: 'rk', path: 'C:\\Users\\Public\\airk\\bin\\rk.exe' } });
/** A window whose service is not there. */
const away = (kind, sentence, setup, more = {}) => ({ service: { kind, sentence, starting: false, ...more }, setup: { ...SET_UP, installed: undefined, bundled: { version: '1.9.201', signed: true }, sentence, ...setup } });
const missing = step => away('not_installed', 'AIRK is not installed on this computer.', { offer: 'install', step });
const reviewed = (action, more) => ({ kind: 'reviewed', id: 'r1', review: review(action, more), changed: false });
const setupScene = (name, study, view, words, run) => ({ name, study, page: 'admin', size: TAB, options: { path: '/admin/setup', view }, async run(s) { await s.f.says(words); await run?.(s); } });
const grouped = () => { const state = payments(), [exporter, specs] = state.folders; state.groups.push(group(66, 'Payouts', [rule(exporter, 'src', 'subtree'), rule(exporter, 'src/legacy', 'exclude'), rule(specs, 'Payments', 'subtree')])); return administration(state); };
const workbench = (name, study, run, options = {}, size = SIDE) => ({ name, study, page: 'workbench', size, options, run });
const find = async ({ w }) => { await w.choose('Payments'); await w.find('settlement date'); };
const map = async ({ w }) => { await w.choose('Payments'); await w.map('settlement_date'); };

// One page holds four results, so that a next page is there.
/** The end of what is open: the actions of a view that is taller than its frame. */
const end = f => f.user.see(`(() => { const last = [...(document.querySelector('dialog[open]') ?? document.querySelector('main') ?? document).querySelectorAll('button')].filter(node => node.checkVisibility()).at(-1); last?.scrollIntoView({ block: 'end' }); return last !== undefined; })()`);
const approve = async ({ a }) => { await a.see('Approve a folder'); await a.type('Source folder', 'D:\\work\\ledger'); await a.press('Edit exclusions'); await a.type('Folder or file to exclude', 'private-notes'); await a.press('Exclude'); await a.press('Done'); };
const FOUR = { per_page_find: 4, per_page_map: 4, shell: 'powershell' };

/** `study` names the drawing in docs/drastically-simplify. An empty one has no drawing. */
export const SCENES = [
  { name: 'folders', study: 'admin-dark', page: 'folders', size: BAR, run: ({ f }) => f.user.see(`document.querySelectorAll('.dot.good').length === 2`) },
  { name: 'folders-first', study: 'admin-empty', page: 'folders', size: BAR, options: { state: administration({ folders: [], groups: [], defaults: [] }) }, run: ({ f }) => f.says('AIRK searches only the folders that you approve') },
  { name: 'folders-stopped', study: 'stopped', page: 'folders', size: BAR, options: { view: away('stopped', 'The AIRK service is stopped.', { offer: 'start' }) }, run: ({ f }) => f.says('Start service') },
  { name: 'folders-setup', study: 'install', page: 'folders', size: BAR, options: { view: missing({ kind: 'idle' }) }, run: ({ f }) => f.says('Set up AIRK') },
  { name: 'admin', study: 'admin', page: 'admin', size: TAB, run: ({ f }) => f.says('The index matches the saved files') },
  { name: 'groups', study: 'admin-groups', page: 'admin', size: TAB, options: { path: '/admin/manage/groups', state: grouped() }, run: ({ f }) => f.says('Payouts') },
  { name: 'approve', study: 'approve', page: 'admin', size: TAB, options: { path: '/admin/manage/folders#add' }, run: approve },
  { name: 'approve-end', study: 'approve', page: 'admin', size: TAB, options: { path: '/admin/manage/folders#add' }, async run(s) { await approve(s); await end(s.f); } },
  { name: 'approve-size', study: '', page: 'admin', size: { width: 842, height: 900 }, options: { path: '/admin/manage/folders#add', exchange: operation => operation === 'catalog.index_setup_measure' ? SIZES_FOUND.over.answer() : undefined },
    async run({ a }) { await a.reviewFolder({ path: 'D:\\work\\ledger' }); await a.see(SIZES_FOUND.over.see); } },
  { name: 'exclusions-left-out', study: '', page: 'admin', size: TAB, options: { path: '/admin/manage/folders', state: administration(oversized()) }, run: ({ a }) => leftOut(a) },
  { name: 'approve-generated', study: '', page: 'admin', size: { width: 842, height: 980 }, options: { path: '/admin/manage/folders#add', exchange: looked }, run: ({ a }) => logs(a) },
  { name: 'exclusions-generated', study: '', page: 'admin', size: { width: 842, height: 980 }, options: { path: '/admin/manage/folders', state: administration(keeping()) }, run: ({ a }) => inLedger(a) },
  { name: 'diagnostics', study: 'diagnostics', page: 'admin', size: TAB, options: { path: '/admin/manage/diagnostics' }, run: ({ f }) => f.says('The index matches the saved files') },
  { name: 'appearance', study: 'appearance', page: 'admin', size: TAB, async run({ f }) { await f.says('The index matches'); await f.user.press(control('Appearance: Follow editor')); await f.says('High contrast takes priority'); } },
  { name: 'admin-narrow', study: '', page: 'admin', size: { width: 420, height: 640 }, run: ({ f }) => f.says('The index matches the saved files') },
  { name: 'help', study: '', page: 'admin', size: TAB, options: { path: '/admin/help' }, run: ({ f }) => f.says('Common questions') },
  setupScene('install', 'install', missing(reviewed('install')), 'Choose shortcut', s => s.f.user.press(control('View setup details'))),
  setupScene('install-end', 'install', missing(reviewed('install')), 'Choose shortcut', async s => { await s.f.user.press(control('View setup details')); await end(s.f); }),
  setupScene('shortcut', 'shortcut', missing(reviewed('install')), 'Choose shortcut', async s => { await s.f.user.press(control('Choose shortcut')); await s.f.says('Choose a command shortcut'); }),
  setupScene('setup-reuse', 'reuse', { setup: { ...SET_UP, bundled: { version: '1.9.201', signed: true } } }, 'Use your existing installation'),
  setupScene('setup-repair', 'repair', away('unverified', 'The installed AIRK could not be verified (digest).', { offer: 'repair', step: reviewed('repair', { installed: pair('1.9.201'), damage: 'airk.exe' }) }), 'Setup found a problem'),
  setupScene('setup-upgrade-offer', 'upgrade', away('incompatible', 'AIRK 1.9.200 does not work with this extension 1.9.201.', { offer: 'upgrade', installed: { version: '1.9.200', program: LOCATIONS.program }, step: { kind: 'idle' } }), 'Review upgrade'),
  setupScene('setup-upgrade', 'upgrade', away('incompatible', 'AIRK 1.9.200 does not work with this extension 1.9.201.', { offer: 'upgrade', step: reviewed('upgrade', { installed: pair('1.9.200') }) }), 'Update the service and CLI'),
  setupScene('setup-replace', 'migration', away('incompatible', 'AIRK 1.9.12 does not work with this extension 1.9.201.', { offer: 'upgrade', step: reviewed('replace', { installed: { ...pair('1.9.12'), shortcut: null }, needsAcknowledgement: true, summary: 'Setup removes AIRK 1.9.12 and its indexes.\nYour source files stay as they are.' }) }), 'I understand'),
  setupScene('setup-continue', 'repair', missing(reviewed('resume')), 'Continue setup'),
  setupScene('setup-interrupted', '', away('not_installed', 'AIRK is not installed on this computer.', { offer: 'install', step: { kind: 'failed', next: 'check', message: 'The result of AIRK setup is not known. Check again to see what is installed.', folder: 'C:\\Users\\Public\\airk-installer-4f2' } }), 'is not known'),
  setupScene('setup-stopped', 'stopped', away('stopped', 'The AIRK service is stopped.', { offer: 'start', installed: { version: '1.9.201', program: LOCATIONS.program } }), 'Start the local service'),
  setupScene('setup-newer', '', away('incompatible', 'AIRK 1.10.0 is newer than this extension 1.9.201 can use. Update the extension.', { offer: 'update_extension', installed: { version: '1.10.0', program: LOCATIONS.program } }), 'never replaces a newer service'),
  setupScene('setup-unavailable', '', away('not_installed', 'AIRK is not installed on this computer.', { offer: 'install', bundle: 'absent', bundled: undefined, unavailable: 'This development build has no AIRK setup.', step: { kind: 'idle' } }), 'cannot set up AIRK here'),
  setupScene('setup-done', '', { setup: { ...SET_UP, bundled: { version: '1.9.201', signed: true }, step: { kind: 'done', result: { state: 'complete', action: 'install', packageVersion: '1.9.201', locations: LOCATIONS, installed: pair('1.9.201') } } } }, 'AIRK is ready'),
  workbench('workbench-first', '', ({ f }) => f.says('Start with one folder or a saved group')),
  workbench('overview', 'workbench-overview', async ({ w }) => { await w.choose('Payments'); await w.settled(); await w.see('Start here'); }),
  workbench('locations', 'locations', async ({ w }) => { await w.choose('Work'); await w.settled(); await w.where(); await w.press('Open apps'); await w.press('Open specs'); await w.press('Open Payments');
    await w.place('payments-api', 'repository'); await w.place('payments-api-old', 'exclude'); await w.place('Payments', 'subtree'); await w.place('Drafts', 'exclude'); }),
  workbench('find', '', find),
  workbench('finding', '', async ({ f, w }) => { await w.choose('Payments'); await w.tab('Find'); await f.user.type(field('What to find'), 'settlement date'); await f.user.key('Enter'); await w.see('Cancel search'); }, { exchange: answers('search', () => never()) }),
  workbench('no-matches', '', async ({ w }) => { await w.choose('Payments'); await w.find('settlement dtae'); await w.see('No matches'); }, { exchange: answers('search', body => output(body, { results: [], total: { kind: 'exact', count: 0 } })) }),
  workbench('filter', 'filter', async s => { await find(s); await s.w.press('Filter'); await s.w.see('Filter results'); }),
  workbench('filter-end', 'filter', async s => { await find(s); await s.w.press('Filter'); await s.w.see('Filter results'); await end(s.f); }),
  workbench('map', 'workbench', map),
  workbench('map-from-editor', 'workbench', async ({ f, w }) => { await f.says('Choose where to search');
    f.page.post({ type: 'open', request: { kind: 'source', source: { path: 'D:\\work\\exporter\\src\\csv.rs', name: 'csv.rs', line: 87, symbol: 'settlement_date', unsaved: true } } });
    await w.settled(); await w.see('unsaved changes'); }),
  workbench('evidence', 'evidence', async s => { await map(s); await s.w.open('Requirement'); await s.w.see('Payouts'); }),
  workbench('citations', 'citations', async s => { await map(s); await s.f.user.press(`document.querySelector('[data-focus="citations"]')`); await s.w.see('Only the text above is copied'); }),
  workbench('narrow', 'narrow', map, {}, NARROW),
  workbench('refreshing', 'refreshing', async s => { await map(s); await s.w.press('Refresh'); await s.w.see('Refreshing'); }, { exchange: operation => operation === 'jobs.get' ? never() : undefined }),
  workbench('unknown', 'unknown', async s => { await map(s); await s.w.see('Freshness unknown'); }, { exchange: everyRead(freshness('unknown', { reason: 'watch_gap' })) }),
  workbench('partial', 'partial', async s => { await find(s); await s.w.see('Importer has no index yet'); }, { exchange: (operation, body) => operation === 'evidence.read' ? changed(body, { ...status(['exporter', 'specs']), selection: status(['exporter', 'specs', 'importer']).selection, coverage: 'partial', coverage_gaps: [{ reason: 'member_unavailable', index_id: ids.importer, cause: 'not_indexed' }] }) : undefined }),
  workbench('expired', 'expired', async s => { await find(s); await s.w.more(); await s.w.see('Load current results'); }, { preferences: FOUR, exchange: answers('search', body => body.continuation ? refusal('stale_continuation') : undefined) }),
  workbench('access-ended', '', async s => { await find(s); await s.w.more(); await s.w.see('no longer available'); }, { preferences: FOUR, exchange: answers('search', body => body.continuation ? refusal('scoped_read_unavailable') : undefined) }),
  workbench('service-away', 'stopped', async s => { await find(s); s.f.change(away('stopped', 'The AIRK service is stopped.', { offer: 'start' })); await s.f.says('may be out of date'); }),
];

async function main([directory, ...wanted]) {
  assert.ok(directory, 'Name a directory for the captures');
  const output = resolve(directory), scenes = SCENES.filter(scene => wanted.length === 0 || wanted.includes(scene.name)), failed = [];
  assert.ok(scenes.length, 'No such scene');
  await mkdir(output, { recursive: true });
  // A few browsers share the work.
  const waiting = [...scenes];
  await Promise.all(Array.from({ length: Math.min(4, scenes.length) }, async () => {
    const browser = await browserHarness();
    try {
      for (let scene; (scene = waiting.shift());) {
        const f = await editorPage(browser, scene.page, { ...scene.options, size: scene.size, scale: 2 });
        try {
          try { await scene.run({ f, w: workbenchSteps(f.user, browser), a: adminSteps(f.user) }); } catch (error) { failed.push(`${scene.name}: ${error.message.slice(0, 700)}`); }
          assert.deepEqual(await f.errors(), [], scene.name);
          for (const theme of THEMES) {
            await f.theme(theme);
            await browser.evaluate(`document.fonts.ready.then(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))))`);
            const { data } = await browser.call('Page.captureScreenshot', { format: 'png' });
            await writeFile(join(output, `${scene.name}-${theme}.png`), Buffer.from(data, 'base64'));
          }
        } finally { await f.close(); }
      }
    } finally { await browser.close(); }
  }));
  if (failed.length) { console.error(failed.join('\n\n')); process.exitCode = 1; }
  else console.log(`${scenes.length} scenes, ${scenes.length * THEMES.length} captures in ${output}`);
}
if (process.argv[1] && import.meta.url.endsWith('/' + process.argv[1].replace(/\\/g, '/').split('/').pop())) await main(process.argv.slice(2));
