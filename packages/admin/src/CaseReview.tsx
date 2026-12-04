// SPDX-License-Identifier: Apache-2.0
import type { JSX } from 'preact';
import { useLayoutEffect, useRef, useState } from 'preact/hooks';
import type { CaseSelection, DispositionAction, ProjectDispositionOutcome } from '../../contracts-gen/i3';
import { caseReason, reviewedCase, validSha, type ReviewedInputs } from '../../ui/src/workbench/caseReview';
import { browserId, type ContextItem } from '../../ui/src/workbench/composeDraft';
import { dispositionMessage } from '../../ui/src/workbench/disposition';
import { indexedSourceLabel } from '../../ui/src/workbench/roleReview';
import { recordId } from './browserRoutes';
import { workbench } from './graphicalWorkbench';
import { projectDisposition, type SaveAttempt } from './ProjectDispositions';
import { composerIndexes, projectSelection } from './projectSpace';
import type { KnownSpace } from './recordBrowser';
import { onSessionChange } from './session';

type Run = Extract<ProjectDispositionOutcome,{status:'case_run_detail'}>;
type Summary = Extract<ProjectDispositionOutcome,{status:'case_found'}>;
const emptyInputs:ReviewedInputs = {build:'',fixture:'',present:'',absent:''};
function outcomeText(result:ProjectDispositionOutcome):string {
  if(result.status==='case_unavailable') return caseReason[result.reason];
  if(result.status==='recording_off') return 'Recording is off for Decision records.';
  if(result.status==='expired' || result.status==='missing') return 'The record is '+result.status+'.';
  return 'The service did not confirm this case.';
}

