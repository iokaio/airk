// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { build } from 'esbuild';
import { browserAvailable, browserHarness } from '../../ui/test/browserHarness.mjs';

test('Workbench shows the exact scoring offer, Cancel sends no mutation, and Download reaches verified readiness', { skip: !browserAvailable }, async () => {
  const browser = await browserHarness();
  try {
    const root = fileURLToPath(new URL('../', import.meta.url));
    const stubs = {
      './session': 'export const currentSession=()=>window.fixtureSession;export const onSessionChange=()=>()=>{};',
      './api': `export const observeBrowserScoring=async()=>{window.calls.push("status");return structuredClone(window.fixtureStatus);};
        export const callProject=async(project,op,body)=>{
          window.calls.push({project,op,body});
          const data=window.fixtureStatus.envelope.result.scoring;
          if(op==="workbench.scoring.review")return {kind:"ok",envelope:{result:data.download}};
          data.search_enabled=true;data.acquisition={phase:"running",source:"hugging_face"};
          return {kind:"ok",envelope:{result:{status:"scoring_started"}}};
        };`,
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
      schema: 'airk.workbench.scoring-status/1', search_enabled: false,
      download: { profile_id: 'catalog-cuda-test', model: 'Qwen3-Reranker-0.6B', bytes: 819267237, adapter: 'Fixture GPU', backend: 'cuda' },
    } } } };
    await browser.evaluate('document.body.innerHTML=' + JSON.stringify('<div id="root"></div>') + ';window.calls=[];window.fixtureSession={};window.fixtureStatus=' + JSON.stringify(status) + ';');
    await browser.evaluate(bundle.outputFiles[0].text);
    await browser.evaluate("(()=>{const input=document.querySelector('#wb-query');input.value='bounded lookup';input.dispatchEvent(new Event('input',{bubbles:true}));})()");
    await browser.evaluate("document.querySelector('form button[type=submit]').click()");
    await browser.observed("document.body.textContent.includes('Improve ranking with local scoring')");
    await browser.evaluate("[...document.querySelectorAll('button')].find(button=>button.textContent==='Improve ranking with local scoring').click()");
    await browser.observed("document.querySelector('section[aria-label^=Review]').textContent.includes('Fixture GPU')");
    const warning = await browser.evaluate("document.querySelector('section[aria-label^=Review]').textContent");
    assert.ok(warning.includes('819,267,237 bytes') && warning.includes('Optional local scoring may use your GPU.'));
    assert.ok(warning.includes('Reranking results may vary with the query, indexed content, and scoring model.'));
    await browser.evaluate("[...document.querySelectorAll('button')].find(button=>button.textContent==='Cancel').click()");
    assert.equal(await browser.evaluate("document.querySelector('section[aria-label^=Review]')===null"), true);
    assert.deepEqual(await browser.evaluate('window.calls'), [
      'status', { project: 'prj_fixture', op: 'workbench.scoring.review', body: {} },
    ]);
    await browser.evaluate("[...document.querySelectorAll('button')].find(button=>button.textContent==='Local scoring is off').click()");
    await browser.observed("document.querySelector('section[aria-label^=Review]')");
    await browser.evaluate("[...document.querySelectorAll('button')].find(button=>button.textContent==='Download').click()");
    await browser.observed("document.body.textContent.includes('Downloading local scoring')");
    assert.deepEqual(await browser.evaluate("window.calls.filter(call=>call.op==='workbench.scoring.download')"), [
      { project: 'prj_fixture', op: 'workbench.scoring.download', body: { profile_id: 'catalog-cuda-test', confirmed: true } },
    ]);
    await browser.evaluate(`Object.assign(window.fixtureStatus.envelope.result.scoring, {
      acquisition: {phase: 'ready', source: 'hugging_face'},
      routes: [{vendor: 'nvidia', backend: 'cuda', availability: 'verified'}],
    })`);
    await browser.observed("document.body.textContent.includes(\"Verified · Matches this build's pinned fingerprints\")");
  } finally {
    await browser.close();
  }
});
