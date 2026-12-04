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
