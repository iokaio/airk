// SPDX-License-Identifier: Apache-2.0
// Captures each designed view of the header, Admin and Help from fixture
// replies: wide and narrow, light and dark, in full height.
// `node admin-captures.mjs <empty directory> [scene…]`
// These images show the design. They prove nothing about a real service.
import assert from 'node:assert/strict';
import { readdir, writeFile } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { person } from '../../packages/admin/test/person.mjs';
import { auto, folder, generated, group, payments, rule, shellFixture, written } from '../../packages/admin/test/shellFixture.mjs';
import { edited, everything, foreign, installed, older, skillsAnswer } from '../../packages/admin/test/skillsFixture.mjs';
import { browserHarness } from '../../packages/ui/test/browserHarness.mjs';
import { adminSteps, named } from './admin-steps.mjs';

const SIZES = [['wide', 1080, 720], ['narrow', 390, 844]], THEMES = ['light', 'dark'];
const none = () => ({ folders: [], groups: [], defaults: [] });
const troubled = () => {
  const state = payments();
  state.folders.push(folder(66, 'Archive', 'E:\\archive', { health: 'missing' }), folder(77, 'Ledger', 'D:\\work\\ledger', { health: 'damaged' }), folder(88, 'Drafts', 'D:\\work\\drafts', { health: 'paused' }));
  return state;
};
const removed = () => { const state = payments(); state.folders.push(folder(99, 'Old exporter', 'D:\\work\\exporter-2024', { removed: 'retained' })); return state; };
const grouped = () => {
  const work = folder(66, 'Work', 'D:\\work', { files: 3121 });
  return { folders: [work], groups: [group(66, 'Payouts', [rule(work, 'apps/payments-api', 'repository'), rule(work, 'specs/Payments', 'subtree'), rule(work, 'specs/Payments/Drafts', 'exclude')])], defaults: [] };
};
const saved = () => {
  const state = payments(), [exporter, specs] = state.folders;
  state.groups = [group(55, 'Payments', [rule(exporter, '', 'repository'), rule(specs, 'Payments'), rule(specs, 'Payments/Drafts', 'exclude')])];
  return state;
};

const AGENTS = '/admin/manage/agents', kept = () => ({ 'airk-navigate': older, 'airk-map-change': installed, 'airk-review': edited, 'airk-pr': foreign });
const withSkills = rows => () => ({ ...payments(), skills: { 'C:\\Users\\Public\\.agents\\skills': rows() } });

