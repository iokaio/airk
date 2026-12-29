// SPDX-License-Identifier: Apache-2.0
// What the shared Workbench holds, keeps and gives away when access ends, when
// the page is hidden and when it comes back.
import assert from 'node:assert/strict';
import test from 'node:test';
import { asked, at, cited, context, file, found, id, mapped, match, overview, refused, related, settle, STATUS, symbol, workbench } from './evidenceWorkbench.mjs';

const LOST = [['revoked access', refused('scoped_read_unavailable')], ['a reply that the service cut off', { kind: 'cut_off' }], ['an ended session', { kind: 'signed_out' }]];
/** All three tabs, a preview, the folder list and a dialog hold evidence. */
async function warm() {
  const page = await asked();
  await page.last('search').answer(found([match('a.rs', 'private text'), match('private-name.rs', 'b')], { continuation: 'private-token' }));
  page.c.openRow(page.c.state.panes.find.rows[0]);
  await page.last('read').answer(file('a.rs', 'private file', 'Exporter', {}, { continuation: 'private-page' }));
  page.c.mapPlace('private/target.rs:3', id('Exporter'));
  await page.last('map').answer(mapped([related({ subject: symbol('Exporter', 'a.rs', 'private_name') })]));
  page.c.selectTab('overview');
  await page.last('overview').answer(overview([{ section: 'stack', subject: symbol('Exporter', 'a.rs', 'private_component'), statement: { kind: 'property', property: 'language', value: 'Rust' },
    basis: 'observed', rule: { id: 'r', version: 1 }, citations: [cited('Exporter', 'a.rs', 3)] }]));
  page.c.selectTab('find');
  page.c.openCitations();
  assert.match(JSON.stringify(page.c.state), /private/);
  return page;
}
/** The base is the user's own choice. Everything else that a reply or the folder list gave must be gone. */
const bare = page => assert.doesNotMatch(JSON.stringify({ ...page.c.state, base: null }), /private|Exporter|idx_|r1/);

for (const [name, reply] of LOST) {
  for (const [through, act, answer] of [
    ['a later page', page => page.c.more(), page => page.last('search').answer(reply)],
    ['a page of a preview', page => { page.c.closeDialog(); page.c.morePreview(); }, page => page.last('read').answer(reply)],
    ['the locations', page => { page.host.tree = async () => reply; page.c.openWhere(); }, settle],
    ['the folder list', page => { page.host.scopes = async () => reply; page.c.scopesChanged(); }, settle],
    ['a saved group', page => { page.c.openWhere(); page.c.saveAs(true); page.c.setGroupName('Payouts'); page.c.applyWhere(); }, page => page.groups.at(-1).answer(reply)],
    ['a refresh', page => page.c.requestRefresh(), page => page.refreshes.at(-1).answer(reply)],
    ['a briefing', page => page.c.openBriefing(), page => page.last('overview').answer(reply)],
  ]) {
    test(`${name} through ${through} removes the evidence, the names and the folder list from every tab`, async () => {
      const page = await warm();
      act(page);
      await settle();
      await answer(page);
      bare(page);
      const { find, dialog, scopes, refresh, access } = page.c.state, out = reply.kind === 'signed_out';
      assert.deepEqual([find.query, dialog, scopes.list, scopes.problem.kind, refresh, access, page.kept.cleared], ['settlement date', null, null, 'revoked', null, out ? 'ended' : 'open', out ? 1 : 0]);
    });
  }
  test(`${name} while the page checks access leaves nothing to show`, async () => {
    const page = await warm();
    page.c.suspend('hidden');
    page.c.resume();
    await settle();
    await page.last('search').answer(reply);
    bare(page);
    assert.equal(page.c.state.scopes.problem.kind, 'revoked');
  });
}

