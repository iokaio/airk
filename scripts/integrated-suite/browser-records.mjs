// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { join } from 'node:path';
import { browserStep, catalogRows, exact, i3, visit } from './browser-common.mjs';
import records from './records-cases.cjs';

const { reviewClass, readBody, browsePage, assertBrowsedNotes, assertCompleteBundle, seedRecords, transferWithNative } = records;

async function projectCall(c, project, operation, request) {
  const response = await i3(c.page, operation, request, project);
  assert.equal(response.status, 200, response.body.error?.code);
  assert.equal(response.body.ok, true, response.body.error?.code);
  return response.body.result;
}

function projectRead(c, fixture, selection, tool, args) {
  const method = { tools_call: { tool, arguments: args, selection: 'admin',
    response_mode: 'full', usage_client: 'unknown' } };
  return projectCall(c, fixture.project, 'search.call', { selection, method }).then(reply => reply.result);
}

function waitForRead(page, tool, predicate = () => true) {
  return page.waitForResponse(response => {
    if (!response.url().endsWith('/search.call')) return false;
    const call = response.request().postDataJSON()?.method?.tools_call;
    return call?.tool === tool && predicate(call.arguments);
  });
}

async function renderedRead(response) {
  const packet = await response.json();
  assert.equal(packet.ok, true, packet.error?.code);
  return packet.result.result;
}

async function openRecords(c, fixture) {
  await visit(c.page, c.origin, '/admin/spaces/' + fixture.project + '/workbench/records');
  await exact(c.page, 'region', 'Records').waitFor();
}

export async function readOneRowRecordPages(readPage, expectedRows) {
  const maxPages = 8;
  const cursors = new Set(), keys = new Set(), pages = [];
  let cursor;
  for (let number = 1; number <= maxPages; number++) {
    const label = 'Records one-row page ' + number;
    const page = await readPage(cursor);
    assert.ok(page.records.length <= 1, label + ' exceeded its row limit');
    for (const row of page.records) {
      const key = JSON.stringify([row.index_id, row.ref?.id]);
      assert.ok(!keys.has(key), label + ' repeated a record');
      keys.add(key);
    }
    pages.push(page);

    // A full page can leave filtered storage rows inside the scan fence.
    cursor = page.next_cursor;
    if (cursor === null) {
      assert.deepEqual(pages.flatMap(page => page.records), expectedRows,
        label + ' ended without exactly the expected records in order');
      return pages;
    }
    assert.ok(typeof cursor === 'string' && cursor.length > 0, label + ' returned an invalid cursor');
    assert.ok(!cursors.has(cursor), label + ' repeated a cursor');
    cursors.add(cursor);
  }
  assert.fail('Records one-row scan did not reach a null cursor within ' + maxPages + ' pages');
}

async function browse(c, fixture, notes) {
  const [response] = await Promise.all([
    waitForRead(c.page, 'read_work', args => args?.view === 'project_list'),
    openRecords(c, fixture),
  ]);
  const initial = browsePage(await renderedRead(response), fixture.project, 50);
  assertBrowsedNotes(initial.records.filter(row => row.ref?.class === reviewClass), notes);
  const panel = c.page.getByRole('region', { name: 'Records', exact: true });
  for (const note of notes) {
    await panel.locator('a[data-help-action="open-record"][href$="/' + note.id + '"]').waitFor();
  }

  const [reviewNotes] = await Promise.all([
    waitForRead(c.page, 'read_work', args => args?.classes?.[0] === reviewClass),
    panel.getByLabel('Record type', { exact: true }).selectOption(reviewClass),
  ]);
  const listing = browsePage(await renderedRead(reviewNotes), fixture.project, 50);
  assert.equal(listing.next_cursor, null, 'Records 50-row Review note filter must exhaust the fixture scan');
  assertBrowsedNotes(listing.records, notes);

  const [filtered] = await Promise.all([
    waitForRead(c.page, 'read_work', args => args?.classes?.[0] === 'decision'),
    panel.getByLabel('Record type', { exact: true }).selectOption('decision'),
  ]);
  const decisions = browsePage(await renderedRead(filtered), fixture.project, 50);
  assert.deepEqual(decisions.records, []);
  assert.equal(decisions.next_cursor, null, 'Records 50-row Decision filter must exhaust the fixture scan');
  await panel.getByText('No saved records on this page.', {exact:true}).waitFor();

  const args = { view: 'project_list', project_id: fixture.project, classes: [reviewClass], limit: 1 };
  const pages = await readOneRowRecordPages(async cursor =>
    browsePage(await projectRead(c, fixture, fixture.selection, 'read_work',
      cursor === undefined ? args : { ...args, cursor }), fixture.project, 1), listing.records);
  const narrow = { ...fixture.selection, index_ids: [notes[0].index_id] };
  const omission = browsePage(await projectRead(c, fixture, narrow, 'read_work', args), fixture.project, 1);
  assert.deepEqual(omission.records, [{ status: 'omitted', reason: 'outside_scope' }]);
  await c.record('records-browse', { initial, listing, decisions, pages, omission });
  await c.capture('records-browsing');
}

