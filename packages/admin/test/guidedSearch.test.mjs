// SPDX-License-Identifier: Apache-2.0
// Actual presentation request owner with synthetic I3 replies; no native parity claim.
import assert from 'node:assert/strict';
import test from 'node:test';
import { build } from 'esbuild';
import { fileURLToPath } from 'node:url';
const root=fileURLToPath(new URL('../',import.meta.url));
const bundle=await build({absWorkingDir:root,entryPoints:['src/SearchScreen.tsx'],bundle:true,write:false,format:'esm',platform:'node',jsx:'automatic',jsxImportSource:'preact'});
const {createSearchWorkspace,guidedArguments,searchBody,completeSearchMarkdown,returnedSearchCursor,returnedSearchScopeMatches}=await import(`data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].contents).toString('base64')}`);
const ns='12'.repeat(16),index='idx_'+'23'.repeat(16),other='idx_'+'24'.repeat(16),project='prj_'+'34'.repeat(16),second='prj_'+'35'.repeat(16);
const ok=result=>({kind:'ok',status:200,envelope:{schema:'airk-admin/1',ok:true,result}});
const fail=code=>({kind:'failed',status:409,envelope:{schema:'airk-admin/1',ok:false,error:{class:'conflict',code,retryable:false}}});
const row=(kind,value)=>({kind,value});
const pages={indexes:[row('index',{id:index,name:'日本語 library',source_import:'complete',tombstone:false}),row('index',{id:other,name:'Other library',source_import:'complete',tombstone:false})],projects:[row('project',{id:project,name:'Application sources'}),row('project',{id:second,name:'Other sources'})],memberships:[row('membership',{project_id:project,index_id:index,scope:[{source_root_id:'src_'+'45'.repeat(16)}]}),row('membership',{project_id:second,index_id:other,scope:[{source_root_id:'src_'+'46'.repeat(16)}]})]};
const observation=(digest='56'.repeat(32),ids=[index])=>({selection:{owner:'admin',scope_identity:digest,catalog_revision:7},members:ids.map(index_id=>({index_id}))});
const binding={scopeIdentity:'56'.repeat(32),catalogRevision:7,indexIds:[index],projectIds:[project]};
const grant=()=>ok({status:'admin_scope_granted',catalog_revision:7,scope_identity:'56'.repeat(32),expires_at_ms:9000});
const deferred=()=>{let resolve;const promise=new Promise(r=>{resolve=r;});return {promise,resolve};};
function fixture(override,restore){const calls=[];let session={owner:'A'};const owner=createSearchWorkspace({session:()=>session,changed(){},async materialize(raw,check){check();return restore?restore(raw,check):raw;},async run(operation,request){calls.push({operation,request:structuredClone(request)});const replacement=override?.(operation,request,calls.length);if(replacement!==undefined)return replacement;if(operation==='catalog.page')return ok({status:'catalog_page',page:{namespace:ns,revision:7,items:pages[request.catalog_page.request.kind],continuation:null}});if(operation==='search.select_scope')return grant();return ok({status:'tool_result',result:{structuredContent:{query:'original',scope_observation:observation(),future:{kept:[1,2,3]}}}});}});return {owner,calls,replaceSession(){session={owner:'B'};}};}
async function applied(f){await f.owner.reload();f.owner.choose([project],[index]);await f.owner.apply();assert.ok(f.owner.view().applied);}

