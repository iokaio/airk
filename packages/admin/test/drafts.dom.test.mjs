// SPDX-License-Identifier: Apache-2.0
// Forms that a person leaves and comes back to, changes that are under way
// when they do, and answers that arrive late.
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserSkip } from '../../ui/test/browserHarness.mjs';
import { named } from '../../../scripts/ui-review/admin-steps.mjs';
import { folder, group, payments, rule } from './shellFixture.mjs';
import { held, none, shellPage } from './shellPageTest.mjs';

const options = { skip: browserSkip, timeout: 90_000, concurrency: false };
const hex = (digits, length) => digits.repeat(length / digits.length);
const FOLDERS = '/admin/manage/folders', GROUPS = '/admin/manage/groups';
const value = (page, name) => page.browser.evaluate(`${named(name)}?.value ?? null`);
const holds = (page, name, wanted) => page.user.see(`${named(name)}?.value === ${JSON.stringify(wanted)}`);
const focusOn = (page, name) => page.user.see(`document.activeElement !== document.body && document.activeElement === ${named(name)}`);
const disabled = (page, name) => page.browser.evaluate(`${named(name)}.matches(':disabled')`);
const back = page => page.browser.evaluate('history.back()'), forward = page => page.browser.evaluate('history.forward()');

test('a half-filled folder form is there again after Help, another page, Back and Forward', options, async t => {
  const page = await shellPage(t, { path: FOLDERS + '#add', state: none() });
  await page.see('Approve a folder');
  await page.type('Source folder', 'D:\\work\\ledger');
  await page.type('Name', 'Ledger books');
  await page.press('Edit exclusions');
  await page.type('Folder or file to exclude', 'build');
  // Enter in the path field adds the path. It does not review the folder, although the rest is complete.
  await page.user.key('Enter');
  await page.see('build/');
  await page.type('Folder or file to exclude', 'half');
  assert.equal(page.sent('catalog.index_setup_draft').length, 0);
  const same = async () => {
    await holds(page, 'Source folder', 'D:\\work\\ledger');
    assert.deepEqual([await value(page, 'Name'), await value(page, 'Folder or file to exclude')], ['Ledger books', 'half']);
    await page.see('build/');
  };
  await page.page('Help');
  await page.see('Common questions');
  await back(page);
  await same();
  await page.tab('Groups');
  await page.see('Saved groups');
  await back(page);
  await same();
  await forward(page);
  await page.see('Saved groups');
  await page.tab('Folders');
  await page.press('Add folder');
  await same();
  assert.doesNotMatch(await page.browser.evaluate(`JSON.stringify([location.href, history.state, { ...localStorage }, { ...sessionStorage }])`), /ledger/i);
  // Cancel ends the draft.
  await page.press('Cancel');
  await page.press('Add folder');
  await holds(page, 'Source folder', '');
});

test('nothing that is under review changes meanwhile, and an open review is asked for again on the return', options, async t => {
  const gate = held(), waiting = [gate];
  const page = await shellPage(t, { path: FOLDERS + '#add', state: none(), ask: operation => operation === 'catalog.index_setup_draft' ? waiting.shift()?.ask() : undefined });
  await page.see('Approve a folder');
  await page.type('Source folder', 'D:\\work\\ledger');
  await page.press('Review folder');
  await gate.arrived;
  for (const name of ['Source folder', 'Name', 'Private index storage', 'Browse', 'Edit exclusions', 'Watch for saved changes']) assert.equal(await disabled(page, name), true, name);
  gate.release(undefined);
  await page.see('Approve and index');
  await page.page('Help');
  await page.see('Common questions');
  await back(page);
  await page.see('Approve and index');
  assert.equal(page.sent('catalog.index_setup_draft').length, 2);
  assert.equal(page.sent('catalog.index_setup_apply').length, 0);
  await page.press('Change');
  await holds(page, 'Source folder', 'D:\\work\\ledger');
  await focusOn(page, 'Source folder');
});

