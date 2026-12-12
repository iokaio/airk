// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import test from 'node:test';
import { readFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import { build } from 'esbuild';

const path = fileURLToPath(new URL('../src/ProjectDispositions.tsx', import.meta.url));
const bundle = await build({ entryPoints: [path], bundle: true, platform: 'node', format: 'esm', write: false });
const { projectDisposition } = await import('data:text/javascript;base64,' + Buffer.from(bundle.outputFiles[0].contents).toString('base64'));
const cases = JSON.parse(await readFile(new URL('../../../fixtures/split/i3/project_disposition_cases.json', import.meta.url), 'utf8'));
const reply = result => ({ kind: 'ok', envelope: { result } });

test('project reopen preserves an unavailable citation without disclosing text', async () => {
  const calls = [];
  const result = await projectDisposition(cases.project, cases.request, async (...args) => {
    calls.push(args);
    return reply(cases.reopened);
  });
  assert.deepEqual(calls, [[cases.project, cases.operation, cases.request]]);
  assert.deepEqual(result.citations, [{ id: '04'.repeat(16), status: 'unavailable', reason: 'out_of_scope' }]);
  assert.equal(result.text, undefined);
});

test('a receipt for another note or a detail supplied to a summary request is refused', async () => {
  for (const result of [cases.saved, { ...cases.reopened, id: '05'.repeat(16) }, { status: 'note_detail', id: cases.request.id, text: 'private' }]) {
    await assert.rejects(projectDisposition(cases.project, cases.request, async () => reply(result)), /did not confirm/);
  }
});


test('case reads and writes preserve the requested run, project, index and Decision', async () => {
  const id='10'.repeat(16), run='11'.repeat(16), other='12'.repeat(16);
  const index=cases.request.index_id, receipt={project_id:cases.project,fixture:{index_id:index}};
  const request=action=>({...cases.request,id,request:action});
  const read=request({action:'read_case_run',run_id:run});
  const confirmed={status:'case_run_detail',run_id:run,receipt,availability:{status:'qualified'}};
  assert.deepEqual(await projectDisposition(cases.project,read,async()=>reply(confirmed)),confirmed);
  for(const value of [{...confirmed,run_id:other},{...confirmed,receipt:{...receipt,project_id:other}},
    {...confirmed,receipt:{...receipt,fixture:{index_id:other}}}]) {
    await assert.rejects(projectDisposition(cases.project,read,async()=>reply(value)),/did not confirm/);
  }
  const saved={status:'case_accepted',id,run_id:run,case_id:'a'.repeat(64)};
  for(const value of [{...saved,id:other},{...saved,run_id:other}]) {
    await assert.rejects(projectDisposition(cases.project,request({action:'accept_case',run_id:run}),async()=>reply(value)),/did not confirm/);
  }
  for(const action of [{action:'reopen_case'},{action:'accept_case',run_id:run},{action:'read_case_detail',record_id:id}]) {
    await assert.rejects(projectDisposition(cases.project,request(action),async()=>reply(confirmed)),/did not confirm/);
  }
  const failed={status:'case_unavailable',reason:'output_not_from_run'};
  assert.deepEqual(await projectDisposition(cases.project,read,async()=>reply(failed)),failed);
});
