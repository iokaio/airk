// SPDX-License-Identifier: Apache-2.0
import { strict as assert } from 'node:assert';
import { test } from 'node:test';
import type { CaseWitness, ProjectDispositionOutcome, ProjectDispositionRequest } from '../generated/i2';
import type { ContextDraft } from '../workbench/contracts';
import { parseReviewListMessage, parseReviewMessage, type ReviewIntent, type ReviewMessage } from '../workbench/reviewIntents';
import { ScopedReviewOperations, type ReviewContext } from '../workbench/reviewOperations';

const hex=(n:string)=>n.repeat(32), scope='a'.repeat(64), project='prj_'+hex('1'), index='idx_'+hex('2'), root='src_'+hex('3');
const source=hex('4'), record=hex('5'), run=hex('6'), digest='b'.repeat(64);
const locator={index_id:index,source_root_id:root,source_relative_path:'notes.md',publication:'test-revision',content_sha256:null,lines:{first:2,last:5}};
const excerpt='Captured café passage.\n';
const save:ReviewIntent={action:'save',disposition:'accept_wording',author:'Editor',text:'Approved wording',items:[source]};
const msg=(intent:ReviewIntent,id=record):ReviewMessage=>({type:'review.call',project,index,scope,id,ticket:hex('7'),intent});
function fixture() {
    const selection={namespace:hex('8'),expected_catalog_revision:9,index_ids:[index],project_ids:[project]};
    const item={nativeId:source,removed:false,revision:'test-revision',lines:locator.lines,text:excerpt,sourceHash:digest,
        origin:{...locator,project_ids:[project],publication:{token:'test-revision'}}} as unknown as ContextDraft;
    let context:ReviewContext|undefined={selection,items:[item],project:{id:project,name:'Project',namespace:selection.namespace,revision:9,binding:scope,
        members:[{id:index,name:'Manuscript',roots:[{id:root,path:'workspace',missing:false}]}]}};
    const controls={confirm:async (_title:string,_detail:string)=>true,call:async (_project:string,req:ProjectDispositionRequest)=>
        ({status:'saved',id:req.id,saved_at_ms:123,retention:{expires_at_ms:null,mode:'until_removed'},capture:null,evidence:[],evidence_omitted:false} as ProjectDispositionOutcome)};
    const writes:ProjectDispositionRequest[]=[];
    const port=new ScopedReviewOperations({current:()=>context,confirm:(...args)=>controls.confirm(...args),
        call:async(project,request)=>{writes.push(structuredClone(request));return controls.call(project,request);}});
    return {port,writes,controls,selection,item,replace:(value:ReviewContext|undefined)=>{context=value;},context:()=>context!};
}

test('editor accepts only closed review intents with bounded opaque selectors',()=>{
    assert.deepEqual(parseReviewMessage({...msg(save)}),msg(save));
    const list = { type: 'review.list', ticket: hex('7'), project, index, scope, cursor: 'retained-page' };
    assert.deepEqual(parseReviewListMessage(list), list);
    for (const change of [{ cursor: 'x'.repeat(4097) }, { scope: 'changed' }, { index: 'unknown' }, { selection: {} }]) {
        assert.equal(parseReviewListMessage({ ...list, ...change }), undefined);
    }
    for (const change of [{selection:{}},{scope:'stale'},{ticket:hex('0')},{intent:{...save,locator}},
        {intent:{...save,items:[source,source]}},{intent:{...save,text:'a'.repeat(256*1024)}},
        {intent:{...save,disposition:'accept_case'}},{intent:{action:'invoke',argv:['records']}}]) {
        assert.equal(parseReviewMessage({...msg(save),...change}),undefined);
    }
});

test('a review saves no citation that AIRK has not confirmed for this window',async()=>{
    const f=fixture(), asked:string[]=[];
    f.controls.confirm=async title=>{asked.push(title);return true;};
    f.replace({...f.context(),unconfirmed:true});
    await assert.rejects(Promise.resolve().then(()=>f.port.perform(msg(save))),/has not confirmed that this window can still read the selected evidence/);
    assert.deepEqual([f.writes,asked],[[],[]]);
    f.replace({...f.context(),unconfirmed:false});
    await f.port.perform(msg(save));
    assert.equal(f.writes.length,1);
});

test('save reconstructs native citations and grant, retains the retry ID, and shows the exact submitted note',async()=>{
    const f=fixture();
    const notices:string[]=[];
    f.controls.confirm=async(title,detail)=>{notices.push(title+'\n'+detail);return true;};
    for(let i=0;i<2;i++) await f.port.perform(msg(save));
    assert.equal(f.writes.length,2);
    assert.deepEqual(f.writes[0],{selection:f.selection,index_id:index,id:record,request:{
        action:'save',author:'Editor',text:'Approved wording',disposition:'accept_wording',evidence:[{id:source,locator:{...locator,content_sha256:digest},excerpt}]}});
    assert.deepEqual(f.writes[1],f.writes[0]);
    assert.match(notices[0],/Manuscript[\s\S]*Accept wording[\s\S]*Author · Editor[\s\S]*Approved wording[\s\S]*notes\.md/);
});

test('a declined confirmation, replaced scope, removed citation or changed review epoch cannot write',async()=>{
    const f=fixture(), current=f.context();
    f.controls.confirm=async()=>false;
    await assert.rejects(f.port.perform(msg(save)),/cancelled/);
    f.controls.confirm=async()=>{f.replace(undefined);return true;};
    await assert.rejects(f.port.perform(msg(save)),/changed/);
    f.replace(current);
    f.controls.confirm=async()=>{f.replace({...current,items:[]});return true;};
    await assert.rejects(f.port.perform(msg(save)),/citation/);
    f.replace(current);
    f.controls.confirm=async()=>{f.port.clear();return true;};
    await assert.rejects(f.port.perform(msg(save)),/scope changed/);
    assert.equal(f.writes.length,0);
});