test('named catalog paging pins actual namespace/revision and selection needs no copied identifiers',async()=>{const f=fixture();await applied(f);assert.deepEqual(f.calls.slice(0,3).map(call=>call.request.catalog_page.request.expected_catalog_revision),[null,7,7]);assert.deepEqual(f.calls[3],{operation:'search.select_scope',request:{admin_scope_grant:{selection:{namespace:ns,expected_catalog_revision:7,index_ids:[index],project_ids:[project]}}}});assert.match(f.owner.view().applied.title,/Application sources.*日本語 library/);});
test('a set-only choice grants its reviewed readable members',async()=>{
 const f=fixture((op,request)=>op==='catalog.page'&&request.catalog_page.request.kind==='memberships'
  ?ok({status:'catalog_page',page:{namespace:ns,revision:7,continuation:null,items:[
    ...pages.memberships,row('membership',{project_id:project,index_id:other,scope:[{source_root_id:'src_'+'46'.repeat(16)}]}),
  ]}}):undefined);
 await f.owner.reload();f.owner.choose([project]);await f.owner.apply();
 assert.deepEqual(f.calls.at(-1).request.admin_scope_grant.selection,{
   namespace:ns,expected_catalog_revision:7,index_ids:[index,other],project_ids:[project],
 });
 assert.deepEqual(f.owner.view().applied.indexIds,[index,other]);
});
test('an empty membership stays in the catalog but grants no Admin Search rows',async()=>{
 const empty=row('membership',{project_id:project,index_id:other,scope:[]});
 const f=fixture((operation,request)=>operation==='catalog.page'&&request.catalog_page.request.kind==='memberships'
  ?ok({page:{namespace:ns,revision:7,continuation:null,items:[...pages.memberships,empty]}}):undefined);
 await f.owner.reload();
 assert.ok(f.owner.view().items.some(item=>item.kind==='membership'&&item.value.index_id===other&&item.value.project_id===project&&item.value.scope.length===0));
 f.owner.choose([project]);await f.owner.apply();
 assert.deepEqual(f.calls.at(-1).request.admin_scope_grant.selection.index_ids,[index]);
});
test('a stale native catalog page gives reload guidance and retains the exact refusal',async()=>{
 const reply=fail('catalog_revision_changed'),f=fixture((op,request)=>op==='catalog.page'&&request.catalog_page.request.kind==='memberships'?reply:undefined);
 await f.owner.reload();
 assert.deepEqual(f.owner.view().catalog.result,reply);
 assert.equal(f.owner.view().problem,'The index library changed while loading. Reload sources before applying a scope.');
 f.owner.choose([project]);await f.owner.apply();
 assert.equal(f.calls.filter(call=>call.operation==='search.select_scope').length,0);
});
test('missing catalog, empty selection and outside-set index never grant or read',async()=>{const f=fixture();f.owner.choose([project],[index]);await f.owner.apply();await f.owner.execute('search',{query:'q'},'full');assert.equal(f.calls.length,0);await f.owner.reload();for(const [sets,ids] of [[[],[]],[[project],[other]],[[second],[index]]]){f.owner.choose(sets,ids);await f.owner.apply();}assert.equal(f.calls.length,3);});
test('catalog revision or namespace move refuses the whole partial picker',async()=>{for(const changed of [{revision:8},{namespace:'99'.repeat(16)}]){const f=fixture((op,request,count)=>op==='catalog.page'&&count===2?ok({page:{namespace:ns,revision:7,...changed,items:[],continuation:null}}):undefined);await f.owner.reload();assert.match(f.owner.view().problem,/Catalog changed/);assert.equal(f.owner.view().items.length,0);f.owner.choose([project]);await f.owner.apply();assert.equal(f.calls.length,2);}});
test('native continuations retain clock and repeated cursor cannot silently select a subset',async()=>{const f=fixture((op,request)=>op==='catalog.page'?ok({page:{namespace:ns,revision:7,items:request.catalog_page.request.after?[]:pages.indexes,continuation:{same:'cursor'}}}):undefined);await f.owner.reload();assert.equal(f.calls.length,2);assert.equal(f.calls[1].request.catalog_page.request.expected_catalog_revision,7);assert.match(f.owner.view().problem,/continuation repeated/);assert.equal(f.owner.view().canApply,false);});
test('failed pending and superseded grant cannot read the previous accepted scope',async()=>{const held=deferred();let hold=false;const f=fixture(op=>op==='search.select_scope'&&hold?held.promise:undefined);await applied(f);hold=true;f.owner.choose([second],[other]);const pending=f.owner.apply();await f.owner.execute('search',{query:'must not run'},'full');assert.equal(f.calls.filter(call=>call.operation==='search.call').length,0);f.owner.choose([project],[index]);held.resolve(grant());await pending;assert.equal(f.owner.view().applied,null);await f.owner.execute('search',{query:'still blocked'},'full');assert.equal(f.calls.filter(call=>call.operation==='search.call').length,0);});
test('read result remains attached to exact original input and stale scope reply is suppressed without replay',async()=>{const held=deferred();const f=fixture(op=>op==='search.call'?held.promise:undefined);await applied(f);const request={query:'original',limit_per_index:3,verification:'require',future:{complete:true}};const pending=f.owner.execute('search',request,'full');request.future.complete=false;assert.equal(f.owner.view().originalRequest.arguments.future.complete,true);await f.owner.execute('search',{query:'duplicate'},'full');assert.equal(f.calls.filter(call=>call.operation==='search.call').length,1);f.owner.choose([second],[other]);held.resolve(ok({complete:'late A'}));await pending;assert.equal(f.owner.view().result.phase,'idle');assert.equal(f.owner.view().originalRequest,null);});
test('new session invalidates catalog applied scope and result before another call',async()=>{const f=fixture();await applied(f);f.replaceSession();assert.equal(f.owner.view().applied,null);assert.equal(f.owner.view().header,null);await f.owner.execute('search',{query:'no'},'full');assert.equal(f.calls.filter(call=>call.operation==='search.call').length,0);});
test('native stale-scope refusal is retained in full and requires explicit reapplication',async()=>{const f=fixture(op=>op==='search.call'?fail('scoped_read_unavailable'):undefined);await applied(f);await f.owner.execute('search',{query:'q'},'full');assert.deepEqual(f.owner.view().result.result,fail('scoped_read_unavailable'));assert.equal(f.owner.view().applied,null);});
test('all advanced inputs and unknown results survive while visible guided inputs have explicit precedence',async()=>{const extra={limit_per_index:2,verification:'require',verification_max_sources:9,verification_max_bytes:999,verification_deadline_ms:500,include_status:true,exclude_path_prefix:'cache',full_chunks:true,language:'rust',reply_detail:'full',evidence_kind:'symbol',future:{kept:true}};const before=structuredClone(extra);const args=guidedArguments('q','hybrid','src',12,extra);assert.deepEqual(args,{...extra,query:'q',mode:'hybrid',path_prefix:'src',limit:12});assert.deepEqual(extra,before);const f=fixture();await applied(f);await f.owner.execute('arbitrary_native_tool',extra,'terse');assert.deepEqual(f.calls.at(-1).request.tools_call.arguments,extra);assert.equal(f.calls.at(-1).request.tools_call.response_mode,'terse');assert.deepEqual(searchBody(f.owner.view().result.result.envelope.result),{query:'original',scope_observation:observation(),future:{kept:[1,2,3]}});});
test('catalog and scope transport rejection settle presentation instead of leaving pending controls',async()=>{const f=fixture(op=>op==='catalog.page'?Promise.reject(new Error('body failed')):undefined);await f.owner.reload();assert.equal(f.owner.view().loading,false);assert.equal(f.owner.view().catalog.result.kind,'transport');assert.equal(f.owner.view().canApply,false);});

