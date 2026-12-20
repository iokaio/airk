// SPDX-License-Identifier: Apache-2.0
import { strict as assert } from 'node:assert';
import { test } from 'node:test';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { CatalogObject, CatalogRequest, CATALOG_UI_OPERATIONS, catalogExport, includesFolder, memberFolders, validateCatalogScope, validateGroupRules, validateCatalogApply, validateCatalogOperation, validateNativeHostContext } from '../indexingCatalog';
import { validateIndexSetupSelection, validateIndexSetupApply, validateNativeIndexSetupDraft, validateIndexSetupReceipt } from '../indexingCatalog';
import { validateNativeSourceDraft, validateSourceMutationSelection } from '../indexingCatalog';
import { catalogObject } from '../indexingCatalog';

const namespace='ab'.repeat(16), caller='cd'.repeat(16), nonce='ef'.repeat(16), digest='12'.repeat(32), project='prj_'+'34'.repeat(16), index='idx_'+'56'.repeat(16), source='src_'+'78'.repeat(16);
const requestDigest='13'.repeat(32);
const operation={operation:'rename_project',id:project,expected_definition_revision:1,name:'Renamed'};
const request:CatalogRequest={caller,key:{namespace,epoch:1,nonce},expected_catalog_revision:1,operation};
function setupFixture(){
    const selection={key:request.key,expected_catalog_revision:1,name:'Explicit setup',primary_root:'/chosen/source',data_root:'/chosen/storage',collection:'fixture',additional_roots:[],setup_watch:false};
    const setupRequest={caller:'9a'.repeat(16),key:request.key,expected_catalog_revision:1,name:selection.name,registration:{binding:'11'.repeat(32),root:'/native/source',data_root:'/native/storage',collection:'fixture'},sources:[{canonical_path:'/native/source',aliases:[],owner:true}],setup_watch:false};
    const draft={schema:1,request:setupRequest,storage_action:'create_missing_leaf',review_digest:digest,future_native_review:'retained'};
    const response={status:'catalog_index_setup_draft',draft,request_digest:requestDigest,future_native_response:'retained'};
    const reserved={schema:1,operation_id:'22'.repeat(16),request:setupRequest,request_digest:requestDigest,index_id:index,source_ids:[source],stage:'reserved',catalog_revision:2,source_revision:1,preparation:null,completion:null,future_native_receipt:'retained'};
    const prepared={...reserved,stage:'prepared',preparation:{digest:'33'.repeat(32),storage_identity:'44'.repeat(32),source_configuration_digest:'55'.repeat(32),review:{expected_catalog_revision:2,expected_source_revision:1}}};
    const ready={...prepared,stage:'ready',catalog_revision:3,source_revision:2,completion:{prepared_digest:prepared.preparation.digest,expected_catalog_revision:2,expected_source_revision:1}};
    return {selection,draft,response,reserved,prepared,ready};
}

test('setup selectors carry choices only; native canonical locations and complete review are retained',()=>{
    const f=setupFixture(),{key,expected_catalog_revision,...choices}=f.selection;
    assert.deepEqual(validateIndexSetupSelection(choices),choices);
    assert.throws(()=>validateIndexSetupSelection({...choices,binding:'11'.repeat(32)}),/fields/);
    assert.throws(()=>validateIndexSetupSelection({...choices,primary_root:'é'.repeat(2049)}),/path/);
    assert.throws(()=>validateIndexSetupSelection({...choices,additional_roots:[{alias:'a',path:'/a'},{alias:'a',path:'/b'}]}),/alias/);
    const reviewed=validateNativeIndexSetupDraft(f.response,f.selection);assert.equal(reviewed.response,f.response);assert.equal(reviewed.draft,f.draft);
    assert.throws(()=>validateNativeIndexSetupDraft(f.response,{...f.selection,key:{...key,nonce:caller}}),/crossed/);
    assert.throws(()=>validateNativeIndexSetupDraft(f.response,{...f.selection,expected_catalog_revision:expected_catalog_revision+1}),/crossed/);
    assert.deepEqual(validateIndexSetupApply({catalog_index_setup_apply:{draft:f.draft},request_digest:requestDigest}),{catalog_index_setup_apply:{draft:f.draft},request_digest:requestDigest});
    const exported=catalogExport({generation:1,busy:false,setupReview:reviewed});assert.match(exported,/future_native_review/);assert.match(exported,/native\/storage/);
});
test('setup full receipt validation fences identity, stage transitions and immutable native preparation',()=>{
    const f=setupFixture();assert.equal(validateIndexSetupReceipt(f.reserved,f.draft),f.reserved);validateIndexSetupReceipt(f.prepared,f.draft,f.reserved);validateIndexSetupReceipt(f.ready,f.draft,f.prepared);
    for(const bad of [{...f.ready,request:{...f.ready.request,caller}},{...f.ready,source_ids:[]},{...f.ready,completion:null},{...f.ready,catalog_revision:2},{...f.ready,source_revision:1}])assert.throws(()=>validateIndexSetupReceipt(bad,f.draft));
    assert.throws(()=>validateIndexSetupReceipt(f.reserved,f.draft,f.prepared),/continuity/);
    assert.throws(()=>validateIndexSetupReceipt({...f.ready,preparation:{...f.prepared.preparation,storage_identity:digest}},f.draft,f.prepared),/continuity/);
});