test('an approval that was sent goes on while another page is open, and Admin says how it ended', options, async t => {
  const gate = held(), page = await shellPage(t, { path: FOLDERS + '#add', state: none(), ask: operation => operation === 'catalog.index_setup_apply' ? gate.ask() : undefined });
  await page.reviewFolder({ path: 'D:\\work\\ledger' });
  await page.press('Approve and index');
  await gate.arrived;
  await page.page('Help');
  await page.see('Common questions');
  await page.page('Admin');
  await page.see('AIRK has not answered yet: adding ledger.');
  gate.release(undefined);
  await page.see('AIRK finished: adding ledger.');
  await page.see('D:\\work\\ledger');
  await page.press('Close');
  await page.gone('AIRK finished');
  await page.press('Add folder');
  await holds(page, 'Source folder', '');
  assert.equal(page.sent('catalog.index_setup_apply').length, 1);
  await page.read();
});

test('a folder that is typed while the last one is being approved stays in the form', options, async t => {
  const gate = held(), page = await shellPage(t, { path: FOLDERS + '#add', state: none(), ask: operation => operation === 'catalog.index_setup_apply' ? gate.ask() : undefined });
  await page.reviewFolder({ path: 'D:\\work\\ledger' });
  await page.press('Approve and index');
  await gate.arrived;
  await page.tab('Groups');
  await page.tab('Folders');
  await page.press('Add folder');
  await page.type('Source folder', 'D:\\work\\invoices');
  gate.release(undefined);
  await page.see('AIRK finished: adding ledger.');
  await holds(page, 'Source folder', 'D:\\work\\invoices');
});

test('a folder that AIRK still adds is no success yet, and Admin follows it until it ends', options, async t => {
  const receipt = stage => ({ receipt: { stage, index_id: 'idx_' + hex('77', 32) } });
  const page = await shellPage(t, { path: FOLDERS + '#add', state: none(), ask: (operation, _body, state) => operation === 'catalog.index_setup_apply' ? { status: 'catalog_index_setup_applied', ...receipt('reserved') }
    : operation === 'catalog.index_setup_receipt' ? { status: 'catalog_index_setup_receipt', ...receipt(state.ended ? 'ready' : 'reserved') } : undefined });
  await page.reviewFolder({ path: 'D:\\work\\ledger' });
  await page.press('Approve and index');
  await page.see('AIRK is still at work: adding ledger.');
  assert.doesNotMatch(await page.read(), /is approved|AIRK finished/);
  await page.tab('Groups');
  await page.see('AIRK is still at work: adding ledger.');
  await page.tab('Folders');
  await page.press('Add folder');
  await holds(page, 'Source folder', 'D:\\work\\ledger');
  await page.page('Help');
  await page.see('Common questions');
  page.state.ended = true;
  await page.page('Admin');
  await page.see('AIRK finished: adding ledger.');
  await page.press('Add folder');
  await holds(page, 'Source folder', '');
  assert.equal(page.sent('catalog.index_setup_apply').length, 1);
  await page.read();
});

test('a removal that waits for open reads is followed until the folder is gone', options, async t => {
  const page = await shellPage(t, { ask: (operation, _body, state) => operation === 'catalog.receipt' ? state.ended ? { status: 'catalog_receipt', receipt: {} } : { status: 'catalog_receipt', receipt: null, fence: { state: 'pending' } }
    : operation === 'catalog.apply' ? { drop: true } : undefined });
  await page.row('Exporter', 'Storage and removal');
  await page.press('Review removal');
  await page.type('Type Exporter to confirm', 'Exporter');
  await page.press('Remove folder');
  await page.see('AIRK is still at work: removing Exporter.');
  assert.doesNotMatch(await page.read(), /Exporter is removed/);
  page.state.folders[0].removed = 'retained'; page.state.revision++; page.state.ended = true;
  await page.see('AIRK finished: removing Exporter.');
  await page.see('This folder is removed, but its index still takes space in');
  assert.equal(page.sent('catalog.apply').length, 1);
});

