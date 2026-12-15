// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
import test from 'node:test';

const { build } = createRequire(new URL('../../admin/package.json', import.meta.url))('esbuild');
const output = await build({ entryPoints: [fileURLToPath(new URL('../src/workbench/impactResult.ts', import.meta.url))],
  bundle: true, platform: 'node', format: 'esm', write: false });
const { impactSummary } = await import('data:text/javascript;base64,' + Buffer.from(output.outputFiles[0].contents).toString('base64'));

const row = (location, kind = 'related') => ({ title: location, location, kind, why: '' });

test('the summary of an impact agrees with the rows below it', () => {
  assert.equal(impactSummary([], ['src/a.rs'], []), 'No related files found.');
  assert.equal(impactSummary([row('src/a.rs:2'), row('src/a.rs:4–9')], ['src/a.rs'], []), 'No related files found outside the changed files.');
  assert.equal(impactSummary([row('src/a.rs:2'), row('src/b.rs:7')], ['src/a.rs'], []), '1 related file found.');
  assert.equal(impactSummary([row('tests/a.rs:2', 'test')], ['src/a.rs'], ['Importer']), 'No related files found. Importer was outside this read scope.');
});
