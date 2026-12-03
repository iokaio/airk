// SPDX-License-Identifier: Apache-2.0
// Real Preact browser callbacks over explicitly synthetic I3 responses.
import assert from 'node:assert/strict';
import {before,after,test} from 'node:test';
import {build} from 'esbuild';
import {fileURLToPath} from 'node:url';
import {readFile} from 'node:fs/promises';
import {webcrypto} from 'node:crypto';
import {browserAvailable,browserHarness} from '../../ui/test/browserHarness.mjs';
const root=fileURLToPath(new URL('../',import.meta.url));let browser;
// Match the session owner's subscribe/unsubscribe semantics. Strategies share
// this same fixture module when Search mounts its guided destinations.
const fixtureSession='export const currentSession=()=>window.session;export const onSessionChange=listener=>{window.sessionListeners.add(listener);return()=>window.sessionListeners.delete(listener);};';
const searchBundle=()=>build({absWorkingDir:root,stdin:{contents:"import {h,render} from 'preact';import {Search} from './src/SearchScreen';render(h(Search,{}),document.getElementById('root'));",resolveDir:root,sourcefile:'guided-search-browser.tsx'},bundle:true,write:false,format:'iife',platform:'browser',jsx:'automatic',jsxImportSource:'preact',plugins:[{name:'synthetic-i3',setup(plugin){plugin.onResolve({filter:/^\.\/api$/},()=>({path:'api',namespace:'search-fixture'}));plugin.onLoad({filter:/.*/,namespace:'search-fixture'},()=>({contents:'export const call=(...args)=>window.testRun(...args);export const isUnknownOutcome=()=>false;export const preparationAdmissionRefused=()=>false;export const preparationOf=()=>null;export const reviewOf=()=>null;'}));plugin.onResolve({filter:/^\.\/session$/},()=>({path:'session',namespace:'search-session'}));plugin.onLoad({filter:/.*/,namespace:'search-session'},()=>({contents:fixtureSession}));}}]});
before(async()=>{if(browserAvailable)browser=await browserHarness();});
after(async t=>{try{await browser?.close();}finally{t.diagnostic(JSON.stringify({browser_ownership:browser?.observation}));}});
test('browser guided Search chooses names without IDs, retains full advanced fields and cited output and copies exact complete native bytes',{skip:browserAvailable?false:'Chromium unavailable.'},async t=>{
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
 stage='named-selection';
 await browser.evaluate(`(()=>{const label=[...document.querySelectorAll('label')].find(node=>node.textContent==='Application sources');label.querySelector('input').click();})()`);
 await browser.observed(`!([...document.querySelectorAll('button')].find(node=>node.textContent==='Use selected sources').disabled)`);
 await browser.evaluate(`[...document.querySelectorAll('button')].find(node=>node.textContent==='Use selected sources').click()`);
 await browser.observed(`document.body.textContent.includes('Applied scope: Application sources')`);
 await browser.evaluate(`(()=>{const input=[...document.querySelectorAll('label')].find(node=>node.textContent.startsWith('Query')).querySelector('input');input.value='owner cancellation';input.dispatchEvent(new Event('input',{bubbles:true}));const area=document.querySelector('textarea');area.value=JSON.stringify({limit_per_index:2,verification:'require',verification_max_sources:3,future_request:{kept:true}});area.dispatchEvent(new Event('input',{bubbles:true}));})()`);
 await browser.observed(`!document.querySelector('form button[type="submit"]').disabled`);
 stage='submit-native-search';
 await browser.evaluate(`document.querySelector('form').dispatchEvent(new Event('submit',{bubbles:true,cancelable:true}))`);
 await browser.observed(`document.body.textContent.includes('api/é-日本語.rs')`);
 assert.equal(await browser.evaluate(`document.querySelector('[aria-label="Search results"] h3')?.textContent`),'Indexed evidence','synthetic lexical packet must pass scope admission, not merely appear in raw JSON');
 assert.equal(await browser.evaluate('window.untrusted'),undefined);
 const reads=await browser.evaluate('window.reads');assert.equal(reads.length,1);assert.deepEqual(reads[0].tools_call.arguments,{limit_per_index:2,verification:'require',verification_max_sources:3,future_request:{kept:true},query:'owner cancellation',mode:'lexical',limit:10});
 const selection=await browser.evaluate(`window.calls.find(call=>call.operation==='search.select_scope').request`);assert.deepEqual(selection,{admin_scope_grant:{selection:{namespace:ns,expected_catalog_revision:7,index_ids:[],project_ids:[project]}}});
 assert.ok(await browser.evaluate(`document.body.textContent.includes('bounded source evidence')&&document.body.textContent.includes('truncated')`));
 await browser.evaluate(`[...document.querySelectorAll('button')].find(node=>node.textContent==='Copy complete JSON').click()`);await browser.observed('window.copied!==undefined');assert.deepEqual(JSON.parse(await browser.evaluate('window.copied')),raw);
 await browser.evaluate(`[...document.querySelectorAll('button')].find(node=>node.textContent==='Copy complete Markdown').click()`);await browser.observed(`window.copied.startsWith('# AIRK indexed evidence')`);assert.ok((await browser.evaluate('window.copied')).includes(JSON.stringify(raw,null,2)));
 } catch(error) { t.diagnostic(JSON.stringify({stage,browser_ownership:browser?.observation}));throw error; }
});