export function CaseReview(props:{project:KnownSpace; items:readonly ContextItem[]; search():void;
  report(value:JSX.Element|undefined):void; add(item:ContextItem):boolean; update(item:ContextItem):void}):JSX.Element {
  const {project} = props, members = composerIndexes(project);
  const [index,setIndex] = useState(members[0]?.id ?? '');
  const [run,setRun] = useState(''), [record,setRecord] = useState('');
  const [receipt,setReceipt] = useState<Run>(), [summary,setSummary] = useState<Summary>();
  const [savedNote,setSavedNote] = useState<string>();
  const [inputs,setInputs] = useState<ReviewedInputs>(emptyInputs);
  const [fixtureKey,setFixtureKey] = useState('');
  const [qualified,setQualified] = useState<{selection:CaseSelection;inputs:ReviewedInputs}>();
  const [author,setAuthor] = useState(''), [note,setNote] = useState('');
  const [busy,setBusy] = useState(false), [message,setMessage] = useState('');
  const [editing,setEditing] = useState(true), [inspect,setInspect] = useState(false);
  const generation = useRef(0), attempt = useRef<SaveAttempt['current']>();
  const sources = props.items.filter(item=>{
    const origin=item.evidence.origin;
    return !item.evidence.removed && 'index_id' in origin && origin.index_id===index && origin.project_ids.includes(project.id);
  });
  const fixture = sources.find(item=>item.key===fixtureKey);
  const origin = fixture?.evidence.origin;
  const fixtureOrigin = origin && 'index_id' in origin ? origin : undefined;
  function invalidate() {
    generation.current++; setBusy(false); setQualified(undefined); setMessage('');
  }
  function closeDisclosure(){
    invalidate(); setReceipt(undefined); setSummary(undefined); setSavedNote(undefined); setInspect(false);
  }
  useLayoutEffect(()=>{
    function clear(){
      closeDisclosure(); setRun(''); setRecord(''); setInputs(emptyInputs); setFixtureKey('');
      setNote(''); setAuthor(''); setEditing(true); attempt.current=undefined;
    }
    const stop=onSessionChange(clear);
    window.addEventListener('pagehide',clear);
    return ()=>{generation.current++;stop();window.removeEventListener('pagehide',clear);};
  },[]);
  useLayoutEffect(()=>{invalidate();},[fixture?.key,fixtureOrigin?.publication.token]);
  function call(id:string,request:DispositionAction) {
    return projectDisposition(project.id,{selection:projectSelection(project,[index]),index_id:index,id,request});
  }
  async function perform(work:(live:()=>boolean)=>Promise<void>){
    if(busy || !index) return;
    const ticket=++generation.current, live=()=>ticket===generation.current;
    setMessage('');setBusy(true);
    try { await work(live); }
    catch(error){if(live()){setQualified(undefined);setMessage(dispositionMessage(error instanceof Error?error.message:'The request failed.'));}}
    finally {if(live())setBusy(false);}
  }
  function showRun(){
    closeDisclosure();setEditing(true);
    void perform(async live=>{
      const result=await call(run,{action:'read_case_run',run_id:run});
      if(!live())return;
      if(result.status==='case_run_detail')setReceipt(result);
      else setMessage(outcomeText(result));
    });
  }
  function qualify(){
    if(!receipt || !fixtureOrigin)return;
    setQualified(undefined);
    void perform(async live=>{
      const selection=await reviewedCase(project.id,receipt.receipt,{index_id:index,source_root_id:fixtureOrigin.source_root_id,
        source_relative_path:fixtureOrigin.source_relative_path,publication:fixtureOrigin.publication.token,content_sha256:null,lines:null},inputs);
      if(!live())return;
      const result=await call(run,{action:'qualify_case',run_id:run,case:selection});
      if(!live())return;
      if(result.status==='case_qualified' && result.case_id===receipt.receipt.case_id) {
        setQualified({selection,inputs});setEditing(false);
      } else setMessage(outcomeText(result));
    });
  }
  function accept(){
    if(!qualified || !receipt || !fixtureOrigin || !author.trim() || !note.trim())return;
    const request={action:'accept_case',run_id:run,case:qualified.selection,author:author.trim(),text:note.trim()} as const;
    const content=JSON.stringify([projectSelection(project,[index]),request]);
    if(attempt.current?.content!==content)attempt.current={content,id:browserId()};
    const id=attempt.current.id;
    void perform(async live=>{
      const result=await call(id,request);
      if(!live())return;
      if(result.status==='case_accepted' && result.case_id===receipt.receipt.case_id) {
        setRecord(result.id);setMessage('Case accepted · Decision '+result.id);
      } else {setQualified(undefined);setMessage(outcomeText(result));}
    });
  }
  function reopen(){
    closeDisclosure();
    void perform(async live=>{
      const result=await call(record,{action:'reopen_case'});
      if(!live())return;
      if(result.status==='case_found'){setSummary(result);setEditing(false);}
      else setMessage(outcomeText(result));
    });
  }
  function showDetail(id:string){
    if(!summary)return;
    setReceipt(undefined);setSavedNote(undefined);
    void perform(async live=>{
      const result=await call(summary.id,{action:'read_case_detail',record_id:id});
      if(!live())return;
      if(result.status==='note_detail')setSavedNote(result.text);
      else if(result.status==='case_run_detail')setReceipt(result);
      else setMessage(outcomeText(result));
    });
  }
  const witness=receipt?.receipt;
  useLayoutEffect(()=>{
    if(!witness){props.report(undefined);return;}
    props.report(<section class="wk-case-activity" aria-label="Opened case receipt">
      <article><strong>Workbench · Opened case receipt</strong><p>{witness.fixture.source_relative_path}</p></article>
      <article><strong>Typed receipt · Manuscript DOCX</strong><p>{witness.assertions.filter(row=>row.outcome==='passed').length} of {witness.assertions.length} checks passed on this output.
        {' '}Build <code title={witness.build.artifact_sha256}>{witness.build.artifact_sha256.slice(0,12)}…</code>.</p></article>
      {!summary && !!note && <article><strong>Review note · Draft</strong><p>{note}</p></article>}</section>);
    return ()=>props.report(undefined);
  },[witness,note,summary,props.report]);
  const available=receipt?.availability.status==='qualified';
  const member=members.find(value=>value.id===index);
  const field=(key:keyof ReviewedInputs,label:string)=><label>{label}<input data-case-field={key} value={inputs[key]}
    onInput={e=>{invalidate();setInputs({...inputs,[key]:e.currentTarget.value});}}/></label>;
  return <><section class="wk-card wk-review wk-case" aria-label="Witnessed case">
    <div class="wk-eyebrow">{summary?'Saved Decision':'Review note'}{witness?' · Witnessed run':''}</div>
    <h2>{witness ? (witness.format==='manuscript_docx'?'Manuscript DOCX':witness.format)+' · '+witness.fixture.source_relative_path.split('/').at(-1) : 'Review a witnessed case'}</h2>
    {summary && <div class="wk-case-summary"><strong>Recorded by {summary.recorded_by}</strong>
      <p>{summary.availability.status==='qualified'?'Qualified receipt':caseReason[summary.availability.reason]}</p>
      <button disabled={busy} onClick={()=>showDetail(summary.id)}>Show saved note</button>
      <button disabled={busy} onClick={()=>showDetail(summary.evidence_id)}>Open linked receipt</button>
      {(savedNote!==undefined || receipt) && <button onClick={()=>{invalidate();setSavedNote(undefined);setReceipt(undefined);}}>Hide detail</button>}
      {savedNote!==undefined && <p class="wk-case-note">{savedNote}</p>}</div>}
    {witness && <>{workbench.Observations(witness,qualified)}
      <div class="wk-case-coverage"><strong>Coverage</strong><p>{witness.format==='manuscript_docx'?'Manuscript DOCX':witness.format} · {witness.fixture.source_relative_path} ·
        {' '}build <code title={witness.build.artifact_sha256}>{witness.build.artifact_sha256.slice(0,12)}…</code>
        {witness.build.declared_revision && <> · Declared revision {witness.build.declared_revision}</>}</p>
        {!summary && !!note && <p>{note}</p>}</div>
      {receipt?.availability.status==='unavailable' && <p role="status">{caseReason[receipt.availability.reason]}</p>}</>}
    {!summary && <div class="wk-review-controls"><button type="button" class="wk-primary" data-case-action="accept"
      disabled={busy || !qualified || !fixture || !author.trim() || !note.trim()} onClick={accept}>Accept this case</button>
      {qualified && <span class="wk-badge wk-review-status">Both observations recorded</span>}</div>}
    <button class="wk-link" data-case-action="edit" aria-expanded={editing} onClick={()=>setEditing(!editing)}>
      {editing?'Close review details':'Review details'}</button>
    {editing && <fieldset class="wk-review-editor" disabled={busy}><legend>Review details</legend>
      <label>Record index<select data-case-field="index" value={index} onChange={e=>{closeDisclosure();setIndex(e.currentTarget.value);
        setRun('');setRecord('');setFixtureKey('');setInputs(emptyInputs);setAuthor('');setNote('');}}>
        {members.map(item=><option key={item.id} value={item.id}>{item.name}</option>)}</select></label>
      <label>Witnessed run ID<input data-case-field="run" value={run} onInput={e=>{closeDisclosure();setRun(e.currentTarget.value);}}/></label>
      <button data-case-action="open" disabled={!recordId(run)} onClick={showRun}>Open witnessed receipt</button>
      {witness && !summary && <>
        <p>Check the expected inputs against the run of <code>{witness.build.relative_path}</code> for Manuscript DOCX.</p>
        <label>Indexed fixture<select data-case-field="source" value={fixtureKey} onChange={e=>{invalidate();setFixtureKey(e.currentTarget.value);}}>
          <option value="">Select a passage from context</option>{sources.map(item=><option value={item.key} key={item.key}>{indexedSourceLabel(item)}</option>)}</select></label>
        {field('build','Expected executable SHA-256')}{field('fixture','Expected fixture SHA-256')}
        {field('present','Expected present')}{field('absent','Expected absent')}
        <label>Recorded by<input data-case-field="author" value={author} onInput={e=>setAuthor(e.currentTarget.value)}/></label>
        <label>Coverage note<textarea data-case-field="note" value={note} onInput={e=>setNote(e.currentTarget.value)}/></label>
        <button data-case-action="qualify" disabled={!available || !fixture || !validSha(inputs.build) || !validSha(inputs.fixture) || !inputs.present || !inputs.absent}
          onClick={qualify}>Check this case</button></>}
      <label>Saved Decision ID<input data-case-field="record" value={record} onInput={e=>{closeDisclosure();setRecord(e.currentTarget.value);}}/></label>
      <button data-case-action="reopen" disabled={!recordId(record)} onClick={reopen}>Reopen saved Decision</button></fieldset>}
    {message && <p role="status" data-case-status>{message}</p>}
  </section>
  {workbench.Source(fixture ? member?.name+' · '+indexedSourceLabel(fixture) : 'Indexed case fixture',
    fixture ? <p>{fixture.title}</p> : <p>Choose the fixture from indexed search results.</p>,
    <><div class="wk-source-actions"><button disabled={!receipt} onClick={()=>setInspect(!inspect)}>{inspect?'Close receipt':'Open receipt'}</button>
      <button onClick={()=>fixture?props.add(fixture):props.search()}>+ Add to context</button>
      <button disabled={!fixture} onClick={()=>fixture && props.update({...fixture,evidence:{...fixture.evidence,pinned:!fixture.evidence.pinned}})}>
        {fixture?.evidence.pinned?'Unpin from brief':'Pin to brief'}</button></div>
      {inspect && witness && <dl class="wk-case-hashes"><dt>Tested build</dt><dd>{witness.build.relative_path} · {witness.build.artifact_sha256}</dd>
        <dt>Fixture</dt><dd>{witness.fixture.source_relative_path} · {witness.fixture.content_sha256}</dd>
        <dt>Output</dt><dd>{witness.output.locator} · {witness.output.content_sha256}</dd></dl>}</>)}</>;
}
