// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import test from 'node:test';
import { fileURLToPath } from 'node:url';

const require = createRequire(new URL('../../admin/package.json', import.meta.url));
const { build } = require('esbuild');
const input = fileURLToPath(new URL('../src/workbench/composeDraft.ts', import.meta.url));
const bundled = await build({ entryPoints: [input], bundle: true, write: false, format: 'esm', platform: 'node' });
const { trimSelection, evidenceText, evidenceState } = await import(
  'data:text/javascript;base64,' + Buffer.from(bundled.outputFiles[0].contents).toString('base64'));

test('textarea selection trims exact original UTF-8 across CRLF and non-ASCII text', () => {
  const original_text = 'header\r\n🐈é\r\nlast';
  const edit = trimSelection(original_text, 'header\n'.length, 'header\n🐈é\n'.length);
  assert.deepEqual(edit, { trim: { start: 8, end: 16 } });
  assert.equal(evidenceText({ original_text, edit }), '🐈é\r\n');
  assert.equal(evidenceState({ edit, removed: false }), 'Trimmed');
  assert.equal(evidenceState({ edit, removed: true }), 'Removed');
  assert.equal(trimSelection(original_text, 8, 10), undefined);
  assert.equal(trimSelection(original_text, 0, 33), undefined);
});
