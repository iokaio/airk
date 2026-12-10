// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import test from 'node:test';
import { indexes, packet, project } from '../../../ui/test/fixtures/workbenchSearch.mjs';
import { createRequire } from 'node:module';
import { browserAvailable, browserHarness } from '../../../ui/test/browserHarness.mjs';

const require = createRequire(import.meta.url);
const { workbenchHtml } = require('../../out/workbench/webview.js');
const { managementHtml } = require('../../out/management/webview.js');
const { initialState } = require('../../out/workbench/model.js');
const { WindowProjectTree } = require('../../out/workbench/evidencePanel.js');

test('management Jobs and Service render a retained exit even without a PID',
  { skip: browserAvailable ? false : 'Chromium is required for editor DOM qualification.' }, async () => {
    const browser = await browserHarness();
    try {
      const tag = '<script nonce="fixture">';
      const html = managementHtml('fixture').replace(tag, tag + 'window.acquireVsCodeApi=()=>({postMessage(){}});');
      const { frameTree } = await browser.call('Page.getFrameTree');
      await browser.call('Page.setDocumentContent', { frameId: frameTree.frame.id, html });
      const previous = { instance: '11'.repeat(16), last_log_unix_ms: 42 };
      const present = (screen, operation, result) => browser.evaluate(
        'window.dispatchEvent(new MessageEvent("message",{data:' + JSON.stringify({
          type: 'state', state: {
            screen, busy: false, ready: { trusted: true, nativeEnabled: true, service: 'ready' },
            workspaceChoices: [], workspaceFolders: [],
            observations: [{ id: 'fixture', operation, ok: true, output: { ok: true, result },
              signals: { readiness: [], coverage: [], continuation: [] } }],
          },
        }) + '})); true');
      const shown = 'document.querySelector("#controls [role=status]")?.textContent';
      const notice = 'Previous instance ended without a record. Instance ' + previous.instance + ', PID unavailable.';
      await present('jobs', 'logs.recent', { page: { records: [{ kind: 'previous_instance_ended_without_record', previous_exit: previous }] } });
      await browser.observed(shown + '?.startsWith(' + JSON.stringify(notice) + ')');
      await present('jobs', 'logs.project_recent', { page: { project: 'ab'.repeat(32), records: [] } });
      await browser.observed('!document.querySelector("#controls [role=status]")');
      await present('service', 'service.health', { observation: { previous_exit: previous } });
      await browser.observed(shown + '?.startsWith(' + JSON.stringify(notice) + ')');
    } finally {
      await browser.close();
    }
  });

test('Management queues an ordinary index job from a registered project card',
  { skip: !browserAvailable }, async () => {
    const browser = await browserHarness();
    try {
      const tag = '<script nonce="fixture">';
      const html = managementHtml('fixture').replace(tag,
        tag + 'window.posts=[];window.acquireVsCodeApi=()=>({postMessage(message){window.posts.push(message);}});');
      const { frameTree } = await browser.call('Page.getFrameTree');
      await browser.call('Page.setDocumentContent', { frameId: frameTree.frame.id, html });
      const binding = 'ab'.repeat(32);
      const state = { screen: 'indexes', busy: false, ready: { trusted: true, nativeEnabled: true, service: 'ready' },
        workspaceChoices: [], workspaceFolders: [],
        observations: [{ id: 'fixture', operation: 'indexes.list', ok: true,
          output: { result: { page: { projects: [{ registration: { binding, collection: 'local', root: '/fixture' } }] } } },
          signals: { readiness: [], coverage: [], continuation: [] } }],
      };
      await browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:' + JSON.stringify({type: 'state', state}) + '})); true');
      const control = "[...document.querySelectorAll('#controls button')].find(button => button.textContent === 'Queue reindex')";
      await browser.observed(control);
      assert.deepEqual(await browser.evaluate("posts.filter(post => post.operation === 'jobs.enqueue')"), []);
      await browser.evaluate(control + '.click(); true');
      assert.deepEqual(await browser.evaluate("posts.filter(post => post.operation === 'jobs.enqueue')"),
        [{ type: 'native', operation: 'jobs.enqueue', body: { enqueue: { project: binding, kind: 'index' } } }]);
    } finally { await browser.close(); }
  });

