// SPDX-License-Identifier: Apache-2.0
// The order of events in the shared Workbench: late replies, paging, changed
// revisions, previews, scopes and refresh. The test holds every reply itself, so
// nothing here waits for time.
import assert from 'node:assert/strict';
import test from 'node:test';
import { evidenceModules } from './evidenceModules.mjs';
import {
  LIST, NAMES, PARTIAL, STATUS, asked, at, cited, context, ended, file, found, id, mapped, match, overview, refused, related, selection, settle, symbol, workbench,
} from './evidenceWorkbench.mjs';

const { frame: { frame } } = await evidenceModules('frame');

const named = name => ({ kind: 'named', name });
const first = (query, more = {}) => ({ base: named('group:Payments'), search: { query, match: 'terms', kind: null, filters: {}, order: 'best' }, ...more });

test('a question goes to the service with its scope, and no view changes the reply', async () => {
  const page = await asked('  settlement date ');
  assert.deepEqual(page.last('search').request, { base: named('group:Payments'), locations: {},
    operation: { op: 'search', input: { query: 'settlement date', match: 'terms', kind: null, filters: {}, order: 'best', limit: 8, detail: false } } });
  await page.last('search').answer(found([match('b.rs', 'second by name'), match('a.rs', 'first by name')]));
  assert.deepEqual(page.rows(), ['second by name', 'first by name']);
  assert.deepEqual(page.c.state.panes.find.total, { kind: 'at_least', count: 40 });
});

test('the reply to an earlier question never replaces the later one', async () => {
  const page = await asked('first'), earlier = page.last('search');
  page.c.setQuery('find', 'second');
  page.c.submit('find');
  const later = page.last('search');
  assert.notEqual(later, earlier);
  assert.equal(earlier.signal.aborted, true);
  await later.answer(found([match('b.rs', 'answer to the second')]));
  await earlier.answer(found([match('a.rs', 'answer to the first')]));
  assert.deepEqual(page.rows(), ['answer to the second']);
  assert.equal(page.c.state.panes.find.phase, 'ready');
});

test('more results repeat the question with the page token and its revisions, and add to the list', async () => {
  const page = await asked(), sent = page.last('search').request;
  await page.last('search').answer(found([match('a.rs', 'a'), match('b.rs', 'b')], { continuation: 'page-2' }));
  page.c.toggle(page.c.state.panes.find.rows[0]);
  page.c.more();
  assert.deepEqual(page.last('search').request, { ...sent, continuation: 'page-2', context: context() });
  await page.last('search').answer(found([match('c.rs', 'c')]));
  assert.deepEqual(page.rows(), ['a', 'b', 'c']);
  // The first page starts checked. A later page never changes the choice.
  assert.deepEqual(page.c.state.panes.find.rows.filter(row => page.c.state.panes.find.checked.includes(row.key)).map(row => row.text), ['b']);
  assert.equal(page.c.state.panes.find.continuation, null);
});

for (const [name, reply] of [
  ['an expired page token', refused('continuation_invalid')], ['a replaced publication', refused('stale_continuation')],
  ['a page of another revision', found([match('c.rs', 'c')], { context: context('r2') })],
]) {
  test(`${name} keeps the listed rows, marks them and asks before it loads the current ones`, async () => {
    const page = await asked();
    await page.last('search').answer(found([match('a.rs', 'a')], { continuation: 'page-2' }));
    page.c.more();
    await page.last('search').answer(reply);
    const pane = page.c.state.panes.find;
    assert.deepEqual([page.rows(), pane.problem.kind, pane.problem.action, pane.continuation], [['a'], 'changed', 'reload', null]);
    const before = page.reads.length;
    page.c.more();
    assert.equal(page.reads.length, before);
    page.c.reload();
    assert.equal(page.last('search').request.continuation, undefined);
    await page.last('search').answer(found([match('n.rs', 'current')]));
    assert.deepEqual([page.rows(), page.c.state.panes.find.problem], [['current'], null]);
  });
}

// Previews
test('a preview that arrives after another row was opened is dropped', async () => {
  const page = await asked();
  await page.last('search').answer(found([match('a.rs', 'a'), match('b.rs', 'b')]));
  const [a, b] = page.c.state.panes.find.rows;
  page.c.openRow(a);
  const late = page.last('read');
  page.c.openRow(b);
  await page.last('read').answer(file('b.rs', 'text of b'));
  await late.answer(file('a.rs', 'text of a'));
  assert.equal(page.c.state.panes.find.preview.source.at.path, 'b.rs');
  assert.deepEqual(page.c.state.panes.find.preview.pages.map(output => output.text), ['text of b']);
});

test('a preview sends the context of its list back unchanged, on each page', async () => {
  const page = await asked();
  await page.last('search').answer(found([match('a.rs', 'a', 'h1', 'Specs')]));
  page.c.openRow(page.c.state.panes.find.rows[0]);
  const { base, operation, context: sent } = page.last('read').request, own = context();
  assert.deepEqual([base, operation.input.folder, operation.input.path, sent], [named('group:Payments'), 'Specs', 'a.rs', own]);
  await page.last('read').answer(file('a.rs', 'page one', 'Specs', {}, { continuation: 'more' }));
  page.c.morePreview();
  assert.deepEqual([page.last('read').request.continuation, page.last('read').request.context], ['more', own]);
  await page.last('read').answer(file('a.rs', 'page two', 'Specs', { citation: { ...cited('Specs', 'a.rs', 1), revision: 'r2' } }));
  const { preview } = page.c.state.panes.find;
  assert.deepEqual([preview.pages.map(output => output.text), preview.problem.title, preview.continuation], [['page one'], 'The index changed', null]);
});