test('a folder that did not start is a failed page, and the evidence on the page stays', async () => {
  for (const more of [{}, { retryable: true, retryAfterMs: 100 }]) {
    const page = await warm(), rows = page.c.state.panes.find.rows;
    page.c.closeDialog();
    page.c.more();
    await page.last('search').answer(refused('project_restart_backoff', more));
    const { panes, access, scopes } = page.c.state;
    assert.deepEqual([panes.find.rows, access, scopes.problem], [rows, 'open', null]);
    assert.match(JSON.stringify(panes.find), /AIRK could not start reading this folder/);
    assert.match(JSON.stringify(page.c.state), /private file/);
  }
});

test('a hidden page keeps everything in memory, and one fresh read brings all of it back', async () => {
  const page = await asked();
  await page.last('overview').answer(overview());
  await page.last('search').answer(found([match('a.rs', 'a'), match('b.rs', 'b')], { continuation: 'two' }));
  page.c.more();
  await page.last('search').answer(found([match('c.rs', 'c')], { continuation: 'three' }));
  page.c.toggle(page.c.state.panes.find.rows[1]);
  page.c.setScroll(240);
  // A place that is no row of the list, with two pages of its own.
  page.c.openSource(cited('Specs', 'spec.rs', 9));
  await page.last('read').answer(file('spec.rs', 'one', 'Specs', {}, { continuation: 'more' }));
  page.c.morePreview();
  await page.last('read').answer(file('spec.rs', 'two', 'Specs'));
  page.c.openFilter();
  page.c.setFilterDraft({ languages: 'rust' });
  const { panes, dialog } = page.c.state, reads = page.reads.length;
  page.c.suspend('hidden');
  assert.deepEqual([page.c.state.access, page.c.state.announcement, page.reads.length], ['checking', '', reads]);
  page.c.resume();
  await settle();
  assert.deepEqual([page.reads.length, page.c.state.access], [reads + 1, 'checking']);
  const { request } = page.last('search');
  assert.deepEqual([request.context, request.continuation], [context(), undefined]);
  await page.last('search').answer(found([match('a.rs', 'a'), match('b.rs', 'b')], { continuation: 'other' }));
  // The very same rows, marks, preview and draft: nothing was built again, and nothing else was read.
  assert.deepEqual([page.c.state.access, page.reads.length], ['open', reads + 1]);
  assert.equal(page.c.state.panes, panes);
  assert.equal(page.c.state.dialog, dialog);
});

test('a page that was hidden while it loaded asks again for what was missing, and only for that', async () => {
  const page = await asked();
  await page.last('search').answer(found([match('a.rs', 'a')], { continuation: 'two' }));
  page.c.openRow(page.c.state.panes.find.rows[0]);
  page.c.more();
  const late = page.last('search');
  page.c.suspend('hidden');
  assert.deepEqual([late.signal.aborted, page.last('read').signal.aborted], [true, true]);
  page.c.resume();
  await page.last('search').answer(found([match('a.rs', 'a')], { continuation: 'two' }));
  assert.deepEqual([page.last('search').request.continuation, page.reads.filter(read => read.op === 'read').length], ['two', 2]);
  await late.answer(found([match('late.rs', 'late')]));
  await page.last('search').answer(found([match('b.rs', 'b')]));
  await page.last('read').answer(file('a.rs', 'text'));
  assert.deepEqual([page.rows(), page.c.state.panes.find.preview.phase], [['a', 'b'], 'ready']);
});

/** The page is hidden while "Where to search" is open, and comes back. The tree is read again before anything is seen. */
const place = (name, path, revision = 'r1') => ({ kind: 'ok', value: { status: { ...STATUS, members: [{ index_id: id(name), name, revision }] }, rows: [{ at: at(name, path), path: path || '.', kind: path ? 'directory' : 'root', level: path ? 1 : 0, children: true, coverage: 'complete' }], total: { kind: 'exact', count: 1 } } });
async function choosing(own = asked) {
  const page = await own('settlement date', { heldTree: true });
  await page.last('search')?.answer(found([match('a.rs', 'a')]));
  page.c.openWhere();
  page.c.whereBase('folder:Specs');
  await page.trees.at(-1).answer(place('Specs', ''));
  page.c.expand(page.c.state.dialog.branches[''].rows[0]);
  await page.trees.at(-1).answer(place('Specs', 'private-name'));
  page.c.choosePlace(page.c.state.dialog.branches[''].rows[0], 'exclude');
  const before = page.c.state.dialog, trees = page.trees.length;
  page.c.suspend('hidden');
  page.c.resume();
  await settle();
  return { page, before, trees };
}
const treeOnly = async (_, options) => { const page = await workbench(options); page.c.setBase('group:Payments'); page.c.cancel(); return page; };