const GIB = 1024 ** 3, MIB = 1024 ** 2, limits = { source_bytes: 4 * GIB, files: 100_000 };
const sizeOf = size_check => ({ status: 'catalog_index_setup_measured', request_digest: '0c'.repeat(32), size_check });
const part = (path, source_bytes, files) => ({ source: 'D:\\work\\ledger', path, source_bytes, files });
const parts = [part('testdata', 5_100_000_000, 88_000), part('assets', 220 * MIB, 3120), part('docs', 96 * MIB, 2204), part('src', 41 * MIB, 2580)];
const run = at => `testdata/run-${String(at + 1).padStart(2, '0')}/logs`, RUNS = 28;
const several = [...Array.from({ length: RUNS }, (_, at) => part(run(at), (150 - at) * MIB, 990 - at)), part('testdata', 5_100_000_000, 88_000), ...parts.slice(1)];
/** What AIRK left out by itself, next to an exclusion of the person, and a folder that it cannot help. */
export const oversized = () => {
  const state = payments(), own = folder(66, 'Ledger', 'D:\\work\\ledger', { files: 61_042, sharing: { revision: 3, enabled: true, exclusions: [] } });
  own.denies = [{ rule_id: 'rule_' + '41'.repeat(32), source_root_id: own.root, kind: 'exact', path: 'private-notes.txt', reason: 'trim' },
    ...Array.from({ length: RUNS }, (_, at) => auto(own, run(at), (150 - at) * MIB, 990 - at)), auto(own, 'media/raw', 210 * MIB, 14)];
  state.folders = [own, folder(77, 'Photos', 'D:\\work\\photos', { health: 'oversized' }), ...state.folders];
  return state;
};
const change = size_check => operation => operation === 'catalog.policy_measure' ? { status: 'catalog_policy_measured', request_digest: '0c'.repeat(32), size_check } : undefined;
const fitsNow = change({ state: 'fits', limits, measured: { source_bytes: 3_865_470_566, files: 70_214 } });
const stillOver = change({ state: 'over', limits, measured: { source_bytes: 4_724_464_026, files: 84_100 }, suggested: [parts[1]].map(own => ({ ...own, source_bytes: 700 * MIB })), fits_after: true, largest: [{ ...parts[1], source_bytes: 700 * MIB }, ...parts.slice(2)] });
export const leftOut = async s => { await s.press('Choose what to leave out', 'Ledger'); await s.see('AIRK left out these subfolders by itself'); };
const instead = async s => { await leftOut(s); await s.press(`Choose something else than logs/ in ${RUNS} subfolders of testdata`); await s.type('Folder or file to leave out', 'testdata/archive'); await s.press('Add'); await s.see('testdata/archive/'); };
/** Each state of the size in the review of a new folder. The measurement of `measuring` and `stopped` never ends. */
export const SIZES_FOUND = {
  measuring: { answer: () => new Promise(() => {}), see: 'Measuring this folder…' },
  stopped: { answer: () => new Promise(() => {}), see: 'You stopped the measurement' },
  fits: { answer: () => sizeOf({ state: 'fits', limits, measured: { source_bytes: 361 * MIB, files: 8101 } }), see: 'At most 361 MB' },
  over: { answer: () => sizeOf({ state: 'over', limits, measured: { source_bytes: 5_474_341_632, files: 95_904 }, suggested: [parts[0]], fits_after: true, largest: parts }), see: 'This is within these limits.' },
  several: { answer: () => sizeOf({ state: 'over', limits, measured: { source_bytes: 5_474_341_632, files: 95_904 }, suggested: several.slice(0, RUNS), fits_after: true, largest: several.slice(RUNS) }), see: `in ${RUNS} subfolders of testdata` },
  'not-enough': { answer: () => sizeOf({ state: 'over', limits, measured: { source_bytes: 9 * GIB, files: 9204 }, suggested: [], fits_after: false, largest: parts.slice(1) }), see: 'is not enough' },
  incomplete: { answer: () => sizeOf({ state: 'incomplete', limits, measured: { source_bytes: 6_500_000_000, files: 108_000 }, largest: parts }), see: 'did not finish measuring in time' },
  uncounted: { answer: () => sizeOf({ state: 'incomplete', limits }), see: 'did not finish measuring in time' },
  unavailable: { answer: () => sizeOf({ state: 'unavailable' }), see: 'could not measure this folder' },
};