function nativeSourceOperation(){
    return {operation:'begin_index_source_change',id:index,expected_source_revision:1,plan:{registration:{binding:digest,root:'/source',data_root:'/data',collection:'fixture'},engine_identity:'21'.repeat(32),job:'22'.repeat(32),
        configuration:{incarnation:'da'.repeat(16),settings:'db'.repeat(32),configuration:{operation:'add_root',alias:'extra',path:'/extra'}},before:{primary_root:'/source',aliases:{}},after:{primary_root:'/source',aliases:{extra:'/extra'}},
        sources:[{id:source,canonical_path:'/source',aliases:[],owner:true},{id:'src_'+'91'.repeat(16),canonical_path:'/extra',aliases:['extra'],owner:false}]}};
}
function nativePolicyOperation(){
    const change={operation:'trim',rule_id:'deny_'+'12'.repeat(16),selector:{source_root_id:source,kind:'subtree',path:'private'}};
    const policy={schema:'airk.source-policy/1',index_id:index,owner_binding:digest,namespace:'collections-1.4',collection:'fixture',epoch:1,roots:[{id:source,canonical_path:'/source',aliases:[],owner:true}],positive_includes:null,
        denies:[{...change.selector,rule_id:change.rule_id,reason:'trim',created_epoch:1}]};
    return {operation:'change_index_policy',id:index,expected_source_revision:1,expected_policy_epoch:0,expected_policy_digest:null,change,
        configuration:{incarnation:'da'.repeat(16),settings:'db'.repeat(32),configuration:{operation:'apply_source_policy',policy,operation_id:'90'.repeat(16)}},engine_identity:'21'.repeat(32)};
}
function nativeSourceFixture(retire=false){
    const operation:CatalogObject=retire?{operation:'retire_index',id:index,expected_definition_revision:1,expected_source_revision:1,reason:{reason:'explicit'}}:nativeSourceOperation();
    const nativeRequest:CatalogRequest={...request,caller:'9a'.repeat(16),operation},metadata={schema:1,operation_id:'90'.repeat(16),caller:nativeRequest.caller,key:nativeRequest.key,request_digest:requestDigest,catalog_revision:2,authority_fence_required:true};
    const proof:CatalogObject={plan_digest:'23'.repeat(32),service:'24'.repeat(16),gate_generation:1,confirmations:[],...(retire?{worker_obligation:{index_id:index,backing:digest,workers:[],providers:[]},worker_confirmations:[]}:{})};
    const begin={request:nativeRequest,metadata,preview_digest:digest,prepared_digest:'25'.repeat(32),proof};
    const response={status:'catalog_source_mutation_draft',draft:{request:nativeRequest,preview:{request_digest:requestDigest,catalog_revision:1,next_revision:2,operation,before:[],after:[],authority_fence_required:true,file_data_changes:retire,future_preview:'retained'},preview_digest:digest,future_draft:'retained'},future_response:'retained'};
    const observation={status:'catalog_source_change_observation',observation:{begin,job:{id:'22'.repeat(32),project:digest,kind:'configure',state:'failed',fencing_generation:1,attempts:2,outcome:{state:'failed',code:'disk_full'},future_job:'retained'},configuration_result:{prior_native_result:'retained'},completion:null as CatalogObject|null,future_observation:'retained'}};
    return {nativeRequest,metadata,begin,response,observation};
}