async function download(c, fixture, note) {
  await openRecords(c, fixture);
  await c.page.locator('table[aria-label="Saved records"] a[href$="/' + note.id + '"]').click();
  const record = exact(c.page, 'region', 'Selected record');
  await exact(record, 'button', 'Export record…').click();
  const panel = exact(record, 'region', 'Export record');
  const [preview] = await Promise.all([
    waitForRead(c.page, 'workbench_records_preview'),
    exact(panel, 'button', 'Review record export').click(),
  ]);
  const reviewed = readBody(await renderedRead(preview));
  const index = fixture.indexes.find(row => row.id === note.index_id);
  await panel.getByText(index.name, { exact: true }).waitFor();
  const button = exact(panel, 'button', 'Download record');
  const [downloaded, response] = await Promise.all([
    c.page.waitForEvent('download'),
    waitForRead(c.page, 'workbench_record_export', args => args?.id === note.id),
    button.click(),
  ]);
  assert.match(downloaded.suggestedFilename(), /^airk-record-[a-z0-9-]+\.json$/);
  const file = join(c.directory, downloaded.suggestedFilename());
  await downloaded.saveAs(file);
  const text = await readFile(file, 'utf8');
  const full = readBody(await renderedRead(response));
  assert.equal(text, full.bundle, 'Downloaded bytes differ from the native response');
  assert.equal(full.snapshot, reviewed.items.find(item => item.id === note.id)?.snapshot);
  assertCompleteBundle(JSON.parse(text), note);

  // The narrow Admin grant must disclose the foreign citation without its bytes.
  const selection = { ...fixture.selection, index_ids: [note.index_id] };
  const grant = await projectCall(c, fixture.project, 'workbench.scope', selection);
  const scope = { class: reviewClass, scope_identity: grant.selection.scope_identity };
  const narrowPreview = readBody(await projectRead(c, fixture, selection, 'workbench_records_preview', scope));
  const row = narrowPreview.items.find(item => item.id === note.id);
  assert.ok(row, 'The narrower scope lost the typed omission');
  const narrowed = readBody(await projectRead(c, fixture, selection, 'workbench_record_export',
    { ...scope, id: note.id, index_id: note.index_id, kind: 'record', snapshot: row.snapshot }));
  const bundle = JSON.parse(narrowed.bundle);
  assert.equal(bundle.schema, 'airk.workbench.transfer/3');
  assert.deepEqual(bundle.items, []);
  assert.equal(bundle.manifest.omissions[0].id, note.id);
  assert.deepEqual(bundle.manifest.omissions[0].citations[1], { ordinal: 1, reason: 'outside_scope' });
  for (const secret of [note.title, note.evidence[1].locator.publication, note.evidence[1].locator.content_sha256]) {
    assert.ok(!narrowed.bundle.includes(secret), 'Narrowed transfer leaked mixed-index record content');
  }
  await c.record('records-transfer', { reviewed, full, narrowPreview, narrowed });
  await c.capture('records-transfer');
}

