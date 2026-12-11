// SPDX-License-Identifier: Apache-2.0
// Real Preact browser callbacks over explicitly synthetic I3 responses.
import assert from 'node:assert/strict';
import {before,after,test} from 'node:test';
import {build} from 'esbuild';
import {fileURLToPath} from 'node:url';
import {browserAvailable,browserHarness} from '../../ui/test/browserHarness.mjs';
const root=fileURLToPath(new URL('../',import.meta.url));let browser;
// Match the session owner subscription semantics.
const fixtureSession='export const currentSession=()=>window.session;export const onSessionChange=listener=>{window.sessionListeners.add(listener);return()=>window.sessionListeners.delete(listener);};';
const searchBundle=()=>build({absWorkingDir:root,stdin:{contents:"import {h,render} from 'preact';import {Search} from './src/SearchScreen';render(h(Search,{}),document.getElementById('root'));",resolveDir:root,sourcefile:'guided-search-browser.tsx'},bundle:true,write:false,format:'iife',platform:'browser',jsx:'automatic',jsxImportSource:'preact',plugins:[{name:'synthetic-i3',setup(plugin){plugin.onResolve({filter:/^\.\/api$/},()=>({path:'api',namespace:'search-fixture'}));plugin.onLoad({filter:/.*/,namespace:'search-fixture'},()=>({contents:'export const call=(...args)=>window.testRun(...args);export const isUnknownOutcome=()=>false;export const preparationAdmissionRefused=()=>false;export const preparationOf=()=>null;export const reviewOf=()=>null;'}));plugin.onResolve({filter:/^\.\/session$/},()=>({path:'session',namespace:'search-session'}));plugin.onLoad({filter:/.*/,namespace:'search-session'},()=>({contents:fixtureSession}));}}]});
before(async()=>{if(browserAvailable)browser=await browserHarness();});
after(async t=>{try{await browser?.close();}finally{t.diagnostic(JSON.stringify({browser_ownership:browser?.observation}));}});
test('browser guided Search chooses names without IDs, sends typed search options and retains cited output and copies exact complete native bytes',{skip:browserAvailable?false:'Chromium unavailable.'},async t=>{
 let stage='prepare-browser-fixture';
 try {
 const ns='12'.repeat(16),index='idx_'+'23'.repeat(16),project='prj_'+'34'.repeat(16),source='src_'+'45'.repeat(16);
 const pages={indexes:[{kind:'index',value:{id:index,name:'日本語 library',source_import:'complete',tombstone:false}}],projects:[{kind:'project',value:{id:project,name:'Application sources'}}],memberships:[{kind:'membership',value:{project_id:project,index_id:index,scope:[{source_root_id:source}]}}]};
 const raw={status:'tool_result',result:{content:[{type:'text',text:JSON.stringify({hits:[{text:'Untrusted <img src=x onerror="window.untrusted=true">',citation:{path:'api/é-日本語.rs',start_line:7,end_line:9,content_hash:'56'.repeat(32)}}],scope_observation:{selection:{owner:'admin',scope_identity:'67'.repeat(32),catalog_revision:7},members:[{index_id:index}]},truncated:true,warnings:['bounded source evidence'],source_verification:{status:'not_checked'},future_native:{kept:['every','field']}})}]}};
 await browser.evaluate(`document.body.innerHTML='<div id="root"></div>';window.calls=[];window.sessionListeners=new Set();window.session={owner:'fixture'};window.pages=${JSON.stringify(pages)};window.nativeResult=${JSON.stringify(raw)};window.reads=[];window.testRun=async(operation,request)=>{window.calls.push({operation,request});let result;if(operation==='catalog.page')result={page:{namespace:'${ns}',revision:7,items:window.pages[request.catalog_page.request.kind],continuation:null}};else if(operation==='search.select_scope')result={status:'admin_scope_granted',catalog_revision:7,scope_identity:'${'67'.repeat(32)}'};else if(operation==='service.resources')result={status:'resources',configuration_error:false,observation:{configuration:{query_concurrency:2}}};else if(operation==='search.call'){window.reads.push(request);result=window.nativeResult;}return {kind:'ok',status:200,envelope:{schema:'airk-admin/1',ok:true,result}};};Object.defineProperty(navigator,'clipboard',{configurable:true,value:{writeText:async text=>{window.copied=text;}}});`);
 stage='compile-search';
 const bundle=await searchBundle();
 stage='mount-search';
 await browser.evaluate(bundle.outputFiles[0].text);
 stage='catalog-observation';
 await browser.observed(`document.body.textContent.includes('Application sources')`);
 assert.equal(await browser.evaluate(`document.querySelector('input[placeholder="idx_…"]')!==null`),false);
 const modes=await browser.evaluate("Array.from(document.querySelectorAll('form select option')).filter(option=>option.closest('label').textContent.startsWith('Retrieval mode')).map(option=>[option.value,option.textContent])");
 assert.deepEqual(modes,[['lexical','Text'],['hybrid','Hybrid'],['vector','Semantic'],['','Use default']]);
 assert.equal(await browser.evaluate("document.querySelector('form').textContent.includes('Gather cited context')"),false);
 stage='named-selection';
 await browser.evaluate(`(()=>{const label=[...document.querySelectorAll('label')].find(node=>node.textContent==='Application sources');label.querySelector('input').click();})()`);
 await browser.observed(`!([...document.querySelectorAll('button')].find(node=>node.textContent==='Use selected sources').disabled)`);
 await browser.evaluate(`[...document.querySelectorAll('button')].find(node=>node.textContent==='Use selected sources').click()`);
 await browser.observed(`document.body.textContent.includes('Applied scope: Application sources')`);
 await browser.evaluate(`(()=>{const input=[...document.querySelectorAll('label')].find(node=>node.textContent.startsWith('Query')).querySelector('input');input.value='owner cancellation';input.dispatchEvent(new Event('input',{bubbles:true}));for(const [label,value] of [['Results per folder','2'],['Saved source checks','require'],['Files to check','3']]){const field=[...document.querySelectorAll('label')].find(node=>node.textContent.trim().startsWith(label)).querySelector('input,select');field.value=value;field.dispatchEvent(new Event(field.tagName==='SELECT'?'change':'input',{bubbles:true}));}})()`);
 await browser.observed(`!document.querySelector('form button[type="submit"]').disabled`);
 stage='submit-native-search';
 await browser.evaluate(`document.querySelector('form').dispatchEvent(new Event('submit',{bubbles:true,cancelable:true}))`);
 await browser.observed(`document.body.textContent.includes('api/é-日本語.rs')`);
 assert.equal(await browser.evaluate(`document.querySelector('[aria-label="Search results"] h3')?.textContent`),'Indexed evidence','synthetic lexical packet must pass scope admission, not merely appear in raw JSON');
 assert.equal(await browser.evaluate('window.untrusted'),undefined);
 const reads=await browser.evaluate('window.reads');assert.equal(reads.length,1);assert.deepEqual(reads[0].tools_call.arguments,{limit_per_index:2,verification:'require',verification_max_sources:3,query:'owner cancellation',mode:'lexical',limit:10});
 const selection=await browser.evaluate(`window.calls.find(call=>call.operation==='search.select_scope').request`);assert.deepEqual(selection,{admin_scope_grant:{selection:{namespace:ns,expected_catalog_revision:7,index_ids:[index],project_ids:[project]}}});
 assert.ok(await browser.evaluate(`document.querySelector('[aria-label="Search results"]').innerText.includes('Some results or folders are missing')`));
 assert.equal(await browser.evaluate(`document.querySelector('form').querySelector('textarea') !== null`), false);
 assert.equal(await browser.evaluate(`document.querySelector('[aria-label="Search results"] .airk-technical-details').open`), false);
 await browser.evaluate(`document.querySelector('[aria-label="Search results"] .airk-technical-details summary').click()`);
 await browser.evaluate(`[...document.querySelectorAll('button')].find(node=>node.textContent==='Copy complete JSON').click()`);await browser.observed('window.copied!==undefined');assert.deepEqual(JSON.parse(await browser.evaluate('window.copied')),raw);
 await browser.evaluate(`[...document.querySelectorAll('button')].find(node=>node.textContent==='Copy complete Markdown').click()`);await browser.observed(`window.copied.startsWith('# AIRK indexed evidence')`);assert.ok((await browser.evaluate('window.copied')).includes(JSON.stringify(raw,null,2)));
 await browser.evaluate(`(() => {
   const run = window.testRun;
   window.testRun = async (...args) => {
     if (args[0] === 'search.call') await new Promise(resolve => { window.releaseSearch = resolve; });
     return run(...args);
   };
   const query = document.querySelector('form input');
   query.value = 'next question';
   query.dispatchEvent(new Event('input', { bubbles: true }));
 })()`);
 await browser.evaluate(`document.querySelector('form').requestSubmit()`);
 await browser.observed(`document.body.innerText.includes('Showing the previous result while the search runs.') &&
   document.querySelector('[aria-label="Search results"]').innerText.includes('owner cancellation')`);
 await browser.evaluate('window.releaseSearch()');
 await browser.observed(`document.querySelector('[aria-label="Search results"]').innerText.includes('next question')`);
 } catch(error) { t.diagnostic(JSON.stringify({stage,browser_ownership:browser?.observation}));throw error; }
});

