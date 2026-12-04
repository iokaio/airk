// SPDX-License-Identifier: Apache-2.0
import { useLayoutEffect, useRef, useState } from 'preact/hooks';
import type { ContextItem } from '../../ui/src/workbench/composeDraft';
import { dispositionEvidence, dispositionMessage } from '../../ui/src/workbench/disposition';
import { indexedSourceLabel } from '../../ui/src/workbench/roleReview';
import { emptyRunDraft, runLabels, worksheetPassages, type RunDraft, type RunFlow, type TurnReport } from '../../ui/src/workbench/runReview';
import { workbench } from './graphicalWorkbench';
import { composerIndexes, projectSelection } from './projectSpace';
import { saveProjectReview, type SaveAttempt } from './ProjectDispositions';
import type { KnownSpace } from './recordBrowser';

export function RunEvidenceReview(props:{flow:RunFlow;project:KnownSpace;items:readonly ContextItem[];report?:TurnReport;
  add(item:ContextItem):boolean;update(item:ContextItem):void;search():void}) {
  const {flow,project,report}=props, labels=runLabels[flow];
  const [draft,setDraft]=useState<RunDraft>(emptyRunDraft);
  const [editing,setEditing]=useState(false), [inspecting,setInspecting]=useState<'source'|'log'|'candidate'>();
  const [busy,setBusy]=useState(false), [message,setMessage]=useState(''), [saved,setSaved]=useState('');
  const members=composerIndexes(project);
  const [index,setIndex]=useState(members[0]?.id ?? '');
  const items=props.items.filter(item=>!item.evidence.removed && 'index_id' in item.evidence.origin);
  const item=(key:string)=>items.find(value=>value.key===key);
  const source=item(draft.source), log=item(draft.log), candidate=item(draft.candidate);
  const inspected=inspecting==='log'?log:inspecting==='candidate'?candidate:inspecting==='source'?source:undefined;
  const output=flow==='worksheet'?worksheetPassages(log,items):[];
  const retained=[...new Set([source,log,flow==='patch'?candidate:undefined].filter((v):v is ContextItem=>!!v))];
  const root=(value:ContextItem)=>{const origin=value.evidence.origin;
    return 'index_id' in origin ? members.find(member=>member.id===origin.index_id)?.name : undefined;};
  const ready=!!(draft.title.trim() && draft.scope.trim() && draft.followup.trim() && draft.author.trim() && index && source && log
    && source.key!==log.key && (flow!=='patch' || candidate && retained.length===3));
  const content=JSON.stringify([draft,index,retained.map(value=>value.key)]);
  const sequence=useRef(0), attempt=useRef<SaveAttempt['current']>();
  useLayoutEffect(()=>()=>{sequence.current++;},[]);
  function set(field:keyof RunDraft,value:string){setDraft(old=>({...old,[field]:value}));setMessage('');}
  async function save(){
    if (!ready || busy || flow==='worksheet') return;
    const ticket=++sequence.current;
    setBusy(true);setMessage('');
    try {
      const selection=projectSelection(project,members.map(member=>member.id));
      const text=[draft.title,labels.disposition,draft.scope,'Open follow-up · '+draft.followup,
        ...retained.map(value=>(value===source?labels.source:value===candidate?'Candidate':labels.log)+' · '+indexedSourceLabel(value))].join('\n\n');
      const receipt=await saveProjectReview(project,index,{action:'save',disposition:flow==='patch'?'offer_patch':'hold_sign_off',
        author:draft.author.trim(),text,evidence:dispositionEvidence(retained,selection)},attempt);
      if (ticket!==sequence.current) return;
      if(receipt.status==='saved'){
        setSaved(content);setMessage('Saved '+receipt.id+' with '+receipt.evidence.length+' citations.'+(receipt.evidence_omitted?' Recording policy omitted selected evidence.':''));
      }else setMessage(receipt.status==='recording_off'?'Recording is off for review notes.':'Save was not confirmed.');
    } catch(error) {if(ticket===sequence.current)setMessage(dispositionMessage(error instanceof Error?error.message:'Save was not confirmed.'));}
    finally {if(ticket===sequence.current)setBusy(false);}
  }
  const field=(key:keyof RunDraft,label:string)=><label>{label}<input data-run-field={key} value={draft[key]} onInput={e=>set(key,e.currentTarget.value)}/></label>;
  const pick=(key:'source'|'candidate'|'log',label:string)=><label>{label}<select data-run-field={key} value={draft[key]} onChange={e=>set(key,e.currentTarget.value)}>
    <option value="">Choose an indexed source</option>{items.map(value=><option key={value.key} value={value.key}>{root(value)} · {indexedSourceLabel(value)}</option>)}</select></label>;
  const editor=editing && <fieldset class="wk-review-editor" disabled={busy}><legend>Review details</legend>
    {field('title','Review title')}{pick('source',labels.source)}{pick('log',labels.log)}
    {flow==='patch' && pick('candidate','Candidate file')}{field('scope','Build, fixture and review scope')}{field('followup','Open follow-up')}
    {flow==='worksheet'?<>{field('presentLabel','Inclusion check name')}{field('present','Text expected in the output')}
      {field('absentLabel','Exclusion check name')}{field('absent','Text expected to be absent')}{field('followupLabel','Open check name')}</>:<>
      {field('author','Recorded by')}<label>Save in index<select data-run-index value={index} onChange={e=>setIndex(e.currentTarget.value)}>
        {members.map(member=><option key={member.id} value={member.id}>{member.name}</option>)}</select></label>
      <p>Saving records the review text, follow-up and qualified citations under the current recording policy.</p></>}
    <button type="button" onClick={()=>setEditing(false)}>Done editing</button></fieldset>;
  return <>{workbench.RunReview({flow,draft,report,log,output,candidate:candidate && indexedSourceLabel(candidate),ready,saved:saved===content,
    action:<button type="button" class="wk-primary" data-run-action={flow} disabled={flow==='worksheet'?!log:!ready || busy} onClick={()=>flow==='worksheet'?setInspecting(inspecting==='log'?undefined:'log'):void save()}>{labels.action}</button>,
    settings:<button type="button" class="wk-link" disabled={busy} onClick={()=>setEditing(!editing)} aria-expanded={editing}>Edit review</button>,
    feedback:<>{editor}{message && <p role="status">{message}</p>}</>})}
    {workbench.Source(source?.title ?? labels.source,source?<p>{root(source)} · {indexedSourceLabel(source)}</p>:<p>Choose a source from the current project in Edit review.</p>,
      <><div class="wk-source-actions"><button type="button" disabled={!source} onClick={()=>setInspecting(inspecting==='source'?undefined:'source')}>
        {flow==='patch'?'Open governing passage':'Open earlier worksheet'}</button>
        <button type="button" onClick={()=>source?props.add(source):props.search()}>+ Add to context</button>
        <button type="button" disabled={!source} onClick={()=>source && props.update({...source,evidence:{...source.evidence,pinned:!source.evidence.pinned}})}>{source?.evidence.pinned?'Unpin from brief':'Pin to brief'}</button>
        {candidate && <button type="button" onClick={()=>setInspecting('candidate')}>Inspect candidate</button>}</div>
        {inspected && <section class="wk-inspector"><code>{root(inspected)} · {indexedSourceLabel(inspected)}</code>{inspecting==='log' && flow==='worksheet'?output.map(value=><div key={value.key}><small>{indexedSourceLabel(value)}</small><pre>{value.evidence.original_text}</pre></div>):<pre>{inspected.evidence.original_text}</pre>}</section>}</>,
      source && root(source),flow==='worksheet'?'Current source':labels.source)}</>;
}