async function consoleSetRead(c, fixture, phase, notes) {
  const index = fixture.indexes[1];
  const directory = join(c.directory,'console-' + phase);
  const slot = c.input.recordFixtures['6.12'].find(s => s.fixtureName === index.name);
  assert.ok(slot, 'console_fixture_source_missing');
  const descriptor = await c.record('console-input-' + phase, {
    cli:c.input.airk, root:join(c.input.tmp,'6.12',slot.slot,'fixture',index.name),
    project:fixture.project, phase, directory, index,
    review:{action:'project_transfer',scope:{project:fixture.project,selection:fixture.selection},
      request:{operation:'preview_export',class:reviewClass}},
  });
  const result = await c.run(c.input.python,['-B',join(c.input.root,'scripts/integrated-suite/console-set.py'),descriptor],
    {cwd:directory,name:'console-driver-' + phase,timeout:180_000});
  assert.equal(result.code,0,'console_set_journey_failed: ' + result.stderr.slice(-2048));
  const receipt = JSON.parse(await readFile(join(directory,'result.json'),'utf8'));
  const page = browsePage(receipt.records,fixture.project,50,'full_text');
  assert.equal(page.next_cursor,null,'console_records_incomplete');
  assertBrowsedNotes(page.records.filter(row => row.status === 'found'),notes);
}

export const browserRecordCases = {
  '6.10': async (c, fixture) => browse(c, fixture, await seedRecords(c, fixture)),
  '6.11': async (c, fixture) => {
    const [note] = await seedRecords(c, fixture);
    await download(c, fixture, note);
    await transferWithNative(c, fixture, note);
  },
  '6.12': async (c, fixture) => {
    const notes = await seedRecords(c,fixture);
    await openRecords(c,fixture);
    const setOnly = {...fixture.selection,index_ids:[]};
    const args = {view:'project_list',project_id:fixture.project,classes:[reviewClass],limit:50};
    const read = selection => projectRead(c,fixture,selection,'read_work',args);
    const initial = browsePage(await read(setOnly),fixture.project,50);
    assertBrowsedNotes(initial.records,notes);
    const detail = await c.cli(['library','show','--set',fixture.project]);
    await consoleSetRead(c,fixture,'before',notes);
    const deleted = fixture.indexes[0].id;
    const members = await c.cli(['library','list','--kind','memberships','--set',fixture.project,'--all']);
    const link = catalogRows(members,'membership').find(row => row.index_id === deleted);
    assert.equal(link?.project_id,fixture.project,'unknown_fixture_membership');
    const change = {operation:'set_group_rules',id:fixture.project,
      expected_scope_revision:detail.detail.item.value.scope_revision,
      rules:catalogRows(members,'membership').filter(row => row.index_id !== deleted)
        .flatMap(row => row.rules.map(({at,mode}) => ({at,mode})))};
    await c.cli(['library','change','--operation',JSON.stringify(change),'--yes','--confirm',fixture.name]);
    const endRefusal = c.expectRefusal('workbench.scope',409,'catalog_revision_changed',fixture.project);
    let stale;
    try {
      stale = await i3(c.page,'workbench.scope',setOnly,fixture.project);
      assert.equal(stale.status,409,'unexpected_stale_scope_status');
    } finally { endRefusal(); }
    await c.record('stale-set-scope',stale);
    assert.equal(stale.body.ok,false,'stale_scope_accepted');
    assert.equal(stale.body.error?.code,'catalog_revision_changed','unexpected_stale_scope_refusal');
    const retained = notes.filter(note => note.index_id !== deleted);
    await browserStep('refresh the stale Records selection', async () => {
      const [refresh] = await Promise.all([waitForRead(c.page,'read_work',a => a.view === 'project_list'),
        c.page.reload({waitUntil:'domcontentloaded'})]);
      const current = browsePage(await renderedRead(refresh),fixture.project,50);
      assertBrowsedNotes(current.records.filter(row => row.status === 'found' && row.ref.class === reviewClass),retained);
      for (const note of retained) await c.page.locator('a[href$="/' + note.id + '"]').first().waitFor();
      assert.equal(await c.page.locator('a[href$="/' + notes.find(note => note.index_id === deleted).id + '"]').count(),0);
    }, 15_000);
    await consoleSetRead(c,fixture,'after',retained);
    await c.capture('refreshed-records-scope');
  },
};