test('native source draft preserves exact frozen inputs and rejects changed selector/revision/plan identity',()=>{
    const f=nativeSourceFixture(),selection={key:request.key,expected_catalog_revision:1,index_id:index,change:{operation:'add_root',alias:'extra',path:'/user-spelling'}};
    const reviewed=validateNativeSourceDraft(f.response,selection);assert.equal(reviewed.response,f.response);assert.equal(reviewed.request,f.response.draft.request);
    assert.equal((reviewed.request.operation.plan as CatalogObject).configuration!==undefined,true,'canonical omitted prepare:false is accepted unchanged');
    assert.throws(()=>validateNativeSourceDraft(f.response,{...selection,index_id:'idx_'+'92'.repeat(16)}),/crossed/);
    assert.throws(()=>validateNativeSourceDraft(f.response,{...selection,expected_catalog_revision:2}),/crossed/);
    assert.throws(()=>validateNativeSourceDraft(f.response,{...selection,change:{operation:'remove_root',alias:'extra'}}),/crossed/);
    assert.throws(()=>validateSourceMutationSelection({operation:'retire_index',reason:{reason:'confirmed_missing_source'}}),/fields/);
    const changed=structuredClone(f.response);catalogObjectForTest(changed.draft.request.operation.plan).after={primary_root:'/source',aliases:{other:'/extra'}};assert.throws(()=>validateNativeSourceDraft(changed,selection),/plan|alias/);
    assert.match(catalogExport({generation:1,busy:false,review:reviewed}),/future_draft/);
    const core=readFileSync(resolve(__dirname,'../../../..','crates/airk-core/src/catalog_source_draft.rs'),'utf8');
    for(const [native,choice] of [['AddRoot',{operation:'add_root',alias:'extra',path:'/extra'}],['RemoveRoot',{operation:'remove_root',alias:'extra'}],['TrimPath',{operation:'trim_path',source_root_id:source,kind:'subtree',path:'private'}],['UnblockPath',{operation:'unblock_path',rule_id:'deny_'+'12'.repeat(16)}]] as const){
        const fields=new RegExp(`    ${native} \\{([\\s\\S]*?)^    \\}`, 'm').exec(core);assert.ok(fields);assert.deepEqual(Object.keys(validateSourceMutationSelection(choice)).filter(key=>key!=='operation').sort(),[...fields![1].matchAll(/^        ([a-z_]+):/gm)].map(value=>value[1]).sort());
    }
});

test('retirement draft discloses queued deletion of derived index files',()=>{
    const {response}=nativeSourceFixture(true);
    const selection={key:request.key,expected_catalog_revision:1,index_id:index,change:{operation:'retire_index'}};
    assert.equal(validateNativeSourceDraft(response,selection).response,response);
    const missingEffect=structuredClone(response);
    missingEffect.draft.preview.file_data_changes=false;
    assert.throws(()=>validateNativeSourceDraft(missingEffect,selection),/crossed_native_source_draft/);
});

test('permanent policy drafts bind explicit selectors to native plans',()=>{
    const f=nativeSourceFixture(true),operation=nativePolicyOperation();
    const impact={target:operation.change.selector,canonical_root:'/source',affected_artifacts:null,affected_vectors:null,affected_facts:null,affected_relationships:null,counts_basis:'Unknown; no retained-evidence scan.',affected_source_root_ids:[source],affected_project_ids:[project],other_covering_index_ids:[],overlap_basis:'Configured source roots only; eligibility and aliases are not certified.'};
    const response={...f.response,draft:{...f.response.draft,request:{...f.nativeRequest,operation},preview:{...f.response.draft.preview,operation,file_data_changes:true,source_policy_impact:impact}}};
    const selection={key:request.key,expected_catalog_revision:1,index_id:index,change:{operation:'trim_path',source_root_id:source,kind:'subtree',path:'private'}};
    const native=validateNativeSourceDraft(response,selection);assert.equal(native.response,response);
    assert.throws(()=>validateNativeSourceDraft(response,{...selection,change:{...selection.change,path:'other'}}),/selection/);
    assert.throws(()=>validateNativeSourceDraft(response,{...selection,change:{operation:'unblock_path',rule_id:operation.change.rule_id}}),/selection/);
    assert.throws(()=>validateNativeSourceDraft({...response,draft:{...response.draft,preview:{...response.draft.preview,file_data_changes:false}}},selection),/crossed_native_source_draft/);
    assert.throws(()=>validateSourceMutationSelection({...selection.change,rule_id:operation.change.rule_id}),/fields/);
    assert.throws(()=>validateCatalogOperation({...operation,expected_policy_epoch:1}),/revision/);
    const changed=structuredClone(operation);changed.configuration.configuration.policy.index_id='idx_'+'91'.repeat(16);assert.throws(()=>validateCatalogOperation(changed),/configuration/);
});