for (const [name, reply] of [
  ['the same path in another folder', file('a.rs', 'wrong', 'Importer')], ['another file', file('b.rs', 'wrong', 'Specs')],
  ['another revision', file('a.rs', 'wrong', 'Specs', {}, { context: { scope: 'c4', publications: [{ index_id: id('Specs'), revision: 'r2' }] } })],
  ['another selection', file('a.rs', 'wrong', 'Specs', {}, { context: { scope: 'c5', publications: [{ index_id: id('Specs'), revision: 'r1' }] } })],
  ['no folder at all', file('a.rs', 'wrong', 'Specs', {}, { context: { scope: 'c4', publications: [] } })],
  ['a folder that moved meanwhile', file('a.rs', 'wrong', 'Specs', {}, { context: { ...context(), publications: context().publications.map(item => item.index_id === id('Importer') ? { ...item, revision: 'r2' } : item) } })],
  ['the same path in another source of the folder', file('a.rs', 'wrong', 'Specs', { at: { ...at('Specs', 'a.rs'), source_root_id: 'src_other' } })],
]) {
  test(`a preview that answers for ${name} is not shown`, async () => {
    const page = await asked();
    await page.last('search').answer(found([match('a.rs', 'a', 'h1', 'Specs')]));
    page.c.openRow(page.c.state.panes.find.rows[0]);
    await page.last('read').answer(reply);
    assert.deepEqual([page.c.state.panes.find.preview.pages, page.c.state.panes.find.preview.phase], [[], 'failed']);
  });
}

test('a reply with a path that no source can have is not shown', async () => {
  for (const path of ['../x.rs', '/etc/passwd', 'C:/x.rs', 'a\\b.rs', 'a//b.rs']) {
    const page = await asked();
    await page.last('search').answer(found([match(path, 'odd')]));
    assert.deepEqual([page.rows(), page.c.state.panes.find.problem.title], [[], 'AIRK sent an answer that this page cannot read'], path);
  }
});

test('Find and Map change each keep their own preview, whichever answers first', async () => {
  const page = await asked();
  await page.last('search').answer(found([match('a.rs', 'a')]));
  page.c.openRow(page.c.state.panes.find.rows[0]);
  const early = page.last('read');
  page.c.selectTab('map');
  page.c.submit('map');
  await page.last('map').answer(mapped([related({ citations: [cited('Importer', 'm.rs', 3)], subject: symbol('Importer', 'm.rs', 'date') })]));
  page.c.openRow(page.c.state.panes.map.rows[0]);
  await page.last('read').answer(file('m.rs', 'of the map', 'Importer'));
  await early.answer(file('a.rs', 'of the search'));
  assert.deepEqual([page.c.state.panes.map.preview.pages[0].text, page.c.state.panes.find.preview.pages[0].text], ['of the map', 'of the search']);
});

for (const [name, change] of [
  ['another question', page => { page.c.setQuery('find', 'other'); page.c.submit('find'); }], ['another folder', page => page.c.setBase('folder:Specs')],
  ['a filter', page => { page.c.openFilter(); page.c.setFilterDraft({ mode: 'exclude', exclude: '.md' }); page.c.applyFilter(); }],
  ['another order', page => page.c.setOrder('path')], ['another page size', page => page.c.setPageSize(20)], ['a cancel', page => page.c.cancel()], ['a closed page', page => page.c.dispose()],
]) {
  test(`${name} ends a restore of several pages, and its late page is dropped`, async () => {
    const earlier = await asked();
    await earlier.last('search').answer(found([match('a.rs', 'a')], { continuation: 'two' }));
    earlier.c.more();
    await earlier.last('search').answer(found([match('b.rs', 'b')]));
    earlier.c.dispose();
    const page = await workbench({ state: earlier.kept.state });
    await page.last('search').answer(found([match('a.rs', 'a')], { continuation: 'two' }));
    const late = page.last('search');
    assert.equal(late.request.continuation, 'two');
    change(page);
    assert.equal(late.signal.aborted, true);
    const newer = page.last('search');
    if (newer !== late) await newer.answer(found([match('n.rs', 'new')]));
    const shown = page.rows(), reads = page.reads.length;
    await late.answer(found([match('b.rs', 'late')]));
    assert.deepEqual([page.rows(), page.reads.length], [shown, reads]);
    assert.ok(!shown.includes('late'));
  });
}

test('a filter, a sort and a page size ask the service again and never change the rows here', async () => {
  const page = await asked();
  await page.last('search').answer(found([match('a.rs', 'a')]));
  page.c.openFilter();
  page.c.setFilterDraft({ mode: 'only', only: 'XLSX, .md' });
  page.c.applyFilter();
  assert.deepEqual(page.last('search').request.operation.input.filters, { extensions: ['.xlsx', '.md'] });
  await page.last('search').answer(found([], {}, { total: { kind: 'exact', count: 0 }, filtered: { hidden: ['code'], hid_every_match: true } }));
  assert.deepEqual([page.rows(), page.c.state.panes.find.hidEveryMatch], [[], true]);
  page.c.clearFilters();
  page.c.setOrder('path');
  page.c.setPageSize(20);
  const { input } = page.last('search').request.operation;
  assert.deepEqual([input.filters, input.order, input.limit], [{}, 'path', 20]);
  assert.equal(page.kept.preferences.per_page_find, 20);
});

test('both kinds of filter stay when the user changes only one of them', async () => {
  const filters = { extensions: ['.xlsx'], exclude_extensions: ['.md'], categories: ['documents'], exclude_categories: ['tests'] };
  const page = await workbench({ opening: first('payout', { search: { ...first('payout').search, filters } }) });
  await page.last('search').answer(found([]));
  page.c.openFilter();
  page.c.setFilterDraft({ languages: 'rust' });
  page.c.applyFilter();
  assert.deepEqual(page.last('search').request.operation.input.filters, { ...filters, languages: ['rust'] });
});

test('an overview that is not served yet says so, and Find still answers', async () => {
  const page = await workbench();
  page.c.setBase('group:Payments');
  await page.last('overview').answer({ kind: 'not_served' });
  assert.deepEqual([page.c.state.panes.overview.problem.kind, page.c.state.panes.overview.problem.title], ['not_served', 'Overview is not yet available']);
  page.c.selectTab('find');
  page.c.setQuery('find', 'payout');
  page.c.submit('find');
  await page.last('search').answer(found([match('a.rs', 'a')]));
  assert.deepEqual(page.rows(), ['a']);
});