test('Admin Search keeps member provenance and refusals in both orders and on scoring fallback', { skip: !browserAvailable }, async () => {
  const namespace = '12'.repeat(16), project = 'prj_' + '34'.repeat(16), rootId = 'src_' + '45'.repeat(16);
  const ids = ['23', '24', '25'].map(id => 'idx_' + id.repeat(16));
  const selection = { owner: 'admin', scope_identity: '67'.repeat(32), catalog_revision: 7 };
  const pages = {
    indexes: ids.map((id, i) => ({ kind: 'index', value: { id, name: ['Primary library', 'Failed library', 'Unqueried library'][i], tombstone: false } })),
    projects: [{ kind: 'project', value: { id: project, name: 'Scoring sources' } }],
    memberships: ids.map(index_id => ({ kind: 'membership', value: { project_id: project, index_id, scope: [{ source_root_id: rootId }] } })),
  };
  const publication = { token: 'airk-r1:' + namespace + ':7:' + '41'.repeat(32), collection: 'primary', generation: 7 };
  const checkedAt = 1796659200000;
  const matchedHash = '42'.repeat(32);
  const sourceVerification = {
    schema: 'airk.saved-source-verification/1', method: 'sha256-full-saved-source/1',
    status: 'verified', requirements_satisfied: true, inventory_complete: true, all_references_accounted: true,
    source_rows_omitted: 0, publication_fence: 'current',
    observed_from_unix_ms: checkedAt, observed_to_unix_ms: checkedAt,
    counts: { matched_sources: 1, checked_sources: 1, requested_sources: 1, mismatched_sources: 0, unchecked_sources: 0, references: 1 },
    origins: [{ id: 'fixture-origin', publication: publication.token }],
    references: [{ id: 'fixture-reference', source_id: 'fixture-source' }],
    sources: [{ id: 'fixture-source', origin_id: 'fixture-origin', state: 'matched', original_root: 'C:/Handbook',
      source_relative_path: 'handbook.pdf', expected_hash: matchedHash, observed_hash: matchedHash,
      reference_ids: ['fixture-reference'], observed_from_unix_ms: checkedAt, observed_to_unix_ms: checkedAt }],
  };
  const accepted = {
    scope_observation: { selection, members: [{ index_id: ids[0], source_root_ids: [rootId], memberships: [{ project_id: project }] }] },
    publication, freshness: { state: 'idle', live_source_verified: true, observed_unix_ms: checkedAt },
    source_verification: sourceVerification,
    coverage: { state: 'partial', reason: 'bounded primary coverage' }, warnings: ['Primary member warning.'],
    completeness: ['partial'], stop: { reason: 'count_limit' }, assessment: { state: 'unverified' }, truncated: true,
    hits: ['First original passage', 'Second original passage'].map((text, i) => ({
      text, citation: { path: 'handbook.pdf', start_line: i + 1, end_line: i + 1, location: { Page: { number: i + 4 } } },
    })),
  };
  const combined = {
    schema: 'airk.combined-read/1', selection: { selection, index_ids: ids, project_ids: [project] },
    publication_vector: { authority: '9a'.repeat(32), members: ids.map((index_id, i) => ({ index_id, publication: i === 0 ? publication : null })) },
    members: [
      { index_id: ids[0], index_name: 'Primary library', outcome: 'complete', result: { structuredContent: accepted, content: [] } },
      { index_id: ids[1], index_name: 'Failed library', outcome: 'failed', is_error: true, result: { error: { code: 'fixture_member_error' } } },
      { index_id: ids[2], index_name: 'Unqueried library', outcome: 'unqueried', result: { stop: { reason: 'fixture_budget_stop' } } },
    ],
    ranking: accepted.hits.map((hit, i) => ({
      index_id: ids[0], result_pointer: '/members/0/result/structuredContent/hits/' + i,
      origin: { index_id: ids[0], project_ids: [project], source_root_id: rootId, source_relative_path: hit.citation.path, publication },
    })),
  };
  const meta = 'airk.workbench.search-scoring/1';
  const scored = { state: 'scored', scope: selection, availability: 'unverified', profile_sha256: 'ab'.repeat(32), ordinary_count: 2, eligible_count: 2,
    scored: [{ ordinary_rank: 2, score: 0.9 }, { ordinary_rank: 1, score: 0.2 }] };
  const wrap = (scoring, result = combined) => ({ status: 'tool_result', result: {
    structuredContent: result, content: [{ type: 'text', text: JSON.stringify(result) }], _meta: { [meta]: scoring },
  } });
  await browser.evaluate('document.body.innerHTML = \'<div id="root"></div>\'; window.sessionListeners = new Set(); window.session = {}; window.pages = ' + JSON.stringify(pages) + '; window.nativeResult = ' + JSON.stringify(wrap(scored)) + ';');
  await browser.evaluate('window.testRun = async (operation, request) => { const map = { "catalog.page": () => ({page:{namespace:' + JSON.stringify(namespace) + ',revision:7,items:window.pages[request.catalog_page.request.kind],continuation:null}}), "search.select_scope": () => ({status:"admin_scope_granted",catalog_revision:7,scope_identity:' + JSON.stringify(selection.scope_identity) + '}), "search.call": () => window.nativeResult }; return {kind:"ok",status:200,envelope:{schema:"airk-admin/1",ok:true,result:map[operation]?.()}}; };');
  await browser.evaluate((await searchBundle()).outputFiles[0].text);
  await browser.observed('document.body.textContent.includes("Scoring sources")');
  await browser.evaluate('[...document.querySelectorAll("label")].find(label => label.textContent === "Scoring sources").querySelector("input").click()');
  await browser.evaluate('[...document.querySelectorAll("button")].find(button => button.textContent === "Use selected sources").click()');
  await browser.observed('document.body.textContent.includes("Applied scope: Scoring sources")');
  await browser.evaluate('(() => { const input = document.querySelector("form input"); input.value = "scope and coverage"; input.dispatchEvent(new Event("input", {bubbles:true})); })()');
  const submit = () => browser.evaluate('document.querySelector("form").dispatchEvent(new Event("submit", {bubbles:true,cancelable:true}))');
  const shown = () => browser.evaluate('[...document.querySelectorAll(\'[aria-label="Passage order"] li > pre\')].map(node => node.textContent)');
  const members = () => browser.evaluate('[...document.querySelectorAll(\'[aria-label="Selected member evidence"]\')].map(node => [...node.children].filter(child => child.tagName !== "DETAILS").map(child => child.textContent).join(" "))');
  const verifyMembers = async () => {
    const details = await members();
    assert.equal(details.length, 3);
    assert.match(details[0], /Primary library · Partial results/);
    assert.match(details[0], /Indexed version 7/);
    assert.match(details[0], /Freshness confirmed/);
    assert.match(details[0], /Saved sources verified at 2026-12-07T16:00:00\.000Z: 1 referenced source matched the indexed bytes/);
    assert.match(details[0], /Search coverage · Partly searched · bounded primary coverage/);
    assert.match(details[0], /Completeness · Partial/);
    assert.match(details[0], /Search stopped · the result count limit/);
    assert.match(details[0], /Assessment · Unverified/);
    assert.match(details[0], /Warning · Primary member warning/);
    assert.match(details[1], /Failed library · Couldn’t search/);
    assert.match(details[2], /Unqueried library · Search did not reach this folder/);
    assert.ok(details.every(text => !text.includes('idx_') && !text.includes('fixture_member_error') && !text.includes('fixture_budget_stop')));
    const retained = await browser.evaluate('JSON.parse(document.querySelector(\'[aria-label="Search results"] .airk-technical-details pre\').textContent)');
    assert.deepEqual(retained.output.envelope.result.result.structuredContent, combined);
  };

  await submit();
  await browser.observed('document.querySelector(\'[aria-label="Passage order"] [role="status"]\')?.textContent.includes("unverified")');
  assert.deepEqual(await shown(), ['Second original passage', 'First original passage']);
  assert.equal(await browser.evaluate('document.querySelector(\'[aria-label="Passage order"] li h4\').textContent'), 'handbook.pdf · page 5');
  assert.equal(await browser.evaluate('document.querySelector(\'[aria-label="Passage order"] li p\').textContent'), 'Primary library');
  await verifyMembers();
  await browser.evaluate('[...document.querySelectorAll("button")].find(button => button.textContent === "Show ordinary order").click()');
  assert.deepEqual(await shown(), ['First original passage', 'Second original passage']);
  await verifyMembers();

  const ordinary = { state: 'ordinary', scope: selection, reason: 'insufficient_host_memory' };
  await browser.evaluate('window.nativeResult = ' + JSON.stringify(wrap(ordinary)));
  await submit();
  await browser.observed('document.querySelector(\'[aria-label="Passage order"] [role="status"]\')?.textContent.includes("needs more system memory")');
  assert.deepEqual(await shown(), ['First original passage', 'Second original passage']);
  assert.equal(await browser.evaluate('document.querySelector(\'[aria-label="Passage order"] [role="status"]\').textContent'),
    'Showing ordinary order because local scoring needs more system memory.');
  await verifyMembers();

  const crossed = structuredClone(combined);
  crossed.selection.selection.catalog_revision = 8;
  crossed.members[0].result.structuredContent.scope_observation.selection.catalog_revision = 8;
  await browser.evaluate('window.nativeResult = ' + JSON.stringify(wrap({ ...scored, scope: crossed.selection.selection }, crossed)));
  await submit();
  await browser.observed('document.querySelector(\'[aria-label="Search results"] h3\')?.textContent.includes("scope could not be confirmed")');
  assert.deepEqual(await shown(), []);
  assert.deepEqual(await members(), []);
});