test('concrete native source configuration keeps collection incarnation and settings independent from registry and backing selectors',()=>{
    const native=nativeSourceFixture(),selection={key:request.key,expected_catalog_revision:1,index_id:index,change:{operation:'add_root',alias:'extra',path:'/extra'}},reviewed=validateNativeSourceDraft(native.response,selection);
    const configuration=catalogObject(catalogObject(reviewed.request.operation.plan).configuration);
    assert.notEqual(configuration.incarnation,request.key.namespace);assert.notEqual(configuration.settings,catalogObject(catalogObject(reviewed.request.operation.plan).registration).binding);
    assert.equal(configuration.incarnation,'da'.repeat(16));assert.equal(configuration.settings,'db'.repeat(32));assert.equal(reviewed.request,native.response.draft.request);
    const exported=JSON.parse(catalogExport({generation:1,busy:false,review:reviewed}));assert.deepEqual(exported.review.request.operation.plan.configuration,configuration);
    for(const [field,value] of [['incarnation','da'.repeat(32)],['settings','db'.repeat(16)],['prepare',true]] as const){
        const invalid=structuredClone(native.nativeRequest);catalogObject(catalogObject(invalid.operation.plan).configuration)[field]=value;assert.throws(()=>validateCatalogApply({catalog_apply:{request:invalid,preview_digest:digest},request_digest:requestDigest}));
    }
    for(const field of ['incarnation','settings'] as const){
        const changed=structuredClone(native.response);changed.draft.request={...changed.draft.request,operation:structuredClone(changed.draft.request.operation)};
        catalogObject(catalogObject(changed.draft.request.operation.plan).configuration)[field]=field==='incarnation'?'dc'.repeat(16):'dd'.repeat(32);
        assert.throws(()=>validateNativeSourceDraft(changed,selection),/crossed_native_source_draft/,'a valid-shaped concrete identity still must match the full native preview');
    }
});
test('a project keeps every rule, and a read takes only whole folders that need no review',()=>{
    const at=(path:string)=>({index_id:index,source_root_id:source,path}),rule=(path:string,mode='subtree')=>({at:at(path),mode});
    const member=(...rules:Record<string,unknown>[])=>({project_id:project,index_id:index,revision:7,rules});
    assert.deepEqual(memberFolders(member(rule(''),rule('docs'))),[{source_root_id:source,kind:'subtree',path:''},{source_root_id:source,kind:'subtree',path:'docs'}]);
    assert.throws(()=>memberFolders(member(rule(''),rule('docs','exclude'))),/selection_unavailable/);
    assert.throws(()=>memberFolders(member(rule('tools','repository'))),/selection_unavailable/);
    assert.throws(()=>memberFolders(member({...rule(''),review:'root_replaced'})),/group_review_required/);
    assert.equal(includesFolder(member(rule('docs','exclude'))),false);
    assert.equal(includesFolder(member(rule('docs','exclude'),rule(''))),true);
    assert.throws(()=>memberFolders({...member(rule('')),index_id:'idx_'+'91'.repeat(16)}),/crossed_group_rule/);
    assert.deepEqual(validateGroupRules([rule('docs'),rule('docs/private','exclude')]),[rule('docs'),rule('docs/private','exclude')]);
    for(const rules of [[],[rule('docs','exclude')],[rule('docs','exact')],Array.from({length:129},(_,i)=>rule(String(i)))])assert.throws(()=>validateGroupRules(rules),/invalid_group_rules/);
    assert.throws(()=>validateGroupRules([rule('docs'),rule('docs')]),/duplicate_group_rule/);
    for(const path of ['a\\b','a:b','a\0b','a//b','/a','a/','a/../b','./a','é'.repeat(2049)])assert.throws(()=>validateGroupRules([rule(path)]),/invalid_catalog_location/);
});
test('source policy selectors keep all native atoms, reject duplicates and match Rust UTF-8/control boundaries',()=>{
    const atoms=[{source_root_id:source,kind:'subtree' as const,path:''},{source_root_id:'src_'+'91'.repeat(16),kind:'exact' as const,path:'a\n\u0085b'}];
    assert.deepEqual(validateCatalogScope(atoms),atoms);
    assert.throws(()=>validateCatalogScope([...atoms,{...atoms[0]}]),/duplicate_membership_scope/);
    assert.doesNotThrow(()=>validateCatalogScope([{source_root_id:source,kind:'exact',path:'é'.repeat(2048)}]));
    assert.throws(()=>validateCatalogScope([{source_root_id:source,kind:'exact',path:'é'.repeat(2049)}]),/invalid_membership_scope/);
    assert.doesNotThrow(()=>validateCatalogScope(Array.from({length:128},(_,i)=>({source_root_id:source,kind:'exact',path:String(i)}))));
    assert.throws(()=>validateCatalogScope(Array.from({length:129},(_,i)=>({source_root_id:source,kind:'exact',path:String(i)}))),/invalid_membership_scope/);
    for(const path of ['a\\b','a:b','a\0b','a//b','/a','a/','a/../b','./a'])assert.throws(()=>validateCatalogScope([{source_root_id:source,kind:'exact',path}]),/invalid_membership_scope/);
    for(const name of ['a\u0080b','a\u009fb','a\u007fb','a\nb'])assert.throws(()=>validateCatalogOperation({...operation,name}),/invalid_catalog_name/);
    assert.doesNotThrow(()=>validateCatalogOperation({...operation,name:'a\u2028b'}));
    assert.doesNotThrow(()=>validateCatalogOperation({...operation,name:'\ufeff'}),'Rust White_Space excludes the ECMAScript BOM');
});
test('UI operation subset and serialized field catalogs agree with native Core contracts',()=>{
    const core=readFileSync(resolve(__dirname,'../../../..','crates/airk-core/src/catalog_management.rs'),'utf8');
    const snake=(name:string)=>name.replace(/[A-Z]/g,(letter,at)=>`${at?'_':''}${letter.toLowerCase()}`);
    const variants=[...core.slice(core.indexOf('pub enum CatalogOperation'),core.indexOf('pub struct CatalogRequest')).matchAll(/^    ([A-Z][A-Za-z]+) \{/gm)].map(match=>snake(match[1]));
    assert.ok(CATALOG_UI_OPERATIONS.every(value=>variants.includes(value)));
    const supported=[
        {operation:'create_group',id:project,name:'New',rules:[{at:{index_id:index,source_root_id:source,path:''},mode:'subtree'}]},operation,
        {operation:'set_group_rules',id:project,expected_scope_revision:1,rules:[{at:{index_id:index,source_root_id:source,path:'docs'},mode:'subtree'},{at:{index_id:index,source_root_id:source,path:'docs/private'},mode:'exclude'}]},
        {operation:'set_agent_availability',id:index,expected_revision:null,enabled:true,exclusions:[{index_id:index,source_root_id:source,path:'drafts'}]},
        {operation:'delete_project',id:project,expected_definition_revision:1,expected_scope_revision:1,expected_defaults_revision:1},
        {operation:'rename_index',id:index,expected_definition_revision:1,name:'New'},
        {operation:'set_project_defaults',project_id:project,expected_defaults_revision:1,index_ids:[index]},
        {operation:'set_context',expected_revision:null,context:{id:'ctx_'+'11'.repeat(16),host:'22'.repeat(32),key:'33'.repeat(32),kind:'empty',name:'Empty window',revision:1,project_ids:[],index_ids:[]}},
        {operation:'delete_context',id:'ctx_'+'11'.repeat(16),expected_revision:1},
        nativeSourceOperation(),
        {operation:'retire_index',id:index,expected_definition_revision:1,expected_source_revision:1,reason:{reason:'explicit'}},
        nativePolicyOperation(),
    ];
    assert.deepEqual(supported.map(value=>value.operation).sort(),[...CATALOG_UI_OPERATIONS].sort());
    for(const value of supported){
        assert.deepEqual(validateCatalogOperation(value),value);assert.throws(()=>validateCatalogOperation({...value,unexpected:true}),/fields/);
        const nativeName=value.operation.split('_').map(part=>part[0].toUpperCase()+part.slice(1)).join('');
        const block=new RegExp(`    ${nativeName} \\{([\\s\\S]*?)^    \\}`, 'm').exec(core);
        assert.ok(block,nativeName);
        const nativeFields=[...block![1].matchAll(/^        ([a-z_]+):/gm)].map(match=>match[1]).sort();
        assert.deepEqual(Object.keys(value).filter(key=>key!=='operation').sort(),nativeFields,`complete ${nativeName} field catalog`);
    }
    assert.throws(()=>validateCatalogOperation({...operation,id:index}),/invalid_catalog_id/);
    assert.throws(()=>validateCatalogOperation({...operation,name:'é'.repeat(129)}),/invalid_catalog_name/);
    assert.throws(()=>validateCatalogOperation({...operation,expected_definition_revision:0}),/revision/);
    const service=readFileSync(resolve(__dirname,'../../../..','crates/airk-core/src/service.rs'),'utf8');
    for(const variant of ['CatalogPage','CatalogDetail','CatalogContext','CatalogPreview','CatalogApply','CatalogReceipt'])assert.match(service,new RegExp(`\\b${variant} \\{`));
    const contextKinds=['folder','workspace','empty','untitled','legacy_pending'];
    const nativeCatalog=readFileSync(resolve(__dirname,'../../../..','crates/airk-core/src/index_catalog.rs'),'utf8');
    const kindBlock=/pub enum ContextKind \{([\s\S]*?)^\}/m.exec(nativeCatalog);assert.ok(kindBlock);
    assert.deepEqual([...kindBlock![1].matchAll(/^    ([A-Z][A-Za-z]+),/gm)].map(match=>snake(match[1])),contextKinds);
    for(const kind of contextKinds){
        assert.doesNotThrow(()=>validateCatalogOperation({operation:'set_context',expected_revision:null,context:{id:'ctx_'+'11'.repeat(16),host:'22'.repeat(32),key:'33'.repeat(32),kind,name:'Context',revision:1,project_ids:[],index_ids:[]}}));
    }
    assert.throws(()=>validateCatalogOperation({operation:'set_context',expected_revision:null,context:{id:'ctx_'+'11'.repeat(16),host:'22'.repeat(32),key:'33'.repeat(32),kind:'empty',name:'Context',revision:2,project_ids:[],index_ids:[]}}),/next_context_revision/);
});
function catalogObjectForTest(input:unknown):CatalogObject {assert.ok(input&&typeof input==='object'&&!Array.isArray(input));return input as CatalogObject;}

test('native host context descriptors preserve complete results and enforce identity, schema and 16 KiB bounds',()=>{
    const host='22'.repeat(32),key='33'.repeat(32),context={id:'ctx_'+'11'.repeat(16),host,key,kind:'empty',name:'Empty window',revision:2,project_ids:[],index_ids:[],future_context_field:{preserved:true}};
    const descriptor={schema:1,namespace,host,key,catalog_revision:3,context,future_descriptor_field:{full:['native','object']}};
    assert.equal(validateNativeHostContext(descriptor),descriptor);
    assert.doesNotThrow(()=>validateNativeHostContext({...descriptor,context:null}));
    for(const value of [{...descriptor,schema:2},{...descriptor,namespace:'bad'},{...descriptor,host:'bad'},{...descriptor,key:'bad'},
        {...descriptor,context:{...context,host:'44'.repeat(32)}},{...descriptor,context:{...context,key:'44'.repeat(32)}},
        {...descriptor,context:{...context,revision:4}},{...descriptor,catalog_revision:0},{...descriptor,future_descriptor_field:'x'.repeat(16384)}]){
        assert.throws(()=>validateNativeHostContext(value));
    }
    const response={status:'catalog_host_context',descriptor,extra_response_field:{preserved:true}};
    const copied=JSON.parse(catalogExport({generation:1,busy:false,outcome:response}));assert.deepEqual(copied.outcome,response);
});