test('an answer about the results says nothing about the tree of another folder', async () => {
  for (const [own, name] of [[asked, 'results of another folder'], [treeOnly, 'only the folder list']]) {
    for (const reply of [refused('scoped_read_unavailable'), { kind: 'cut_off' }]) {
      const { page, trees } = await choosing(own);
      if (own === asked) await page.last('search').answer(found([match('a.rs', 'a')]));
      assert.deepEqual([page.c.state.access, page.trees.length], ['checking', trees + 1], name);
      await page.trees.at(-1).answer(reply);
      assert.equal(page.c.state.dialog, null, name);
      bare(page);
    }
  }
});

test('the tree comes back with its open branches after each of them was read again', async () => {
  for (const own of [asked, treeOnly]) {
    const { page, before, trees } = await choosing(own);
    if (own === asked) await page.last('search').answer(found([match('a.rs', 'a')]));
    await page.trees[trees].answer(place('Specs', ''));
    assert.equal(page.c.state.access, 'checking');
    await page.trees[trees + 1].answer(place('Specs', 'private-name'));
    assert.deepEqual([page.c.state.access, page.c.state.dialog, page.trees.length], ['open', before, trees + 2]);
  }
});

test('a tree that changed, failed or answers too late draws no earlier row', async () => {
  const { page, before, trees } = await choosing();
  const [, late] = [await page.last('search').answer(found([match('a.rs', 'a')])), page.trees[trees]];
  // The service does not answer: the cover stays until the user asks again.
  await late.answer({ kind: 'unreachable' });
  assert.deepEqual([page.c.state.access, page.c.state.check.title], ['checking', 'The service did not answer']);
  page.c.retry();
  const cut = page.last('search');
  page.c.suspend('hidden');
  page.c.resume();
  await cut.answer(found([match('late.rs', 'late')]));
  assert.equal(page.c.state.access, 'checking');
  await page.last('search').answer(found([match('a.rs', 'a')]));
  const early = page.trees.at(-1);
  page.c.suspend('hidden');
  page.c.resume();
  await page.last('search').answer(found([match('a.rs', 'a')]));
  // The reply to a read of before the second absence comes after the check began.
  await early.answer(place('Specs', 'late'));
  assert.equal(page.c.state.access, 'checking');
  await page.trees.at(-1).answer(place('Specs', '', 'r2'));
  const { draft, branches, restarted } = page.c.state.dialog;
  assert.deepEqual([page.c.state.access, draft, Object.values(branches).flatMap(branch => branch.rows), restarted, page.rows()], ['open', before.draft, [], true, ['a']]);
  // Another refusal leaves the draft and the results, and the tree says why it is empty.
  const next = await choosing();
  await next.page.last('search').answer(found([match('a.rs', 'a')]));
  await next.page.trees.at(-1).answer(refused('scope_name_unknown'));
  const { dialog, access } = next.page.c.state;
  assert.deepEqual([access, dialog.draft, Object.values(dialog.branches).map(branch => [branch.phase, branch.rows.length])], ['open', next.before.draft, [['failed', 0]]]);
});