// Rust context payloads enter the actual Search component with an explicitly
// synthetic Admin transport scope. Original fixture files remain untouched.
// Their original bearer grants are not browser grants; rewriting the transport
// observations here establishes UI semantics, never actual I3 qualification.
// Answer /3: the Rust-emitted reply alone, and a synthetic combined wrapper
// of emitted replies (no Rust-emitted combined /3 case exists yet).
const loopCases=JSON.parse(await readFile(new URL('../../../fixtures/split/arbiter/answer_loop_cases.json',import.meta.url),'utf8'));
const emittedReply=structuredClone(loopCases.response_cases.find(row=>row.id==='two_parts_valid').response);
const otherIndex='idx_'+'77'.repeat(16),otherReply=JSON.parse(JSON.stringify(emittedReply).replaceAll(emittedReply.scope.index_id,otherIndex));
const combinedReply={schema:'airk.combined-read/1',context:{schema:'airk.combined-context/2',future:{kept:true}},
 selection:{project_ids:[],index_ids:[emittedReply.scope.index_id,otherIndex,'idx_'+'78'.repeat(16)]},
 publication_vector:{authority:'07'.repeat(32),members:[emittedReply.scope.index_id,otherIndex,'idx_'+'78'.repeat(16)].map(index_id=>({index_id,publication:emittedReply.scope.publication}))},
 members:[{index_id:emittedReply.scope.index_id,outcome:'complete',is_error:false,result:emittedReply},{index_id:otherIndex,outcome:'complete',is_error:false,result:otherReply},
  {index_id:'idx_'+'78'.repeat(16),outcome:'failed',is_error:true,result:{isError:true,content:[{type:'text',text:'retry later'}]}}]};