// Files that a program wrote by itself, in a new folder and in folders that are indexed.
const LOGS = { parent: 'runs', name: 'logs' }, CALLS = { path: 'exports/calls' }, ENV = { path: '.venv/Lib/site-packages' };
const programs = (owner, ...more) => [written(owner, LOGS, 84, 41_200, 2_900 * MIB), written(owner, ENV, 1, 6_120, 310 * MIB, { reason: 'python_packages' }), written(owner, CALLS, 1, 940, 12 * MIB), ...more];
const fitting = { state: 'fits', limits, measured: { source_bytes: 361 * MIB, files: 8101 } };
/** The measurement finds these files, less what the person keeps by then. */
export const looked = (operation, body) => {
  if (operation !== 'catalog.index_setup_measure') return undefined;
  const choice = body.method.catalog_index_setup_measure.draft.request.generated_files, root = 'src_' + '77'.repeat(16);
  const kept = (choice?.kept ?? []).map(({ place }) => ({ root, place })), keeps = place => kept.some(own => JSON.stringify(own.place) === JSON.stringify(place));
  return { ...sizeOf(fitting), generated_files: choice?.on === false ? { rule: 1, state: 'off', kept } : generated('on', programs({ root }).filter(own => !keeps(own.place)), { kept }) };
};
export const logs = async s => { await s.reviewFolder({ path: 'D:\\work\\ledger' }); await s.see('AIRK leaves out 48,260 files'); }, KEEP_LOGS = 'Keep in the index: logs/ in 84 subfolders of runs';
/** `Ledger` leaves them out, and `Reports` comes from an earlier version. */
const withPrograms = (more = {}) => () => {
  const state = payments(), own = folder(66, 'Ledger', 'D:\\work\\ledger', { files: 8101 }), old = folder(77, 'Reports', 'D:\\work\\reports', { files: 12_400 });
  own.generated = generated('on', programs(own));
  old.generated = generated('suggested', [written(old, { parent: 'nightly', name: 'output' }, 31, 9_300, 640 * MIB)]);
  Object.assign(own, more);
  state.folders = [own, old, ...state.folders];
  return state;
};
export const keeping = () => {
  const state = withPrograms()(), [own] = state.folders;
  own.choice = { rule: 1, on: true, kept: [{ root: own.root, ...CALLS }] };
  own.generated = generated('on', programs(own).slice(0, 2), { kept: [{ root: own.root, place: CALLS }] });
  own.denies = [auto(own, 'runs/a/logs', 90 * MIB, 700), auto(own, 'runs/b/logs', 70 * MIB, 610)];
  return state;
};
const turned = (on, pending = false) => () => {
  const state = withPrograms()(), [own] = state.folders;
  own.choice = { rule: 1, on, kept: [{ root: own.root, ...CALLS }] };
  own.generated = { rule: 1, state: on ? 'on' : 'off', kept: [{ root: own.root, place: CALLS }], ...(pending ? { pending } : {}) };
  return state;
};
const found = (size_check, left) => operation => operation === 'catalog.policy_measure' ? { status: 'catalog_policy_measured', request_digest: '0c'.repeat(32), size_check, generated_files: left } : undefined;
const own66 = { root: 'src_' + '66'.repeat(16) }; export const inLedger = async s => { await s.row('Ledger', 'Review exclusions'); await s.see('Generated files'); };
const tooLarge = { state: 'over', limits, measured: { source_bytes: 4_724_464_026, files: 84_100 }, suggested: [{ ...parts[1], source_bytes: 700 * MIB }], fits_after: true, largest: [{ ...parts[1], source_bytes: 700 * MIB }, ...parts.slice(2)] };

