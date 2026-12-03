// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import test from 'node:test';
import { build } from 'esbuild';
import { fileURLToPath } from 'node:url';
import { describe, indexes, namespace, project, query, respond, revision, workspace } from '../../ui/test/fixtures/workbenchSearch.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));
const compiled = await build({ absWorkingDir: root,
  stdin: { contents: "export {browserWorkbenchSearch} from './src/workbenchSearch'; export {projectObservation} from './src/projectSpace';", resolveDir: root },
  bundle: true, write: false, platform: 'node', format: 'esm', jsx: 'automatic', jsxImportSource: 'preact' });
const { browserWorkbenchSearch, projectObservation } = await import('data:text/javascript;base64,' + Buffer.from(compiled.outputFiles[0].contents).toString('base64'));
const unchanged = () => {};
const ok = (operation, result) => ({ kind: 'ok', status: 200, envelope: { schema: 'airk-admin/1', operation, ok: true, result } });

test('a scoped singleton uses the combined owner and keeps its complete I3 evidence', async () => {
  const reads = [];
  const port = browserWorkbenchSearch(projectObservation(describe([indexes[0]]), project), async (operation, request) => {
    assert.notEqual(operation, 'search.select_scope');
    return ok(operation, respond(operation, request));
  }, async (id, operation, request) => {
    assert.equal(id, project);
    const reply = ok(operation, respond(operation, request));
    reads.push({ request, reply });
    return reply;
  });
  const result = await port.search(query, undefined, unchanged);
  assert.equal(result.partial, false);
  assert.equal(result.citations[0].title, 'write_payout_row');
  const selection = { namespace, expected_catalog_revision: revision, index_ids: [indexes[0].id], project_ids: [project] };
  assert.deepEqual(reads.map(read => read.request.selection), [selection]);
  assert.deepEqual(reads.map(read => read.request.method.tools_call.arguments), [{
    query, limit: 32, max_bytes: 65536, detail: true,
    project_ids: [project], index_ids: [indexes[0].id], member_availability: 'report',
  }]);
  assert.deepEqual(result.native.map(packet => packet.response), reads.map(read => read.reply));
});

test('an unrelated project reply cannot surface in the bookmark or dispatch a stale follow-up', async () => {
  let calls = [];
  const port = browserWorkbenchSearch(projectObservation(describe(), project), async (operation, request) => {
    calls.push(operation);
    return ok(operation, respond(operation, request));
  }, async (id, operation, request) => {
    assert.equal(id, project);
    calls.push(operation);
    const value = respond(operation, request);
    if (request.method.tools_call.tool === 'airk_find_code') {
      value.result.structuredContent.selection.project_ids = ['prj_' + 'fe'.repeat(16)];
    }
    return ok(operation, value);
  });
  const result = await port.search(query, workspace, unchanged);
  assert.equal(result.partial, true);
  assert.deepEqual(result.missing.map(folder => folder.name), ['payments']);
  assert.equal(result.citations.length, 0);
  assert.equal(result.native.length, 0);
  assert.ok(result.coverage.some(row => row.kind === 'Code' && row.state === 'unavailable'));

  calls = [];
  await assert.rejects(port.search(query, workspace, () => {
    if (calls.length) throw Error('View changed');
  }), /View changed/);
  assert.deepEqual(calls, ['catalog.page']);
});

test('an explicit index sends only its project-bound selection and never widens on a missing choice', async () => {
  const requests = [];
  const port = browserWorkbenchSearch(projectObservation(describe(), project),
    async (operation, request) => ok(operation, respond(operation, request)),
    async (id, operation, request) => {
      assert.equal(id, project);
      requests.push(request);
      return ok(operation, respond(operation, request));
    });
  const selected = indexes[1].id;
  const result = await port.search(query, undefined, unchanged, selected);
  const selection = { namespace, expected_catalog_revision: revision, index_ids: [selected], project_ids: [project] };
  assert.deepEqual(result.selection, selection);
  assert.equal(requests.length, 1);
  for (const request of requests) {
    assert.deepEqual(request.selection, selection);
    assert.deepEqual(request.method.tools_call.arguments.index_ids, [selected]);
    assert.deepEqual(request.method.tools_call.arguments.project_ids, [project]);
  }
  await assert.rejects(port.search(query, undefined, unchanged, 'idx_' + 'fe'.repeat(16)), /no longer in this project/);
  assert.equal(requests.length, 1);
});

test('the browser evidence port retains the exact scoped document fact request and reply', async () => {
  const reads = [];
  const port = browserWorkbenchSearch(projectObservation(describe([indexes[0]]), project), async (operation, request) =>
    ok(operation, respond(operation, request)), async (id, operation, request) => {
    assert.equal(id, project);
    const response = ok(operation, respond(operation, request));
    reads.push({ operation: request.method.tools_call.tool, request, response });
    return response;
  });
  const capture = await port.captureEvidence(unchanged);
  const retained = [];
  const arguments_ = { kind: 'requirement', name: query, path_prefix: 'docs/', limit: 7, compact: false };
  const result = await capture.read({ tool: 'airk_document_facts', arguments: arguments_ }, unchanged, receipt => retained.push(receipt));
  assert.equal(reads.length, 1);
  assert.equal(reads[0].operation, 'airk_document_facts');
  assert.deepEqual(reads[0].request.method.tools_call.arguments, { ...arguments_, project_ids: [project],
    index_ids: [indexes[0].id], member_availability: 'report' });
  assert.deepEqual(result.observation, reads[0]);
  assert.deepEqual(retained, reads);
});