test('full Markdown preserves unknown native fields, original input and adversarial fence bytes',()=>{const raw={future:{all:['retained']},text:'```\n<script>untrusted</script>\n```',warnings:['partial'],source_verification:{state:'unobserved'}};const request={query:'original',budget:{deadline_ms:2000}},before=structuredClone(raw),markdown=completeSearchMarkdown(raw,request);assert.ok(markdown.includes(JSON.stringify(raw,null,2)));assert.ok(markdown.includes(JSON.stringify(request,null,2)));assert.ok(markdown.includes('````json'));assert.deepEqual(raw,before);});
test('native continuation is offered only for a currently supported cursor input and retains opaque bytes',()=>{assert.equal(returnedSearchCursor({content:{page:{cursor:'opaque-current-[]'}}},'symbols'),'opaque-current-[]');assert.equal(returnedSearchCursor({cursor:'not-supported'},'search'),null);assert.equal(returnedSearchCursor({cursor:'opaque'},'unknown-tool'),null);});

test('original pending scope grant settles before a remounted page can grant another scope',async()=>{const session={},held=deferred(),calls=[];let first=true;const deps={session:()=>session,changed(){},async materialize(raw,check){check();return raw;},async run(operation,request){calls.push({operation,request});if(operation==='catalog.page')return ok({page:{namespace:ns,revision:7,items:pages[request.catalog_page.request.kind],continuation:null}});if(operation==='search.select_scope'&&first){first=false;return held.promise;}return grant();}};const old=createSearchWorkspace(deps);await old.reload();old.choose([project],[index]);const pending=old.apply();await Promise.resolve();assert.equal(calls.filter(call=>call.operation==='search.select_scope').length,1);old.dispose();const next=createSearchWorkspace(deps);await next.reload();next.choose([second],[other]);const replacement=next.apply();await Promise.resolve();assert.equal(calls.filter(call=>call.operation==='search.select_scope').length,1);held.resolve(grant());await pending;await replacement;assert.equal(calls.filter(call=>call.operation==='search.select_scope').length,2);assert.deepEqual(calls.at(-1).request.admin_scope_grant.selection.index_ids,[other]);assert.ok(next.view().applied);});