test('nothing is read before a scope is chosen, and the question waits for it', async () => {
  const page = await workbench({ opening: { search: { query: 'payout', match: 'phrase', kind: null, filters: {}, order: 'path' }, base: null } });
  assert.equal(page.reads.length, 0);
  assert.equal(page.c.state.panes.find.problem.kind, 'where');
  page.c.setBase('folder:Specs');
  const { base, operation } = page.last('search').request;
  assert.deepEqual([base, operation.input.query, operation.input.match, operation.input.order], [named('folder:Specs'), 'payout', 'phrase', 'path']);
});

test('an empty or too long question stays on the page', async () => {
  const page = await asked('   ');
  assert.equal(page.last('search'), undefined);
  assert.equal(page.c.state.announcement, 'Type what to find.');
  page.c.setQuery('find', 'é'.repeat(300));
  page.c.submit('find');
  assert.equal(page.last('search'), undefined);
  assert.equal(page.c.state.panes.find.problem.title, 'This question is too long');
});

test('cancel ends the read and keeps the question', async () => {
  const page = await asked(), read = page.last('search');
  page.c.cancel();
  assert.equal(read.signal.aborted, true);
  await read.answer(found([match('a.rs', 'too late')]));
  assert.deepEqual([page.rows(), page.c.state.find.asked, page.c.state.panes.find.problem.title], [[], 'settlement date', 'Search cancelled']);
});

test('a service that is stopped keeps the first question until the user tries again', async () => {
  let running = false;
  const page = await workbench({ opening: first('payout'), scopes: async () => running ? { kind: 'ok', value: LIST } : { kind: 'unreachable' } });
  assert.deepEqual([page.reads.length, page.c.state.scopes.phase, page.c.state.scopes.problem.text], [0, 'failed', 'If it is stopped, run airk service start. Then try again.']);
  running = true;
  page.c.retry();
  await settle();
  assert.equal(page.last('search').request.operation.input.query, 'payout');
});

// Refresh
test('refresh keeps the earlier results on screen and then asks the same question from page one', async () => {
  const page = await asked();
  await page.last('search').answer(found([match('a.rs', 'a'), match('b.rs', 'b')], { continuation: 'page-2' }));
  page.c.requestRefresh();
  assert.deepEqual(page.refreshes[0].folders, NAMES.map(id));
  assert.deepEqual(page.rows(), ['a', 'b']);
  await page.refreshes[0].answer({ kind: 'ok', value: { failed: [], finished: NAMES.map(name => ended(name)) } });
  const { request } = page.last('search');
  assert.deepEqual([request.continuation, request.context], [undefined, undefined]);
  // One file changed, so its citation is another one. Only the unchanged one stays checked.
  await page.last('search').answer(found([match('a.rs', 'a'), match('b.rs', 'b, changed', 'h2')]));
  assert.deepEqual(page.c.state.panes.find.rows.filter(row => page.c.state.panes.find.checked.includes(row.key)).map(row => row.text), ['a']);
  assert.equal(page.c.state.refresh, null);
});

test('a search of a whole base names the finished refresh of every folder, and nothing else does', async () => {
  const whole = NAMES.map(name => ended(name)), job = name => ({ index_id: id(name), job_id: 'j', attempt: 1, publication: 'r2' });
  const again = async (page, finished) => {
    page.c.requestRefresh();
    if (page.c.state.dialog) page.c.refresh(page.c.state.dialog.folders.map(folder => folder.id));
    await page.refreshes.at(-1).answer({ kind: 'ok', value: { failed: [], finished } });
  };
  const page = await asked();
  await page.last('search').answer(found([match('a.rs', 'a')]));
  await again(page, whole);
  // In the order of the folder IDs, which is not the order of the list.
  assert.deepEqual(page.last('search').request.refresh, ['Exporter', 'Importer', 'Specs'].map(job));
  // The refresh belongs to that one page. The next page and a new question do not repeat it.
  await page.last('search').answer(found([match('a.rs', 'a')], { continuation: 'page-2' }));
  page.c.more();
  assert.equal('refresh' in page.last('search').request, false);
  await page.last('search').answer(found([match('b.rs', 'b')]));
  page.c.reload();
  assert.equal('refresh' in page.last('search').request, false);
  await page.last('search').answer(found([match('a.rs', 'a')]));
  // Two of three folders do not make the whole base current.
  await again(page, whole.slice(0, 2));
  assert.equal('refresh' in page.last('search').request, false);

  const part = await workbench({ opening: first('settlement', { locations: { include: [{ folder: 'Specs', path: 'docs', mode: 'subtree' }] } }) });
  await part.last('search').answer(found([match('a.rs', 'a')]));
  await again(part, whole);
  assert.equal('refresh' in part.last('search').request, false);

  const map = await asked();
  map.c.selectTab('map');
  map.c.submit('map');
  await map.last('map').answer(mapped([related()]));
  await again(map, whole);
  assert.equal('refresh' in map.last('map').request, false);
});

test('a refresh that no longer fits the base is left out, and the question is asked once more', async () => {
  const page = await asked();
  await page.last('search').answer(found([match('a.rs', 'a')]));
  page.c.requestRefresh();
  await page.refreshes[0].answer({ kind: 'ok', value: { failed: [], finished: NAMES.map(name => ended(name)) } });
  const sent = page.last('search').request, reads = page.reads.length;
  await page.last('search').answer(refused('invalid_arguments'));
  const { refresh, ...question } = sent;
  assert.equal(refresh.length, 3);
  assert.deepEqual([page.reads.length, page.last('search').request], [reads + 1, question]);
  await page.last('search').answer(found([match('n.rs', 'current')]));
  assert.deepEqual([page.rows(), page.c.state.panes.find.problem], [['current'], null]);
});

