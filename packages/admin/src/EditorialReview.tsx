// SPDX-License-Identifier: Apache-2.0
import { useLayoutEffect, useRef, useState } from 'preact/hooks';
import { evidenceText, type ContextItem } from '../../ui/src/workbench/composeDraft';
import { dispositionEvidence, dispositionMessage } from '../../ui/src/workbench/disposition';
import { blankReview, reviewLabels, reviewNote, reviewStatus, type ReviewDraft, type ReviewFlow, type ReviewStep } from '../../ui/src/workbench/editorialReview';
import { indexedSourceLabel } from '../../ui/src/workbench/roleReview';
import { workbench } from './graphicalWorkbench';
import { composerIndexes, projectSelection } from './projectSpace';
import { saveProjectReview, type SaveAttempt } from './ProjectDispositions';
import type { KnownSpace } from './recordBrowser';

export function EditorialReview(props: { project: KnownSpace; flow: ReviewFlow; step: ReviewStep; items: readonly ContextItem[];
  next():void; search():void; add(item:ContextItem):boolean; update(item:ContextItem):void; ownerChanged(owner:string):void }) {
  const {project,flow,step} = props, labels = reviewLabels(flow,step);
  const [draft,setDraft] = useState<ReviewDraft>(blankReview);
  const [editing,setEditing] = useState(false);
  const [inspection,inspect] = useState<'current'|'governing'>();
  const [saved,setSaved] = useState<{draft:ReviewDraft;index:string;items:readonly ContextItem[]}>();
  const members = composerIndexes(project);
  const [index,setIndex] = useState(members[0]?.id ?? '');
  const [busy,setBusy] = useState(false), [message,setMessage] = useState('');
  const version = useRef(0), attempt = useRef<SaveAttempt['current']>();
  useLayoutEffect(()=>()=>{version.current++;},[]);
  const items = props.items.filter(item=>!item.evidence.removed);
  const governing = items.find(item=>item.key===draft.source);
  const redline = flow==='wording' && step==='draft';
  const source = redline ? items.find(item=>item.key===draft.editedSource) : governing;
  const inspected = inspection==='governing' ? governing : inspection==='current' ? source : undefined;
  useLayoutEffect(()=>inspect(undefined),[step,source?.key,governing?.key]);
  useLayoutEffect(()=>props.ownerChanged(draft.owner),[draft.owner,props.ownerChanged]);
  function rootName(item?:ContextItem) {
    const origin=item?.evidence.origin;
    return origin && 'index_id' in origin ? members.find(member=>member.id===origin.index_id)?.name : undefined;
  }
  const sourceRoot=rootName(source);
  const ready = !!(rootName(governing) && draft.subject.trim() && draft.firstText.trim() && draft.secondText.trim() && draft.owner.trim() && draft.rationale.trim());
  function edit<K extends keyof ReviewDraft>(field:K,value:ReviewDraft[K]) {
    setDraft(prior=>({...prior,[field]:value}));setMessage('');
  }
  async function save() {
    if (!ready || busy || !index || !draft.author.trim()) return;
    const ticket = ++version.current;
    setBusy(true);setMessage('');
    try {
      const selection = projectSelection(project,members.map(member=>member.id));
      const result = await saveProjectReview(project,index,{action:'save',disposition:labels.disposition,
        author:draft.author.trim(),text:reviewNote(flow,draft),evidence:dispositionEvidence(items,selection)},attempt);
      if (ticket !== version.current) return;
      if (result.status==='saved') {
        setSaved({draft,index,items:props.items});
        setMessage('Saved '+result.id+' with '+result.evidence.length+' citations.'+
          (result.evidence_omitted?' Recording policy omitted selected evidence.':''));
      }
      else setMessage(result.status==='recording_off'?'Recording is off for review notes.':'Save was not confirmed.');
    } catch(error) {
      if(ticket===version.current)setMessage(dispositionMessage(error instanceof Error ? error.message : 'Save was not confirmed.'));
    } finally {if(ticket===version.current)setBusy(false);}
  }
  const field=(key:keyof ReviewDraft,label:string,long=false)=><label key={key}>{label}{long
    ? <textarea data-review-field={key} value={draft[key]} onInput={e=>edit(key,e.currentTarget.value)} rows={2}/>
    : <input data-review-field={key} value={draft[key]} onInput={e=>edit(key,e.currentTarget.value)}/>}</label>;
  const settings = <button type="button" class="wk-link" disabled={busy} aria-expanded={editing} onClick={()=>setEditing(!editing)}>Edit review</button>;
  const sourcePicker = (key:'source'|'editedSource', label:string) => <label>{label}<select data-review-field={key} value={draft[key]} onChange={e=>edit(key,e.currentTarget.value)}>
    <option value="">Select an indexed passage</option>{items.filter(item=>'index_id' in item.evidence.origin).map(item=>
      <option key={item.key} value={item.key}>{indexedSourceLabel(item)}</option>)}</select></label>;
  const editor = editing ? <fieldset class="wk-review-editor" disabled={busy}><legend>Review details</legend>
    {field('subject','Question or section')}{field('firstTitle',labels.first+' title')}{field('firstText',labels.first,true)}
    {flow==='architecture' && field('firstWork','Work required for the recommendation')}
    {field('secondTitle',labels.second+' title')}{field('secondText',labels.second,true)}
    {flow==='architecture' && field('secondWork','Work required for the alternative')}{field('owner',labels.owner)}{field('rationale',flow==='architecture'?'Rationale and approval status':'Scope of the evidence',true)}
    {field('revisions','Cited revisions',true)}{field('author','Recorded by')}
    {sourcePicker('source','Governing source')}
    {flow==='wording' && <>{sourcePicker('editedSource','Guide passage being edited')}{field('openIssue','Open follow-up')}</>}
    <label>Save in index<select value={index} onChange={e=>{setIndex(e.currentTarget.value);setMessage('');}}>
      {members.map(member=><option value={member.id} key={member.id}>{member.name}</option>)}</select></label>
    <button type="button" onClick={()=>setEditing(false)}>Done editing</button></fieldset> : null;
  const status=reviewStatus(flow,step,ready && !!draft.author.trim() && !!index,
    !!saved && saved.draft===draft && saved.index===index && saved.items===props.items);
  return <>{workbench.Review({flow,step,draft,status,editor:settings,action:<>{redline &&
    <button type="button" disabled={!governing} onClick={()=>inspect(inspection==='governing'?undefined:'governing')}>Inspect cited revision</button>}<button type="button" class="wk-primary" data-review-action={step}
    disabled={busy || (step==='decision' && (!ready || !draft.author.trim() || !index))}
    onClick={()=>step==='draft'?props.next():void save()}>{labels.action}</button></>,
    feedback:<>{editor}{message && <p role="status">{message}</p>}{step==='decision' && !ready && <p>Choose a governing source and complete the review before saving.</p>}</>})}
    {workbench.Source(source?.title ?? (redline?'Choose the guide passage':'Choose a governing source'),source
      ? <p>{sourceRoot} · {indexedSourceLabel(source)}</p> : <p>Select a passage from search and link it in Edit review.</p>,
      <><div class="wk-source-actions"><button type="button" disabled={!source} onClick={()=>inspect(inspection==='current'?undefined:'current')}>{flow==='wording' && step==='decision'?'Open cited passage':'Inspect source →'}</button>
        <button type="button" onClick={()=>{if(source)props.add(source);else props.search();}}>+ Add to context</button><button type="button" disabled={!source} onClick={()=>{
          if(source)props.update({...source,evidence:{...source.evidence,pinned:!source.evidence.pinned}});}}>{source?.evidence.pinned?'Unpin from brief':'Pin to brief'}</button></div>
        {inspected && <section class="wk-inspector"><code>{indexedSourceLabel(inspected)}</code><pre>{evidenceText(inspected.evidence)}</pre></section>}</>,
      sourceRoot && sourceRoot+' · indexed')}</>;
}