test('a same-session external scope replacement cannot label a foreign full native result as the applied selection',async()=>{for(const native of [{scope_observation:{selection:{scope_identity:'99'.repeat(32)}},hits:[{text:'foreign actual evidence'}]},{schema:'airk.combined-read/1',publication_vector:{authority:'99'.repeat(32),members:[]},members:[]},{error:{code:'readiness_unknown'},future_native:{kept:true}}]){const reply=ok({status:'tool_result',result:{structuredContent:native}}),f=fixture(op=>op==='search.call'?reply:undefined);await applied(f);assert.equal(f.owner.view().applied.scopeIdentity,'56'.repeat(32));await f.owner.execute('search',{query:'q'},'full');assert.equal(f.owner.view().applied,null);assert.equal(f.owner.view().verifiedScope,false);assert.deepEqual(f.owner.view().result.result,reply,'full actual reply survives scope refusal');assert.equal(f.owner.view().originalRequest.scopeIdentity,'56'.repeat(32));await f.owner.execute('search',{query:'no replay'},'full');assert.equal(f.calls.filter(call=>call.operation==='search.call').length,1);}});
test('native admin source identity differs from combined authority and binds every exact roster',()=>{
 const digest='56'.repeat(32),aggregate='78'.repeat(32),native={schema:'airk.combined-read/1',selection:{selection:{owner:'admin',scope_identity:digest,catalog_revision:7},project_ids:[project],index_ids:[index]},publication_vector:{authority:aggregate,members:[{index_id:index}]},members:[{index_id:index,outcome:'complete',is_error:false,result:{scope_observation:observation()}}]};
 assert.equal(returnedSearchScopeMatches({scope_observation:observation()},binding),true);
 assert.equal(returnedSearchScopeMatches(native,binding),true);assert.equal(returnedSearchScopeMatches(native,binding,true),true);
 for(const mutate of [value=>value.selection.selection.owner='window',value=>value.selection.selection.scope_identity='99'.repeat(32),value=>value.selection.selection.catalog_revision=8,value=>value.selection.index_ids=[other],value=>value.selection.project_ids=[second],value=>value.members.push(value.members[0]),value=>value.publication_vector.members=[],value=>value.members[0].result.scope_observation.selection.scope_identity='99'.repeat(32)]){const crossed=structuredClone(native);mutate(crossed);assert.equal(returnedSearchScopeMatches(crossed,binding),false);}
 assert.equal(returnedSearchScopeMatches({schema:'airk.combined-read/1',publication_vector:{authority:digest}},binding),false);
 assert.equal(returnedSearchScopeMatches({evidence:{scope_observation:observation()}},binding),false);
 const compressed=structuredClone(native);compressed.members[0].result={$airk_shared_native_header_fields:{id:'ab'.repeat(32),values:[]}};
 assert.equal(returnedSearchScopeMatches(compressed,binding),true);assert.equal(returnedSearchScopeMatches(compressed,binding,true),false);
});

test('a selected scope changing during actual asynchronous metadata proof suppresses late presentation',async()=>{const entered=deferred(),held=deferred();const f=fixture(undefined,async(raw,check)=>{entered.resolve();await held.promise;check();return {...raw,derived_view:'materialized'};});await applied(f);const pending=f.owner.execute('search',{query:'q'},'full');await entered.promise;assert.equal(f.owner.view().result.phase,'pending');assert.equal(f.owner.view().logicalBody,null);f.owner.choose([second],[other]);held.resolve();await pending;assert.equal(f.owner.view().result.phase,'idle');assert.equal(f.owner.view().logicalBody,null);});
test('unsupported native metadata preserves exact raw reply without guessed presentation',async()=>{const f=fixture(undefined,()=>Promise.reject(Error('unsupported future metadata')));await applied(f);await f.owner.execute('search',{query:'q'},'full');assert.equal(f.owner.view().verifiedScope,true);assert.equal(f.owner.view().logicalBody,null);assert.match(f.owner.view().metadataError,/no reference or citation was guessed/);assert.deepEqual(f.owner.view().result.result.envelope.result,{status:'tool_result',result:{structuredContent:{query:'original',scope_observation:observation(),future:{kept:[1,2,3]}}}});});
test('a foreign returned scope never enters native metadata or Search projection',async()=>{let proofs=0;const f=fixture(op=>op==='search.call'?ok({status:'tool_result',result:{structuredContent:{scope_observation:{selection:{scope_identity:'99'.repeat(32)}}}}}):undefined,async raw=>{proofs++;return raw;});await applied(f);await f.owner.execute('search',{query:'q'},'full');assert.equal(proofs,0);assert.equal(f.owner.view().logicalBody,null);assert.equal(f.owner.view().applied,null);});

