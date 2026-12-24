// SPDX-License-Identifier: Apache-2.0
// The words for files and folders that indexing leaves out. Each expected text
// is written out here; none is derived from the module.
import assert from 'node:assert/strict';
import test from 'node:test';
import { build } from 'esbuild';
import { fileURLToPath } from 'node:url';

const bundle = await build({
  absWorkingDir: fileURLToPath(new URL('../', import.meta.url)),
  entryPoints: ['src/omissions.ts'], bundle: true, write: false, format: 'esm', platform: 'node',
});
const { leftOut, likelyLeftOut } = await import(
  `data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].contents).toString('base64')}`
);

test('an index lists its left-out formats, with a few examples of each', () => {
  assert.deepEqual(leftOut({
    files: 1205, formats: [
      { extension: 'pdf', files: 1200, paths: ['policies/travel.pdf', '@docs/plan.pdf'] },
      { extension: 'doc', files: 1, paths: ['old.doc'] },
      { extension: '', files: 4 },
    ], withheld_folders: ['.', 'vendor/lib'],
  }), {
    formats: {
      summary: '1,205 files have formats that AIRK cannot read as text.',
      rows: ['.pdf: 1,200 files, such as policies/travel.pdf, @docs/plan.pdf', '.doc: 1 file, old.doc', 'Other files: 4 files'],
    },
    folders: ['The whole folder', 'vendor/lib'], notes: [],
  });
  assert.equal(leftOut({ files: 1, formats: [{ extension: 'pdf', files: 1 }] }).formats.summary,
    '1 file has a format that AIRK cannot read as text.');
});

test('a cut list and an unchecked folder are said, and silence means nothing was reported', () => {
  assert.deepEqual(leftOut({ files: 0, formats: [], truncated: true, unexamined_roots: 1 }), {
    formats: null, folders: [],
    notes: ['More is left out than this list shows.', 'AIRK has not finished checking one of its folders.'],
  });
  assert.deepEqual(leftOut({ files: 0, formats: [], unexamined_roots: 2 }).notes,
    ['AIRK has not finished checking 2 of its folders.']);
  for (const value of [undefined, null, {}, { files: 0, formats: [] }, { files: 3 }, { files: -1, formats: [] },
    { files: 3, formats: ['pdf'] }]) assert.equal(leftOut(value), null);
});

test('the counts in a folder review say that they are judged from names', () => {
  const formats = [{ extension: 'pdf', files: 3 }, { extension: '', files: 1 }];
  assert.equal(likelyLeftOut({ state: 'complete', files: 4, formats }),
    'About 4 files (3 .pdf, 1 other). This is judged from file names, so the number can change.');
  assert.equal(likelyLeftOut({ state: 'partial', files: 4, formats, truncated: true }),
    'At least 4 files (3 .pdf, 1 other, and other formats). This is judged from file names, so the number can change. AIRK did not look through everything.');
  assert.equal(likelyLeftOut({ state: 'complete', files: 0, formats: [] }), 'Probably none, judged from file names.');
  assert.equal(likelyLeftOut({ state: 'partial', files: 0, formats: [] }),
    'None found so far, judged from file names. AIRK did not look through everything.');
  assert.equal(likelyLeftOut({ state: 'unavailable' }), 'AIRK could not check this before indexing.');
  for (const value of [undefined, null, {}, { state: 'complete' }, { state: 'done', files: 4, formats }]) {
    assert.equal(likelyLeftOut(value), null);
  }
});