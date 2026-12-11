// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { build } from 'esbuild';

const src = fileURLToPath(new URL('../../ui/src', import.meta.url));
const bundle = await build({ stdin: { contents: 'export {typeText, paramsOf} from "./helpSchema";',
  resolveDir: src, sourcefile: 'help-schema.ts' }, bundle: true, write: false, platform: 'node', format: 'esm' });
const actual = await import(`data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString('base64')}`);

test('Help schema null-only is null and does not accept arbitrary any', () => {
  assert.equal(actual.typeText({ type: 'null' }, null), 'null');
});
test('Help schema nullable enum preserves the actual enum and null alternative', () => {
  assert.equal(actual.typeText({ anyOf: [{ enum: ['lexical', 'hybrid'] }, { type: 'null' }] }, null), 'one of "lexical", "hybrid" or null');
});
test('Help schema optionality and nullable type are independent', () => {
  const parameters = actual.paramsOf({ type: 'object', properties: {
    optional: { type: ['string', 'null'] }, required: { type: 'string' },
  }, required: ['required'] });
  assert.deepEqual(parameters.map(({ name, type, required }) => ({ name, type, required })), [
    { name: 'required', type: 'string', required: true }, { name: 'optional', type: 'string or null', required: false },
  ]);
});