test('a refresh names each folder without a new index and says why', async () => {
  const page = await asked(), failed = (name, reason) => ({ id: id(name), reason, code: null });
  await page.last('search').answer(found([match('a.rs', 'a')]));
  const reads = page.reads.length;
  for (const [value, message, asks] of [
    [{ finished: [], failed: [failed('Specs', 'failed')] }, 'Specs: refresh failed. Specs still answers from the earlier index.', 0],
    [{ finished: [], failed: NAMES.map(name => failed(name, 'cancelled')) }, 'Exporter, Specs and Importer: refresh cancelled. Exporter, Specs and Importer still answer from the earlier index.', 0],
    [{ finished: [], failed: [failed('Specs', 'unknown')] }, 'Specs: the answer was lost, so it is not known whether the refresh ran.', 0],
    [{ finished: [ended('Specs', null)], failed: [] }, 'Specs: the refresh ended without a new index. Specs still answers from the earlier index.', 0],
    [{ finished: [ended('Exporter')], failed: [failed('Specs', 'cancelled')] }, 'Specs: refresh cancelled. Specs still answers from the earlier index.', 1],
  ]) {
    page.c.requestRefresh();
    await page.refreshes.at(-1).answer({ kind: 'ok', value });
    assert.deepEqual([page.c.state.refresh.message, page.reads.length - reads], [message, asks]);
  }
});

test('a refresh reloads only an answer that used one of the refreshed folders', async () => {
  const page = await asked(), only = name => ({ context: { scope: 'c4', publications: [{ index_id: id(name), revision: 'r1' }] } });
  await page.last('search').answer(found([match('a.rs', 'a')], { ...only('Exporter'), continuation: 'two' }));
  page.c.selectTab('map');
  page.c.submit('map');
  await page.last('map').answer(mapped([related()]));
  page.c.selectTab('overview');
  await page.last('overview').answer(overview([], only('Exporter')));
  page.c.requestRefresh();
  const { find, overview: shown } = page.c.state.panes, reads = page.reads.length;
  await page.refreshes[0].answer({ kind: 'ok', value: { failed: [], finished: [ended('Specs')] } });
  // Find and Overview read Exporter alone. The change map read all three, so it is read again when it is opened.
  assert.deepEqual([page.reads.length, page.c.state.panes.map.status], [reads, null]);
  assert.ok(page.c.state.panes.find === find && page.c.state.panes.overview === shown);
  page.c.requestRefresh();
  await page.refreshes[1].answer({ kind: 'ok', value: { failed: [], finished: [ended('Exporter')] } });
  assert.deepEqual([page.reads.length, page.last('overview').request.context, page.c.state.panes.find.status], [reads + 1, undefined, null]);
});

const PROGRESS = { cancel: 'none', folders: NAMES.map(name => ({ id: id(name), job_id: 'j1', state: 'running', phase: 'extracting', processed: 3, total: null, paused: false, stalled: false })) };
test('a cancelled refresh follows a job that would not stop to its end', async () => {
  const page = await asked();
  await page.last('search').answer(found([match('a.rs', 'a')]));
  page.c.requestRefresh();
  const [{ watch, answer }] = page.refreshes;
  watch.onProgress(PROGRESS);
  page.c.cancelRefresh();
  assert.deepEqual([page.c.state.refresh.phase, watch.cancel.aborted, watch.signal.aborted], ['cancelling', true, false]);
  watch.onProgress({ ...PROGRESS, cancel: 'refused' });
  assert.match(page.c.state.refresh.message, /could not cancel every job/);
  await answer({ kind: 'ok', value: { failed: [], finished: NAMES.map(name => ended(name)) } });
  assert.equal(page.c.state.refresh, null);
});

test('a page that was away follows the same jobs further and starts none', async () => {
  const page = await asked();
  await page.last('search').answer(found([match('a.rs', 'a')]));
  page.c.requestRefresh();
  page.refreshes[0].watch.onProgress(PROGRESS);
  page.c.suspend('hidden');
  assert.equal(page.refreshes[0].watch.signal.aborted, true);
  page.c.resume();
  assert.equal(page.refreshes.length, 1);
  await page.last('search').answer(found([match('a.rs', 'a')]));
  assert.deepEqual([page.refreshes.length, page.refreshes[1].watch.from], [2, PROGRESS]);
});

test('a search of part of a folder asks before it refreshes the whole folder', async () => {
  const page = await workbench({ opening: { base: named('folder:Specs'), locations: { include: [{ mode: 'subtree', at: { folder: 'Specs', path: 'drafts' } }] } } });
  page.c.requestRefresh();
  assert.equal(page.refreshes.length, 0);
  assert.deepEqual([page.c.state.dialog.kind, page.c.state.dialog.folders.map(folder => folder.name)], ['refresh', ['Specs']]);
});

// Where to search
const TWO = { ...LIST, folders: LIST.folders.map(folder => folder.name === 'Specs' ? { ...folder, roots: [...folder.roots, { id: 'src_shared', primary: false, alias: 'shared', path: 'D:\\shared' }] } : folder) };
const pick = (folder, path, mode) => ({ folder, path: path || '.', at: at(folder, path), mode });

test('an exclusion without a folder is shown, and nothing is applied until the user settles it', async () => {
  const locations = { include: [{ mode: 'subtree', at: { folder: 'Specs', path: 'api' } }], exclude: [{ path: 'secret' }] };
  const page = await workbench({ opening: first('payout', { locations }) });
  // The question goes out as it came, so the service can refuse it. Nothing is dropped.
  assert.deepEqual(page.last('search').request.locations, locations);
  await page.last('search').answer(refused('location_folder_required', { details: { kind: 'candidates', names: ['folder:Exporter', 'folder:Specs'] } }));
  page.c.openWhere();
  assert.deepEqual(page.c.state.dialog.draft.unresolved, [{ mode: 'exclude', at: { path: 'secret' }, folders: NAMES }]);
  const reads = page.reads.length;
  page.c.applyWhere();
  page.c.saveAs(true);
  page.c.setGroupName('Payouts');
  page.c.applyWhere();
  await settle();
  assert.deepEqual([page.reads.length, page.groups.length, page.c.state.dialog.kind], [reads, 0, 'where']);
  page.c.placeUnresolved(0, 'Exporter');
  const { unresolved, choices } = page.c.state.dialog.draft;
  assert.deepEqual([unresolved, choices.map(({ folder, path, mode }) => [folder, path, mode])], [[], [['Specs', 'api', 'subtree'], ['Exporter', 'secret', 'exclude']]]);
  page.c.saveAs(false);
  page.c.applyWhere();
  assert.deepEqual(page.last('search').request.locations.exclude, [{ folder: 'Exporter', path: 'secret' }]);
});

