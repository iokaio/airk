// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { build } from 'esbuild';
import { browserSkip, browserHarness } from '../../ui/test/browserHarness.mjs';
import { person } from './person.mjs';

test('Workbench shows the two effective settings and opens local scoring without acquiring a model', { skip: browserSkip, timeout: 60_000 }, async () => {
  const browser = await browserHarness();
  try {
    const user = person(browser);
    const root = fileURLToPath(new URL('../', import.meta.url));
    const stubs = {
      './session': 'export const currentSession=()=>window.fixtureSession;export const onSessionChange=()=>()=>{};',
      './api': 'export const observeBrowserScoring=async()=>{window.calls.push("status");return structuredClone(window.fixtureStatus);};',
      './workbenchSearch': 'export const withOutlines=pages=>pages;export const browserWorkbenchSearch=()=>({search:async query=>({query,citations:[],native:[],notices:[],missing:[],coverage:[{indexId:"idx_fixture",name:"Fixture",kind:"Scope",state:"complete",reasons:[]}],partial:false})});',
      './WorkbenchExportControls': 'export const WorkbenchExportControls=()=>null;',
    };
    const bundle = await build({
      absWorkingDir: root, bundle: true, write: false, format: 'iife', platform: 'browser',
      jsx: 'automatic', jsxImportSource: 'preact',
      stdin: {
        contents: `import {h,render} from 'preact';
import {BrowserSearch} from './src/BrowserSearch';
render(h(BrowserSearch,{
  project:{id:'prj_fixture',name:'Fixture',namespace:'13'.repeat(16),revision:1,state:'catalogued',truncated:false,
    members:[{id:'idx_fixture',name:'Fixture',state:'catalogued',roots:[{id:'src_fixture',path:'C:\\\\Fixture',missing:false}]}]},
  chatItems:[],updateChatItem(){},onIndexFolder(){},onChatContext(){return true;},
}),document.getElementById('root'));`,
        resolveDir: root, sourcefile: 'workbench-scoring-fixture.tsx',
      },
      plugins: [{ name: 'owner-status-fixture', setup(plugin) {
        plugin.onResolve({ filter: /./ }, args => (
          args.importer.endsWith('BrowserSearch.tsx') && Object.hasOwn(stubs, args.path) ? { path: args.path, namespace: 'status-fixture' } : null));
        plugin.onLoad({ filter: /.*/, namespace: 'status-fixture' }, args => ({ contents: stubs[args.path] }));
      } }],
    });
    const { status: scoring } = JSON.parse(readFileSync(new URL('../../../fixtures/split/i3/cpu-scoring.json', import.meta.url), 'utf8'));
    const status = { kind: 'ok', envelope: { result: { scoring } } };
    await browser.evaluate('document.body.innerHTML=' + JSON.stringify('<main id="root"></main>') + ';window.calls=[];window.fixtureSession={};window.fixtureStatus=' + JSON.stringify(status) + ';');
    await browser.evaluate(bundle.outputFiles[0].text);
    const searchBox = `document.querySelector('input[type="search"]')`;
    await user.type(searchBox, 'bounded lookup');
    await user.key('Enter');
    const details = `document.querySelector('main details')`;
    await user.see(`${details} && window.calls.length === 1`);
    await user.open(details);
    await user.see(`${details}.innerText.includes('Built-in model Alibaba-NLP/gte-reranker-modernbert-base')`);
    const body = await browser.evaluate(`${details}.innerText`);
    assert.match(body, /Built-in model Alibaba-NLP\/gte-reranker-modernbert-base/);
    assert.doesNotMatch(body, /Revision f7481e6055501a30fb19d090657df9ec1f79ab2c/);
    assert.match(body, /Verified: matches this build's fingerprints/);
    assert.match(body, /CPU scorer Ready/);
    assert.match(body, /Search reranking off \(default on\)/);
    assert.match(body, /Screen context selection on \(default on\)/);
    assert.match(body, /Reranking results may vary with the query, indexed content, and scoring model/);
    assert.deepEqual(await browser.evaluate('window.calls'), ['status']);
    assert.equal(await browser.evaluate("[...document.querySelectorAll('button')].some(b=>/download model|import model|remove model/i.test(b.textContent))"), false);
  } finally {
    await browser.close();
  }
});