test('a starting place that was sent says how it ended, also after its page was left', options, async t => {
  const gate = held(), answers = [gate.ask, () => ({ drop: true })], page = await shellPage(t, { ask: operation => operation === 'scope.default' ? answers.shift()?.() : undefined });
  await page.row('Exporter', 'Manage exceptions');
  await page.press('Set client defaults');
  await page.type('Workspace folder', 'D:\\work\\web');
  await page.press('Set default');
  await gate.arrived;
  await page.type('Workspace folder', 'D:\\work\\app');
  await page.tab('Groups');
  await page.see('AIRK has not answered yet: changing where a client starts in D:\\work\\web.');
  gate.release(undefined);
  await page.see('AIRK finished: changing where a client starts in D:\\work\\web.');
  // What was typed since is still there. Its answer gets lost before AIRK reads it, and the list tells.
  await page.tab('Folders');
  await page.row('Exporter', 'Manage exceptions');
  await page.press('Set client defaults');
  await holds(page, 'Workspace folder', 'D:\\work\\app');
  await page.press('Set default');
  await page.press('Check what happened');
  await page.see('The list of AIRK does not show this change.');
  await page.press('Set default');
  await page.see('The default is saved.');
  await holds(page, 'Workspace folder', '');
  assert.deepEqual(page.state.defaults.map(entry => entry.folder), ['D:\\work\\web', 'D:\\work\\app']);
  await page.read();
});

test('an approval that was left and lost its answer stays unknown until AIRK says what happened', options, async t => {
  const gate = held(), page = await shellPage(t, { path: FOLDERS + '#add', state: none(), ask: (operation, _body, state) =>
    operation === 'catalog.index_setup_apply' ? gate.ask() : operation === 'catalog.index_setup_receipt' ? state.known ? { status: 'catalog_index_setup_receipt', receipt: { stage: 'ready', index_id: 'idx_' + hex('77', 32) } } : { drop: true } : undefined });
  await page.reviewFolder({ path: 'D:\\work\\ledger' });
  await page.press('Approve and index');
  await gate.arrived;
  await page.tab('Groups');
  gate.release({ drop: true });
  await page.see('It is not known whether AIRK finished: adding ledger.');
  page.state.known = true;
  await page.press('Check what happened');
  await page.see('AIRK finished: adding ledger.');
  assert.equal(page.sent('catalog.index_setup_apply').length, 1);
});

test('a new group, a new name and new storage are kept too, each for its own folder or group', options, async t => {
  const page = await shellPage(t, { path: GROUPS });
  await page.press('New group');
  await page.type('Name', 'Payouts');
  await page.press('Add the whole folder');
  await page.tab('Folders');
  await page.row('Specs', 'Storage and removal');
  await page.type('Folder name', 'Papers');
  await page.press('Move index');
  await page.type('New index storage', 'E:\\papers');
  await page.tab('Groups');
  await page.press('New group');
  await holds(page, 'Name', 'Payouts');
  await page.see('The whole folder');
  await page.tab('Folders');
  await page.row('Exporter', 'Storage and removal');
  await holds(page, 'Folder name', 'Exporter');
  await page.press('Folders', 'Location');
  await page.row('Specs', 'Storage and removal');
  await holds(page, 'Folder name', 'Papers');
  await page.press('Move index');
  await holds(page, 'New index storage', 'E:\\papers');
});

test('a group draft says when somebody saved other locations meanwhile', options, async t => {
  const state = payments(), [exporter, specs] = state.folders;
  state.groups = [group(55, 'Payments', [rule(exporter), rule(specs)])];
  const page = await shellPage(t, { path: GROUPS, state, ask: (operation, body, now) => {
    if (operation !== 'catalog.page' || !now.scope || body.catalog_page.request.kind !== 'projects') return undefined;
    return { status: 'catalog_page', page: { namespace: hex('07', 32), revision: now.revision, continuation: null, items: [{ kind: 'project', value: { id: state.groups[0].id, name: 'Payments', definition_revision: 9, scope_revision: now.scope, defaults_revision: 9, default_indexes: [], group: { rules: 2, repositories: 0, exclusions: 0 } } }] }, capabilities: {} };
  } });
  await page.press('Edit locations', 'Payments');
  await page.press('Remove the whole folder');
  page.state.scope = 11; page.state.revision++;
  await page.browser.evaluate(`document.dispatchEvent(new Event('visibilitychange'))`);
  await page.see('The saved locations of this group changed after you began. If you save, yours replace them.');
  await page.press('Use the saved locations');
  await page.user.see(`document.querySelectorAll('.rules tbody tr').length === 2`);
});