/** `study` names the drawing in docs/drastically-simplify. An empty one has no drawing. */
export const SCENES = [
  { name: 'first-folder', study: 'admin-empty', state: none, path: '/admin/', run: s => s.see('Add your first folder') },
  { name: 'folders', study: 'admin', run: s => s.see('The index matches the saved files') },
  { name: 'folders-repair', study: 'diagnostics', state: troubled, run: s => s.see('The index is damaged') },
  { name: 'add-folder', study: 'approve', path: '/admin/manage/folders#add', run: async s => {
    await s.see('Approve a folder'); await s.type('Source folder', 'D:\\work\\ledger'); await s.press('Edit exclusions'); await s.type('Folder or file to exclude', 'private-notes'); await s.press('Exclude'); await s.press('Done'); } },
  { name: 'add-folder-review', study: 'approve', path: '/admin/manage/folders#add', run: s => s.reviewFolder({ path: 'D:\\work\\ledger' }) },
  ...Object.entries(SIZES_FOUND).map(([name, { answer, see }]) => ({ name: `add-folder-size-${name}`, study: '', path: '/admin/manage/folders#add',
    exchange: operation => operation === 'catalog.index_setup_measure' ? answer() : undefined,
    run: async s => { await s.reviewFolder({ path: 'D:\\work\\ledger' }); if (name === 'stopped') await s.press('Stop measuring'); await s.see(see); } })),
  { name: 'sharing', study: 'browser-access', run: async s => { await s.row('Exporter', 'Manage exceptions'); await s.see('private-notes'); } },
  { name: 'sharing-review', study: 'browser-access', run: async s => { await s.row('Specs', 'Change'); await s.press('Specs is available to AI agents'); await s.press('Review changes'); await s.see('Save sharing'); } },
  { name: 'exclusions', study: 'excluded', run: async s => { await s.row('Exporter', 'Review exclusions'); await s.see('Nothing is excluded here'); } },
  { name: 'folders-left-out', study: '', state: oversized, run: s => s.see('left out because the folder is over the 4.0 GB limit') },
  { name: 'exclusions-left-out', study: '', state: oversized, run: leftOut },
  { name: 'exclusions-left-out-open', study: '', state: oversized, run: async s => { await leftOut(s); await s.press(`Show the ${RUNS} folders named logs`); await s.see('Leave out all of testdata'); } },
  { name: 'exclusions-replace', study: '', state: oversized, run: instead },
  { name: 'exclusions-replace-review', study: '', state: oversized, exchange: fitsNow, run: async s => { await instead(s); await s.press('Review'); await s.see('At most 3.6 GB'); } },
  { name: 'exclusions-replace-over', study: '', state: oversized, exchange: stillOver, run: async s => { await instead(s); await s.press('Review'); await s.see('This folder is then still too large'); } },
  { name: 'exclusions-remove-left-out', study: '', state: oversized, exchange: stillOver, run: async s => { await leftOut(s); await s.press('Remove the exclusion media/raw'); await s.see('After that update AIRK leaves out by itself'); } },
  { name: 'add-folder-generated', study: '', path: '/admin/manage/folders#add', exchange: looked, run: logs },
  { name: 'add-folder-generated-kept', study: '', path: '/admin/manage/folders#add', exchange: looked, run: async s => { await logs(s); await s.press(KEEP_LOGS); await s.see('You keep these in the index:'); } },
  { name: 'add-folder-generated-all', study: '', path: '/admin/manage/folders#add', exchange: looked, run: async s => { await logs(s); await s.press('Index them all'); await s.see('together with all other files'); } },
  { name: 'add-folder-generated-unknown', study: '', path: '/admin/manage/folders#add', exchange: operation => operation === 'catalog.index_setup_measure' ? sizeOf({ state: 'incomplete', limits }) : undefined, run: async s => { await s.reviewFolder({ path: 'D:\\work\\ledger' }); await s.see('It is not known yet how many there are'); } },
  { name: 'add-folder-generated-form', study: '', path: '/admin/manage/folders#add', exchange: looked, run: async s => { await logs(s); await s.press(KEEP_LOGS); await s.see('You keep these in the index:'); await s.press('Change'); await s.see('Leave out generated files'); } },
  { name: 'folders-generated', study: '', state: withPrograms(), run: s => s.see('48,260 generated files left out') },
  { name: 'exclusions-generated', study: '', state: withPrograms(), run: inLedger },
  { name: 'exclusions-generated-kept', study: '', state: keeping, run: inLedger },
  { name: 'exclusions-generated-off', study: '', state: turned(false), run: inLedger },
  { name: 'exclusions-generated-pending', study: '', state: turned(true, true), run: inLedger },
  { name: 'exclusions-generated-unread', study: '', state: keeping, exchange: operation => operation === 'catalog.policy_status' ? { error: { code: 'registry_busy', class: 'refused', retryable: false }, httpStatus: 409 } : undefined, run: async s => { await inLedger(s); await s.see('Try again'); } },
  { name: 'exclusions-generated-suggested', study: '', state: withPrograms(), run: async s => { await s.press('Decide what to do', 'Reports'); await s.see('Do not suggest this again'); } },
  { name: 'exclusions-generated-keep-review', study: '', state: keeping, exchange: found(tooLarge, generated('on', programs(own66).slice(1, 2), { kept: [{ ...own66, place: CALLS }, { ...own66, place: LOGS }] })), run: async s => { await inLedger(s); await s.press(KEEP_LOGS); await s.see('Size after this change'); } },
  { name: 'exclusions-generated-again-review', study: '', state: keeping, exchange: found(fitting, generated('on', programs(own66))), run: async s => { await inLedger(s); await s.press('Leave out again: exports/calls/'); await s.see('Size after this change'); } },
  { name: 'exclusions-generated-all-review', study: '', state: withPrograms(), exchange: found(fitting, { rule: 1, state: 'off' }), run: async s => { await inLedger(s); await s.press('Index them all'); await s.see('Size after this change'); } },
  { name: 'exclusions-generated-suggested-review', study: '', state: withPrograms(), exchange: found(fitting, generated('on', [written({ root: 'src_' + '77'.repeat(16) }, { parent: 'nightly', name: 'output' }, 31, 9_300, 640 * MIB)])), run: async s => { await s.press('Decide what to do', 'Reports'); await s.press('Leave them out'); await s.see('Size after this change'); } },
  { name: 'storage', study: '', run: async s => { await s.row('Exporter', 'Storage and removal'); await s.see('Private storage'); } },
  { name: 'move-index', study: '', run: async s => { await s.row('Exporter', 'Storage and removal'); await s.press('Move index'); await s.type('New index storage', 'E:\\indexes\\exporter'); await s.press('Review move'); await s.see('Review the move of Exporter'); } },
  { name: 'removal', study: '', run: async s => { await s.row('Exporter', 'Storage and removal'); await s.press('Review removal'); await s.see('Type Exporter to confirm'); } },
  { name: 'purge', study: '', state: removed, run: async s => { await s.press('Review the stored index'); await s.press('Review and delete'); await s.see('Delete the stored index of Old exporter'); } },
  { name: 'groups', study: 'admin-groups', path: '/admin/manage/groups', state: grouped, run: s => s.see('Payouts') },
  { name: 'group-edit', study: 'browser-groups', path: '/admin/manage/groups', state: grouped, run: async s => { await s.row('Payouts', 'Edit locations'); await s.see('specs/Payments/Drafts'); } },
  { name: 'group-payments', study: 'admin-groups', path: '/admin/manage/groups', state: saved, run: s => s.see('1 exclusion') },
  { name: 'group-payments-edit', study: 'browser-groups', path: '/admin/manage/groups', state: saved, run: async s => { await s.row('Payments', 'Edit locations'); await s.see('Payments/Drafts'); } },
  { name: 'diagnostics', study: 'diagnostics', path: '/admin/manage/diagnostics', state: troubled, run: s => s.see('The index is damaged') },
  { name: 'agents', study: 'agents-install', path: AGENTS, run: s => s.see('Install all 11') },
  { name: 'agents-update', study: 'agents-installed', path: AGENTS, state: withSkills(kept), run: s => s.see('Review update') },
  { name: 'skills', study: 'browser-skills', path: AGENTS, run: async s => { await s.press('Choose skills'); await s.see('5 of 11 selected'); } },
  { name: 'skills-kept', study: 'browser-skills', path: AGENTS, state: withSkills(kept), run: async s => { await s.press('Choose skills'); await s.see('Review update of'); } },
  { name: 'skills-review', study: 'agents-install', path: AGENTS, run: async s => { await s.press('Choose skills'); await s.press('Review 5 skills'); await s.see('Install 5'); } },
  { name: 'skills-conflict', study: 'agents-conflict', path: AGENTS, state: withSkills(kept), run: async s => { await s.press('Install all 11'); await s.press('Compare files for Review'); await s.see('My own line'); } },
  { name: 'skills-installed', study: 'agents-installed', path: AGENTS, run: async s => { await s.press('Install all 11'); await s.press('Install 11'); await s.see('11 skills installed'); } },
  { name: 'skills-incomplete', study: '', path: AGENTS, state: () => ({ ...payments(), skillsFail: 'airk-plan' }), run: async s => { await s.press('Install all 11'); await s.press('Install 11'); await s.see('not attempted'); } },
  { name: 'skills-lost', study: '', path: AGENTS, exchange(operation, body, state) {
    if (operation !== 'skills.apply') return undefined;
    skillsAnswer(operation, body, state);
    const path = Object.keys(state.skills)[0];
    state.skills[path]['airk-review'] = { ...installed, managed: false };
    state.skillsMore = { left_behind: ['C:\\Users\\Public\\.agents\\.airk-skills-7f'] };
    return { drop: true };
  }, run: async s => {
    await s.press('Install all 11');
    await s.press('Install 11');
    await s.press('Check what happened');
    await s.see('the same files, not installed by AIRK');
    await s.see('left this folder behind');
  } },
  { name: 'skills-no-update', study: '', path: AGENTS, run: async (s, user) => {
    await s.press('Install all 11');
    await s.press('Install 11');
    await s.see('11 skills installed');
    await user.see('document.activeElement?.id === "skills-ended"');
    await user.key('Tab');
    await user.key('Tab');
    await user.key('Tab');
    await user.see('document.activeElement === (' + named('Check for updates') + ')');
    await user.key('Enter');
    await s.see('Nothing to change.');
    await user.see('document.activeElement?.textContent === "Review skill update"');
  } },
  { name: 'skills-removal', study: '', path: AGENTS, state: withSkills(everything), run: async s => { await s.press('Review removal'); await s.see('Type codex to confirm'); } },
  { name: 'help-skills', study: 'browser-help-skills', path: '/admin/help/skills', run: s => s.see('Look for missed consequences') },
  { name: 'help-skill', study: 'browser-help-skills', path: '/admin/help/airk-review', run: s => s.see('Copy guide') },
  { name: 'appearance', study: 'browser-appearance', run: async (s, user) => { await s.see('The index matches'); await user.press(`document.querySelector('.appearance > button')`); await s.see('High contrast takes priority'); } },
  { name: 'help', study: 'browser-help', path: '/admin/help', run: s => s.see('Common questions') },
  { name: 'help-search', study: 'browser-help-search', path: '/admin/help', run: s => s.searchHelp('exclude markdown files') },
  { name: 'help-topic', study: 'browser-help-topic', path: '/admin/help/searching', run: s => s.see('In a terminal') },
  { name: 'help-command', study: '', path: '/admin/help/command.search', run: s => s.see('In a terminal') },
  { name: 'service-stopped', study: 'stopped', stopped: true, run: s => s.see('AIRK is not running') },
  { name: 'signed-out', study: '', signedOut: true, run: s => s.see('This browser is signed out') },
];

