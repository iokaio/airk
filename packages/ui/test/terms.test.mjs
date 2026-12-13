// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { oldNames, report } from './oldNames.mjs';

const { build } = createRequire(new URL('../../vscode/package.json', import.meta.url))('esbuild');
const bundle = await build({ entryPoints: [fileURLToPath(new URL('../src/terms.ts', import.meta.url))],
  bundle: true, write: false, format: 'esm', platform: 'node' });
const { TERMS, folderAdded, searchableIn } = await import('data:text/javascript;base64,'
  + Buffer.from(bundle.outputFiles[0].contents).toString('base64'));

test('the shared terms are the words the owner approved', () => {
  assert.deepEqual({ ...TERMS }, {
    project: 'Project',
    projects: 'Projects',
    createProject: 'Create a project',
    switchProject: 'Switch project',
    unnamedProject: 'Unnamed project',
    allProjectFolders: 'All folders in this project',
    folderDefaults: 'Folder defaults',
    windowFolders: "This window's folders",
    windowFoldersChanged: "This window's folders changed. Choose them again.",
    notInProject: 'Not in a project',
    addFolder: 'Add a folder',
    makeSearchable: 'Make this folder searchable',
    openInWorkbench: 'Open in Workbench',
    followProgress: 'Follow progress',
    noProjects: 'No projects yet. A project is created when you add a folder.',
    noSearchableFolder: 'This project has no searchable folder yet. Add a folder, then wait for text indexing to finish.',
  });
  assert.equal(folderAdded('Field Notes', 'Field Notes 2'),
    'Field Notes was added to the project “Field Notes 2”. You can search it in the Workbench once text indexing finishes; meaning-based search improves when vectors finish.');
  assert.equal(searchableIn(['Docs', 'Source']), 'Searchable in: Docs, Source');
  assert.equal(searchableIn([]), 'Not in a project');
  assert.deepEqual(oldNames([...Object.values(TERMS), folderAdded('a', 'b'), searchableIn(['a'])].join('\n')), []);
});

test('the old names are found in any case, number and spacing, and other words are left alone', () => {
  for (const [text, name] of [
    ['Index sets', 'index set'],
    ['Create an INDEX  SET', 'index set'],
    ['Project spaces', 'project space'],
    ['Workspace switching', 'workspace switching'],
    ['Unnamed workspace', 'unnamed workspace'],
    ['Switch workspace', 'switch workspace'],
    ['Select a workspace', 'select a workspace'],
    ['Search scope out of date', 'search scope'],
    ['Read scope', 'read scope'],
    ['Workspaces', 'workspaces'],
  ]) assert.deepEqual(oldNames(text).map(found => found.name), [name], text);
  for (const text of ['Projects', 'Choose a workspace folder', 'Manage Workspace Trust', 'index_set_ids',
    'The index settings changed', 'Workbench', 'Reset the index']) {
    assert.deepEqual(oldNames(text), [], text);
  }
  assert.deepEqual(report([['One', 'Index sets\nProjects'], ['Two', 'Index sets']]), ['"index set" in "Index sets" — One, Two']);
});