test('the source of the folder that was chosen before never gets into a group', options, async t => {
  const late = held(), first = 'idx_' + hex('11', 32), second = 'idx_' + hex('22', 32);
  const page = await shellPage(t, { path: GROUPS, state: { ...payments(), groups: [] }, ask: (operation, body, state) => {
    if (operation !== 'catalog.page' || body.catalog_page.request.kind !== 'sources') return undefined;
    if (body.catalog_page.request.index_id === first) return state.slow ? late.ask() : undefined;
    return state.broken ? { error: { code: 'service_busy', class: 'refused', retryable: true }, httpStatus: 409 } : undefined;
  } });
  page.state.slow = page.state.broken = true;
  await page.press('New group');
  await page.type('Name', 'Payouts');
  await late.arrived;
  await page.choose('Indexed folder', second);
  await page.user.see(`document.querySelector('.card [role=alert]') !== null`);
  late.release(undefined);
  // The answer for Exporter came, and Specs has none, so there is no place to add.
  await page.user.see(`document.querySelector('.card [role=alert]') !== null`);
  assert.equal(await page.browser.evaluate(`[...document.querySelectorAll('button')].some(node => node.innerText.trim() === 'Add the whole folder' || node.innerText.trim() === 'Add location')`), false);
  page.state.broken = false;
  await page.press('Try again');
  await page.press('Add the whole folder');
  await page.press('Create group');
  await page.see('Specs');
  assert.deepEqual(page.sent('catalog.preview')[0].catalog_preview.request.operation.rules, [{ at: { index_id: second, source_root_id: 'src_' + hex('22', 32), path: '' }, mode: 'subtree' }]);
});

test('a path that was typed for one folder of a group never moves to another folder', options, async t => {
  const page = await shellPage(t, { path: GROUPS, state: { ...payments(), groups: [] } });
  await page.press('New group');
  await page.type('Path in this folder', 'docs/exporter-only');
  await page.choose('Indexed folder', 'idx_' + hex('22', 32));
  await holds(page, 'Path in this folder', '');
  await page.press('Add location');
  await page.see('Enter a path.');
  await page.choose('Indexed folder', 'idx_' + hex('11', 32));
  await holds(page, 'Path in this folder', 'docs/exporter-only');
});

test('the sharing choices stay as they are while AIRK reviews them', options, async t => {
  const gate = held(), page = await shellPage(t, { ask: operation => operation === 'catalog.preview' ? gate.ask() : undefined });
  await page.row('Specs', 'Change');
  await page.press('Specs is available to AI agents');
  await page.press('Review changes');
  await gate.arrived;
  for (const name of ['Specs is available to AI agents', 'Exporter is available to AI agents', 'Add subfolder', 'Cancel', 'Review changes']) assert.equal(await disabled(page, name), true, name);
  gate.release(undefined);
  await page.press('Save sharing');
  await page.see('Sharing for Specs is saved.');
  assert.deepEqual(page.sent('catalog.apply').map(call => [call.method.catalog_apply.request.operation.enabled, call.method.catalog_apply.request.operation.exclusions]), [[true, []]]);
  assert.equal(await disabled(page, 'Specs is available to AI agents'), false);
});