test('an unplaced location can be removed, and a source that is not in the list stays unplaced', async () => {
  const page = await workbench({ list: TWO, opening: { base: named('group:Payments'), locations: { exclude: [{ folder: 'Specs', path: '@absent/x' }, { folder: 'Specs', path: '@shared/y' }] } } });
  page.c.openWhere();
  const { unresolved, choices } = page.c.state.dialog.draft;
  assert.deepEqual([unresolved, choices.map(choice => choice.at.source_root_id)], [[{ mode: 'exclude', at: { folder: 'Specs', path: '@absent/x' }, folders: [] }], ['src_shared']]);
  page.c.placeUnresolved(0, 'Importer');
  assert.equal(page.c.state.dialog.problem, 'Importer has no source with this name. Choose another folder, or remove the location.');
  page.c.removeUnresolved(0);
  page.c.applyWhere();
  assert.deepEqual(page.last('overview').request.locations, { exclude: [{ folder: 'Specs', path: '@shared/y' }] });
});

test('a group whose rules were not all read, or that needs review, is not copied into a new group', () => {
  const draft = { base: named('group:Payments'), entire: true, choices: [], unresolved: [] }, group = more => ({ ...LIST, groups: [{ ...LIST.groups[0], ...more }] });
  assert.equal(selection.groupRules(draft, LIST).rules.length, 3);
  for (const more of [{ complete: false }, { needs_review: true }]) assert.ok('problem' in selection.groupRules(draft, group(more)), JSON.stringify(more));
  assert.ok('problem' in selection.groupRules({ ...draft, unresolved: [{ mode: 'exclude', at: { path: 'x' }, folders: NAMES }] }, LIST));
});

test('an answer to a saved group never replaces a newer choice', async () => {
  const page = await asked();
  await page.last('search').answer(found([match('a.rs', 'a')]));
  page.c.openWhere();
  page.c.saveAs(true);
  page.c.setGroupName('Payouts');
  page.c.applyWhere();
  assert.equal(page.c.state.dialog.saving, true);
  page.c.closeDialog();
  page.c.openWhere();
  assert.equal(page.groups[0].signal.aborted, true);
  await page.groups[0].answer({ kind: 'ok', value: { name: 'Payouts' } });
  assert.deepEqual([page.c.state.base.name, page.c.state.dialog.kind, page.c.state.dialog.saving, page.rows()], ['group:Payments', 'where', false, ['a']]);
});

/** A page of the location tree. What lies below one directory is read from its folder alone, so only that folder is in the reply. */
const places = (rows, revision = 'r1', folders = NAMES) => ({ kind: 'ok', value: { status: { ...STATUS, members: STATUS.members.filter(member => folders.includes(member.name)).map(member => ({ ...member, revision })) }, total: { kind: 'exact', count: rows.length },
  rows: rows.map(([name, path]) => ({ at: at(name, path), path: path || '.', kind: path ? 'directory' : 'root', level: path ? 1 : 0, children: true, coverage: 'complete' })) } });
test('a branch names only the folder it was read from, and each one is drawn', async () => {
  const page = await workbench({ heldTree: true });
  page.c.setBase('group:Payments');
  page.c.openWhere();
  await page.trees[0].answer(places([['Exporter', ''], ['Specs', '']]));
  const [exporter, specs] = page.c.state.dialog.branches[''].rows, key = selection.atKey(specs.at);
  page.c.expand(exporter);
  await page.trees[1].answer(places([['Exporter', 'src']], 'r1', ['Exporter']));
  page.c.expand(specs);
  const next = places([['Specs', 'open']], 'r1', ['Specs']);
  next.value.continuation = 'two';
  await page.trees[2].answer(next);
  page.c.loadBranch(key);
  assert.deepEqual([page.trees[3].request.input.parent, page.trees[3].request.continuation], [{ folder: 'Specs', path: '.' }, 'two']);
  await page.trees[3].answer(places([['Specs', 'paid']], 'r1', ['Specs']));
  const { branches, restarted } = page.c.state.dialog;
  assert.deepEqual([Object.values(branches).flatMap(branch => branch.rows.map(row => row.at.path)), restarted, page.trees.length], [['', '', 'src', 'open', 'paid'], false, 4]);
  // The names of every folder are still known, so a row of the first level can be chosen.
  page.c.choosePlace(exporter, 'subtree');
  assert.deepEqual(page.c.state.dialog.draft.choices.map(choice => choice.folder), ['Exporter']);
  // Its own folder with another revision starts the list again, also on a next page.
  page.c.expand(exporter);
  page.c.expand(page.c.state.dialog.branches[selection.atKey(exporter.at)].rows[0]);
  await page.trees[4].answer(places([['Exporter', 'src/new']], 'r2', ['Exporter']));
  assert.deepEqual([page.c.state.dialog.restarted, page.c.state.dialog.draft.choices.length], [true, 1]);
});

test('branches of two indexes are never drawn as one tree', async () => {
  const page = await workbench({ heldTree: true });
  page.c.setBase('group:Payments');
  page.c.openWhere();
  await page.trees[0].answer(places([['Exporter', ''], ['Specs', '']]));
  for (const row of page.c.state.dialog.branches[''].rows) page.c.expand(row);
  assert.deepEqual(page.trees.slice(1).map(tree => tree.request.input.parent), [{ folder: 'Exporter', path: '.' }, { folder: 'Specs', path: '.' }]);
  await page.trees[2].answer(places([['Specs', 'new']], 'r2', ['Specs']));
  const { branches, expanded, restarted } = page.c.state.dialog;
  assert.deepEqual([Object.keys(branches), expanded, restarted, page.trees.length], [[''], [], true, 4]);
  assert.equal(page.trees[1].signal.aborted, true);
  await page.trees[1].answer(places([['Exporter', 'late']], 'r1', ['Exporter']));
  await page.trees[3].answer(places([['Exporter', ''], ['Specs', '']], 'r2'));
  assert.deepEqual(page.c.state.dialog.branches[''].rows.map(row => row.at.index_id), [id('Exporter'), id('Specs')]);
});