test('captured guided workflow reads bind the accepted native scope and retain complete current input/results',async()=>{
 const f=fixture();await applied(f);const capture=f.owner.captureReads();assert.deepEqual(capture.indexIds,[index]);assert.ok(Object.isFrozen(capture.indexIds));
 const result=await capture.read('symbols',{name:'refreshSession',limit:7,future_input:{kept:true}});
 assert.deepEqual(result.logical.future,{kept:[1,2,3]});assert.deepEqual(result.request.arguments.future_input,{kept:true});assert.equal(result.scopeIdentity,'56'.repeat(32));
 const before=f.calls.length;f.owner.choose([second],[other]);await assert.rejects(capture.read('file_info',{path:'outside.rs'}),/scope changed/);assert.equal(f.calls.length,before,'a revoked capture must not dispatch');
});
test('a replacement management session cannot reuse an otherwise unchanged workflow capture',async()=>{
 const f=fixture();await applied(f);const capture=f.owner.captureReads(),before=f.calls.length;f.replaceSession();await assert.rejects(capture.read('symbols',{}),/scope changed/);assert.equal(f.calls.length,before);
});

test('scope changed while a workflow read is held refuses delivery and prevents later reads in that capture',async()=>{
 const hold=deferred();let held=false;const f=fixture(op=>op==='search.call'&&held?hold.promise:undefined);await applied(f);const capture=f.owner.captureReads();held=true;
 const pending=capture.read('file_info',{path:'first.rs'});f.owner.choose([second],[other]);hold.resolve(ok({status:'tool_result',result:{structuredContent:{scope_observation:observation(),future:{kept:true}}}}));
 await assert.rejects(pending,/scope changed/);const sent=f.calls.filter(call=>call.operation==='search.call').length;await assert.rejects(capture.read('file_info',{path:'second.rs'}),/scope changed/);assert.equal(sent,1);assert.equal(f.calls.filter(call=>call.operation==='search.call').length,1);
});


test('a restored foreign member ends the captured scope and never becomes logical evidence',async()=>{
 let proofs=0;const f=fixture(undefined,async raw=>{proofs++;return {...raw,scope_observation:observation('99'.repeat(32))};});await applied(f);
 assert.equal(await f.owner.execute('search',{query:'q'},'full'),undefined);assert.equal(proofs,1);assert.equal(f.owner.view().verifiedScope,false);assert.equal(f.owner.view().logicalBody,null);assert.equal(f.owner.view().applied,null);
 const sent=f.calls.length;await f.owner.execute('search',{query:'no replay'},'full');assert.equal(f.calls.length,sent);
});


test('effective projects use nonempty pinned memberships across original grant indexes before read narrowing',async()=>{
 const empty='prj_'+'36'.repeat(16);
 const combined=(ids,projects_)=>({schema:'airk.combined-read/1',selection:{selection:{owner:'admin',scope_identity:binding.scopeIdentity,catalog_revision:7},index_ids:ids,project_ids:projects_},publication_vector:{authority:'78'.repeat(32),members:ids.map(index_id=>({index_id}))},members:ids.map(index_id=>({index_id,outcome:'complete',is_error:false,result:{scope_observation:observation(binding.scopeIdentity,[index_id])}}))});
 let returnedProjects=[project,second];
 const f=fixture((op,request)=>{
  if(op==='catalog.page'){
   const kind=request.catalog_page.request.kind;let items=pages[kind];
   if(kind==='projects')items=[...items,row('project',{id:empty,name:'Empty original project'})];
   if(kind==='memberships')items=[...items,row('membership',{project_id:empty,index_id:index,scope:[]})];
   return ok({status:'catalog_page',page:{namespace:ns,revision:7,items,continuation:null}});
  }
  if(op==='search.call')return ok({status:'tool_result',result:{structuredContent:combined(request.tools_call.arguments.index_ids??[index,other],returnedProjects)}});
 });
 await f.owner.reload();f.owner.choose([project,second,empty],[index,other]);await f.owner.apply();
 const first=await f.owner.execute('search',{query:'original grant'},'full');assert.ok(first);assert.deepEqual(first.logical.selection.project_ids,[project,second]);
 const narrowed={query:'narrowed',project_ids:[project,second,empty],index_ids:[index]};
 const secondRead=await f.owner.execute('search',narrowed,'full');assert.ok(secondRead);assert.deepEqual(secondRead.logical.selection.project_ids,[project,second]);assert.deepEqual(secondRead.request.arguments,narrowed);
 returnedProjects=[project,second,empty];assert.equal(await f.owner.execute('search',narrowed,'full'),undefined);assert.equal(f.owner.view().applied,null);
});
