// SPDX-License-Identifier: Apache-2.0
// Which approved folder an editor window has open. The expected folders are
// written by hand.
import assert from 'node:assert/strict';
import { fileURLToPath } from 'node:url';
import test from 'node:test';
import { build } from 'esbuild';

const { outputFiles } = await build({
  absWorkingDir: fileURLToPath(new URL('../../..', import.meta.url)),
  stdin: { contents: "export { folderOf } from './packages/admin/src/manage/openFolder';",
    resolveDir: fileURLToPath(new URL('../../..', import.meta.url)) },
  bundle: true, write: false, format: 'esm', platform: 'node',
});
const { folderOf } = await import('data:text/javascript;base64,' + Buffer.from(outputFiles[0].contents).toString('base64'));

const FOLDERS = [{ id: 'code', path: 'D:\\code' }, { id: 'airk', path: 'D:\\code\\airk' }, { id: 'notes', path: '/home/pat/notes' }];

test('the approved folder is the open folder itself or the deepest one that holds it', () => {
  assert.equal(folderOf(['D:\\code\\airk'], FOLDERS), 'airk');
  assert.equal(folderOf(['D:\\code\\airk\\packages\\admin'], FOLDERS), 'airk');
  assert.equal(folderOf(['D:\\code\\other'], FOLDERS), 'code');
  assert.equal(folderOf(['/home/pat/notes/2026'], FOLDERS), 'notes');
});

test('a Windows drive ignores the case and the kind of separator, and other paths keep their case', () => {
  assert.equal(folderOf(['d:/CODE/Airk/'], FOLDERS), 'airk');
  assert.equal(folderOf(['/home/Pat/notes'], FOLDERS), null);
});

test('a folder whose name only starts the same, or that lies above every approved folder, is none', () => {
  assert.equal(folderOf(['D:\\code\\airk-feedback'], FOLDERS), 'code');
  assert.equal(folderOf(['D:\\codex'], FOLDERS), null);
  assert.equal(folderOf(['D:\\'], FOLDERS), null);
  assert.equal(folderOf([], FOLDERS), null);
  assert.equal(folderOf(['D:\\code'], []), null);
  assert.equal(folderOf(['D:\\code'], [{ id: 'empty', path: '' }]), null);
});

test('the first open folder that has an approved folder decides', () => {
  assert.equal(folderOf(['E:\\elsewhere', '/home/pat/notes', 'D:\\code\\airk'], FOLDERS), 'notes');
});