test('the active file offers its folder and its nearest repository, and only a complete list proves the nearest', async () => {
  const list = (paths, more = {}) => ({ rows: paths.map(path => ({ at: at('Exporter', path), path, kind: 'repository', level: 1, children: false, coverage: 'complete' })), total: { kind: 'exact', count: paths.length }, ...more });
  for (const [status, chosen] of [[STATUS, 'api/nested'], [PARTIAL, undefined]]) {
    const pages = [list(['api'], { continuation: 'two' }), list(['api/nested'])];
    const page = await workbench({ host: { activeSource: () => ({ at: at('Exporter', 'api/nested/src/x.rs'), unsaved: false }) },
      tree: async ({ input }) => ({ kind: 'ok', value: { status, ...(input.repositories_only ? pages.shift() : list([])) } }) });
    page.c.setBase('group:Payments');
    page.c.openWhere();
    page.c.chooseActive('repository');
    for (let turn = 0; turn < 4; turn++) await settle();
    assert.equal(page.c.state.dialog.draft.choices[0]?.path, chosen);
    if (chosen === undefined) assert.match(page.c.state.dialog.problem, /could not tell which repository/);
    page.c.chooseActive('folder');
    assert.equal(page.c.state.dialog.draft.choices.at(-1).path, 'api/nested/src');
  }
});

test('a repository choice stops at a nested checkout and an exclusion wins', () => {
  const draft = { base: named('folder:Exporter'), entire: false, choices: [pick('Exporter', 'api', 'repository'), pick('Exporter', 'api/old', 'exclude')], unresolved: [] };
  const nested = [at('Exporter', 'api'), at('Exporter', 'api/fixtures/demo')], check = path => selection.rowState(draft, { at: at('Exporter', path), path, kind: 'directory' }, nested).check;
  assert.deepEqual(['api', 'api/src', 'api/fixtures/demo', 'api/old/x', 'ui', ''].map(check), ['on', 'on', 'off', 'excluded', 'off', 'mixed']);
  assert.deepEqual(selection.toRequest(draft), { include: [{ mode: 'repository', at: { folder: 'Exporter', path: 'api' } }], exclude: [{ folder: 'Exporter', path: 'api/old' }] });
  assert.equal(selection.choiceSummary(draft.choices), '1 repository · 1 exclusion');
});

test('a group made from part of another group cannot bring back what that group leaves out', () => {
  const list = { ...LIST, groups: [{ id: 'prj_part', name: 'Part', needs_review: false, complete: true, rules: [{ at: at('Specs', 'open'), mode: 'subtree' }, { at: at('Specs', 'open/private'), mode: 'exclude' }] }] };
  const draft = path => ({ base: named('group:Part'), entire: false, choices: [pick('Specs', path, 'subtree')], unresolved: [] });
  assert.deepEqual(selection.groupRules(draft('open'), list), { rules: [{ at: at('Specs', 'open'), mode: 'subtree' }, { at: at('Specs', 'open/private'), mode: 'exclude' }] });
  assert.deepEqual(selection.groupRules(draft(''), list), { problem: 'Part holds only part of Specs. Start from the folder Specs to save it.' });
  // A whole folder is saved at its root, which is an empty path.
  assert.deepEqual(selection.groupRules({ base: named('folder:Specs'), entire: true, choices: [], unresolved: [] }, list), { rules: [{ at: at('Specs', ''), mode: 'subtree' }] });
});

test('a match takes the check of its own file from the list beside the results', async () => {
  const page = await asked();
  const results = [match('src/a.rs', 'date'), match('src/b.rs', 'date'), match('src/b.rs', 'date again'), match('src/a.rs', 'date', 'h1', 'Specs')];
  const verification = [{ at: at('Exporter', 'src/a.rs'), check: 'matched' }, { at: at('Exporter', 'src/b.rs'), check: 'mismatch' }];
  await page.last('search').answer(found(results, {}, { verification }));
  // The same path in another folder is another file, and nothing was reported about it.
  assert.deepEqual(page.c.state.panes.find.rows.map(row => row.check), ['matched', 'mismatch', 'mismatch', null]);
});

// Map change and the overview
test('two opposite guards of one line stay two rows, also on two pages', async () => {
  const page = await workbench();
  page.c.setBase('group:Payments');
  page.c.selectTab('map');
  page.c.setQuery('map', 'settlement');
  page.c.submit('map');
  const guarded = (condition, line) => related({ condition, citations: [cited('Exporter', 'a.rs', 6), cited('Exporter', 'a.rs', line)] }), verification = [{ at: at('Exporter', 'a.rs'), check: 'matched' }];
  await page.last('map').answer(mapped([guarded('payout.is_manual', 4)], { verification, total: { kind: 'exact', count: 2 } }, { continuation: 'two' }));
  page.c.more();
  await page.last('map').answer(mapped([guarded('!(payout.is_manual)', 5)], { verification, total: { kind: 'exact', count: 2 } }));
  const { rows } = page.c.state.panes.map;
  assert.equal(rows.length, 2);
  assert.notEqual(rows[0].identity, rows[1].identity);
  page.c.toggle(rows[1]);
  page.c.openCitations();
  const { text } = page.c.state.dialog;
  assert.match(text, /when !\(payout\.is\\_manual\)/);
  for (const line of ['a.rs:6', 'a.rs:4', 'a.rs:5']) assert.ok(text.includes(line), line);
});

