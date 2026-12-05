// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { build } from 'esbuild';
import { browserAvailable, browserHarness } from '../../ui/test/browserHarness.mjs';

test('Workbench shows the two effective settings and opens local scoring without acquiring a model', { skip: !browserAvailable }, async () => {
  const browser = await browserHarness();
  try {
    const root = fileURLToPath(new URL('../', import.meta.url));
    const stubs = {
      './session': 'export const currentSession=()=>window.fixtureSession;export const onSessionChange=()=>()=>{};',
      './api': 'export const observeBrowserScoring=async()=>{window.calls.push("status");return structuredClone(window.fixtureStatus);};',
      './workbenchSearch': 'export const browseWorkbenchFolders=()=>{};export const browserWorkbenchSearch=()=>({search:async query=>({query,citations:[],native:[],notices:[],missing:[],coverage:[],partial:false})});',
      './folderPicker': 'export const FolderPicker=()=>null;',
      './WorkbenchRecordTransfer': 'export const WorkbenchRecordTransfer=()=>null;',
    };
    const bundle = await build({
      absWorkingDir: root, bundle: true, write: false, format: 'iife', platform: 'browser',
      jsx: 'automatic', jsxImportSource: 'preact',
      stdin: {
        contents: "import {h,render} from 'preact';import {WorkbenchSearchScreen} from './src/WorkbenchSearchScreen';render(h(WorkbenchSearchScreen,{project:{id:'prj_fixture',members:[]},onIndexFolder(){},onIndexLibrary(){}}),document.getElementById('root'));",
        resolveDir: root, sourcefile: 'workbench-scoring-fixture.tsx',
      },
      plugins: [{ name: 'owner-status-fixture', setup(plugin) {
        plugin.onResolve({ filter: /./ }, args => (
          args.importer.endsWith('WorkbenchSearchScreen.tsx') && Object.hasOwn(stubs,args.path) ? { path: args.path, namespace: 'status-fixture' } : null));
        plugin.onLoad({ filter: /.*/, namespace: 'status-fixture' }, args => ({ contents: stubs[args.path] }));
      } }],
    });
    const status = { kind: 'ok', envelope: { result: { scoring: {
      schema: 'airk.workbench.scoring-status/2', search_enabled: true, screen_context_enabled: false,
      configuration_revision: 'absent', target: 'x86_64-pc-windows-msvc', ordinary_retrieval: true,
      model: 'Alibaba-NLP/gte-reranker-modernbert-base', model_revision: 'f7481e6055501a30fb19d090657df9ec1f79ab2c',
      catalog_sha256: 'c'.repeat(64), verification: 'verified', active_route: { vendor: 'nvidia', backend: 'cuda', availability: 'verified' },
    } } } };
    await browser.evaluate('document.body.innerHTML=' + JSON.stringify('<div id="root"></div>') + ';window.calls=[];window.fixtureSession={};window.fixtureStatus=' + JSON.stringify(status) + ';');
    await browser.evaluate(bundle.outputFiles[0].text);
    await browser.evaluate("(()=>{const input=document.querySelector('#wb-query');input.value='bounded lookup';input.dispatchEvent(new Event('input',{bubbles:true}));})()");
    await browser.evaluate("document.querySelector('form button[type=submit]').click()");
    await browser.observed("document.querySelector('.wk-scoring-status details')");
    await browser.evaluate("document.querySelector('.wk-scoring-status summary').click()");
    const body = await browser.evaluate("document.querySelector('.wk-scoring-status details').innerText");
    assert.match(body, /Built-in model Alibaba-NLP\/gte-reranker-modernbert-base/);
    assert.match(body, /Revision f7481e6055501a30fb19d090657df9ec1f79ab2c/);
    assert.match(body, /Verified: matches this build's fingerprints/);
    assert.match(body, /Active route NVIDIA CUDA · shape helpers on CPU/);
    assert.match(body, /Search reranking on \(default on\)/);
    assert.match(body, /Screen context selection off \(default on\)/);
    assert.match(body, /Reranking results may vary with the query, indexed content, and scoring model/);
    assert.deepEqual(await browser.evaluate('window.calls'), ['status']);
    assert.equal(await browser.evaluate("[...document.querySelectorAll('button')].some(b=>/download|import model|remove model/i.test(b.textContent))"), false);
  } finally {
    await browser.close();
  }
});