async function loadShell(browser) {
  const tag = '<script nonce="fixture">';
  const html = workbenchHtml('fixture').replace(tag, tag+'window.acquireVsCodeApi=()=>({postMessage(){}});');
  const { frameTree } = await browser.call('Page.getFrameTree');
  await browser.call('Page.setDocumentContent',{frameId:frameTree.frame.id,html});
}

test('the VS Code breadcrumb and active project show the admitted display name once it arrives',
  { skip: !browserAvailable }, async () => {
    const browser = await browserHarness();
    try {
      await loadShell(browser);
      const initial = initialState();
      const tree = new WindowProjectTree({
        scope: () => ({ scope_identity: '01'.repeat(32), window_scope_selection: {
          namespace: '02'.repeat(16), expected_catalog_revision: 7, project_ids: [project], index_ids: [],
        } }),
        names: () => undefined,
        async projectName(id) { assert.equal(id, project); return 'Payout demo'; },
        transport: () => ({ async request() { throw Error('Fixture contains no index details'); }, close() {} }),
        changed() {},
      });
      const present = () => browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:' +
        JSON.stringify({type:'state',state:{...initial,tree:tree.forDisplay(initial)}}) + '})); true');
      const breadcrumb = 'document.querySelector(".wk-breadcrumb strong")?.textContent';
      await present();
      await browser.observed(breadcrumb + '===' + JSON.stringify(project));
      await tree.prepareOverview();
      await present();
      await browser.observed(breadcrumb + '==="Payout demo"');
      assert.equal(await browser.evaluate('document.querySelector(".wk-project-tree > strong").textContent'), 'Payout demo');
      assert.equal(tree.reviewProjects()[0].id, project);
      assert.equal(tree.reviewProjects()[0].name, 'Payout demo');
    } finally { await browser.close(); }
  });

