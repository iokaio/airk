// SPDX-License-Identifier: Apache-2.0
// Captures each designed view of the header, Admin and Help from fixture
// replies: wide and narrow, light and dark, in full height.
// `node admin-captures.mjs <empty directory> [scene…]`
// These images show the design. They prove nothing about a real service.
import assert from 'node:assert/strict';
import { readdir, writeFile } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { person } from '../../packages/admin/test/person.mjs';
import { folder, group, payments, rule, shellFixture } from '../../packages/admin/test/shellFixture.mjs';
import { browserHarness } from '../../packages/ui/test/browserHarness.mjs';
import { adminSteps } from './admin-steps.mjs';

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

/** `study` names the drawing in docs/drastically-simplify. An empty one has no drawing. */
export const SCENES = [
  { name: 'first-folder', study: 'admin-empty', state: none, path: '/admin/', run: s => s.see('Add your first folder') },
  { name: 'folders', study: 'admin', run: s => s.see('The index matches the saved files') },
  { name: 'folders-repair', study: 'diagnostics', state: troubled, run: s => s.see('The index is damaged') },
  { name: 'add-folder', study: 'approve', path: '/admin/manage/folders#add', run: async s => {
    await s.see('Approve a folder'); await s.type('Source folder', 'D:\\work\\ledger'); await s.press('Edit exclusions'); await s.type('Folder or file to exclude', 'private-notes'); await s.press('Exclude'); await s.press('Done'); } },
  { name: 'add-folder-review', study: 'approve', path: '/admin/manage/folders#add', run: s => s.reviewFolder({ path: 'D:\\work\\ledger' }) },
  { name: 'sharing', study: 'browser-access', run: async s => { await s.row('Exporter', 'Manage exceptions'); await s.see('private-notes'); } },
  { name: 'sharing-review', study: 'browser-access', run: async s => { await s.row('Specs', 'Change'); await s.press('Specs is available to AI agents'); await s.press('Review changes'); await s.see('Save sharing'); } },
  { name: 'exclusions', study: 'excluded', run: async s => { await s.row('Exporter', 'Review exclusions'); await s.see('Nothing is excluded here'); } },
  { name: 'storage', study: '', run: async s => { await s.row('Exporter', 'Storage and removal'); await s.see('Private storage'); } },
  { name: 'move-index', study: '', run: async s => { await s.row('Exporter', 'Storage and removal'); await s.press('Move index'); await s.type('New index storage', 'E:\\indexes\\exporter'); await s.press('Review move'); await s.see('Review the move of Exporter'); } },
  { name: 'removal', study: '', run: async s => { await s.row('Exporter', 'Storage and removal'); await s.press('Review removal'); await s.see('Type Exporter to confirm'); } },
  { name: 'purge', study: '', state: removed, run: async s => { await s.press('Review the stored index'); await s.press('Review and delete'); await s.see('Delete the stored index of Old exporter'); } },
  { name: 'groups', study: 'admin-groups', path: '/admin/manage/groups', state: grouped, run: s => s.see('Payouts') },
  { name: 'group-edit', study: 'browser-groups', path: '/admin/manage/groups', state: grouped, run: async s => { await s.row('Payouts', 'Edit locations'); await s.see('specs/Payments/Drafts'); } },
  { name: 'group-payments', study: 'admin-groups', path: '/admin/manage/groups', state: saved, run: s => s.see('1 exclusion') },
  { name: 'group-payments-edit', study: 'browser-groups', path: '/admin/manage/groups', state: saved, run: async s => { await s.row('Payments', 'Edit locations'); await s.see('Payments/Drafts'); } },
  { name: 'diagnostics', study: 'diagnostics', path: '/admin/manage/diagnostics', state: troubled, run: s => s.see('The index is damaged') },
  { name: 'agents', study: '', path: '/admin/manage/agents', run: s => s.see('Agent setup') },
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
      const state = (scene.state ?? payments)(), fixture = await shellFixture({ state, stopped: scene.stopped });
      if (scene.signedOut) state.signedOut = true;
      try {
        await browser.call('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false });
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
      } finally { await fixture.close(); }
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