const nativeCases=[{name:'emitted_answer_v3_with_synthetic_i3_scope_observation',output:emittedReply},{name:'synthetic_combined_answer_v3',output:combinedReply}];
function adminAnswerFixture(nativeCase){
 const original=nativeCase.output,output=structuredClone(original);
 const ids=output.members?output.members.map(member=>member.index_id):[output.scope.index_id];
 const authority='67'.repeat(32),ns='12'.repeat(16),project='prj_'+'34'.repeat(16);
 const source={owner:'admin',scope_identity:authority,catalog_revision:7};
 const observation=members=>({selection:structuredClone(source),members:members.map(index_id=>({index_id}))});
 if(output.schema==='airk.combined-read/1'){
  output.selection={...output.selection,selection:structuredClone(source),project_ids:[project]};
  for(const member of output.members)if(member.outcome==='complete'&&!member.is_error)member.result={...member.result,scope_observation:observation([member.index_id])};
 }else output.scope_observation=observation(ids);
 const pages={indexes:ids.map((id,i)=>({kind:'index',value:{id,name:`Native fixture index ${i+1}`,source_import:'complete',tombstone:false}})),projects:[{kind:'project',value:{id:project,name:'Native fixture sources'}}],memberships:ids.map((id,i)=>({kind:'membership',value:{project_id:project,index_id:id,scope:[{source_root_id:'src_'+String(i+1).padStart(32,'0')}]}}))};
 return {raw:{status:'tool_result',result:{structuredContent:output}},ids,authority,ns,project,pages};
}
test('all Answer fixtures bind explicit synthetic Admin transport through the real controller and asynchronous metadata codec',async()=>{
 const compiled=await build({absWorkingDir:root,stdin:{contents:"export {createSearchWorkspace,returnedSearchScopeMatches} from './src/SearchScreen';export {createBrowserNativeMetadataCodec} from '../ui/src/nativeMetadataCodec';",resolveDir:root},bundle:true,write:false,format:'esm',platform:'node',jsx:'automatic',jsxImportSource:'preact'});
 const {createSearchWorkspace,returnedSearchScopeMatches,createBrowserNativeMetadataCodec}=await import(`data:text/javascript;base64,${Buffer.from(compiled.outputFiles[0].contents).toString('base64')}`);
 for(const nativeCase of nativeCases){
  const original=structuredClone(nativeCase.output),f=adminAnswerFixture(nativeCase),session={},codec=createBrowserNativeMetadataCodec(webcrypto.subtle);
  const expected={scopeIdentity:f.authority,catalogRevision:7,indexIds:f.ids,projectIds:[f.project]};
  assert.equal(returnedSearchScopeMatches(original,expected),false,'original bearer/unbound fixture must remain refused in Admin');
  const owner=createSearchWorkspace({session:()=>session,changed(){},materialize:(raw,check)=>codec.materializeNativeMetadata(raw,check),async run(operation,request){let result;
   if(operation==='catalog.page')result={page:{namespace:f.ns,revision:7,items:f.pages[request.catalog_page.request.kind],continuation:null}};
   else if(operation==='search.select_scope')result={status:'admin_scope_granted',catalog_revision:7,scope_identity:f.authority};
   else {assert.equal(operation,'search.call');result=f.raw;}
   return {kind:'ok',status:200,envelope:{schema:'airk-admin/1',ok:true,result}};
  }});
  await owner.reload();owner.choose([f.project],[]);await owner.apply();
  const result=await owner.execute('answer',{schema:'airk.arbiter.context.request/3',question:'Where is café defined?',budget:loopCases.default_budget},'full');
  assert.ok(result,nativeCase.name);assert.equal(owner.view().verifiedScope,true);assert.deepEqual(result.raw,f.raw);
  const output=result.logical;
  if(original.members){assert.deepEqual(output.publication_vector,original.publication_vector);for(let i=0;i<original.members.length;i++){const member=output.members[i];if(original.members[i].outcome==='complete'&&!original.members[i].is_error){const {scope_observation,...context}=member.result;assert.deepEqual(context,original.members[i].result);}else assert.deepEqual(member,original.members[i]);}}
  else {const {scope_observation,...context}=output;assert.deepEqual(context,original);}
  assert.deepEqual(nativeCase.output,original);owner.dispose();
 }
});
for(const nativeCase of nativeCases)test(`guided Search shared Answer entrypoint: ${nativeCase.name}`,{skip:browserAvailable?false:'Chromium unavailable.'},async()=>{
 const {raw,authority,ns,pages}=adminAnswerFixture(nativeCase);
 await browser.evaluate(`document.body.innerHTML='<div id="root"></div>';window.calls=[];window.sessionListeners=new Set();window.session={owner:'fixture-${nativeCase.name}'};window.pages=${JSON.stringify(pages)};window.nativeResult=${JSON.stringify(raw)};window.testRun=async(operation,request)=>{window.calls.push({operation,request});let result;if(operation==='catalog.page')result={page:{namespace:'${ns}',revision:7,items:window.pages[request.catalog_page.request.kind],continuation:null}};else if(operation==='search.select_scope')result={status:'admin_scope_granted',catalog_revision:7,scope_identity:'${authority}'};else if(operation==='service.resources')result={status:'resources',configuration_error:false,observation:{configuration:{query_concurrency:2}}};else if(operation==='search.call')result=window.nativeResult;return {kind:'ok',status:200,envelope:{schema:'airk-admin/1',ok:true,result}};};Object.defineProperty(navigator,'clipboard',{configurable:true,value:{writeText:async text=>{window.copied=text;}}});window.copied=undefined;`);
 const bundle=await searchBundle();
 await browser.evaluate(bundle.outputFiles[0].text);
 await browser.observed(`document.body.textContent.includes('Native fixture sources')`);
 await browser.evaluate(`[...document.querySelectorAll('label')].find(node=>node.textContent==='Native fixture sources').querySelector('input').click()`);
 await browser.observed(`![...document.querySelectorAll('button')].find(node=>node.textContent==='Use selected sources').disabled`);
 await browser.evaluate(`[...document.querySelectorAll('button')].find(node=>node.textContent==='Use selected sources').click()`);
 await browser.observed(`document.body.textContent.includes('Applied scope: Native fixture sources')`);
 await browser.evaluate(`(()=>{const select=[...document.querySelectorAll('select')].find(node=>[...node.options].some(option=>option.value==='answer'));select.value='answer';select.dispatchEvent(new Event('change',{bubbles:true}));})()`);
 await browser.observed(`[...document.querySelectorAll('label')].some(node=>node.textContent.startsWith('Question'))`);
 await browser.evaluate(`(()=>{const input=[...document.querySelectorAll('label')].find(node=>node.textContent.startsWith('Question')).querySelector('input');input.value='Where is café defined?';input.dispatchEvent(new Event('input',{bubbles:true}));})()`);
 await browser.observed(`!document.querySelector('form button[type="submit"]').disabled`);
 await browser.evaluate(`document.querySelector('form').dispatchEvent(new Event('submit',{bubbles:true,cancelable:true}))`);
 await browser.observed(`document.body.textContent.includes('Across parts')`);
 assert.equal(await browser.evaluate(`document.querySelector('[aria-label="Search results"] h3')?.textContent`),'Indexed evidence');
 const successful=nativeCase.output.members?nativeCase.output.members.filter(member=>member.outcome==='complete'):[nativeCase.output];
 const records=successful.length*emittedReply.records.length;
 assert.equal(await browser.evaluate(`document.querySelectorAll('[id^="answer-management-answer-"]').length`),records);
 assert.equal(await browser.evaluate(`new Set([...document.querySelectorAll('[id^="answer-management-answer-"]')].map(node=>node.id)).size`),records);
 const targets=await browser.evaluate(`(()=>{const buttons=[...document.querySelectorAll('button')].filter(node=>/^(search|symbols) [0-9a-f]{12} · /.test(node.textContent));return buttons.map(button=>{button.click();return document.activeElement.id;});})()`);
 assert.equal(new Set(targets).size,records,'same record SHA in distinct native members must retain distinct citation targets');
 assert.ok(await browser.evaluate(`['Part 1: Where is the restart guard defined?','Sub-need 2.1 (documentation): README section on search','Evidence records','Decisions','Model decided (top score)'].every(text=>document.body.textContent.includes(text))`));
 await browser.evaluate(`[...document.querySelectorAll('button')].find(node=>node.textContent==='Copy complete JSON').click()`);
 await browser.observed('window.copied!==undefined');assert.deepEqual(JSON.parse(await browser.evaluate('window.copied')),raw);
 await browser.evaluate(`[...document.querySelectorAll('button')].find(node=>node.textContent==='Copy complete Markdown').click()`);
 await browser.observed(`window.copied!==undefined&&window.copied.includes('# AIRK indexed evidence')`);const copied=await browser.evaluate('window.copied');
 assert.ok(copied.includes(JSON.stringify(raw,null,2)),'the complete response is in the Markdown copy');assert.ok(copied.includes('#### Part 1: Where is the restart guard defined?'),'the readable Answer precedes it');
 const request=await browser.evaluate(`window.calls.find(call=>call.operation==='search.call').request.tools_call.arguments`);
 assert.equal(request.schema,loopCases.request_schema);assert.equal(request.question,'Where is café defined?');assert.deepEqual(request.budget,loopCases.default_budget);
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
  const publication = { token: 'airk-r1:fixture', collection: 'primary', generation: 7 };
  const accepted = {
    scope_observation: { selection, members: [{ index_id: ids[0], source_root_ids: [rootId], memberships: [{ project_id: project }] }] },
    publication, freshness: { status: 'freshness confirmed' }, source_verification: { status: 'saved source verified' },
    coverage: { reason: 'bounded primary coverage' }, warnings: ['primary member warning'], truncated: true,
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
  const scored = { state: 'scored', scope: selection, availability: 'unverified', profile_sha256: 'ab'.repeat(32), ordinary_count: 2,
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
    for (const wanted of ['Primary library · complete', 'publication', 'freshness confirmed', 'saved source verified', 'bounded primary coverage', 'primary member warning', 'truncated']) assert.ok(details[0].includes(wanted), wanted);
    assert.match(details[1], /Failed library · failed.*fixture_member_error/);
    assert.match(details[2], /Unqueried library · unqueried.*fixture_budget_stop/);
  };

  await submit();
  await browser.observed('document.querySelector(\'[aria-label="Passage order"] [role="status"]\')?.textContent.includes("unverified")');
  assert.deepEqual(await shown(), ['Second original passage', 'First original passage']);
  assert.equal(await browser.evaluate('document.querySelector(\'[aria-label="Passage order"] li h4\').textContent'), 'handbook.pdf · page 5');
  assert.equal(await browser.evaluate('document.querySelector(\'[aria-label="Passage order"] li p\').textContent'), 'Primary library · ' + ids[0]);
  await verifyMembers();
  await browser.evaluate('[...document.querySelectorAll("button")].find(button => button.textContent === "Show ordinary order").click()');
  assert.deepEqual(await shown(), ['First original passage', 'Second original passage']);
  await verifyMembers();

  const ordinary = { state: 'ordinary', scope: selection, reason: 'insufficient_host_memory' };
  await browser.evaluate('window.nativeResult = ' + JSON.stringify(wrap(ordinary)));
  await submit();
  await browser.observed('document.querySelector(\'[aria-label="Passage order"] [role="status"]\')?.textContent.includes("insufficient_host_memory")');
  assert.deepEqual(await shown(), ['First original passage', 'Second original passage']);
  await verifyMembers();

  const crossed = structuredClone(combined);
  crossed.selection.selection.catalog_revision = 8;
  crossed.members[0].result.structuredContent.scope_observation.selection.catalog_revision = 8;
  await browser.evaluate('window.nativeResult = ' + JSON.stringify(wrap({ ...scored, scope: crossed.selection.selection }, crossed)));
  await submit();
  await browser.observed('document.querySelector(\'[aria-label="Search results"] h3\')?.textContent.includes("scope not verified")');
  assert.deepEqual(await shown(), []);
  assert.deepEqual(await members(), []);
});
