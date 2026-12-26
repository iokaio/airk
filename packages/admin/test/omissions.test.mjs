// SPDX-License-Identifier: Apache-2.0
// The words for files and folders that indexing leaves out. Each expected text
// is written out here; none is derived from the module.
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';
import { build } from 'esbuild';
import { fileURLToPath } from 'node:url';

const bundle = await build({
  absWorkingDir: fileURLToPath(new URL('../', import.meta.url)),
  entryPoints: ['src/omissions.ts'], bundle: true, write: false, format: 'esm', platform: 'node',
});
const { KNOWN_BINARY_EXTENSIONS, leftOut, likelyLeftOut } = await import(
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
      summary: '1,205 files could not be read as UTF-8 text or have formats that AIRK cannot read as text.',
      rows: ['.pdf: 1,200 files, such as policies/travel.pdf, @docs/plan.pdf', '.doc: 1 file, old.doc', 'Other files: 4 files'],
      tip: 'If these are text files, save them as UTF-8 and refresh so AIRK can index them.',
    },
    folders: ['The whole folder', 'vendor/lib'], inUse: null, skippedLinks: null, notes: [],
  });
  assert.deepEqual(leftOut({ files: 1, formats: [{ extension: 'pdf', files: 1 }] }).formats, {
    summary: '1 file has a format that AIRK cannot read as text.',
    rows: ['.pdf: 1 file'],
    tip: null,
  });
  assert.deepEqual(leftOut({ files: 2, formats: [{ extension: 'txt', files: 2, paths: ['ansi.txt', 'utf16.txt'] }] }).formats, {
    summary: '2 files could not be read as UTF-8 text.',
    rows: ['.txt: 2 files, ansi.txt, utf16.txt'],
    tip: 'If these are text files, save them as UTF-8 and refresh so AIRK can index them.',
  });
  assert.deepEqual(leftOut({ files: 1, formats: [{ extension: 'csv', files: 1, paths: ['sales.csv'] }] }).formats, {
    summary: '1 file could not be read as UTF-8 text.',
    rows: ['.csv: 1 file, sales.csv'],
    tip: 'If this is a text file, save it as UTF-8 and refresh so AIRK can index it.',
  });
  assert.deepEqual(leftOut({ files: 1, formats: [{ extension: '', files: 1, paths: ['README'] }] }).formats, {
    summary: '1 file could not be read as UTF-8 text.',
    rows: ['Other files: 1 file, README'],
    tip: 'If this is a text file, save it as UTF-8 and refresh so AIRK can index it.',
  });
  assert.deepEqual(leftOut({
    files: 3,
    formats: [
      { extension: 'reg', files: 1, paths: ['settings.reg'] },
      { extension: 'pdf', files: 2, paths: ['a.pdf', 'b.pdf'] },
    ],
  }).formats, {
    summary: '3 files could not be read as UTF-8 text or have formats that AIRK cannot read as text.',
    rows: ['.reg: 1 file, settings.reg', '.pdf: 2 files, a.pdf, b.pdf'],
    tip: 'If these are text files, save them as UTF-8 and refresh so AIRK can index them.',
  });
});

test('KNOWN_BINARY_EXTENSIONS matches crates/airk-core/src/omitted_files.rs exactly', async () => {
  const rust = await readFile(new URL('../../../crates/airk-core/src/omitted_files.rs', import.meta.url), 'utf8');
  const match = rust.match(/pub const KNOWN_BINARY_EXTENSIONS: &\[&str\] = &\[([\s\S]*?)\];/);
  assert.ok(match, 'KNOWN_BINARY_EXTENSIONS not found in crates/airk-core/src/omitted_files.rs');
  const fromRust = [...match[1].matchAll(/"([^"]+)"/g)].map(item => item[1]);
  assert.ok(fromRust.length > 0, 'parsed Rust KNOWN_BINARY_EXTENSIONS is empty');
  assert.deepEqual([...KNOWN_BINARY_EXTENSIONS], fromRust);
});