test('a second project cannot open a save dialog while the first confirmation is pending',async()=>{
    const f=fixture(), first=f.context(), other='prj_'+hex('9');
    let resolveDialog!:(confirmed:boolean)=>void;
    let dialogs=0;
    f.controls.confirm=async()=>{dialogs++;return new Promise<boolean>(resolve=>{resolveDialog=resolve;});};
    const pending=f.port.perform(msg(save));
    const selection={...first.selection,project_ids:[other]};
    f.replace({...first,selection,project:{...first.project,id:other}});
    await assert.rejects(f.port.perform({...msg(save),project:other}),/awaiting confirmation/);
    f.port.clear();
    await assert.rejects(f.port.perform({...msg(save),project:other}),/awaiting confirmation/);
    assert.equal(dialogs,1);
    resolveDialog(true);
    await assert.rejects(pending,/changed/);
    assert.equal(f.writes.length,0);
});

test('a dispatched editor save settles after its review admission changes', async () => {
    const f = fixture();
    let sent!: () => void, deliver!: (result: ProjectDispositionOutcome) => void;
    const dispatched = new Promise<void>(resolve => { sent = resolve; });
    const client = new Promise<ProjectDispositionOutcome>(resolve => { deliver = resolve; });
    f.controls.call = async () => { sent(); return client; };
    const saving = f.port.perform(msg(save));
    await dispatched;
    f.port.clear();
    f.replace(undefined);
    deliver({ status: 'saved', id: record, saved_at_ms: 123, retention: { expires_at_ms: null, mode: 'until_removed' },
        evidence: [{ id: source, class: 'selected_evidence', locator }], evidence_omitted: false });
    const receipt = await saving;
    assert.equal(receipt.status, 'saved');
    if (receipt.status === 'saved') {
        assert.equal(receipt.id, record);
        assert.deepEqual(receipt.evidence, []);
    }
    assert.equal(f.writes.length, 1);
});

test('a saved note reveals details only after reopen, and a stale native reply cannot reopen it',async()=>{
    const f=fixture(), detail=msg({action:'read_detail',record});
    await assert.rejects(f.port.perform(detail),/Reopen/);
    f.controls.call=async()=>({status:'found',id:record,citations:[]} as unknown as ProjectDispositionOutcome);
    await f.port.perform(msg({action:'reopen'}));
    f.controls.call=async()=>({status:'note_detail',id:record,text:'Saved note'});
    assert.equal((await f.port.perform(detail)).status,'note_detail');
    await assert.rejects(f.port.perform(msg({action:'read_detail',record:hex('d')})),/Reopen/);
    f.controls.call=async()=>{f.replace(undefined);return {status:'note_detail',id:record,text:'Private'};};
    await assert.rejects(f.port.perform(detail),/changed/);
});

test('opening a saved citation reads its native detail only from the reopened note', async () => {
    const f = fixture(), open = msg({action:'open_source', record:source});
    assert.deepEqual(parseReviewMessage({...open}), open);
    assert.equal(parseReviewMessage({...open, intent:{...open.intent, locator}}), undefined);
    await assert.rejects(f.port.perform(open), /Reopen/);
    f.controls.call = async () => ({
        status:'found', id:record, citations:[{status:'available', id:source, locator}],
    } as ProjectDispositionOutcome);
    await f.port.perform(msg({action:'reopen'}));
    await assert.rejects(f.port.perform(msg({action:'open_source', record})), /Choose a source citation/);
    f.controls.call = async () => ({status:'evidence_detail', id:source, locator, excerpt_state:'location_only'});
    assert.deepEqual(await f.port.perform(open), {status:'evidence_detail', id:source, locator, excerpt_state:'location_only'});
    assert.deepEqual(f.writes.at(-1)?.request, {action:'read_detail', record_id:source});
});

test('case acceptance binds the exact witnessed run and fixture publication to the checked inputs',async()=>{
    const f=fixture();
    const inputs={source,build:digest,fixture:digest,present:digest,absent:'c'.repeat(64)};
    const accept=msg({action:'accept_case',run,inputs,author:'Local QA',text:'Accepted'});
    await assert.rejects(f.port.perform(accept),/Inspect/);
    const witness={project_id:project,fixture:{...locator,publication:'witnessed-revision'},build:{artifact_sha256:digest,relative_path:'export',source_root_id:root,declared_revision:null},
        case_id:digest} as unknown as CaseWitness;
    f.controls.call=async()=>({status:'case_run_detail',run_id:run,receipt:witness,availability:{}} as ProjectDispositionOutcome);
    await f.port.perform(msg({action:'read_case_run',run},run));
    await assert.rejects(f.port.perform(accept),/exact case/);
    f.controls.call=async()=>({status:'case_qualified',run_id:run,case_id:digest});
    await f.port.perform(msg({action:'qualify_case',run,inputs},run));
    await assert.rejects(f.port.perform(msg({action:'accept_case',run,inputs:{...inputs,build:'d'.repeat(64)},author:'Local QA',text:'Changed'})),/exact case/);
    f.controls.call=async()=>({status:'recording_off'});
    assert.equal((await f.port.perform(accept)).status,'recording_off');
    const accepted=f.writes.at(-1)?.request;
    assert.ok(accepted?.action === 'accept_case');
    assert.equal(accepted.case.fixture.publication,'witnessed-revision');
    f.port.clear();
    await assert.rejects(f.port.perform(accept),/Inspect/);
});