test('the shipped editor shell visibly discloses the frozen turn, blocked previews and project cutoffs',
  { skip: browserAvailable ? false : 'Chromium is required for editor DOM qualification.' }, async () => {
    const browser = await browserHarness();
    try {
      await browser.call('Emulation.setDeviceMetricsOverride',{width:1680,height:1030,deviceScaleFactor:1,mobile:false});
      await loadShell(browser);
      const initial = initialState();
      const state = {...initial,tree:{binding:'fixture',label:'Project',nodes:[{id:'p',kind:'project',label:'Project',
        children:[{id:'i',kind:'index',label:'Manuscript',path:'fixture/root',status:'1 root',watchLabel:'Watch paused',coverage:'Search coverage · complete',readiness:'Readiness unavailable',children:[{id:'r',kind:'root',label:'source3',path:'fixture/root'}]}],status:'Partial · continuation unavailable',partial:true}]}};
      const present = async composer => browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:'+
        JSON.stringify({type:'state',state:{...state,composer}})+'})); true');
      const pending={id:'payments',kind:'index',label:'Payments spec',path:'/payments',search:{state:'unavailable',reasons:['unpublished','read_failed']}};
      const pendingTree={...state.tree,nodes:[{id:'p',kind:'project',label:'Project',children:[pending]}]};
      await browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:'+JSON.stringify({type:'state',state:{...initial,tree:pendingTree}})+'})); true');
      const row='document.querySelector(".wk-project-tree > .wk-named-root > summary")';
      await browser.observed(row+'?.querySelector(".wk-badge")?.textContent==="not published"');
      assert.ok(await browser.evaluate('(()=>{const row='+row+',name=row.querySelector("span[title]"),badge=row.querySelector(".wk-badge");return name.scrollWidth<=name.clientWidth+1 && name.getBoundingClientRect().right<=badge.getBoundingClientRect().left+1 && badge.getBoundingClientRect().right<=row.closest(".wk-rail").getBoundingClientRect().right;})()'), 'Payments spec and its full publication badge fit the rail');
      assert.ok(await browser.evaluate('(()=>{const name='+row+'.querySelector("span[title]"),word=new Range();word.setStart(name.firstChild,0);word.setEnd(name.firstChild,8);return word.getClientRects().length===1;})()'), 'Payments wraps at the space before spec');
      assert.ok(await browser.evaluate('(()=>{const text=new Range();text.selectNodeContents('+row+'.querySelector(".wk-badge"));return text.getClientRects().length===1;})()'), 'The publication badge occupies one line');
      await present(initial.composer);
      await browser.observed('document.querySelector(".wk-project-tree > details > summary")?.innerText.includes("continuation unavailable")');
      await browser.evaluate('document.querySelector(".wk-project-tree > details").open=true');
      const index='document.querySelector(".wk-project-tree .wk-named-root")';
      const name=index+'?.querySelector(":scope > summary > span[title]")';
      await browser.observed(name+'?.textContent==="Manuscript" && '+name+'.title.includes("Watch paused")');
      await browser.evaluate(index+'.open=true');
      await browser.observed(index+'.querySelector(":scope > .wk-tree-status")?.textContent.replaceAll("\\u2009"," ")==="1 root · Paused · Cov✓ · Ready?"');
      const width = await browser.evaluate('(()=>{const row='+index+'.querySelector(":scope > .wk-tree-status");return {needed:row.scrollWidth,available:row.clientWidth};})()');
      assert.ok(width.needed<=width.available+1,'Expanded root status width '+JSON.stringify(width));
      assert.equal(await browser.evaluate(index+'.querySelector(":scope > .wk-named-root > summary > span[title]").textContent'),'Manuscript');
      assert.equal(await browser.evaluate(index+'.querySelectorAll(":scope > .wk-tree-action").length'),3);
      const request = {packet_id:'fixture-packet',packet_sha256:'0'.repeat(64),destination:'Reviewed destination',prompt:'Review the contract',
        skill:{name:'Reviewed skill',text:'Cite the contract.'},history:[{role:'user',text:'Previously curated message'}],
        attachment_utf8:'',attachment_budget_bytes:4096,context_enabled:true};
      await present({...initial.composer,preview:{request,receipt:{included_item_ids:[],
        omissions:[{item_id:'source1',reason:'secret_redaction',secret_rule:'private_key_marker'}]}}});
      const visible = 'document.body.innerText';
      for(const text of ['Reviewed destination','Reviewed skill','Previously curated message','Sensitive content redacted · private key marker']){
        await browser.observed(visible+'.includes('+JSON.stringify(text)+')');
      }
      await present({...initial.composer,preview:{blocked:{reason:'oversized_pins',requiredBytes:4200,budget:4096,pinIds:['source1']},
        receipt:{omissions:[]}}});
      await browser.observed('[...document.querySelectorAll("[role=alert]")].some(el=>el.getClientRects().length && el.innerText.includes("oversized pins") && el.innerText.includes("4200"))');
      assert.ok(await browser.evaluate('document.getElementById("send").disabled'));
      await present({...initial.composer,previewError:'The native preview was refused.'});
      await browser.observed('[...document.querySelectorAll("[role=alert]")].some(el=>el.getClientRects().length && el.innerText.includes("The native preview was refused."))');
      assert.ok(await browser.evaluate('document.getElementById("send").disabled'));
    } finally { await browser.close(); }
  });

