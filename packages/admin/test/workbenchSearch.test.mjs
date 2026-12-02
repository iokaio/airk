// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import test from 'node:test';
import { build } from 'esbuild';
import { fileURLToPath } from 'node:url';
import { indexes, project, query, respond, scopeIdentity, workspace } from '../../ui/test/fixtures/workbenchSearch.mjs';

const compiled = await build({ absWorkingDir: fileURLToPath(new URL('../', import.meta.url)),
  entryPoints: ['src/workbenchSearch.ts'], bundle: true, write: false, platform: 'node', format: 'esm',
  jsx: 'automatic', jsxImportSource: 'preact' });
const { browserWorkbenchSearch } = await import('data:text/javascript;base64,' + Buffer.from(compiled.outputFiles[0].contents).toString('base64'));
const unchanged = () => {};
const ok = (operation, result) => ({ kind: 'ok', status: 200, envelope: { schema: 'airk-admin/1', operation, ok: true, result } });

test('a singleton search still uses the combined owner and keeps complete I3 evidence', async () => {
  const reads = [];
  const port = browserWorkbenchSearch(async (operation, request) => {
    const value = respond(operation, request);
    if (operation === 'catalog.page') {
      value.page.items = value.page.items.filter(item => ![item.value.id, item.value.index_id].includes(indexes[1].id));
    }
    const reply = ok(operation, value);
    if (operation === 'search.call') reads.push({ request, reply });
    return reply;
  });
  const result = await port.search(query, undefined, unchanged);
  assert.equal(result.partial, false);
  assert.equal(result.citations[0].title, 'write_payout_row');
  assert.deepEqual(reads.map(read => read.request.tools_call.arguments.index_ids), [[indexes[0].id], [indexes[0].id]]);
  assert.deepEqual(reads.map(read => read.request.tools_call.arguments.project_ids), [[project], [project]]);
  assert.deepEqual(result.native.map(packet => packet.response), reads.map(read => read.reply));
});

test('a replaced grant cannot surface a different selection or dispatch a stale follow-up', async () => {
  let calls = [];
  const port = browserWorkbenchSearch(async (operation, request) => {
    calls.push(operation);
    const value = respond(operation, request);
    if (operation === 'search.call' && request.tools_call.tool === 'find_code') {
      value.result.structuredContent.selection.selection.scope_identity = 'fe'.repeat(32);
    }
    return ok(operation, value);
  });
  const result = await port.search(query, workspace, unchanged);
  assert.equal(result.partial, true);
  assert.deepEqual(result.missing.map(folder => folder.name), ['payments']);
  assert.equal(result.citations.length, 0);
  assert.equal(result.native.length, 1);
  assert.equal(result.native[0].operation, 'document_facts');
  assert.equal(result.native[0].response.envelope.result.result.structuredContent.selection.selection.scope_identity, scopeIdentity);
  assert.ok(result.coverage.some(row => row.kind === 'Code' && row.state === 'unavailable'));

  calls = [];
  await assert.rejects(port.search(query, workspace, () => {
    if (calls.length) throw Error('View changed');
  }), /View changed/);
  assert.deepEqual(calls, ['catalog.page']);
});
