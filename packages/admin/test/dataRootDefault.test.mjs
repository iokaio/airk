// SPDX-License-Identifier: Apache-2.0
// Index setup data root: an empty field means the default inside the
// installation's data location, and Review never depends on the field having
// been pre-filled (1.8.205: the default was missing and Review stayed disabled).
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
const { dataRootChoice, dataRootShown, dataLocationOf } = await import(
  `data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].contents).toString('base64')}`
);

const base = 'C:\\Users\\fixture\\AppData\\Local\\AIRK Service\\data\\indexes';

test('an empty field uses the collection folder inside the data location', () => {
  assert.deepEqual(
    dataRootChoice({ typed: '', dataBase: base, lookupError: null, collection: 'airk', collectionValid: true }),
    { root: `${base}\\airk`, isDefault: true },
  );
  assert.deepEqual(
    dataRootChoice({ typed: '   ', dataBase: base, lookupError: null, collection: 'airk', collectionValid: true }),
    { root: `${base}\\airk`, isDefault: true },
  );
});

test('a typed or picked data root is sent as-is, even before the default is known', () => {
  for (const dataBase of [base, null]) {
    assert.deepEqual(
      dataRootChoice({ typed: ' D:\\indexes\\airk ', dataBase, lookupError: null, collection: 'airk', collectionValid: true }),
      { root: 'D:\\indexes\\airk', isDefault: false },
    );
  }
});

test('an unknown data location is looked up at review time, and a failed lookup is reported', () => {
  assert.deepEqual(
    dataRootChoice({ typed: '', dataBase: null, lookupError: null, collection: 'airk', collectionValid: true }),
    { pending: true },
  );
  const failed = dataRootChoice({
    typed: '',
    dataBase: null,
    lookupError: 'Reload this view to browse folders.',
    collection: 'airk',
    collectionValid: true,
  });
  assert.ok('missing' in failed && failed.missing.includes('Reload this view to browse folders.'));
  const invalid = dataRootChoice({ typed: '', dataBase: base, lookupError: null, collection: '..', collectionValid: false });
  assert.ok('missing' in invalid);
});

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

// 1.8.220 gate case 5.3: the default used to be written into the field by an
// effect that could run after the user's own entry and replace it.
test('a typed data root is shown unchanged whatever the data location lookup returns', () => {
  const typed = 'D:\\fixtures\\browser-suite\\fixture-data';
  for (const dataBase of [null, base]) {
    assert.equal(
      dataRootShown({ typed, touched: true, dataBase, collection: 'browser-suite', collectionValid: true }),
      typed,
    );
  }
});

test('an untouched data root shows the collection folder once the data location is known', () => {
  assert.equal(
    dataRootShown({ typed: '', touched: false, dataBase: base, collection: 'airk', collectionValid: true }),
    `${base}\\airk`,
  );
  assert.equal(dataRootShown({ typed: '', touched: false, dataBase: null, collection: 'airk', collectionValid: true }), '');
  assert.equal(dataRootShown({ typed: '', touched: false, dataBase: base, collection: '..', collectionValid: false }), '');
});
