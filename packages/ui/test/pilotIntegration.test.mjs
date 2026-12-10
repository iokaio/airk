// SPDX-License-Identifier: Apache-2.0
// The shared read adapters use this closed request contract.
import assert from 'node:assert/strict';
import test from 'node:test';
import { readFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
const { build } = createRequire(new URL('../../admin/package.json', import.meta.url))('esbuild');
const bundle = await build({ entryPoints: [fileURLToPath(new URL('../src/pilotContract.ts', import.meta.url))],
  bundle: true, write: false, format: 'esm', platform: 'node', target: 'node24' });
const { parsePilotRequest } = await import(`data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString('base64')}`);
const cases = JSON.parse(await readFile(new URL('./fixtures/pilot_cases.json', import.meta.url), 'utf8'));
for (const row of cases.request_cases) {
  test(`Shared pilot admission ${row.name}`, () => {
    const parsed = parsePilotRequest(row.request);
    assert.equal(parsed !== null, row.accepted);
    if (row.accepted) assert.deepEqual(parsed, row.request);
  });
}