test('shipped editor cards follow native scores across indexes and restore ordinary order from the same read',
  { skip: browserAvailable ? false : 'Chromium is required for editor DOM qualification.' }, async () => {
    const browser = await browserHarness();
    try {
      await loadShell(browser);
      const state = initialState();
      const row = (id, name, indexId) => ({
        id, name, indexId, indexName:indexId, relative:name+'.rs', role:'Evidence', sourceState:'current', coverage:'complete',
        text:'Full '+name, startLine:1, endLine:1, origin:{index_id:indexId,source_relative_path:name+'.rs'},
      });
      const results = [row('a','Alpha','first'),row('b','Beta','second'),row('c','Gamma','first')];
      const scored = {state:'scored',availability:'verified',profile_sha256:'09'.repeat(32),ordinary_count:3,eligible_count:3,
        scored:[{ordinary_rank:2,score:0.9,scored_passage_tokens:30},{ordinary_rank:1,score:0.6}]};
      for (const [generation, ids, expected] of [[1, undefined, ['Beta','Alpha','Gamma']], [2,['c','a'],['Gamma','Alpha','Beta']]]) {
        const searchRead = {request:{arguments:{query:'combined'}}, response:{structuredContent:{members:[{index_id:'first'},{index_id:'second'}],
          ranking:['a','b','c'],cursor:'retained'},_meta:{'airk.workbench.search-scoring/1':scored}}};
        const next = {...state,generation,initialized:true,query:'combined',results,codeScoring:scored,scoredCodeIds:ids,searchRead};
        await browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:'+JSON.stringify({type:'state',state:next})+'})); true');
        await browser.observed('document.querySelectorAll(".wb-results .wk-result-title").length === 3');
        const titles = () => browser.evaluate('[...document.querySelectorAll(".wb-results .wk-result-title")].map(el=>el.textContent)');
        assert.deepEqual(await titles(), expected);
        assert.match(await browser.evaluate('document.querySelector(".wb-results .wk-score").textContent'), /0[.]90.*ordinary rank 2.*30 tokens/);
        assert.equal(await browser.evaluate('document.getElementById("codeOrder").hidden'),false);
        await browser.evaluate('document.getElementById("codeOrder").click()');
        assert.deepEqual(await titles(), ['Alpha','Beta','Gamma']);
        assert.equal(await browser.evaluate('document.querySelectorAll(".wb-results .wk-score").length'),0);
        await browser.evaluate('document.getElementById("codeOrder").click()');
        assert.deepEqual(await titles(), expected);
        const secondary = await browser.evaluate('document.querySelector("#results article p.meta").textContent');
        assert.match(secondary,/ordinary rank 2.*30 tokens/);
        assert.deepEqual(await browser.evaluate('JSON.parse(document.querySelector("#searchReceipt pre").textContent)'),searchRead);
      }
    } finally { await browser.close(); }
  });

test('editor keeps first-use and covering-test locations from both selected indexes', () => {
  const {projectSearch} = require('../../out/workbench/model.js');
  const source = packet('find_code', indexes.slice(0,2));
  const before = structuredClone(source);
  const view = projectSearch(source, indexes.slice(0,2), []);
  assert.deepEqual(view.results.map(row=>[row.indexName,row.relative,row.role]), [
    ['Exporter','src/csv.rs',source.members[0].result.structuredContent.results[0].role],
    ['Exporter','src/csv.rs','First use'], ['Exporter','checks/test_csv_export.py','Covering test'],
    ['Importer','tests/payout.rs',source.members[1].result.structuredContent.results[0].role],
  ]);
  assert.deepEqual(view.results.map(row=>row.origin.project_ids), [[project],[project],[project],[project]]);
  assert.equal(view.results[1].startLine,88);
  assert.equal(view.results[2].origin.publication.token,indexes[0].publication.token);
  assert.deepEqual(source,before);
  const crossed = structuredClone(source);
  crossed.agent_evidence.members[0].locations[1].result_pointer = '/members/1/result/structuredContent/results/0/first_uses/0';
  const partial = projectSearch(crossed,indexes.slice(0,2),[]);
  assert.equal(partial.partial,true);
  assert.equal(partial.coverage[0].coverage,'partial');
  assert.ok(partial.coverage[0].reasons.includes('unverified citation'));
  assert.equal(partial.coverage[1].coverage,'complete');
  assert.equal(partial.results.length,3);
});