test('without an answer about access the evidence stays covered, and the user can ask again', async () => {
  const page = await asked();
  await page.last('search').answer(found([match('a.rs', 'a')]));
  for (const [end, title] of [[() => page.last('search').answer({ kind: 'unreachable' }), 'The service did not answer'], [() => page.c.cancel(), 'Access was not checked']]) {
    page.c.suspend('hidden');
    page.c.resume();
    await end();
    assert.deepEqual([page.c.state.access, page.c.state.check.title, page.rows()], ['checking', title, ['a']]);
    // A question from outside waits, too.
    page.c.open({ tab: 'overview' });
    assert.equal(page.c.state.tab, 'find');
    page.c.retry();
    await page.last('search').answer(found([match('a.rs', 'a')]));
    assert.deepEqual([page.c.state.access, page.c.state.check, page.c.state.tab], ['open', null, 'overview']);
    page.c.selectTab('find');
    assert.deepEqual(page.rows(), ['a']);
  }
});

test('a page that goes into the back-forward cache holds no name that a reply gave', async () => {
  const page = await warm();
  page.c.suspend('leaving');
  bare(page);
  assert.doesNotMatch(JSON.stringify(page.kept.state), /private/);
});

test('an index that changed while the page was away is read again, and the page says so', async () => {
  for (const changed of [refused('read_context_changed', { details: { kind: 'changed', what: 'publication' } }), found([match('a.rs', 'private text')], { context: context('r2') })]) {
    const page = await warm();
    page.c.suspend('hidden');
    page.c.resume();
    await page.last('search').answer(changed);
    // The rows, the other tabs and the open citations were of the earlier revision.
    bare({ c: { state: { ...page.c.state, scopes: null, find: null, map: null, panes: { ...page.c.state.panes, find: null } } } });
    assert.deepEqual([page.c.state.access, page.rows(), page.c.state.dialog, page.last('search').request.context], ['open', [], null, undefined]);
    assert.match(page.c.state.returned.find, /index changed while this page was away/);
    await page.last('search').answer(found([match('n.rs', 'current')], { context: context('r2') }));
    // The choice belonged to the earlier revision. The current results start checked.
    assert.deepEqual([page.rows(), page.c.state.panes.find.checked], [['current'], [0]]);
  }
});

test('a return that cannot bring everything back says what is missing', async () => {
  const page = await asked();
  for (let number = 0; number < 22; number++) { if (number) page.c.more(); await page.last('search').answer(found([match(`${number}.rs`, `${number}`)], { continuation: `after-${number}` })); }
  page.c.toggle(page.c.state.panes.find.rows[21]);
  page.c.openSource(cited('Specs', 'spec.rs', 9));
  page.c.dispose();
  const { state } = page.kept, back = async (pages, last) => {
    const again = await workbench({ state: structuredClone(state) });
    for (let number = 0; number < pages; number++) await again.last('search').answer(number === pages - 1 && last ? last : found([match(`${number}.rs`, `${number}`)], { continuation: `after-${number}` }));
    return [again.rows().length, again.reads.length, again.c.state.returned.find];
  };
  assert.deepEqual(await back(20), [20, 20, 'Only the first 20 pages were read again. Citations that you chose on the other pages are no longer checked. The source that was open is closed.']);
  assert.deepEqual(await back(3, refused('queue_full', { retryable: true })), [2, 3, 'Only 2 of 20 pages could be read again. Citations that you chose on the other pages are no longer checked. The source that was open is closed.']);
});

test('a mark that the user changes while the pages come back is not set back', async () => {
  const page = await asked();
  await page.last('search').answer(found([match('a.rs', 'a'), match('b.rs', 'b')], { continuation: 'two' }));
  page.c.more();
  await page.last('search').answer(found([match('c.rs', 'c')]));
  page.c.toggle(page.c.state.panes.find.rows[2]);
  page.c.dispose();
  const back = await workbench({ state: page.kept.state });
  await back.last('search').answer(found([match('a.rs', 'a'), match('b.rs', 'b')], { continuation: 'two' }));
  back.c.toggle(back.c.state.panes.find.rows[0]);
  // The page can leave again before every page is back. It keeps all the marks.
  back.c.save();
  assert.deepEqual([back.kept.state.positions.find.pages, back.kept.state.positions.find.checked], [2, [1, 2]]);
  await back.last('search').answer(found([match('c.rs', 'c')]));
  assert.deepEqual([back.c.state.panes.find.checked, back.c.state.returned], [[1, 2], {}]);
});

