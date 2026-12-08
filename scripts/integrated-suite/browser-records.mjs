// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { join } from 'node:path';
import { exact, i3, visit } from './browser-common.mjs';
import records from './records-cases.cjs';

const { reviewClass, readBody, browsePage, assertBrowsedNotes, assertCompleteBundle, seedRecords } = records;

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
  await exact(c.page, 'heading', 'Saved records').waitFor();
}

export async function readOneRowRecordPages(readPage) {
  const first = await readPage();
  assert.equal(first.records.length, 1, 'Records one-row page 1 must contain one review note');
  assert.ok(first.next_cursor, 'Records one-row page 1 must continue to the second review note');
  const second = await readPage(first.next_cursor);
  assert.equal(second.records.length, 1, 'Records one-row page 2 must contain one review note');

  // Reaching the row limit can leave filtered storage rows inside the scan fence.
  // This small fixture fits the remaining scan on one empty terminal page.
  const terminal = second.next_cursor ? await readPage(second.next_cursor) : null;
  if (terminal) {
    assert.deepEqual(terminal.records, [], 'Records one-row page 3 must contain no additional review notes');
    assert.equal(terminal.next_cursor, null, 'Records one-row page 3 must exhaust the fixture scan');
  }
  return { first, second, terminal };
}

async function browse(c, fixture, notes) {
  const [response] = await Promise.all([
    waitForRead(c.page, 'read_work', args => args?.view === 'project_list'),
    openRecords(c, fixture),
  ]);
  const initial = browsePage(await renderedRead(response), fixture.project, 50);
  assertBrowsedNotes(initial.records.filter(row => row.ref?.class === reviewClass), notes);
  const panel = c.page.getByRole('region', { name: 'Browse project records' });
  for (const note of notes) {
    await panel.locator('a[data-help-action="open-record"][href$="/' + note.id + '"]').waitFor();
  }

  const [reviewNotes] = await Promise.all([
    waitForRead(c.page, 'read_work', args => args?.classes?.[0] === reviewClass),
    panel.getByLabel('Filter by record class').selectOption(reviewClass),
  ]);
  const listing = browsePage(await renderedRead(reviewNotes), fixture.project, 50);
  assert.equal(listing.next_cursor, null, 'Records 50-row Review note filter must exhaust the fixture scan');
  assertBrowsedNotes(listing.records, notes);

  const [filtered] = await Promise.all([
    waitForRead(c.page, 'read_work', args => args?.classes?.[0] === 'decision'),
    panel.getByLabel('Filter by record class').selectOption('decision'),
  ]);
  const decisions = browsePage(await renderedRead(filtered), fixture.project, 50);
  assert.deepEqual(decisions.records, []);
  assert.equal(decisions.next_cursor, null, 'Records 50-row Decision filter must exhaust the fixture scan');
  await panel.getByText('No saved records on this page.', {exact:true}).waitFor();

  const args = { view: 'project_list', project_id: fixture.project, classes: [reviewClass], limit: 1 };
  const { first, second, terminal } = await readOneRowRecordPages(async cursor =>
    browsePage(await projectRead(c, fixture, fixture.selection, 'read_work',
      cursor ? { ...args, cursor } : args), fixture.project, 1));
  assert.deepEqual([...first.records, ...second.records], listing.records);
  const narrow = { ...fixture.selection, index_ids: [notes[0].index_id] };
  const omission = browsePage(await projectRead(c, fixture, narrow, 'read_work', args), fixture.project, 1);
  assert.deepEqual(omission.records, [{ status: 'omitted', reason: 'outside_scope' }]);
  await c.record('records-browse', { initial, listing, decisions, first, second, terminal, omission });
  await c.capture('records-browsing');
}

async function download(c, fixture, note) {
  await openRecords(c, fixture);
  const panel = c.page.getByRole('region', { name: 'Record transfer' });
  const [preview] = await Promise.all([
    waitForRead(c.page, 'workbench_records_preview'),
    exact(panel, 'button', 'Review portable downloads').click(),
  ]);
  const reviewed = readBody(await renderedRead(preview));
  const index = fixture.indexes.find(row => row.id === note.index_id);
  const button = panel.getByRole('listitem').filter({ hasText: index.name })
    .getByRole('button', { name: 'Download record', exact: true });
  const [downloaded, response] = await Promise.all([
    c.page.waitForEvent('download'),
    waitForRead(c.page, 'workbench_record_export', args => args?.id === note.id),
    button.click(),
  ]);
  assert.equal(downloaded.suggestedFilename(), 'airk-record-' + note.id + '.json');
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

export const browserRecordCases = {
  '6.10': async (c, fixture) => browse(c, fixture, await seedRecords(c, fixture)),
  '6.11': async (c, fixture) => download(c, fixture, (await seedRecords(c, fixture))[0]),
};
