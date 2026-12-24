// SPDX-License-Identifier: Apache-2.0
// The data location of the installation, which Add folder uses when no storage folder is chosen.
import assert from 'node:assert/strict';
import test from 'node:test';
import { build } from 'esbuild';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('../', import.meta.url));
const bundle = await build({
  absWorkingDir: root,
  entryPoints: ['src/dataRootDefault.ts'],
  bundle: true,
  write: false,
  format: 'esm',
  platform: 'node',
  jsx: 'automatic',
  jsxImportSource: 'preact',
});
const { dataLocationOf } = await import(
  `data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].contents).toString('base64')}`
);

const base = 'C:\\Users\\fixture\\AppData\\Local\\AIRK Service\\data\\indexes';

test('the data location is the starting-list entry the service marks as data', () => {
  // The exact starting list the 1.8.205 service returned (paths shortened).
  const listing = {
    entries: [
      { name: 'C:', path: 'C:\\', kind: 'folder', start: 'drive' },
      { name: 'tdotn', path: 'C:\\Users\\tdotn', kind: 'folder', start: 'home' },
      { name: 'indexes', path: base, kind: 'folder', start: 'airk_location', airk_location: 'data' },
    ],
  };
  assert.equal(dataLocationOf(listing), base);
  assert.equal(dataLocationOf({ entries: listing.entries.slice(0, 2) }), null);
});
