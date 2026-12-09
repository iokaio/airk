// SPDX-License-Identifier: Apache-2.0
const assert = require('node:assert/strict');
const test = require('node:test');
const {mkdir, mkdtemp, readFile, rm, writeFile} = require('node:fs/promises');
const {tmpdir} = require('node:os');
const {join} = require('node:path');
const {assertCleanFrame, seedRuntimeArguments} = require('./capture-vscode.cjs');

test('the editor screenshot guard rejects a toast and an Extension Development Host', () => {
    const title = 'payout - Visual Studio Code';
    assert.doesNotThrow(() => assertCleanFrame({title,toasts:0}, 'Payout Workbench'));
    assert.throws(() => assertCleanFrame({title,toasts:1}, 'Payout Workbench'), /notification toast.*Capture refused/);
    assert.throws(() => assertCleanFrame({title:'[Extension Development Host] payout',toasts:0}, ''),
        /Extension Development Host.*Capture refused/);
    assert.throws(() => assertCleanFrame(undefined, ''), /Could not inspect/);
});

test('runtime arguments are seeded as valid JSON under the private editor home', async t => {
    const directory = await mkdtemp(join(tmpdir(), 'airk-release-editor-'));
    t.after(() => rm(directory, {recursive:true,force:true}));
    const app = join(directory, 'app');
    await mkdir(join(app, 'out'), {recursive:true});
    await writeFile(join(app, 'product.json'), JSON.stringify({dataFolderName:'.vscode'}));
    const editor = {directory, input:{editorCli:join(app, 'out', 'cli.js')}};
    await seedRuntimeArguments(editor);
    assert.deepEqual(JSON.parse(await readFile(join(directory,'home','.vscode','argv.json'),'utf8')), {});
    await assert.rejects(seedRuntimeArguments(editor), {code:'EEXIST'});
});