test('Map change opens the indexed place that the claim names', async () => {
  const page = await workbench(), claim = (subject, citations = []) => ({ section: 'components', subject, statement: { kind: 'property', property: 'entry_point', value: 'run' }, basis: 'observed', rule: { id: 'r', version: 1 }, citations });
  const component = { kind: 'component', at: at('Exporter', ''), name: 'Exporter' };
  page.c.setBase('group:Payments');
  await page.last('overview').answer(overview());
  assert.deepEqual(page.c.mapTarget(claim(symbol('Exporter', 'src/csv.rs', 'run'))), { target: 'src/csv.rs:3', folder: id('Exporter') });
  // A component is not a place in a file. Its citation is.
  assert.deepEqual(page.c.mapTarget(claim(component, [cited('Importer', 'tests/payout.rs', 31)])), { target: 'tests/payout.rs:31', folder: id('Importer') });
  assert.equal(page.c.mapTarget(claim(component)), null);
  page.c.mapPlace('src/csv.rs:3', id('Exporter'));
  assert.deepEqual([page.last('map').request.operation.input.subject, page.last('map').request.locations], [{ kind: 'target', target: 'src/csv.rs:3' }, {}]);
  // Two folders hold this path, so the map starts from nothing. The user names one, and the question stays.
  await page.last('map').answer(mapped([], { total: { kind: 'unknown' }, missing: [{ gap: 'ambiguous', evidence: 'unique_definition', check: 'qualify_target' }] }));
  assert.equal(page.c.state.panes.map.origin, id('Exporter'));
  page.c.mapIn(id('Exporter'));
  assert.deepEqual([page.last('map').request.operation.input.subject, page.last('map').request.locations], [{ kind: 'target', target: 'src/csv.rs:3' }, { include: [{ mode: 'subtree', at: { folder: 'Exporter', path: '.' } }] }]);
});

test('a folder that is chosen for a map never widens the locations of the question', async () => {
  const arm = (folder, path) => ({ mode: 'subtree', at: { folder, path } });
  const page = await workbench({ opening: { base: named('group:Payments'), locations: { include: [arm('Exporter', 'src'), arm('Specs', 'open')], exclude: [{ folder: 'Exporter', path: 'src/old' }, { folder: 'Specs', path: 'open/x' }] }, target: { kind: 'target', target: 'a.rs' } } });
  // The reply says what it searched. A group can hold two parts of one folder, and its own exclusions stay with it.
  const status = { ...STATUS, selection: { include: [{ mode: 'subtree', at: at('Exporter', 'src') }, { mode: 'repository', at: at('Exporter', 'lib') }, { mode: 'subtree', at: at('Specs', 'open') }], exclude: [at('Exporter', 'src/old'), at('Exporter', 'src/of-the-group')] } };
  await page.last('map').answer(mapped([], { missing: [{ gap: 'ambiguous', evidence: 'unique_definition', check: 'qualify_target' }] }, { status }));
  page.c.mapIn(id('Exporter'));
  assert.deepEqual(page.last('map').request.locations, { include: [arm('Exporter', 'src'), { mode: 'repository', at: { folder: 'Exporter', path: 'lib' } }], exclude: [{ folder: 'Exporter', path: 'src/old' }] });
});

test('a map that finds the target in another folder is not the answer for the folder where the user started', async () => {
  const page = await workbench(), row = related({ subject: symbol('Specs', 'src/csv.rs', 'run'), citations: [cited('Specs', 'src/csv.rs', 3)] });
  page.c.setLayout('wide');
  page.c.setBase('group:Payments');
  const answered = async (name, more) => { await page.last('map').answer(mapped([row], { targets: [symbol(name, 'src/csv.rs', 'run')], total: { kind: 'exact', count: 9 } }, more)); return page.c.state.panes.map; };
  page.c.mapPlace('src/csv.rs:3', id('Exporter'));
  const other = await answered('Specs', { continuation: 'two' });
  assert.deepEqual([other.rows, other.checked, other.total, other.continuation, other.preview, page.c.state.announcement], [[], [], null, null, null, 'The answer is for another folder. Choose which location you mean.']);
  // Typing in the box changes nothing about the answer that is on the page.
  page.c.setQuery('map', 'run');
  assert.equal(page.c.state.panes.map.origin, id('Exporter'));
  // The user names the folder that has it. Now its answer is the one that was asked for.
  page.c.mapIn(id('Specs'));
  assert.deepEqual(page.last('map').request.locations, { include: [{ mode: 'subtree', at: { folder: 'Specs', path: '.' } }] });
  assert.equal((await answered('Specs')).rows.length, 1);
  page.c.mapPlace('src/csv.rs:3', id('Specs'));
  assert.equal((await answered('Specs')).rows.length, 1);
  // The user's own words name no folder, so every folder can answer them.
  page.c.setQuery('map', 'src/csv.rs:3');
  page.c.submit('map');
  assert.equal((await answered('Importer')).rows.length, 1);
});

test('a mode that the user only passes does not end "Entire selection"', async () => {
  const row = (path, kind) => ({ at: at('Exporter', path), path, kind, level: 1, children: false, coverage: 'complete' }), rows = [row('api', 'repository'), row('docs', 'directory')];
  const page = await workbench({ tree: async () => ({ kind: 'ok', value: { status: STATUS, rows, total: { kind: 'exact', count: 2 } } }) }), draft = () => { const { entire, choices } = page.c.state.dialog.draft; return [entire, ...choices.map(choice => choice.mode)]; };
  page.c.setBase('group:Payments');
  page.c.openWhere();
  await settle();
  const seen = ['repository', 'subtree', 'exclude'].map(mode => { page.c.choosePlace(rows[0], mode, true); return draft(); });
  assert.deepEqual(seen, [[false, 'repository'], [false, 'subtree'], [true, 'exclude']]);
  // A mode where the user stops counts, and an exclusion later does not bring the whole back.
  page.c.choosePlace(rows[0], 'subtree', true);
  page.c.leavePlace();
  page.c.choosePlace(rows[0], 'exclude', true);
  assert.deepEqual(draft(), [false, 'exclude']);
  // Nor does another location, or a checkbox.
  page.c.entire(true);
  page.c.choosePlace(rows[0], 'subtree', true);
  page.c.choosePlace(rows[1], 'exclude', true);
  assert.deepEqual(draft(), [false, 'subtree', 'exclude']);
  page.c.entire(true);
  page.c.choosePlace(rows[0], 'subtree');
  page.c.choosePlace(rows[0], null);
  assert.deepEqual(draft(), [false, 'exclude']);
});

test('the briefing is the first page of the service, and a next page is only mentioned', async () => {
  const page = await workbench();
  page.c.setBase('group:Payments');
  await page.last('overview').answer(overview());
  page.c.openBriefing();
  const { request } = page.last('overview');
  assert.deepEqual([request.operation.input.brief, request.continuation], [true, undefined]);
  const reads = page.reads.length;
  await page.last('overview').answer(overview([], { continuation: 'two' }));
  assert.deepEqual([page.reads.length, page.c.state.dialog.phase], [reads, 'ready']);
  assert.match(page.c.state.dialog.text, /more/i);
});

