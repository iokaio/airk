// SPDX-License-Identifier: Apache-2.0
// Browser DOM adapter over retained guided inputs and owning fact/citation/native-source projections.
import {useEffect,useRef,useState} from 'preact/hooks';
import { h, type JSX } from 'preact';
import { presentationComponents } from '../../ui/src/presentation';
import {Field,NumberField,Text} from './render';
import type {ScopedReadCapture,ScopedReadObservation} from './SearchScreen';
import {guidedEvidenceRequest,guidedIndexedFiles,type GuidedEvidenceRoute,type GuidedFields} from './guidedEvidence';
import {FactHandles,factList,continueFacts} from '../../vscode/src/explorerFacts';
import {RefRegistry,originArgs} from '../../vscode/src/explorerSearch';
import type {FactListView} from '../../vscode/src/explorerContracts';
import {parseCitations} from '../../vscode/src/explorerContracts';
import type {NativeTool} from '../../ui/src/evidenceCore';
import {nativeSavedSourceState,verificationLabel,readResultBody} from '../../vscode/src/sourceVerification';
import {completeEvidenceMarkdown} from './evidenceExports';
import {publicationOf,absentFromIndex} from '../../ui/src/evidenceCore';

type Rec=Record<string,unknown>;
const rec=(v:unknown):Rec=>v!==null&&typeof v==='object'&&!Array.isArray(v)?v as Rec:{};
const names:Record<GuidedEvidenceRoute,string>={'code/symbols':'Symbols','code/references':'Textual references','code/outline':'Selected-source outline','docs/facts':'Document facts','evidence/inspector':'Inspector','evidence/checker':'Check citations'};
const kinds = {
  any: 'Any fact', requirement: 'Requirement', decision: 'Decision', design: 'Design',
  architecture: 'Architecture', feature: 'Feature', acceptance: 'Acceptance criteria', date: 'Date',
  section: 'Section', table_row: 'Table row', table_cell: 'Table cell',
};
const checkLabels: Record<string, string> = {
  unchecked: 'Unchecked', outside_collection: 'Outside the selected folder',
  not_found: 'Missing from index', line_out_of_range: 'Line outside indexed text',
  matches_index: 'Saved text verified', changed_since_index: 'Saved file changed', missing: 'Saved file missing',
};
const ui = presentationComponents<JSX.Element>(h);
const task: Record<GuidedEvidenceRoute, { action: string; description: string }> = {
  'code/symbols': { action: 'Find symbols', description: 'Find declarations in the selected indexes and see their file and line locations.' },
  'code/references': { action: 'Find text references', description: 'Find exact text in indexed files, including comments, strings and definitions.' },
  'code/outline': { action: 'Show file outline', description: 'See the headings or declarations from the indexed file.' },
  'docs/facts': { action: 'Find document facts', description: 'Find extracted facts with their original page, slide or sheet locations so you can verify them in the source.' },
  'evidence/inspector': { action: 'Inspect source', description: 'See the indexed file and when AIRK checked whether its saved copy matches.' },
  'evidence/checker': { action: 'Check citations', description: 'Check cited lines against the selected index and see when AIRK compared saved files.' },
};
export const guidedEvidenceAction = (route: GuidedEvidenceRoute) => task[route].action;
export const guidedEvidenceTitle=(route:GuidedEvidenceRoute)=>names[route];
export interface GuidedInputSnapshot {route:GuidedEvidenceRoute;fields:GuidedFields;additionalArguments:Rec}
export interface GuidedToolReport {inputs:GuidedInputSnapshot;scope:string;reads:ScopedReadObservation[];facts?:FactListView;related?:FactListView[];checks?:{citation:string;state:string;message:string}[];error?:string;historical?:boolean}
function download(name:string,text:string,type='application/json'){const url=URL.createObjectURL(new Blob([text],{type})),a=document.createElement('a');a.href=url;a.download=name;a.click();setTimeout(()=>URL.revokeObjectURL(url),0);}
export function EvidenceToolsScreen(props:{route:GuidedEvidenceRoute;scopeIdentity?:string;disabled:boolean;capture():ScopedReadCapture;active?:boolean}):JSX.Element {
 const [fields,setFields]=useState<GuidedFields>({name:'',path:'',prefix:'',kind:'requirement',exact:true,limit:props.route==='code/outline'?100:50,text:''}),[verification,setVerification]=useState(''),[busy,setBusy]=useState(false),[error,setError]=useState(''),[report,setReport]=useState<GuidedToolReport>(),[paths,setPaths]=useState<string[]>([]),[direction,setDirection]=useState<'incoming'|'outgoing'>('outgoing'),[hops,setHops]=useState(1);
 const handles=useRef(new FactHandles(new RefRegistry()));
 const lifetime=useRef({active:props.active!==false,route:props.route,epoch:0});if(lifetime.current.active!==(props.active!==false)||lifetime.current.route!==props.route){lifetime.current={active:props.active!==false,route:props.route,epoch:lifetime.current.epoch+1};}
 useEffect(()=>()=>{lifetime.current.active=false;lifetime.current.epoch++;},[]);
 const put=<K extends keyof GuidedFields>(key:K,value:GuidedFields[K])=>setFields(prior=>({...prior,[key]:value}));
 const project=props.scopeIdentity??'',stale=!!report&&(report.scope!==project||report.historical===true);
 const run=async(action?:{tool:string;args:Rec},files=false)=>{
  if(busy||props.disabled||!lifetime.current.active)return;const viewEpoch=lifetime.current.epoch;const viewCurrent=()=>{if(!lifetime.current.active||lifetime.current.epoch!==viewEpoch)throw Error('The original guided view was hidden or replaced. No further reads were sent.');};setBusy(true);setError('');const previous=action&&report?.scope===project&&!stale?report:undefined;const reads:ScopedReadObservation[]=previous?[...previous.reads]:[];let capture:ScopedReadCapture|undefined,inputs:GuidedInputSnapshot|undefined;
  try{
   const supplied=verification ? { verification } : {};inputs=previous?.inputs??{route:props.route,fields:structuredClone(fields),additionalArguments:structuredClone(supplied)};
   viewCurrent();capture=props.capture();capture.checkCurrent();const scope=project;
   const read=async(tool:string,args:Rec)=>{viewCurrent();capture!.checkCurrent();const result=await capture!.read(tool,args);viewCurrent();capture!.checkCurrent();if(result.scopeIdentity!==scope)throw Error('The displayed scope was replaced before this result returned.');reads.push(result);return result;};
   if(props.route==='evidence/checker'&&!action){
    if(capture.indexIds.length!==1)throw Error('Checking pasted paths needs one explicitly chosen index. Narrow the named sources above and apply before checking.');
    const parsed=parseCitations(fields.text),unique=[...new Set(parsed.citations.filter(c=>!c.absolute).map(c=>c.path))],byPath=new Map<string,Rec>();
    if(!parsed.citations.length)throw Error('No supported relative path:line citations were found. This is not a successful check.');
    for(const path of unique.slice(0,25)){const result=await read('file_info',{...supplied,path});const members=Array.isArray(result.logical.members)?result.logical.members.map(rec):[];if(members.length!==1||members[0].index_id!==capture.indexIds[0])throw Error('The returned member does not identify the selected index.');const body=readResultBody(members[0].result);if(!Object.keys(body).length)throw Error('The canonical member file record could not be read; the complete reply remains available.');byPath.set(path,body);}
    const checks=parsed.citations.map(c=>{const info=byPath.get(c.path),lines=info?.indexed_lines;let state='unchecked',message='AIRK couldn’t confirm the saved file.';if(c.absolute){state='outside_collection';message='Absolute and parent-relative paths are not checked.';}else if(!info){message='The check can read up to 25 distinct files.';}else if(absentFromIndex(info)){state='not_found';message='Not present in this selected index publication.';}else if(Number.isSafeInteger(lines)&&c.endLine>Number(lines)){state='line_out_of_range';message=`Beyond ${lines} indexed lines.`;}else if(Number.isSafeInteger(lines)){const hash=info.content_hash;state=typeof hash==='string'?nativeSavedSourceState(info,hash,publicationOf(info)):'unchecked';message=verificationLabel(info.source_verification);}return {citation:c.text,state,message};});
    viewCurrent();capture.checkCurrent();setReport({inputs,scope,reads,checks,...((parsed.limited||unique.length>25)?{error:[...(parsed.limited?['Citation parser limit reached; further citations were not checked.']:[]),...(unique.length>25?[`Only 25 of ${unique.length} distinct relative paths were checked; ${unique.length-25} were not checked.`]:[])].join(' ')}:{})});
   }else{
    const request=action??guidedEvidenceRequest(props.route,fields,supplied),result=await read(request.tool,request.args);
    const facts=['symbols','code_facts','references','outline','document_facts','list_files','relationships'].includes(request.tool)?factList({tool:('airk_'+request.tool) as NativeTool,args:request.args,limit:fields.limit},result.logical,publicationOf(result.logical),scope,handles.current,result.raw):undefined;
    if(files&&facts)setPaths([...new Set(facts.items.map(item=>item.path))]);
    viewCurrent();capture.checkCurrent();setReport({...previous,inputs,scope,reads,...(previous?.facts?{facts:previous.facts,related:[...(previous.related??[]),...(facts?[facts]:[])]}:facts?{facts}:{})});
   }
  }catch(failure){const message=failure instanceof Error?failure.message:String(failure);setError('AIRK couldn’t finish this read. Check the selected folder and inputs.');if(inputs)setReport({inputs,scope:project,reads,error:message});}
  finally{setBusy(false);}
 };
 const copy=async(text:string)=>{try{await navigator.clipboard.writeText(text);}catch(failure){setError(`Clipboard write failed. Select or export the complete retained result below. ${failure instanceof Error?failure.message:String(failure)}`);}};
 const save=(name:string,text:string,type?:string)=>{try{download(name,text,type);}catch(failure){setError(`Export failed; the complete result remains below. ${failure instanceof Error?failure.message:String(failure)}`);}};
 const more=async(shown:FactListView,position:number)=>{
  if(!report||!shown.more||busy||props.disabled||stale||!lifetime.current.active)return;const epoch=lifetime.current.epoch;const current=()=>{if(!lifetime.current.active||lifetime.current.epoch!==epoch)throw Error('The original guided view was hidden or replaced.');};setBusy(true);setError('');
  const reads=[...report.reads];try{const capture=props.capture(),port={call:async(tool:NativeTool,args:Rec)=>{current();capture.checkCurrent();const result=await capture.read(tool,args);current();capture.checkCurrent();reads.push(result);return {payload:result.logical,rawPayload:result.raw,publication:publicationOf(result.logical)};}};
   const next=await continueFacts(port,handles.current,report.scope,shown.more);current();capture.checkCurrent();const updated={...next,items:[...shown.items,...next.items],returned:shown.items.length+next.items.length};setReport({...report,reads,...(position===0?{facts:updated}:{related:report.related?.map((item,index)=>index===position-1?updated:item)})});
  }catch(failure){setError('AIRK couldn’t continue this evidence read. Reopen it in the current scope.');setReport({...report,reads,error:failure instanceof Error?failure.message:String(failure),historical:true});}finally{setBusy(false);}
 };
 const fileRoute=props.route==='code/outline'||props.route==='evidence/inspector';
 return <section aria-label={names[props.route]}><h2>{names[props.route]}</h2>
  <p>{task[props.route].description}</p>
  <form onSubmit={event=>{event.preventDefault();void run();}}>
   {(props.route==='code/symbols'||props.route==='code/references'||props.route==='docs/facts')&&<Field label={props.route==='docs/facts'?'Text contains':'Identifier or symbol name'} value={fields.name} onInput={value=>put('name',value)}/>}
   {props.route==='code/symbols'&&<label><input type="checkbox" checked={fields.exact} onChange={e=>put('exact',e.currentTarget.checked)}/>Match the name exactly</label>}
   {fileRoute&&<><Field label="Indexed relative source path" value={fields.path} onInput={value=>put('path',value)}/><button type="button" disabled={busy||props.disabled} onClick={()=>void run(guidedIndexedFiles(fields.prefix),true)}>Choose from indexed files</button>{paths.length>0&&<label>Indexed files<select value={fields.path} onChange={e=>put('path',e.currentTarget.value)}><option value="">Choose a source</option>{paths.map(path=><option value={path}>{path}</option>)}</select></label>}</>}
   {props.route!=='evidence/checker'&&<Field label="Path prefix (optional)" value={fields.prefix} onInput={value=>put('prefix',value)}/>}
   {props.route==='docs/facts'&&<label>Fact kind<select value={fields.kind} onChange={e=>put('kind',e.currentTarget.value)}>{Object.entries(kinds).map(([kind, label]) => <option key={kind} value={kind}>{label}</option>)}</select></label>}
   {props.route === 'evidence/checker' && <label class="airk-citation-editor">
     <span>Report or citations</span>
     <textarea value={fields.text} maxLength={65536} rows={4} onInput={event => put('text', event.currentTarget.value)} />
     <span class="muted">Example <code>guides/tides.md:12</code></span>
   </label>}
   {props.route!=='evidence/inspector'&&props.route!=='evidence/checker'&&<NumberField label="Result limit" value={fields.limit} min={1} max={100} onInput={value=>put('limit',value)}/>}
   {(props.route === 'evidence/inspector' || props.route === 'evidence/checker') &&
     <label class="field">Saved source checks
       <select value={verification} onChange={event => setVerification(event.currentTarget.value)}>
         <option value="">Use current setting</option><option value="report">Report checks</option>
         <option value="require">Require matching saved files</option><option value="off">Skip checks</option>
       </select>
     </label>}
   <button type="submit" disabled={busy||props.disabled}>{busy ? 'Checking…' : task[props.route].action}</button>
  </form>
  {busy && ui.LoadingState({ message: 'Reading indexed evidence…' })}
  {props.disabled && !props.scopeIdentity && <p>Choose and apply sources to use this tool.</p>}
  {!report && !busy && !props.disabled && !error &&
    ui.EmptyState({ title: 'Choose what to inspect' })}
  {error && <p role="alert"><Text value={error}/></p>}
  {report && <section aria-label="Guided evidence results">
    {stale && <p role="alert">Historical result from another scope. Select the current sources and read again.</p>}
    {[...(report.facts ? [report.facts] : []), ...(report.related ?? [])].map((facts, position) =>
      <section key={position} aria-label={position === 0 ? 'Facts' : 'Related facts'}>
        <h3>{position === 0 ? 'Facts found' : 'Related facts'}</h3>
        <p>{facts.returned === 0
          ? position === 0 && props.route === 'code/references' ? 'No text references matched in the files searched.' : 'No matching facts on this page.'
          : `${facts.returned} ${facts.returned === 1 ? 'result' : 'results'} shown.`}
          {facts.truncated ? ' Coverage is incomplete.' : ''}
        </p>
        {facts.items.some(item => item.symbolRef) && <div class="row">
          <label class="field">Relationship direction
            <select value={direction} onChange={event => setDirection(event.currentTarget.value === 'incoming' ? 'incoming' : 'outgoing')}>
              <option value="outgoing">References from the symbol</option>
              <option value="incoming">References to the symbol</option>
            </select>
          </label>
          <NumberField label="Relationship depth" value={hops} min={1} max={3} onInput={setHops} />
        </div>}
        {facts.items.map((item, index) => <article key={index} class="admin-fact">
          <h4><Text value={item.name || item.path} /></h4>
          <p><Text value={[item.path, item.location ?? (item.startLine ? `line ${item.startLine}${item.endLine && item.endLine !== item.startLine ? '–' + item.endLine : ''}` : '')].filter(Boolean).join(' · ')} /></p>
          {(item.signature || item.detail) && <p><Text value={item.signature ?? item.detail ?? ''} /></p>}
          <div class="actions">
            {item.ref && <button type="button" disabled={busy || props.disabled || stale} onClick={() => {
              const ref = handles.current.refs.get(item.ref!, report.scope);
              void run({ tool: 'file_info', args: { path: ref.path, ...originArgs(ref.origin) } });
            }}>Inspect indexed source</button>}
            {item.symbolRef && <button type="button" disabled={busy || props.disabled || stale} onClick={() => {
              const symbol = handles.current.symbols.get(item.symbolRef!, report.scope);
              void run({ tool: 'relationships', args: { symbol: symbol.symbolId, direction, hops, limit: 50, max_bytes: 16384, ...originArgs(symbol.origin) } });
            }}>Show relationship candidates</button>}
            <button type="button" class="secondary" onClick={() => void copy(item.startLine
              ? `${item.path}:${item.startLine}${item.endLine ? '–' + item.endLine : ''}` : item.path)}>Copy source location</button>
          </div>
        </article>)}
        {facts.more && <button type="button" disabled={busy || props.disabled || stale} onClick={() => void more(facts, position)}>Load more facts</button>}
      </section>
    )}
    {report.reads.filter(read => rec(read.request).tool === 'file_info').map((read, readNumber) => {
      const members = Array.isArray(read.logical.members) ? read.logical.members.map(rec) : [{ result: read.logical }];
      return members.map((member, memberNumber) => {
        const file = readResultBody(member.result);
        const source = rec(file.source);
        const path = [source.relative_path, file.path, rec(rec(read.request).arguments).path].find(value => typeof value === 'string');
        return <section key={readNumber + ':' + memberNumber} aria-label="Indexed source">
          <h3><Text value={typeof path === 'string' ? path : 'Selected file'} /></h3>
          {typeof source.root === 'string' && <p><Text value={source.root} /></p>}
          {member.outcome === 'failed' || file.error !== undefined ? <p role="alert">AIRK couldn’t inspect this file.</p>
            : absentFromIndex(file) ? <p>The file is missing from this indexed version.</p>
            : <>
              {typeof file.indexed_lines === 'number' && <p>{file.indexed_lines} indexed lines</p>}
              {typeof file.source_bytes === 'number' && <p>{file.source_bytes.toLocaleString()} bytes</p>}
              <p>{verificationLabel(file.source_verification)}</p>
            </>}
        </section>;
      });
    })}
    {report.checks?.length ? ui.CompactTable({
      label: 'Citation checks', rows: report.checks, key: row => row.citation + ':' + report.checks!.indexOf(row),
      columns: [
        { label: 'Citation', cell: row => <Text value={row.citation} /> },
        { label: 'Status', cell: row => checkLabels[row.state] ?? 'Check unavailable' },
        { label: 'Observation', cell: row => <Text value={row.message} /> },
      ],
    }) : null}
    {report.error && <p role="status">Some requested evidence was unavailable. See the sources above and Technical details.</p>}
    {(() => {
      const markdown = () => completeEvidenceMarkdown(report, report.reads.map(read => read.request));
      const details = {
        filename: 'airk-guided-evidence.json',
        value: report,
        extraActions: <>
          <button type="button" onClick={() => void copy(markdown())}>Copy complete guided run Markdown</button>
          <button type="button" onClick={() => save('airk-guided-evidence.md', markdown(), 'text/markdown')}>Export complete guided run Markdown</button>
        </>,
      };
      return ui.TechnicalDetails(details);
    })()}
  </section>}
 </section>;
}