test('an opening that waits for the first screen ends with the session', async () => {
  let release;
  const page = await workbench({ scopes: () => new Promise(done => { release = done; }) });
  page.c.open({ base: { kind: 'named', name: 'folder:Specs' }, search: { query: 'private words', match: 'terms', kind: null, filters: {}, order: 'best' } });
  page.c.endSession();
  page.host.scopes = async () => ({ kind: 'ok', value: { complete: true, folders: [], groups: [] } });
  page.c.resume();
  release({ kind: 'signed_out' });
  await settle();
  assert.deepEqual([page.reads.length, page.c.state.find.query, page.c.state.base], [0, '', null]);
});

test('a page that was signed out starts as a first visit when a session begins', async () => {
  const page = await warm();
  page.c.endSession();
  bare(page);
  assert.equal(page.c.state.access, 'ended');
  const before = page.reads.length;
  page.c.selectTab('map');
  page.c.retry();
  await settle();
  assert.equal(page.reads.length, before);
  page.c.resume();
  await settle();
  assert.deepEqual([page.reads.length, page.c.state.base, page.c.state.find.query], [before, null, 'settlement date']);
});

test('the kept view holds the question, the revision and row numbers, and no evidence', async () => {
  const page = await asked();
  await page.last('search').answer(found([match('private-path.rs', 'private text', 'private-hash')], { continuation: 'secret-token' }));
  page.c.more();
  await page.last('search').answer(found([match('b.rs', 'b')]));
  // The first page starts checked and a later page does not. The user swaps them.
  for (const row of [...page.c.state.panes.find.rows]) page.c.toggle(row);
  page.c.dispose();
  assert.doesNotMatch(JSON.stringify(page.kept.state), /private|secret-token|Lines|src_/);
  assert.deepEqual(page.kept.state.positions, { find: { context: context(), checked: [1], opened: null, pages: 2, scroll: 0 } });

  const back = await workbench({ state: page.kept.state });
  assert.deepEqual([back.c.state.tab, back.c.state.find.asked, back.rows()], ['find', 'settlement date', []]);
  await back.last('search').answer(found([match('private-path.rs', 'private text')], { continuation: 'another-token' }));
  assert.equal(back.last('search').request.continuation, 'another-token');
  await back.last('search').answer(found([match('b.rs', 'b')]));
  assert.deepEqual([back.rows(), back.c.state.panes.find.checked, back.c.state.returned], [['private text', 'b'], [1], {}]);
});

test('row numbers are used only at the same revision', async () => {
  const page = await asked();
  await page.last('search').answer(found([match('a.rs', 'a'), match('b.rs', 'b')]));
  page.c.toggle(page.c.state.panes.find.rows[0]);
  page.c.dispose();
  const back = await workbench({ state: page.kept.state }), other = { context: context('r2') }, rows = [match('x.rs', 'x'), match('y.rs', 'y')];
  // A service that answers with another revision instead of a refusal is not trusted either.
  await back.last('search').answer(found(rows, other));
  assert.deepEqual([back.rows(), back.c.state.panes.find.problem.action], [[], 'reload']);
  back.c.reload();
  await back.last('search').answer(found(rows, other));
  assert.deepEqual(back.c.state.panes.find.checked, [0, 1]);
});

test('a target that a reply named is not kept', async () => {
  const page = await workbench();
  page.c.setBase('group:Payments');
  page.c.mapPlace('private/target.rs:3', id('Exporter'));
  await page.last('map').answer(mapped([related()]));
  page.c.save();
  const { map, positions, unkept } = page.kept.state;
  assert.deepEqual([map.query, map.asked, positions.map, unkept], ['', null, undefined, ['map']]);
  assert.doesNotMatch(JSON.stringify(page.kept.state), /private/);
  // The return says why the box is empty.
  const back = await workbench({ state: page.kept.state });
  assert.deepEqual([back.c.state.tab, back.c.state.returned.map], ['map', 'The last target came from a result, so it was not kept.']);
});