test('a cut list and an unchecked folder are said, and silence means nothing was reported', () => {
  assert.deepEqual(leftOut({ files: 0, formats: [], truncated: true, unexamined_roots: 1 }), {
    formats: null, folders: [], inUse: null, skippedLinks: null,
    notes: ['More is left out than this list shows.', 'AIRK has not finished checking one of its folders.'],
  });
  assert.deepEqual(leftOut({
    files: 0,
    formats: [],
    in_use_files: {
      total: 2,
      stale: 1,
      missing: 1,
      files: [{ path: 'budget.xlsx', stale: true }, { path: 'draft.docx', stale: false }],
    },
  }), {
    formats: null,
    folders: [],
    inUse: {
      summary: '2 files in use by another program (1 with kept earlier content that may be out of date, 1 not indexed yet). AIRK will retry automatically.',
      paths: ['budget.xlsx', 'draft.docx'],
      truncated: false,
      note: null,
    },
    skippedLinks: null,
    notes: [],
  });
  assert.deepEqual(leftOut({
    files: 0,
    formats: [],
    skipped_links: {
      total: 10,
      directories: 7,
      files: 3,
      paths: ['vendor/link_a', 'docs/link_b'],
      truncated: true,
    },
  }), {
    formats: null,
    folders: [],
    inUse: null,
    skippedLinks: {
      summary: 'AIRK does not follow links. 10 links were skipped: 7 to folders, 3 to files.',
      paths: ['vendor/link_a', 'docs/link_b'],
      truncated: true,
      note: 'More links were skipped than this list shows.',
      detail: 'Links to files that are indexed here anyway do not affect searches.',
    },
    notes: [],
  });
  assert.deepEqual(leftOut({
    files: 0,
    formats: [],
    skipped_links: { total: 1, directories: 1, paths: ['vendor/dir_link'] },
  }).skippedLinks, {
    summary: 'AIRK does not follow links. 1 link to a folder was skipped.',
    paths: ['vendor/dir_link'],
    truncated: false,
    note: null,
    detail: 'Links to files that are indexed here anyway do not affect searches.',
  });
  assert.deepEqual(leftOut({
    files: 0,
    formats: [],
    skipped_links: { total: 10, other: 10, paths: ['sym'] },
  }).skippedLinks, {
    summary: 'AIRK does not follow links. 10 links were skipped.',
    paths: ['sym'],
    truncated: false,
    note: null,
    detail: 'Links to files that are indexed here anyway do not affect searches.',
  });
  assert.deepEqual(leftOut({
    files: 0,
    formats: [],
    skipped_links: { total: 1, other: 1, paths: ['sym'] },
  }).skippedLinks, {
    summary: 'AIRK does not follow links. 1 link was skipped.',
    paths: ['sym'],
    truncated: false,
    note: null,
    detail: 'Links to files that are indexed here anyway do not affect searches.',
  });
  assert.deepEqual(leftOut({
    files: 0,
    formats: [],
    in_use_files: { total: 1, stale: 1, files: [{ path: 'open.xlsx', stale: true }] },
  }).inUse, {
    summary: '1 file in use by another program (kept earlier content may be out of date). AIRK will retry automatically.',
    paths: ['open.xlsx'],
    truncated: false,
    note: null,
  });
  assert.deepEqual(leftOut({
    files: 0,
    formats: [],
    in_use_files: { total: 10, missing: 10, files: [{ path: 'a.xlsx', stale: false }], truncated: true },
  }).inUse, {
    summary: '10 files in use by another program (not indexed yet). AIRK will retry automatically.',
    paths: ['a.xlsx'],
    truncated: true,
    note: 'More files are in use than this list shows.',
  });
  assert.deepEqual(leftOut({
    files: 0,
    formats: [],
    in_use_files: { total: 1, stale: 1, files: [{ path: 'open.xlsx', stale: true }] },
  }, { autoRetry: false }).inUse, {
    summary: '1 file in use by another program (kept earlier content may be out of date). Refresh the folder after you close the program.',
    paths: ['open.xlsx'],
    truncated: false,
    note: null,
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
  assert.equal(likelyLeftOut({ state: 'complete', files: 0, formats: [] }),
    'None found by name. AIRK checks the contents while it indexes.');
  assert.equal(likelyLeftOut({ state: 'complete', files: 0, formats: [], skipped_links: 3 }),
    'None found by name. AIRK checks the contents while it indexes. AIRK does not follow links and will skip 3 of them.');
  assert.equal(likelyLeftOut({ state: 'complete', files: 0, formats: [], skipped_links: 1 }),
    'None found by name. AIRK checks the contents while it indexes. AIRK does not follow links and will skip 1.');
  assert.equal(likelyLeftOut({ state: 'partial', files: 4, formats, skipped_links: 1 }),
    'At least 4 files (3 .pdf, 1 other). This is judged from file names, so the number can change. AIRK did not look through everything. AIRK does not follow links and will skip at least 1.');
  assert.equal(likelyLeftOut({ state: 'partial', files: 0, formats: [] }),
    'None found by name so far. AIRK did not look through everything, and it checks the contents while it indexes.');
  assert.equal(likelyLeftOut({ state: 'unavailable' }), 'AIRK could not check this before indexing.');
  for (const value of [undefined, null, {}, { state: 'complete' }, { state: 'done', files: 4, formats }]) {
    assert.equal(likelyLeftOut(value), null);
  }
});
