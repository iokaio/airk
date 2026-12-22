// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { build } from 'esbuild';

test('the Admin envelope keeps 64-bit Usage numbers and leaves other results alone', async () => {
  const { outputFiles: [bundle] } = await build({ entryPoints: [fileURLToPath(new URL('../src/envelope.ts', import.meta.url))],
    bundle: true, write: false, format: 'esm', platform: 'neutral', logLevel: 'warning' });
  const { parseEnvelope } = await import('data:text/javascript;base64,' + Buffer.from(bundle.text).toString('base64'));
  const response = operation => parseEnvelope(200, '{"schema":"airk-admin/1","ok":true,"operation":"' + operation
    + '","result":{"rows":[{"calls":18446744073709551615,"failed":9007199254740993,"tool":"text with \\"calls\\":15"}],"folders_left_out":3}}');
  const usage = response('usage.read').envelope.result;
  assert.deepEqual(usage, { rows: [{ calls: '18446744073709551615', failed: '9007199254740993', tool: 'text with "calls":15' }], folders_left_out: '3' });
  assert.equal(typeof response('catalog.page').envelope.result.rows[0].calls, 'number');
});