test('sharing shows what is in force until the choice is saved', options, async t => {
  const page = await shellPage(t);
  await page.row('Exporter', 'Manage exceptions');
  await page.press('Exporter is available to AI agents');
  await page.see('Not saved');
  await page.see('Now: All indexed content is available except private-notes.');
  await page.see('Your choice to close this folder takes effect when you review and save.');
  assert.equal(await page.browser.evaluate(`[...document.querySelectorAll('h3 .pill')].map(node => node.innerText).join()`), 'All clients');
  await page.tab('Groups');
  await page.tab('Folders');
  await page.see('All local MCP clients');
  await page.row('Exporter', 'Manage exceptions');
  await page.see('Not saved');
  await page.press('Review changes');
  await page.press('Cancel', 'Review sharing for Exporter');
  await focusOn(page, 'Review changes');
  await page.press('Review changes');
  await page.press('Save sharing');
  await page.see('AI agents cannot read this folder.');
  assert.doesNotMatch(await page.read(), /Not saved/);
});

test('a move that was stopped before its index was ready says so and goes on from there', options, async t => {
  const page = await shellPage(t);
  await page.row('Exporter', 'Storage and removal');
  await page.press('Move index');
  await page.type('New index storage', 'E:\\indexes\\exporter');
  await page.press('Review move');
  await page.press('Move index', 'Review the move of Exporter');
  await page.see('Searches cannot read Exporter until the new index is ready. AIRK is building the index there.');
  const rule = 'AIRK deletes the old index in C:\\Users\\Public\\airk\\exporter after the new one is built completely.', moved = page.state.folders[0];
  await page.see(rule);
  moved.health = 'never';
  await page.see('This folder has no index yet. Refresh to build it.');
  await page.press('Refresh now');
  await page.gone('This folder has no index yet.');
  assert.deepEqual(page.sent('jobs.enqueue'), [{ enqueue: { project: moved.binding, kind: 'index' } }]);
  // A part of the index answers searches while the build goes on, and also after somebody stopped it. The old index stays.
  await page.see('Searches use the new index now. AIRK is building the index there.');
  await page.see(rule);
  moved.health = 'partial';
  await page.see('Saved changes are not indexed yet.');
  await page.see('Searches use the new index now.');
  await page.see(rule);
  await page.press('Refresh now');
  await page.see('AIRK is building the index there.');
  assert.equal(page.sent('jobs.enqueue').length, 2);
  moved.health = 'ready';
  await page.gone('AIRK is building the index there.');
  await page.see('Searches use the new index now.');
  await page.see(rule);
  assert.doesNotMatch(await page.read(), /Refresh now/);
});

test('a purge names every storage folder that it empties', options, async t => {
  const state = payments(), old = folder(99, 'Old exporter', 'D:\\old', { removed: 'retained' });
  old.left = [{ data_root: '\\\\?\\E:\\indexes\\old', collection: 'old', files: 4000, bytes: 1_073_741_824, complete: false }];
  state.folders.push(old);
  const page = await shellPage(t, { state });
  await page.press('Review the stored index');
  await page.press('Review and delete');
  await page.see('AIRK deletes the index in C:\\Users\\Public\\airk\\old exporter (214 MB in 312 files).');
  await page.see('AIRK deletes the index in E:\\indexes\\old (at least 1.0 GB in 4,000 files).');
});

const NAME = 'Quinn’s "old" $HOME `x`';
for (const [system, printed] of [['Windows NT 10.0', String.raw`airk search "words to find" --in 'group:Quinn’’s "old" $HOME ${'`'}x${'`'}'`], ['X11; Linux x86_64', String.raw`airk search "words to find" --in 'group:Quinn’s "old" $HOME ${'`'}x${'`'}'`]]) {
  test(`a copied command keeps a name with quotes and dollar signs in one piece on ${system}`, options, async t => {
    const state = payments();
    state.groups[0].name = NAME;
    const page = await shellPage(t, { path: GROUPS, state, before: `Object.defineProperty(navigator, 'userAgent', { value: 'Mozilla/5.0 (${system})' });` });
    await page.press('Copy CLI command');
    assert.deepEqual(await page.copied(), [printed]);
  });
}
