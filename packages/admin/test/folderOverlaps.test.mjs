// SPDX-License-Identifier: Apache-2.0
// Pure path containment and overlap detection for Add folder review (#2).
import assert from 'node:assert/strict';
import { fileURLToPath } from 'node:url';
import test from 'node:test';
import { build } from 'esbuild';

const { outputFiles } = await build({
  absWorkingDir: fileURLToPath(new URL('../../..', import.meta.url)),
  stdin: { contents: "export { below, folderOverlaps } from './packages/admin/src/manage/catalog';",
    resolveDir: fileURLToPath(new URL('../../..', import.meta.url)) },
  bundle: true, write: false, format: 'esm', platform: 'node',
});
const { below, folderOverlaps } =
  await import('data:text/javascript;base64,' + Buffer.from(outputFiles[0].contents).toString('base64'));

test('below normalizes Windows prefixes, separators and case without conflating UNC and POSIX roots', () => {
  assert.equal(below('D:\\Long Folder\\Trip', 'd:/long folder/trip/'), '');
  assert.equal(below('\\\\?\\D:\\Long Folder\\Trip', 'D:\\Long Folder\\Trip\\notes'), 'notes');
  assert.equal(below('D:\\Long Folder\\Trip', 'D:\\Long Folder\\Trip2'), null);
  assert.equal(below('\\\\?\\UNC\\srv\\share\\a', '\\\\SRV\\share\\a\\b'), 'b');
  assert.equal(below('\\\\srv\\share', '/srv/share'), null);
  assert.equal(below('/work/trip', '/work/Trip'), null);
  assert.equal(below('/work/trip', '/work/trip/notes'), 'notes');
  assert.equal(below('C:\\', 'c:\\work\\trip'), 'work/trip');
});

test('folderOverlaps compares service-resolved paths without folding case', () => {
  const added = [
    { name: 'Work', path: 'D:\\Work' },
    { name: 'Trip', path: 'D:\\Work\\Trip' },
    { name: 'Notes', path: 'D:\\Work\\Trip\\notes' },
    { name: 'Trip2', path: 'D:\\Work\\Trip2' },
  ];
  assert.deepEqual(folderOverlaps('\\\\?\\D:/Work/Trip/', added), {
    same: ['Trip'],
    parents: ['Work'],
    inside: ['Notes'],
  });
  // Different canonical casing is not treated as a proved overlap.
  assert.deepEqual(folderOverlaps('d:/WORK/TRIP/', added), { same: [], parents: [], inside: [] });
  assert.deepEqual(folderOverlaps('D:\\Other', added), { same: [], parents: [], inside: [] });
});
