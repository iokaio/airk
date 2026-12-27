// SPDX-License-Identifier: Apache-2.0
// Admin as a person uses it: folders, what is left out, what AI agents may
// read, groups, and the end of a folder. The expected requests are written by
// hand from the contracts of the operations.
import assert from 'node:assert/strict';
import { writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import test from 'node:test';
import { browserSkip } from '../../ui/test/browserHarness.mjs';
import { named } from '../../../scripts/ui-review/admin-steps.mjs';
import { folder, group, payments, rule } from './shellFixture.mjs';
import { held, none, shellPage } from './shellPageTest.mjs';

const options = { skip: browserSkip, timeout: 90_000, concurrency: false };
const hex = (digits, length) => digits.repeat(length / digits.length);
const EXPORTER = 'idx_' + hex('11', 32), EXPORTER_ROOT = 'src_' + hex('11', 32), SPECS = 'idx_' + hex('22', 32), SPECS_ROOT = 'src_' + hex('22', 32);
const PAYMENTS = 'prj_' + hex('55', 32), REVIEW = hex('0c', 32), DIGEST = hex('0d', 64);
const refusal = (code, more = {}) => ({ error: { code, class: 'refused', retryable: false, ...more }, httpStatus: 409 });

test('a folder is reviewed with its exact place, exclusions and storage before AIRK reads it', options, async t => {
  const page = await shellPage(t, { path: '/admin/manage/folders#add', state: none() });
  await page.reviewFolder({ path: 'D:\\work\\ledger', name: 'Ledger books', exclude: ['private-notes', 'build/output'] });
  assert.equal(await page.address(), '/admin/manage/folders');
  const review = await page.read();
  for (const words of ['D:\\work\\ledger', 'private-notes/', 'build/output/', 'C:\\Users\\Public\\airk\\ledger-books', 'Watch for saved changes', 'Available to AI agents']) assert.ok(review.includes(words), words);
  assert.deepEqual(page.sent('catalog.index_setup_draft'), [{ catalog_index_setup_draft: { selection: {
    expected_catalog_revision: 41, name: 'Ledger books', primary_root: 'D:\\work\\ledger', data_root: 'C:\\Users\\Public\\airk\\ledger-books', collection: 'ledger-books', additional_roots: [], setup_watch: true,
    exclusions: [{ root: null, kind: 'subtree', path: 'private-notes' }, { root: null, kind: 'subtree', path: 'build/output' }] } } }]);
  assert.equal(page.sent('catalog.index_setup_apply').length, 0);
  await page.press('Approve and index');
  await page.see('Ledger books is approved');
  await page.see('AI agents cannot read it yet.');
  const [applied] = page.sent('catalog.index_setup_apply');
  assert.equal(applied.review, REVIEW);
  assert.equal(applied.method.catalog_index_setup_apply.draft.preview_digest, DIGEST);
  await page.press('Follow progress in Folders');
  await page.see('AIRK is building the first index.');
  await page.read();
});

test('Add folder reviews the first free automatic storage and approves exactly that draft', options, async t => {
  const existing = folder(11, 'airk-click-test', 'D:\\work\\first');
  const page = await shellPage(t, {
    path: '/admin/manage/folders#add',
    state: { ...none(), folders: [existing] },
    ask: (operation, body) => {
      if (operation === 'catalog.index_setup_draft' && body.catalog_index_setup_draft.selection.collection === 'airk-click-test') {
        return refusal('index_setup_storage_occupied');
      }
      return undefined;
    },
  });
  await page.type('Source folder', 'D:\\work\\second');
  await page.type('Name', 'AIRK click test');
  await page.press('Review folder');
  await page.see('Review AIRK click test');
  const selections = page.sent('catalog.index_setup_draft').map(call => call.catalog_index_setup_draft.selection);
  assert.deepEqual(selections.map(({ collection, data_root }) => [collection, data_root]), [
    ['airk-click-test', 'C:\\Users\\Public\\airk\\airk-click-test'],
    ['airk-click-test-2', 'C:\\Users\\Public\\airk\\airk-click-test-2'],
  ]);
  assert.deepEqual(selections.map(({ name, primary_root, expected_catalog_revision }) => [name, primary_root, expected_catalog_revision]),
    [['AIRK click test', 'D:\\work\\second', 41], ['AIRK click test', 'D:\\work\\second', 41]]);
  assert.equal(page.sent('catalog.index_setup_apply').length, 0);
  await page.see('airk-click-test-2');
  await page.press('Approve and index');
  const [applied] = page.sent('catalog.index_setup_apply');
  assert.deepEqual(applied.method.catalog_index_setup_apply.draft.request.registration,
    { root: 'D:\\work\\second', data_root: 'C:\\Users\\Public\\airk\\airk-click-test-2', collection: 'airk-click-test-2' });
  await page.see('AIRK click test is approved');
});

test('the index of a removed folder is never passed over, and the same folder can be added again beside its own index', options, async t => {
  const RETAINED = 'The storage folder still holds the index of a removed folder. Purge that index first, or choose another folder.';
  const codes = { trip: 'index_setup_storage_retained', 'busy-trip': 'index_setup_storage_occupied', 'busy-trip-2': 'index_setup_storage_retained', 'same-trip': 'index_setup_already_registered' };
  const page = await shellPage(t, { path: '/admin/manage/folders#add', state: none(), ask: (operation, body) => {
    const code = operation === 'catalog.index_setup_draft' ? codes[body.catalog_index_setup_draft.selection.collection] : undefined;
    return code ? refusal(code) : undefined;
  } });
  const asked = () => page.sent('catalog.index_setup_draft').map(call => call.catalog_index_setup_draft.selection.data_root);
  await page.type('Source folder', 'D:\\work\\trip');
  // Storage that AIRK chose itself.
  await page.press('Review folder');
  await page.see(RETAINED);
  assert.deepEqual(asked(), ['C:\\Users\\Public\\airk\\trip']);
  // A later candidate.
  await page.type('Name', 'Busy trip');
  await page.press('Review folder');
  await page.see(RETAINED);
  assert.deepEqual(asked().slice(1), ['C:\\Users\\Public\\airk\\busy-trip', 'C:\\Users\\Public\\airk\\busy-trip-2']);
  // Storage that the person chose.
  await page.type('Name', 'Trip');
  await page.type('Private index storage', 'E:\\kept');
  await page.press('Review folder');
  await page.see(RETAINED);
  assert.deepEqual(asked().slice(3), ['E:\\kept']);
  assert.equal(page.sent('catalog.index_setup_apply').length, 0);
  // The same folder and storage already have an index, so AIRK proposes another place.
  await page.press('Cancel');
  await page.press('Add folder');
  await page.type('Source folder', 'D:\\work\\trip');
  await page.type('Name', 'Same trip');
  await page.press('Review folder');
  await page.see('Review Same trip');
  await page.see('C:\\Users\\Public\\airk\\same-trip-2');
  assert.deepEqual(asked().slice(4), ['C:\\Users\\Public\\airk\\same-trip', 'C:\\Users\\Public\\airk\\same-trip-2']);
  assert.equal(page.sent('catalog.index_setup_apply').length, 0);
});

test('a folder that is paused, damaged or just refreshed gets no watch note that its card contradicts', options, async t => {
  const names = { 'Quiet one': folder(11, 'Quiet one', 'D:\\a', { health: 'paused' }), 'Broken one': folder(12, 'Broken one', 'D:\\b'), 'Fresh one': folder(13, 'Fresh one', 'D:\\c'), 'Plain one': folder(14, 'Plain one', 'D:\\d') };
  const page = await shellPage(t, { state: { ...none(), folders: Object.values(names) }, ask: (operation, body) => {
    if (operation !== 'indexes.status') return undefined;
    const freshness = body.index_id === names['Fresh one'].id ? { state: 'current', reason: 'polled' }
      : { state: 'unknown', reason: 'polled', ...(body.index_id === names['Broken one'].id ? { failure: 'index_damaged' } : {}) };
    return { status: 'index_status', result: { isError: false, structuredContent: { schema: 'airk.index.status/3', index_state: 'available', freshness } } };
  } });
  await page.see('The index is damaged. Rebuild it.');
  for (const [name, action, refresh] of [['Quiet one', 'Resume indexing', false], ['Broken one', 'Rebuild', false], ['Fresh one', 'Refresh now', false], ['Plain one', 'Refresh now', true]]) {
    const card = `[...document.querySelectorAll('.cards > li')].find(node => node.querySelector('h3').innerText.startsWith(${JSON.stringify(name)}))`;
    // The first folder of the list, by name, is open already.
    if (name !== 'Broken one') await page.press(`Actions for ${name}`);
    await page.user.see(`${card}.innerText.includes(${JSON.stringify(action)})`);
    await page.user.see(`${card}.querySelector('.card-more .switch-row')`);
    const text = await page.user.see(`${card}.innerText`);
    assert.equal(text.includes('cannot confirm that it saw every change. Use Refresh now to be sure.'), refresh, `${name}: ${text}`);
    assert.doesNotMatch(text, /On a Mac/);
  }
});

test('a wrong path or a pattern is explained next to the field, and a refusal keeps what was typed', options, async t => {
  const answers = [refusal('index_setup_storage_retained')];
  const page = await shellPage(t, { path: '/admin/manage/folders#add', state: none(), ask: operation => operation === 'catalog.index_setup_draft' ? answers.shift() : undefined });
  await page.see('Approve a folder');
  await page.type('Source folder', 'D:\\work\\ledger');
  await page.press('Edit exclusions');
  for (const [typed, said] of [['*.pdf', 'An ignore file such as .airkignore handles patterns.'], ['D:\\other', 'This path is not inside the folder.'], ['D:\\work\\ledger', 'This is the folder itself.']]) {
    await page.type('Folder or file to exclude', typed);
    await page.press('Exclude');
    await page.see(said);
  }
  await page.type('Folder or file to exclude', 'D:\\WORK\\ledger\\docs\\plan.md');
  await page.choose('Covers', 'exact');
  await page.press('Exclude');
  await page.press('Review folder');
  await page.see('The storage folder still holds the index of a removed folder. Purge that index first, or choose another folder.');
  await page.type('Private index storage', 'E:\\indexes\\ledger');
  await page.press('Review folder');
  await page.see('Approve and index');
  const { selection } = page.sent('catalog.index_setup_draft').at(-1).catalog_index_setup_draft;
  assert.deepEqual([selection.data_root, selection.exclusions], ['E:\\indexes\\ledger', [{ root: null, kind: 'exact', path: 'docs/plan.md' }]]);
  await page.read();
});

test('a folder that may have been added is looked up under the same review and never sent twice', options, async t => {
  const page = await shellPage(t, { path: '/admin/manage/folders#add', state: none(), ask: (operation, _body, state) => {
    if (operation === 'catalog.index_setup_apply') return { drop: true };
    if (operation === 'catalog.index_setup_receipt') return state.known ? { status: 'catalog_index_setup_receipt', receipt: { stage: 'ready', index_id: 'idx_' + hex('77', 32) } } : { drop: true };
    return undefined;
  } });
  await page.reviewFolder({ path: 'D:\\work\\ledger' });
  await page.press('Approve and index');
  await page.press('Check what happened');
  await page.see('AIRK did not answer.');
  page.state.known = true;
  await page.press('Check what happened');
  await page.see('ledger is approved');
  assert.equal(page.sent('catalog.index_setup_apply').length, 1);
  for (const call of page.sent('catalog.index_setup_receipt')) assert.equal(call.review, REVIEW);
});

test('a slow review keeps what was typed, sends one request and can be left', options, async t => {
  const gate = held(), page = await shellPage(t, { path: '/admin/manage/folders#add', state: payments(), ask: operation => operation === 'catalog.index_setup_draft' ? gate.ask() : undefined });
  await page.see('Approve a folder');
  await page.type('Source folder', 'D:\\work\\ledger');
  await page.press('Review folder');
  await gate.arrived;
  await page.user.see(`document.querySelector('button[type=submit].primary')?.getAttribute('aria-busy') === 'true'`);
  await page.user.see(`document.querySelector('button[type=submit].primary').disabled`);
  await page.press('Cancel');
  await page.see('Indexed folders');
  gate.release(undefined);
  await page.see('The index matches the saved files');
  assert.equal(page.sent('catalog.index_setup_draft').length, 1);
});

test('watching says what the native watcher can establish even when freshness is polled', options, async t => {
  const good = folder(11, 'Mac watched', '/Users/tester/mac');
  const limited = folder(22, 'Over limit', '/Users/tester/large');
  const off = folder(33, 'Watching off', '/Users/tester/off', { watching: false });
  const waiting = folder(44, 'Watch starting', '/Users/tester/waiting');
  const page = await shellPage(t, {
    state: { ...none(), folders: [good, limited, off, waiting] },
    ask: (operation, body) => {
      if (operation === 'indexes.status') return { status: 'index_status', result: { isError: false, structuredContent: {
        schema: 'airk.index.status/3', index_state: 'available', freshness: { state: 'unknown', reason: 'polled' },
      } } };
      if (operation !== 'indexes.watch_state') return undefined;
      const binding = body.watch.project;
      const failure = binding === limited.binding ? 'project_directory_limit'
        : binding === waiting.binding ? 'backend_unavailable' : null;
      return { status: 'watch', observation: { enabled: binding !== off.binding, backend: failure ? 'periodic_fallback' : 'native', failure } };
    },
  });
  for (const [name, words] of [
    ['Mac watched', 'AIRK updates this folder when files change, but it cannot confirm that it saw every change. Use Refresh now to be sure.'],
    ['Over limit', 'AIRK cannot watch all of this folder because it is over a watch limit. AIRK checks it from time to time.'],
    ['Watch starting', 'AIRK cannot watch all of this folder right now. AIRK checks it from time to time.'],
    ['Watching off', null],
  ]) {
    const card = `[...document.querySelectorAll('.cards > li')].find(node => node.querySelector('h3').innerText.startsWith(${JSON.stringify(name)}))`;
    if (name !== 'Mac watched') await page.press(`Actions for ${name}`);
    await page.user.see(`${card}.querySelector('.card-more .switch-row')`);
    const observed = await page.user.see(`${card}.innerText`);
    if (words) await page.user.see(`${card}.innerText.includes(${JSON.stringify(words)})`);
    else assert.doesNotMatch(observed, /watch limit|cannot confirm that it saw|cannot watch all/);
  }
  assert.doesNotMatch(await page.read(), /The system cannot report changes/);
});

test('each folder says what its index holds, and the next step fits its state', options, async t => {
  const state = { ...none(), folders: [folder(11, 'Ready one', 'D:\\a'), folder(12, 'First one', 'D:\\b', { health: 'first' }), folder(13, 'Moved one', 'E:\\c', { health: 'missing' }),
    folder(14, 'Broken one', 'D:\\d', { health: 'damaged' }), folder(15, 'Quiet one', 'D:\\e', { health: 'paused' }), folder(16, 'Behind one', 'D:\\f', { health: 'partial', leftOut: 3 }), folder(17, 'Early one', 'D:\\g', { health: 'unread' })] };
  const page = await shellPage(t, { state });
  await page.see('The index is damaged. Rebuild it.');
  const expected = { 'Ready one': ['Ready', 'The index matches the saved files.', 'Refresh now'], 'First one': ['Indexing', 'AIRK is building the first index.', 'Stop indexing'],
    'Moved one': ['Failed', 'It may have been moved or renamed', 'Refresh now'], 'Early one': ['Unknown', 'AIRK finds no index for this folder yet', 'Refresh now'], 'Broken one': ['Failed', 'The index is damaged. Rebuild it.', 'Rebuild'],
    'Quiet one': ['Paused', 'Searches use the last index.', 'Resume indexing'], 'Behind one': ['Partial', '3 files left out', 'Refresh now'] };
  for (const [name, [label, words, action]] of Object.entries(expected)) {
    const card = `[...document.querySelectorAll('.cards > li')].find(node => node.querySelector('h3').innerText.startsWith(${JSON.stringify(name)}))`;
    // The first folder of the list, by name, is open already.
    if (name !== 'Behind one') await page.user.press(`document.querySelector(${JSON.stringify(`[aria-label="Actions for ${name}"]`)})`);
    await page.user.see(`${card}.querySelector('.card-more')`);
    const shown = await page.user.see(`${card}.innerText.replace(/\\s+/g, ' ')`);
    for (const part of [label, words, action]) assert.ok(shown.includes(part), `${name}: ${part} in ${shown}`);
  }
  await page.press('Rebuild', 'Broken one');
  await page.user.see(`document.body.innerText.match(/AIRK is indexing saved changes/g)?.length === 1`);
  assert.deepEqual(page.sent('recovery.plan_create'), [{ plan_create: { request: { selection: { selected: [hex('14', 64)] }, operation: 'rebuild' } } }]);
  await page.read();
});

test('a state that settles after the work has ended is read again without a press', options, async t => {
  const state = { ...none(), folders: [folder(11, 'Exporter', 'D:\\a', { health: 'stale' })] }, page = await shellPage(t, { state });
  await page.see('AIRK may have missed changes.');
  state.folders[0].health = 'ready';
  await page.see('The index matches the saved files.');
  const reads = page.sent('indexes.status').length;
  assert.ok(reads >= 2 && reads <= 4, `${reads} reads`);
});

test('a folder waiting for a resident place is checked again without a press', options, async t => {
  const state = { ...none(), folders: [folder(11, 'Project notes', 'D:\\work\\notes')] };
  const page = await shellPage(t, { state, ask: (operation, _body, state) => {
    if (operation !== 'indexes.status' || state.placeAvailable) return undefined;
    const error = { code: 'scoped_connection_unavailable', retryable: true, resident_limit: 2, retry_after_ms: 2000, message: 'An internal service message.' };
    return { status: 'tool_result', result: { isError: true, structuredContent: { error } } };
  } });
  await page.see('AIRK is busy with other folders and will check this index again shortly.');
  await page.user.see(`document.querySelector('.cards > li h3 .pill.quiet')?.innerText === 'Unknown'`);
  assert.doesNotMatch(await page.read(), /internal service message/i);

  const pictures = process.env.AIRK_F9_CARD_PICTURES;
  if (pictures) {
    for (const scheme of ['light', 'dark']) {
      await page.browser.call('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: scheme }] });
      await page.user.see(`matchMedia('(prefers-color-scheme: ${scheme})').matches`);
      const clip = await page.browser.evaluate(`(() => {
        const { x, y, width, height } = document.querySelector('.cards > li').getBoundingClientRect();
        return { x: x - 8, y: y - 8, width: width + 16, height: height + 16, scale: 1 };
      })()`);
      const { data } = await page.browser.call('Page.captureScreenshot', { format: 'png', clip });
      await writeFile(join(pictures, `resident-place-${scheme}.png`), Buffer.from(data, 'base64'));
    }
  }

  state.placeAvailable = true;
  await page.see('The index matches the saved files.');
  assert.ok(page.sent('indexes.status').length >= 2);
});

test('the state of a folder arrives without moving the actions below it', options, async t => {
  const gate = held(), state = { ...none(), folders: [folder(11, 'Exporter', 'D:\\a')] };
  const page = await shellPage(t, { state, ask: (operation, _body, state) => operation === 'indexes.status' && !state.readable ? gate.ask() : undefined });
  const places = () => page.browser.evaluate(`[...document.querySelectorAll('.card-more .card-row:first-child button.link')].map(node => { const { left, top } = node.getBoundingClientRect(); return [node.innerText.trim(), Math.round(left), Math.round(top)]; })`);
  await page.see('AIRK is reading the state of this index.');
  const before = await places();
  assert.deepEqual(before.map(([name]) => name), ['Refresh now', 'Review exclusions', 'Storage and removal']);
  page.state.readable = true;
  gate.release(undefined);
  await page.see('The index matches the saved files.');
  assert.deepEqual(await places(), before);
});

test('watching is one switch, and refresh asks for one index job', options, async t => {
  const page = await shellPage(t);
  await page.press('Watch files in Exporter');
  await page.user.see(`document.querySelector('[aria-label="Watch files in Exporter"]').getAttribute('aria-checked') === 'false'`);
  await page.press('Refresh now', 'Exporter');
  await page.see('Stop indexing');
  assert.deepEqual(page.sent('indexes.watch'), [{ configure_watch: { project: hex('11', 64), enabled: false } }]);
  assert.deepEqual(page.sent('jobs.enqueue'), [{ enqueue: { project: hex('11', 64), kind: 'index' } }]);
});

test('sharing stays off until it is reviewed, and an exception closes a subfolder for every client', options, async t => {
  const page = await shellPage(t);
  await page.row('Specs', 'Change');
  await page.see('AI agents cannot read this folder.');
  await page.press('Specs is available to AI agents');
  await page.press('Add subfolder');
  await page.type('Subfolder', 'D:\\work\\payments\\Drafts');
  await page.press('Add exception');
  await page.see('Review sharing before saving.');
  assert.equal(page.sent('catalog.preview').length, 0);
  await page.press('Review changes');
  await page.see('Every local MCP client can read Specs.');
  await page.see('Drafts stays closed.');
  assert.deepEqual(page.sent('catalog.preview'), [{ catalog_preview: { request: { expected_catalog_revision: 41, operation: {
    operation: 'set_agent_availability', id: SPECS, expected_revision: null, enabled: true, exclusions: [{ index_id: SPECS, source_root_id: SPECS_ROOT, path: 'Drafts' }] } } } }]);
  await page.press('Save sharing');
  await page.see('Sharing for Specs is saved. New reads follow it now.');
  await page.see('All indexed content is available except the subfolders listed here.');
  await page.read();
  const [applied] = page.sent('catalog.apply');
  assert.deepEqual([applied.review, applied.method.catalog_apply.preview_digest], [REVIEW, DIGEST]);
});

test('an exception stays under an enabled folder, and removing it is a reviewed change too', options, async t => {
  const page = await shellPage(t);
  await page.row('Exporter', 'Manage exceptions');
  await page.see('private-notes');
  await page.press('Remove the exception private-notes');
  await page.see('No exceptions.');
  await page.press('Cancel');
  await page.see('private-notes');
  assert.equal(page.sent('catalog.preview').length, 0);
  await page.press('Remove the exception private-notes');
  await page.press('Review changes');
  await page.press('Save sharing');
  await page.see('Sharing for Exporter is saved.');
  assert.deepEqual(page.sent('catalog.apply')[0].method.catalog_apply.request.operation, { operation: 'set_agent_availability', id: EXPORTER, expected_revision: 3, enabled: true, exclusions: [] });
});

test('a folder that was replaced on the disk says that agents cannot read it, and its owner settles it', options, async t => {
  const state = payments();
  state.folders[0].sharing.review = 'root_replaced';
  const page = await shellPage(t, { state });
  await page.see('The folder changed on the disk, so AI agents cannot read it now.');
  await page.row('Exporter', 'Manage exceptions');
  await page.see('Another folder is now at this path');
  // What is saved says On. The hold is stronger, so nothing here calls the folder available.
  await page.see('AI agents cannot read this folder.');
  assert.doesNotMatch(await page.read(), /All indexed content|All clients/);
  await page.press('Keep these choices');
  await page.press('Review changes');
  await page.see('Save sharing');
  await page.read();
});

test('two changed folders are reviewed one after the other, each at its own revision', options, async t => {
  const page = await shellPage(t);
  await page.row('Specs', 'Change');
  await page.press('Specs is available to AI agents');
  await page.press('Importer is available to AI agents');
  for (const [name, more] of [['Importer', true], ['Specs', false]]) {
    await page.press('Review changes');
    await page.see(`Review sharing for ${name}`);
    if (more) await page.see('You review 1 more folder after this one.');
    await page.press('Save sharing');
    await page.see(`Sharing for ${name} is saved.`);
  }
  assert.deepEqual(page.sent('catalog.preview').map(call => call.catalog_preview.request.expected_catalog_revision), [41, 42]);
});

test('a change elsewhere stops a review and applies nothing, and the next review works', options, async t => {
  const answers = [refusal('catalog_revision_changed')];
  const page = await shellPage(t, { ask: operation => operation === 'catalog.apply' ? answers.shift() : undefined });
  await page.row('Specs', 'Change');
  await page.press('Specs is available to AI agents');
  await page.press('Review changes');
  await page.press('Save sharing');
  await page.see('The folder list changed. Reload it, then try again.');
  await page.press('Review again');
  await page.press('Review changes');
  await page.press('Save sharing');
  await page.see('Sharing for Specs is saved.');
  await page.read();
});

test('an exclusion of an approved folder names the folder before it runs and can be taken back', options, async t => {
  const page = await shellPage(t);
  await page.row('Exporter', 'Review exclusions');
  await page.see('Nothing is excluded here.');
  await page.type('Folder or file to exclude', 'docs/drafts');
  await page.press('Exclude');
  await page.see('leaves the index of Exporter, for you and for AI agents.');
  assert.deepEqual(page.sent('catalog.source_draft')[0].catalog_source_mutation_draft.selection.change, { operation: 'trim_path', source_root_id: EXPORTER_ROOT, kind: 'subtree', path: 'docs/drafts' });
  await page.type('Type Exporter to confirm', 'Exporter');
  await page.press('Exclude and update the index');
  await page.see('docs/drafts is excluded.');
  assert.equal(page.sent('catalog.apply')[0].confirm_text, 'Exporter');
  await page.press('Remove the exclusion docs/drafts');
  await page.see('AI agents can then read it too, unless an exception covers it.');
  await page.read();
  // Each review gives the focus back to the control that asked for it, and to the path field when that is gone.
  const focusOn = name => page.user.see(`document.activeElement !== document.body && document.activeElement === ${named(name)}`);
  await page.press('Cancel', 'Review the removed exclusion');
  await focusOn('Remove the exclusion docs/drafts');
  await page.type('Folder or file to exclude', 'build');
  await page.press('Exclude');
  await page.press('Cancel', 'Review the new exclusion');
  await focusOn('Folder or file to exclude');
  await page.press('Remove the exclusion docs/drafts');
  await page.type('Type Exporter to confirm', 'Exporter');
  await page.press('Include and index again');
  await page.see('docs/drafts is no longer excluded.');
  await page.see('Nothing is excluded here.');
  await focusOn('Folder or file to exclude');
});

test('removing a folder keeps its index, and deleting the stored index is a step of its own', options, async t => {
  const page = await shellPage(t);
  await page.row('Exporter', 'Storage and removal');
  await page.press('Review removal');
  await page.see('The index stays in C:\\Users\\Public\\airk\\exporter until you delete it.');
  await page.type('Type Exporter to confirm', 'exporter');
  assert.equal(await page.browser.evaluate(`[...document.querySelectorAll('button')].find(node => node.innerText === 'Remove folder').disabled`), true);
  await page.type('Type Exporter to confirm', 'Exporter');
  await page.press('Remove folder');
  await page.see('Exporter is removed. Its index is still stored.');
  await page.press('Folders', 'Location');
  await page.see('The index is still stored');
  await page.press('Review the stored index');
  await page.press('Review and delete');
  await page.see('AIRK deletes the index in C:\\Users\\Public\\airk\\exporter (214 MB in 312 files).');
  await page.see('AIRK deletes this folder’s usage counts.');
  await page.see('Your files in D:\\work\\exporter stay untouched.');
  assert.deepEqual(page.sent('catalog.preview').at(-1).catalog_preview.request.operation, { operation: 'purge_index', id: EXPORTER, expected_definition_revision: 5 });
  await page.type('Type Exporter to confirm', 'Exporter');
  await page.press('Delete stored index');
  await page.see('AIRK is deleting the stored index.');
  // The deletion ends in the service, which then forgets the folder. The page finds out by itself.
  page.state.folders.splice(0, 1);
  await page.see('AIRK has deleted the stored index.');
  await page.press('Folders', 'Location');
  await page.gone('Removed folders');
  assert.deepEqual(page.sent('catalog.apply').map(call => [call.method.catalog_apply.request.operation.operation, call.confirm_text]), [['begin_index_source_change', 'Exporter'], ['purge_index', 'Exporter']]);
});

test('the deletion of an index is followed from its acknowledgement, also when the list fails once and then answers slowly', options, async t => {
  const state = payments(), old = folder(99, 'Old exporter', 'D:\\old', { removed: 'retained' });
  state.folders.push(old);
  let looks = 0;
  const page = await shellPage(t, { state, ask: async (operation, body) => {
    if (operation !== 'catalog.page' || old.removed !== 'purging' || body.catalog_page.request.kind !== 'indexes') return undefined;
    if (looks++ === 0) return refusal('service_busy');
    // Longer than the time between two looks.
    if (state.folders.includes(old)) state.folders.splice(state.folders.indexOf(old), 1);
    await new Promise(resolve => setTimeout(resolve, 3_000));
    return undefined;
  } });
  await page.press('Review the stored index');
  await page.press('Review and delete');
  await page.type('Type Old exporter to confirm', 'Old exporter');
  await page.press('Delete stored index');
  await page.see('AIRK is deleting the stored index.');
  await page.see('AIRK has deleted the stored index.');
  assert.ok(looks >= 2 && looks <= 3, `${looks} looks`);
});

for (const [outcome, width, words] of [
  ['ready', 1080, 'Ready. The index matches the saved files.'],
  ['unavailable', 390, 'Unknown.'],
]) {
  test(`Storage buttons stay in place when delayed index health is ${outcome}`, options, async t => {
    const sample = folder(11, 'Sample reports', 'D:\\examples\\reports'), health = held();
    t.after(() => health.release());
    const page = await shellPage(t, {
      state: { folders: [sample], groups: [], defaults: [] },
      ask: (operation, body) => operation === 'indexes.status' && body.index_id === sample.id ? health.ask() : undefined,
    });
    await page.browser.call('Emulation.setDeviceMetricsOverride', { width, height: 900, deviceScaleFactor: 1, mobile: false });
    await page.row(sample.name, 'Storage and removal');
    await health.arrived;
    await page.see('Storage and removal');
    await page.see('Checking…');
    const capture = async stage => {
      const output = process.env.AIRK_STORAGE_SHOTS;
      if (!output || outcome !== 'ready') return;
      for (const theme of ['light', 'dark']) {
        await page.browser.call('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: theme }] });
        const clip = await page.browser.evaluate(`document.fonts.ready.then(() => new Promise(done => requestAnimationFrame(() => {
          const card = [...document.querySelectorAll('.narrow-page .card')].find(card => card.querySelector('h3').textContent === 'Index');
          const { x, y, width, height } = card.getBoundingClientRect();
          done({ x: scrollX + x, y: scrollY + y, width, height, scale: 1 });
        })))`);
        const { data } = await page.browser.call('Page.captureScreenshot', { format: 'png', clip });
        await writeFile(join(output, `storage-${stage}-${theme}.png`), Buffer.from(data, 'base64'), { flag: 'wx' });
      }
      await page.browser.call('Emulation.setEmulatedMedia', { features: [] });
    };
    const places = () => page.browser.evaluate(`Object.fromEntries([...document.querySelectorAll('.narrow-page .card button')].map(button => {
      const { x, y, width, height } = button.getBoundingClientRect();
      return [button.textContent.trim(), { x, y, width, height }];
    }))`);
    const before = await places();
    await capture('checking');
    health.release(outcome === 'ready' ? undefined : refusal('index_status_unavailable'));
    await page.see(words);
    const after = await places();
    for (const label of ['Rename', 'Rebuild index', 'Move index', 'Review removal', 'Pause indexing']) {
      assert.ok(after[label], label);
      assert.deepEqual(after[label], before[label], label);
    }
    await capture('ready');
    await page.press('Move index');
    await page.see('Stored now in');
  });
}

test('an index moves to other storage after a review that names both places', options, async t => {
  const state = payments();
  state.folders[0].denies.push({ rule_id: 'rule_' + hex('41', 32), source_root_id: EXPORTER_ROOT, kind: 'subtree', path: 'docs/drafts' });
  const answers = [refusal('index_move_same_storage')], reload = held(), first = held(), old = state.folders[0].binding, asked = [];
  let moved = false;
  const page = await shellPage(t, { state, ask: (operation, body) => {
    if (operation === 'catalog.index_setup_apply') moved = true;
    if (moved) asked.push(body.progress?.project ?? body.watch?.project);
    return operation === 'catalog.index_move_draft' ? answers.shift()
      : moved && operation === 'catalog.page' ? reload.ask() : moved && operation === 'indexes.status' && body.index_id === EXPORTER ? first.ask() : undefined;
  } });
  await page.row('Exporter', 'Storage and removal');
  await page.press('Move index');
  await page.see('Stored now in');
  await page.type('New index storage', 'C:\\Users\\Public\\airk\\exporter');
  await page.press('Review move');
  await page.see('The index is already in this folder.');
  await page.type('New index storage', 'E:\\indexes\\exporter');
  await page.press('Review move');
  await page.see('Review the move of Exporter');
  const review = await page.read();
  for (const words of ['C:\\Users\\Public\\airk\\exporter', 'E:\\indexes\\exporter', 'searches and the Workbench cannot read Exporter', 'AIRK then deletes the old index.', '1 exclusion stay', 'Your files in D:\\work\\exporter stay untouched']) assert.ok(review.includes(words), words);
  assert.deepEqual(page.sent('catalog.index_move_draft').at(-1), { catalog_index_move_draft: { selection: { expected_catalog_revision: 41, index_id: EXPORTER, data_root: 'E:\\indexes\\exporter' } } });
  assert.equal(page.sent('catalog.index_setup_apply').length, 0);
  await page.press('Move index', 'Review the move of Exporter');
  await page.see('AIRK now keeps the index of Exporter in E:\\indexes\\exporter.');
  const [applied] = page.sent('catalog.index_setup_apply');
  assert.deepEqual([applied.review, applied.confirm_text, applied.method.catalog_index_setup_apply.draft.request.moves.index_id], [REVIEW, undefined, EXPORTER]);
  // Until the list is read again it knows the old index only, and its state is no progress of the new one.
  await reload.arrived;
  assert.ok(await page.browser.evaluate(`[...document.querySelectorAll('button')].find(node => node.innerText.trim() === 'Follow progress in Folders').disabled`));
  reload.release();
  await page.press('Follow progress in Folders');
  await first.arrived;
  await page.see('D:\\work\\exporter');
  assert.doesNotMatch(await page.browser.evaluate(`[...document.querySelectorAll('.cards > li')].find(node => node.querySelector('h3').innerText.startsWith('Exporter')).innerText`), /Ready|The index matches/);
  first.release();
  await page.see('AIRK is building the first index.');
  assert.ok(!asked.includes(old), 'The page still asks about the old index');
  await page.read();
});

test('a move with a lost answer is looked up, and a busy folder or too many exclusions are explained', options, async t => {
  const page = await shellPage(t, { ask: (operation, _body, state) => {
    if (operation === 'catalog.index_move_draft' && state.refuse) return refusal(state.refuse);
    if (operation === 'catalog.index_setup_apply') return { drop: true };
    if (operation === 'catalog.index_setup_receipt') return state.known ? { status: 'catalog_index_setup_receipt', receipt: { stage: 'ready', index_id: EXPORTER } } : { drop: true };
    return undefined;
  } });
  await page.row('Exporter', 'Storage and removal');
  await page.press('Move index');
  await page.type('New index storage', 'E:\\indexes\\exporter');
  for (const [code, said] of [['index_move_busy', 'Another change to this folder is not finished. After a move, wait until the new index is complete and AIRK has deleted the old one.'], ['index_setup_too_many_exclusions', 'This folder has more than 64 exclusions, so AIRK cannot move its index.']]) {
    page.state.refuse = code;
    await page.press('Review move');
    await page.see(said);
  }
  page.state.refuse = null;
  await page.press('Review move');
  await page.press('Move index', 'Review the move of Exporter');
  await page.press('Check what happened');
  await page.see('AIRK did not answer.');
  page.state.known = true;
  await page.press('Check what happened');
  await page.see('AIRK now keeps the index of Exporter in E:\\indexes\\exporter.');
  assert.equal(page.sent('catalog.index_setup_apply').length, 1);
  for (const call of page.sent('catalog.index_setup_receipt')) assert.equal(call.review, REVIEW);
});

test('a purge that somebody else started is explained', options, async t => {
  const state = payments();
  state.folders.push(folder(99, 'Old exporter', 'D:\\old', { removed: 'retained' }));
  const page = await shellPage(t, { state, ask: operation => operation === 'catalog.preview' ? refusal('index_purge_pending') : undefined });
  await page.press('Review the stored index');
  await page.press('Review and delete');
  await page.see('AIRK is already deleting this index.');
});

test('a group shows its locations, and an edit sends every location back', options, async t => {
  const state = payments(), [exporter, specs] = state.folders;
  state.groups = [group(55, 'Payments', [rule(exporter, '', 'repository'), rule(specs, 'Payments'), rule(specs, 'Payments/Drafts', 'exclude')])];
  const page = await shellPage(t, { path: '/admin/manage/groups', state });
  await page.see('1 repository + 1 folder · 1 exclusion');
  await page.see('Nested repositories are outside this group.');
  await page.press('Copy CLI command', 'Payments');
  assert.deepEqual(await page.copied(), ['airk search "words to find" --in group:Payments']);
  await page.press('Edit locations', 'Payments');
  await page.choose('Indexed folder', 'idx_' + hex('33', 32));
  await page.type('Path in this folder', 'src');
  await page.press('Add location');
  await page.press('Save locations');
  await page.see('1 repository + 2 folders · 1 exclusion');
  assert.deepEqual(page.sent('catalog.preview')[0].catalog_preview.request.operation, { operation: 'set_group_rules', id: PAYMENTS, expected_scope_revision: 10, rules: [
    { at: { index_id: EXPORTER, source_root_id: EXPORTER_ROOT, path: '' }, mode: 'repository' }, { at: { index_id: SPECS, source_root_id: SPECS_ROOT, path: 'Payments' }, mode: 'subtree' },
    { at: { index_id: SPECS, source_root_id: SPECS_ROOT, path: 'Payments/Drafts' }, mode: 'exclude' }, { at: { index_id: 'idx_' + hex('33', 32), source_root_id: 'src_' + hex('33', 32), path: 'src' }, mode: 'subtree' }] });
  assert.ok(page.sent('catalog.apply').every(call => call.method.catalog_apply.request.operation.operation !== 'set_agent_availability'));
  await page.read();
});

test('a group with the name of a folder says how each of them is named', options, async t => {
  const page = await shellPage(t, { path: '/admin/manage/groups', state: { ...payments(), groups: [] } });
  await page.press('New group');
  await page.type('Name', 'exporter');
  await page.see('A folder is called Exporter too. Searches and commands then need folder:Exporter or group:exporter.');
  await page.type('Name', 'Payouts');
  await page.user.see(`!document.body.innerText.includes('A folder is called')`);
});

test('a group is created, renamed and deleted, and only its deletion asks for the name', options, async t => {
  const page = await shellPage(t, { path: '/admin/manage/groups', state: { ...payments(), groups: [] } });
  await page.see('No groups yet');
  await page.press('New group');
  await page.type('Name', 'Payouts');
  assert.equal(await page.browser.evaluate(`[...document.querySelectorAll('button')].find(node => node.innerText === 'Create group').disabled`), true);
  await page.press('Add the whole folder');
  await page.press('Create group');
  await page.row('Payouts', 'Rename');
  await page.type('Group name', 'Settlements');
  await page.user.key('Enter');
  await page.see('Settlements');
  await page.row('Settlements', 'Delete group');
  await page.see('The folders, their indexes and your files stay as they are.');
  await page.type('Type Settlements to confirm', 'Settlements');
  await page.press('Delete group', 'Delete Settlements');
  await page.see('No groups yet');
  const changes = page.sent('catalog.apply').map(call => [call.method.catalog_apply.request.operation.operation, call.confirm_text]);
  assert.deepEqual(changes, [['create_group', undefined], ['rename_project', undefined], ['delete_project', 'Settlements']]);
});

test('Open Workbench takes the folder along without putting it in the address', options, async t => {
  const page = await shellPage(t);
  await page.press('Open Workbench', 'Exporter');
  await page.user.see(`document.querySelector('.ev-where-name strong')?.innerText === 'Exporter'`);
  assert.equal(await page.address(), '/admin/workbench');
});

test('a list that cannot be read says so, is not called empty, and is read again', options, async t => {
  const page = await shellPage(t, { ask: (operation, _body, state) => operation === 'catalog.page' && !state.readable ? refusal('service_busy', { retryable: true }) : undefined });
  await page.user.see(`document.querySelector('[role=alert]') !== null`);
  assert.doesNotMatch(await page.read(), /Add your first folder|No folder is approved/);
  page.state.readable = true;
  await page.press('Try again');
  await page.see('The index matches the saved files');
});

test('while the list is slow, the page says so and the tabs work', options, async t => {
  const gate = held(), page = await shellPage(t, { ask: (operation, _body, state) => operation === 'catalog.page' && !state.readable ? gate.ask() : undefined });
  await page.see('Reading your folders…');
  await page.tab('Diagnostics');
  await page.see('AIRK Service');
  page.state.readable = true;
  gate.release(undefined);
  await page.tab('Folders');
  await page.see('D:\\work\\exporter');
});

test('every Admin page has the header and the tabs, and names no internal thing', options, async t => {
  const page = await shellPage(t);
  for (const [tab, words, path] of [['Groups', 'Saved groups', 'groups'], ['Diagnostics', 'Service and diagnostics', 'diagnostics'], ['Agent setup', 'Agent setup', 'agents'], ['Usage', 'Agent tool calls', 'usage'], ['Folders', 'The index matches the saved files', 'folders']]) {
    await page.tab(tab);
    await page.user.see(`location.pathname === '/admin/manage/${path}'`);
    await page.see(words);
    assert.equal(await page.browser.evaluate(`[...document.querySelectorAll('nav[aria-label="AIRK"] a, nav[aria-label="Admin"] a')].map(node => node.innerText).join()`), 'Workbench,Admin,Help,Folders,Groups,Diagnostics,Agent setup,Usage');
    assert.deepEqual(await page.browser.evaluate(`[...document.querySelectorAll('[aria-current]')].map(node => node.innerText)`), ['Admin', tab]);
    await page.read();
  }
});

test('no Admin page runs past the side, however narrow it is', options, async t => {
  const page = await shellPage(t);
  const fits = async name => {
    for (const width of [240, 300, 390, 721]) {
      await page.browser.call('Emulation.setDeviceMetricsOverride', { width, height: 720, deviceScaleFactor: 1, mobile: false });
      // A table has a sideways scroll of its own. Everything else stays inside the window.
      const past = await page.browser.evaluate(`[...document.querySelectorAll('main *')].filter(node => node.checkVisibility() && !node.parentElement.closest('.scroll, .hidden-text, svg') && !node.matches('.hidden-text'))
        .filter(node => { const { width, right } = node.getBoundingClientRect(); return width > 1 && right > innerWidth + 0.5; }).map(node => node.className + ': ' + node.innerText?.slice(0, 60))`);
      assert.deepEqual(past, [], `${name} at ${width} px`);
    }
    await page.browser.call('Emulation.setDeviceMetricsOverride', { width: 1080, height: 800, deviceScaleFactor: 1, mobile: false });
  };
  await page.see('The index matches the saved files');
  await fits('Folders');
  await page.row('Exporter', 'Manage exceptions'); await page.see('private-notes'); await fits('Sharing');
  await page.press('Folders', 'Location'); await page.row('Exporter', 'Review exclusions'); await page.see('Nothing is excluded here'); await fits('Exclusions');
  await page.press('Folders', 'Location'); await page.row('Exporter', 'Storage and removal'); await page.see('Private storage'); await fits('Storage');
  await page.press('Move index'); await page.type('New index storage', 'E:\\indexes\\exporter'); await page.press('Review move'); await page.see('Review the move of Exporter'); await fits('Move index');
  await page.press('Folders', 'Location'); await page.press('Add folder'); await page.see('Approve a folder'); await fits('Add folder');
  await page.tab('Groups'); await page.see('Payments'); await fits('Groups');
  await page.press('Edit locations', 'Payments'); await page.see('Locations of Payments'); await fits('Edit locations');
  await page.tab('Diagnostics'); await page.see('AIRK Service'); await fits('Diagnostics');
  await page.tab('Agent setup'); await page.see('Install all 11'); await fits('Agent setup');
  await page.press('Choose skills'); await page.see('5 of 11 selected'); await fits('Choose skills');
  await page.press('Review 5 skills'); await page.see('Install 5'); await fits('Skill review');
  await page.press('Install 5'); await page.see('5 skills installed'); await page.press('View files'); await page.press('Review'); await page.see('Follow these steps.'); await fits('Skill result');
});

test('a folder whose first full pass failed shows Partial index without claiming the previous index is kept, and exclusions refusal names blocking jobs', options, async t => {
  const jobId = hex('4a', 64);
  const state = {
    ...none(),
    folders: [
      folder(11, 'Partial one', 'D:\\partial', { files: 32, health: 'ready' }),
      folder(12, 'Complete one', 'D:\\complete', { files: 120, health: 'missing' }),
    ],
  };
  const page = await shellPage(t, {
    state,
    ask: (operation, body) => {
      if (operation === 'indexes.status' && body.index_id === EXPORTER) {
        return {
          status: 'tools_call',
          result: {
            isError: false,
            structuredContent: {
              schema: 'airk.status/2',
              index_state: 'available',
              files: 32,
              publication: { token: `airk-r1:${hex('0e', 32)}:1:${hex('11', 64)}` },
              freshness: {
                state: 'unknown',
                reason: 'never_indexed',
                failure: 'storage_full',
                last_reconciled_unix_ms: null,
                checked_unix_ms: Date.now() - 30_000,
              },
            },
          },
        };
      }
      if (operation === 'catalog.source_draft') {
        return refusal('source_change_jobs_pending', {
          retryable: true,
          native: {
            status: 'source_change_busy',
            code: 'source_change_jobs_pending',
            busy: {
              index_id: EXPORTER,
              pending_jobs: 1,
              running_jobs: 1,
              jobs: [
                { id: jobId, kind: 'verify', state: 'running', automatic: false },
                { id: hex('5b', 64), kind: 'index', state: 'pending', automatic: false },
              ],
            },
          },
        });
      }
      return undefined;
    },
  });
  await page.see('Partial index');
  const shown = await page.read();
  assert.match(shown, /Partial one[\s\S]*Partial index[\s\S]*Only part of this folder is indexed so far/);
  assert.doesNotMatch(shown.split('Complete one')[0], /previous index is kept/);
  assert.match(shown.split('Complete one')[1], /The previous index is kept\./);

  await page.row('Partial one', 'Review exclusions');
  await page.see('Nothing is excluded here');
  await page.type('Folder or file to exclude', 'D:\\partial\\drafts');
  await page.press('Exclude');
  await page.see('Cannot change this folder while an integrity check you started is running and indexing is waiting, so nothing was changed. Wait for them to finish, then try again.');
  const alertText = await page.browser.evaluate(`document.querySelector('[role=alert]')?.innerText ?? ''`);
  assert.doesNotMatch(alertText, /idx_|airk job|Stop indexing/);
});

test('C3: paused folder in exclusion claim gap keeps polling without user action until settled, and paused failed exclusion offers Refresh now', options, async t => {
  const state = {
    ...none(),
    folders: [
      folder(11, 'ClaimGap', 'D:\\claimgap', { files: 40, health: 'ready' }),
      folder(12, 'PausedFailed', 'D:\\pausedfailed', { files: 40, health: 'ready' }),
    ],
  };
  const GAP_ID = state.folders[0].id;
  const FAIL_ID = state.folders[1].id;
  let gapReads = 0;
  let settled = false;
  const page = await shellPage(t, {
    state,
    ask: (operation, body) => {
      if (operation === 'indexes.status' && body.index_id === GAP_ID) {
        gapReads += 1;
        if (gapReads >= 2) settled = true;
        if (!settled) {
          return {
            status: 'tools_call',
            result: {
              isError: false,
              structuredContent: {
                schema: 'airk.index.status/3',
                index_state: 'unavailable',
                files: null,
                index_error: { code: 'source_policy_unavailable' },
                source_policy: { removal_pending: true, control_dependencies: ['source_policy'] },
                freshness: { describes: 'folder', state: 'unknown', reason: 'evidence_unavailable', checked_unix_ms: Date.now() },
              },
            },
          };
        }
        return {
          status: 'tools_call',
          result: {
            isError: false,
            structuredContent: {
              schema: 'airk.index.status/3',
              index_state: 'available',
              files: 35,
              publication: { token: `airk-r1:${hex('0e', 32)}:2:${hex('22', 64)}` },
              freshness: { describes: 'folder', state: 'current', reason: 'paused', last_reconciled_unix_ms: Date.now(), checked_unix_ms: Date.now() },
            },
          },
        };
      }
      if (operation === 'indexes.progress' && body.progress?.project === state.folders[0].binding) {
        return { observation: null, pending_job: null, queued_jobs: [], project_paused: true };
      }
      if (operation === 'catalog.policy_status' && body.catalog_policy_status?.index_id === GAP_ID) {
        return {
          index_id: GAP_ID,
          snapshot: { policy: { denies: [{ rule_id: 'r1', path: 'secret' }] }, application: null },
          job: { id: 'pol-gap', kind: 'configure', state: 'running', work: 'applying_exclusion', can_stop: false, retry: 'automatic' },
        };
      }
      if (operation === 'indexes.status' && body.index_id === FAIL_ID) {
        return {
          status: 'tools_call',
          result: {
            isError: false,
            structuredContent: {
              schema: 'airk.index.status/3',
              index_state: 'unavailable',
              files: null,
              index_error: { code: 'source_policy_unavailable' },
              source_policy: { removal_pending: true, control_dependencies: ['source_policy'] },
              freshness: { describes: 'folder', state: 'unknown', reason: 'evidence_unavailable', checked_unix_ms: Date.now() },
            },
          },
        };
      }
      if (operation === 'indexes.progress' && body.progress?.project === state.folders[1].binding) {
        return { observation: null, pending_job: null, queued_jobs: [], project_paused: true };
      }
      if (operation === 'catalog.policy_status' && body.catalog_policy_status?.index_id === FAIL_ID) {
        return {
          index_id: FAIL_ID,
          snapshot: { policy: { denies: [{ rule_id: 'r2', path: 'secret' }] }, application: null },
          job: { id: 'pol-fail', kind: 'configure', state: 'failed', work: 'applying_exclusion', can_stop: false, retry: 'none' },
        };
      }
      return undefined;
    },
  });

  // First read: ClaimGap is Updating (no Resume indexing, no Stop indexing) even though paused & progress is empty.
  await page.see('Applying an exclusion.');
  const firstCardButtons = await page.browser.evaluate(`[...document.querySelectorAll('li.card')[0].querySelectorAll('button')].map(b => b.innerText.trim())`);
  assert.ok(!firstCardButtons.includes('Resume indexing'), `must not offer Resume indexing during paused exclusion claim gap: ${JSON.stringify(firstCardButtons)}`);
  assert.ok(!firstCardButtons.includes('Stop indexing'), `must not offer Stop indexing during exclusion: ${JSON.stringify(firstCardButtons)}`);

  // Without ANY user click, Admin automatically polls again (~2s) and transitions ClaimGap to Paused (settled).
  await page.see('Indexing is paused. Searches use the last index.');
  assert.ok(gapReads >= 2, `expected automatic follow-up read without user action, got ${gapReads}`);

  // Expand PausedFailed (second card): must offer Refresh now, NOT Resume indexing!
  await page.press('Actions for PausedFailed');
  await page.see('Refresh the folder to try again.');
  const secondCardButtons = await page.browser.evaluate(`[...document.querySelectorAll('li.card')[1].querySelectorAll('button')].map(b => b.innerText.trim())`);
  assert.ok(secondCardButtons.includes('Refresh now'), `paused failed exclusion must offer Refresh now: ${JSON.stringify(secondCardButtons)}`);
  assert.ok(!secondCardButtons.includes('Resume indexing'), `paused failed exclusion must not offer Resume indexing: ${JSON.stringify(secondCardButtons)}`);
});