test('a copy takes the exact text on the screen without a new read, and stops when access is lost', async () => {
  const page = await warm(), { text } = page.c.state.dialog, before = page.reads.length;
  void page.c.copyDialog(text);
  assert.deepEqual([page.copies[0].text, page.reads.length], [text, before]);
  await page.copies[0].answer(true);
  assert.deepEqual([page.c.state.dialog.copied, page.c.state.announcement], [true, 'Copied.']);
  void page.c.copyDialog(text);
  page.c.more();
  await page.last('search').answer(refused('scoped_read_unavailable'));
  assert.equal(page.copies[1].signal.aborted, true);
  await page.copies[1].answer(true);
  assert.doesNotMatch(page.c.state.announcement, /Copied/);
  await page.c.copyDialog(text);
  assert.equal(page.copies.length, 2);
});

test('opening the original stops when access is lost', async () => {
  const page = await warm(), { source } = page.c.state.panes.find.preview;
  void page.c.openOriginal(source);
  assert.deepEqual(page.opens[0].target, { at: at('Exporter', 'a.rs'), path: 'D:\\work\\Exporter\\a.rs', location: { Lines: { start: 3, end: 3 } } });
  page.c.endSession();
  assert.equal(page.opens[0].signal.aborted, true);
  await page.opens[0].answer({ opened: true });
  assert.doesNotMatch(page.c.state.announcement, /opened/);
  await page.c.openOriginal(source);
  assert.equal(page.opens.length, 1);
});

test('a service that is away changes the state line only, and an answer takes it back', async () => {
  const { c, reads, last } = await asked();
  await last('search').answer(found([match('a.rs', 'a')], { continuation: 'two' }));
  const before = c.state, sent = reads.length;
  c.serviceAway(true);
  assert.deepEqual([c.state.away, c.state.access, c.state.panes, c.state.dialog, reads.length], [true, 'open', before.panes, null, sent]);
  c.serviceAway(false);
  assert.equal(c.state.away, false);
  c.more();
  await last('search').answer({ kind: 'unreachable' });
  assert.deepEqual([c.state.away, c.state.panes.find.rows.length], [true, 1]);
  c.more();
  await last('search').answer(found([match('b.rs', 'b', 'h2')]));
  assert.deepEqual([c.state.away, c.state.panes.find.rows.length], [false, 2]);
});

test('the word of the host that the service is away holds against an earlier request', async () => {
  const { c, last } = await asked(), rows = more => found([match('a.rs', 'a')], more);
  c.serviceAway(true);
  // It was sent before, so it says nothing about now. Its rows are shown.
  await last('search').answer(rows({ continuation: 'two' }));
  assert.deepEqual([c.state.away, c.state.panes.find.rows.length], [true, 1]);
  c.more();
  await last('search').answer(refused('queue_full', { retryable: true }));
  assert.equal(c.state.away, true);
  c.more();
  await last('search').answer(rows({ continuation: 'three' }));
  assert.equal(c.state.away, false);
  // The other way round, an old request without an answer does not undo "back".
  c.serviceAway(true);
  c.more();
  c.serviceAway(false);
  await last('search').answer({ kind: 'unreachable' });
  assert.equal(c.state.away, false);
});

for (const [name, reply] of LOST) {
  test(`${name} while the service is away is not drawn with the evidence once more`, async () => {
    for (const away of [page => page.c.serviceAway(true), async page => { page.c.openBriefing(); await page.last('overview').answer({ kind: 'unreachable' }); }]) {
      const page = await warm();
      await away(page);
      page.c.more();
      const drawn = [];
      page.c.subscribe(() => drawn.push({ c: { state: page.c.state } }));
      await page.last('search').answer(reply);
      assert.ok(drawn.length > 0);
      drawn.forEach(bare);
    }
  });
}