async function capture(scenes, output, [size, width, height], failed) {
  const browser = await browserHarness();
  try {
    await browser.call('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value: 'reduce' }] });
    for (const scene of scenes) {
      const state = (scene.state ?? payments)(), fixture = await shellFixture({ state, stopped: scene.stopped, exchange: scene.exchange });
      if (scene.signedOut) state.signedOut = true;
      const { identifier } = await browser.call('Page.addScriptToEvaluateOnNewDocument', {
        // The fixture server can be assigned a port used by an earlier scene.
        source: `if (location.origin === ${JSON.stringify(fixture.origin)}) sessionStorage.clear();`,
      });
      try {
        await browser.call('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false });
        await browser.call('Page.navigate', { url: 'about:blank' });
        await browser.call('Page.navigate', { url: fixture.origin + (scene.path ?? '/admin/manage/folders') });
        const user = person(browser);
        try { await scene.run(adminSteps(user), user); } catch (error) { failed.push(scene.name); console.error(`${scene.name} ${size}: ${error.message.slice(0, 900)}\n`); }
        // The window grows until the page needs no scroll bar, also while a last reply still adds to it.
        for (let tall = height, more = 1; more > 0 && tall < 6000; tall += more) {
          await browser.call('Emulation.setDeviceMetricsOverride', { width, height: tall, deviceScaleFactor: 1, mobile: false });
          more = await browser.evaluate(`(async () => { await new Promise(done => setTimeout(done, 150)); const main = document.querySelector('main'); return main.scrollHeight - main.clientHeight; })()`);
        }
        for (const theme of THEMES) {
          await browser.evaluate(`document.documentElement.dataset.theme = ${JSON.stringify(theme)}; document.fonts.ready.then(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))))`);
          const { data } = await browser.call('Page.captureScreenshot', { format: 'png' });
          await writeFile(join(output, `${scene.name}-${size}-${theme}.png`), Buffer.from(data, 'base64'));
        }
      } finally {
        try { await browser.call('Page.removeScriptToEvaluateOnNewDocument', { identifier }); }
        finally { await fixture.close(); }
      }
    }
  } finally { await browser.close(); }
}

export async function captures([directory, ...wanted]) {
  assert.ok(directory, 'Name an empty directory for the captures');
  const output = resolve(directory), scenes = SCENES.filter(scene => wanted.length === 0 || wanted.includes(scene.name)), failed = [];
  if (wanted.length === 0) assert.deepEqual(await readdir(output), [], 'The directory for the captures must be empty');
  assert.ok(scenes.length, 'No such scene');
  // Two browsers for each size, each with every second scene.
  await Promise.all(SIZES.flatMap(size => [0, 1].map(half => capture(scenes.filter((_, at) => at % 2 === half), output, size, failed))));
  if (failed.length) process.exitCode = 1;
  else console.log(`${scenes.length} scenes, ${scenes.length * SIZES.length * THEMES.length} captures in ${output}`);
}
if (process.argv[1] && import.meta.url.endsWith('/' + process.argv[1].replace(/\\/g, '/').split('/').pop())) await captures(process.argv.slice(2));