test('B2: Workbench hides Cancel refresh for non-stoppable exclusions and treats exclusion completion without revision as success with reload', async () => {
  const collectText = node => {
    if (node == null || typeof node === 'boolean') return [];
    if (typeof node === 'string' || typeof node === 'number') return [String(node)];
    if (Array.isArray(node)) return node.flatMap(collectText);
    return collectText(node.children);
  };
  const findButtons = node => {
    if (node == null || typeof node !== 'object') return [];
    if (Array.isArray(node)) return node.flatMap(findButtons);
    const own = node.tag === 'button' ? [collectText(node.children).join('').trim()] : [];
    return [...own, ...findButtons(node.children)];
  };
  const h = (tag, props, ...children) => ({ tag, props, children });

  const page = await asked();
  await page.last('search').answer(found([match('a.rs', 'a')]));
  page.c.requestRefresh();
  const [{ watch, answer }] = page.refreshes;

  // F1: While enqueue reply is held (waiting/asked, job_id === null), Cancel refresh must NOT appear and cancelRefresh() does nothing.
  page.c.openDetails();
  const buttonsWaiting = findButtons(frame({ h, c: page.c, s: page.c.state }));
  assert.ok(!buttonsWaiting.includes('Cancel refresh'), `F1: Cancel refresh must be hidden before enqueue acceptance, saw: ${JSON.stringify(buttonsWaiting)}`);
  watch.onProgress({
    cancel: 'none',
    folders: [{
      id: id('Specs'), job_id: null, state: 'asked', phase: null,
      processed: null, total: null, paused: false, stalled: false,
    }],
  });
  const buttonsAsked = findButtons(frame({ h, c: page.c, s: page.c.state }));
  assert.ok(!buttonsAsked.includes('Cancel refresh'), `F1: Cancel refresh must be hidden while enqueue is in flight (asked), saw: ${JSON.stringify(buttonsAsked)}`);
  page.c.cancelRefresh();
  assert.equal(page.c.state.refresh.phase, 'running', 'F1: cancelRefresh must be a no-op before an accepted stoppable job exists');
  assert.equal(watch.cancel.aborted, false, 'F1: refreshCancel must not abort while enqueue reply is held');

  // Waiting exclusion alone -> Cancel refresh must NOT appear in header or details dialog.
  watch.onProgress({
    cancel: 'none',
    folders: [{
      id: id('Specs'), job_id: 'j-excl', state: 'queued', phase: null,
      processed: null, total: null, paused: false, stalled: false,
      work: 'applying_exclusion', canStop: false,
    }],
  });
  page.c.openDetails();
  const buttonsQueued = findButtons(frame({ h, c: page.c, s: page.c.state }));
  assert.ok(!buttonsQueued.includes('Cancel refresh'), `Cancel refresh must be hidden for queued exclusion, saw buttons: ${JSON.stringify(buttonsQueued)}`);

  // Running exclusion alone -> Cancel refresh must still NOT appear.
  watch.onProgress({
    cancel: 'none',
    folders: [{
      id: id('Specs'), job_id: 'j-excl', state: 'running', phase: 'preparing',
      processed: 5, total: 20, paused: false, stalled: false,
      work: 'applying_exclusion', unit: 'excluded_files_removed', canStop: false,
    }],
  });
  const buttonsRunning = findButtons(frame({ h, c: page.c, s: page.c.state }));
  assert.ok(!buttonsRunning.includes('Cancel refresh'), `Cancel refresh must be hidden for running exclusion, saw buttons: ${JSON.stringify(buttonsRunning)}`);

  // Mixed group (stoppable Index + non-stoppable exclusion) -> Cancel refresh IS shown.
  watch.onProgress({
    cancel: 'none',
    folders: [
      {
        id: id('Exporter'), job_id: 'j-idx', state: 'running', phase: 'extracting',
        processed: 2, total: 10, paused: false, stalled: false,
        work: 'indexing', canStop: true,
      },
      {
        id: id('Specs'), job_id: 'j-excl', state: 'running', phase: 'preparing',
        processed: 5, total: 20, paused: false, stalled: false,
        work: 'applying_exclusion', canStop: false,
      },
    ],
  });
  const buttonsMixed = findButtons(frame({ h, c: page.c, s: page.c.state }));
  assert.ok(buttonsMixed.includes('Cancel refresh'), `Cancel refresh must appear for mixed group with stoppable job, saw: ${JSON.stringify(buttonsMixed)}`);

  // Exclusion finishing with publication: null is a success (no warning message) and reloads the folder!
  const readsBefore = page.reads.length;
  await answer({
    kind: 'ok',
    value: {
      failed: [],
      finished: [{ index_id: id('Specs'), job_id: 'j-excl', attempt: 1, publication: null, work: 'applying_exclusion' }],
    },
  });
  assert.equal(page.c.state.refresh, null, 'B2: applied exclusion without revision must finish cleanly with no failure message');
  assert.equal(page.reads.length, readsBefore + 1, 'B2: applied exclusion without revision must reload the folder');

  // Also when the pane had previously failed while policy-blocked (context === null), completing the exclusion reloads it!
  const blockedPage = await asked();
  await blockedPage.last('search').answer(refused('source_policy_unavailable'));
  assert.equal(blockedPage.c.state.panes.find.context, null);
  const blockedReadsBefore = blockedPage.reads.length;
  blockedPage.c.requestRefresh();
  await blockedPage.refreshes[0].answer({
    kind: 'ok',
    value: {
      failed: [],
      finished: [{ index_id: id('Specs'), job_id: 'j-excl2', attempt: 1, publication: null, work: 'applying_exclusion' }],
    },
  });
  assert.equal(blockedPage.c.state.refresh, null);
  assert.equal(blockedPage.reads.length, blockedReadsBefore + 1, 'B2: previously blocked pane must reload after exclusion finishes');
});
