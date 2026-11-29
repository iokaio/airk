// SPDX-License-Identifier: Apache-2.0
import { ANSWER_SCHEMA, answerPartitions, isAnswerEnvelope } from '../workbenchAnswerNavigation';
import { publicationRelationLabel } from '../publications';
import { h, render, type ComponentChildren } from 'preact';
import { answerPresentation, answerStatusLine, type AnswerNode } from '../answerPresentation';
import { ANSWER_DEFAULT_BUDGET } from '../../../ui/src/answerBudget';
import { ANSWER_REQUEST_SCHEMA, answerTransportTimeout } from '../workbenchAnswerClient';
import type { ContextResponseV3 } from '../generated/arbiter';
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'preact/hooks';
import { applyWorkbenchUpdate, defaultWorkbenchFormDraft, normalizeWorkbenchFormDraft, object, openSelectionLines, parseWorkbenchMessage, toolFormArguments, validateOpenSelection, Value, EvidenceCard, WorkbenchFormDraft, WorkbenchMessage, WorkbenchState, WorkbenchTurn, workbenchToolFields } from '../workbenchContracts';
import {verificationLabel} from '../sourceVerification';
import { canonical, combinedReadDetails, discoveryDetails, markdown, materializeCapabilityMember, openSelectionArgv, searchExecutionLabel, workbenchStepReportOmissions } from '../workbenchRender';
import { agentFactViewOfTurn, MAP_FOCI, RELATED_PURPOSES, type AgentFactRead, type MapFocus, type RelatedPurpose } from '../agentFacts';
import { AgentFacts } from '../explorerWebview/agentFactsView';
import './style.css';
declare function acquireVsCodeApi(): { postMessage(message:WorkbenchMessage):void };
const vscode=acquireVsCodeApi(),send=(message:WorkbenchMessage)=>vscode.postMessage(message);
const COMMANDS=['/search','/symbols','/code-facts','/refs','/read','/outline','/files','/info','/imports','/facts','/changes --since','/status','/diagnostics','/capabilities','/context','/relationships','/help'];
const RECIPES=[['definition','Explore a definition'],['documents','Collect document evidence'],['impact','Find possible impact'],['tests','Find test mentions'],['component','Explore a component'],['readiness','Check retrieval readiness']];
function AnswerView(props: { answer: ContextResponseV3; identity: string; cards: EvidenceCard[]; disabled: boolean; member?:number }) {
    // Every located span the tree offers opens through the host's retained card for it; the renderer never names a source.
    const cardFor=(record:string,span:number)=>props.cards.find(card=>card.step===record&&card.resultPointer===`/spans/${span}`);
    const open=(record:string,span:number)=>send({type:'openAnswerCitation',turn:props.identity,record,span,...(props.member===undefined?{}:{member:props.member})});
    const show = (value: AnswerNode | string): ComponentChildren => {
        if(typeof value === 'string')return value;
        const locator=value.sourceLocator,card=locator&&cardFor(locator.record,locator.span);
        return h(value.tag, {
            ...(value.id ? { id: value.id, tabIndex: -1 } : {}),
            ...(value.citationTarget ? { type: 'button', onClick: () => { const record = document.getElementById(value.citationTarget!);
                record?.closest('details')?.setAttribute('open', ''); record?.focus(); record?.scrollIntoView({ block: 'start' }); } } : {}),
            ...(locator ? { type: 'button', class: 'source', disabled: props.disabled||!card, title: card?'Open the cited lines':'No verified source binding was returned for this span',
                onClick: () => open(locator.record,locator.span) } : {}),
        }, ...value.children.map(show));
    };
    return <>{show(answerPresentation(props.answer, props.member===undefined?props.identity:`${props.identity}-member-${props.member}`))}
        {!props.cards.length&&<p class="note">No cited span carried a verified source binding, so none can be opened here. Every returned record remains above and in copies and exports.</p>}</>;
}
interface ToolFormProps {
    state:WorkbenchState;issue:string;currentDraft:()=>WorkbenchFormDraft|undefined;
    onSelect:(tool:string)=>void;onField:(tool:string,name:string,value:string)=>void;onReset:(tool:string)=>void;onIssue:(issue:string)=>void;
}
function ToolForm({state,issue,currentDraft,onSelect,onField,onReset,onIssue}:ToolFormProps){
    const draft=normalizeWorkbenchFormDraft(state.session?.formDraft)??defaultWorkbenchFormDraft(),tool=draft.activeTool,values=draft.values[tool]??{};
    const schema=object(state.operations?.[tool]),fields=workbenchToolFields(schema,state.combinedControls);
    const submit=(execute:boolean)=>{try{const latest=currentDraft();if(!latest||latest.activeTool!==tool)throw new Error('Choose the tool form in the current session.');const args=toolFormArguments(schema,latest.values[tool]??{},state.combinedControls),scope=latest.scope,queryScope:Value={};for(const key of ['project_ids','index_ids','member_availability']){if(args[key]!==undefined){queryScope[key]=args[key];delete args[key];}}send({type:'run',input:`${tool} form`,prepare:!execute,pathPrefix:scope,plan:{steps:[{id:'form',tool,args}],path_prefix:scope,...(Object.keys(queryScope).length?{query_scope:queryScope}:{})}});onIssue('');}catch(error){onIssue(error instanceof Error?error.message:'Review the form values.');}};
    return <details class="tool-form" open><summary>Tool form</summary><div class="tool-form-toolbar"><label>Operation<select aria-label="Operation" value={tool} onChange={e=>onSelect(e.currentTarget.value)}>{Object.keys(state.operations??{}).map(name=><option value={name}>{name}</option>)}</select></label><button class="icon-button" type="button" title="Reset this tool form" aria-label="Reset this tool form" disabled={!state.session} onClick={()=>onReset(tool)}><Icon name="reset"/></button></div><form onSubmit={e=>{e.preventDefault();submit(false);}}>
        {fields.map(field=><label key={field.name}>{field.label}{field.required?' *':''}
            {field.type==='boolean'||field.values?<select aria-label={field.label} required={field.required} value={values[field.name]??''} onChange={e=>onField(tool,field.name,e.currentTarget.value)}><option value="">{field.defaultValue!==undefined?`Default (${String(field.defaultValue)})`:'Default'}</option>{field.type==='boolean'?<><option value="true">Yes</option><option value="false">No</option></>:field.values?.map(value=><option value={value}>{value}</option>)}</select>
                :<input aria-label={field.label} required={field.required} type={field.type==='integer'?'number':'text'} placeholder={field.defaultValue!==undefined?`Default: ${String(field.defaultValue)}`:undefined} min={field.minimum} max={field.maximum} minLength={field.minLength} maxLength={field.maxLength??4096} value={values[field.name]??''} onInput={e=>onField(tool,field.name,e.currentTarget.value)}/>}
            {field.description&&<small class="form-hint">{field.description}</small>}
        </label>)}
        {issue&&<p role="alert">{issue}</p>}
        <button disabled={state.busy} type="submit">Prepare form</button><button disabled={state.busy} type="button" onClick={e=>{if(e.currentTarget.form?.reportValidity()){submit(true);}}}>Run form</button>
    </form></details>;
}
function countLabel(count:Value,unit:string):string {
    const scope=typeof count.scope==='string'?count.scope.replaceAll('_',' '):'verified scope';
    if(count.scope==='verified_lexical_candidates'&&count.complete===true&&typeof count.total_matches==='number')return `${count.total_matches} ${unit} in verified lexical candidates; whole-query total unknown`;
    if(count.complete===true&&typeof count.total_matches==='number')return `${count.total_matches} ${unit} (${scope})`;
    return `${typeof count.lower_bound==='number'?`At least ${count.lower_bound} verified ${unit}`:'Total unknown'} (${scope}; total unknown)`;
}
function CombinedMemberDetails({member,display}:{member:Value;display?:import('../workbenchContracts').CapabilityFieldDisplay}){
    const [opened,setOpened]=useState(false),native=object(object(member.result).structuredContent??member.result);
    let materialized:Value|undefined,issue:string|undefined;
    if(opened){try{materialized=materializeCapabilityMember(member.result,display);}catch(error){issue=error instanceof Error?error.message:'Capability display unavailable.';}}
    const outcome=member.outcome??object(native.source_verification).status??(object(member.result).isError===true?'failed':'observed');
    return <details onToggle={event=>setOpened(event.currentTarget.open)}><summary>{typeof member.index_name==='string'?`${member.index_name} (${String(member.index_id)})`:String(member.index_id)}: {String(outcome)}{typeof member.elapsed_ms==='number'?` · ${member.elapsed_ms} ms`:''}</summary>
        <pre>{canonical({index_id:member.index_id,index_name:member.index_name,elapsed_ms:member.elapsed_ms,allocation:member.allocation,cutoff:member.cutoff,reference_bindings:member.reference_bindings})}</pre>
        {native.source_verification&&<p>{verificationLabel(native.source_verification)}</p>}{native.execution&&<p>{searchExecutionLabel(native.execution)}</p>}
        {issue&&<p class="warning">{issue} The complete original response remains available below.</p>}
        {opened&&<pre>{canonical(materialized??member.result)}</pre>}
    </details>;
}
function DiscoveryDetails({turn,state}:{turn:WorkbenchTurn;state:WorkbenchState}){
    const logical=state.metadataViews?.[turn.id]??turn.envelope??{};
    const details=useMemo(()=>discoveryDetails(logical),[logical]);
    const combined=useMemo(()=>combinedReadDetails(logical),[logical]);
    return <>{state.metadataIssues?.[turn.id]&&<p class="warning">{state.metadataIssues[turn.id]}</p>}{workbenchStepReportOmissions(turn.envelope??{})>0&&<p class="warning">{workbenchStepReportOmissions(turn.envelope??{})} step reports exceed the supported display limit. The complete original response remains in copies and exports.</p>}{combined.map(({step,result})=><section class="discovery-details" key={'combined-'+step}><h3>{step?'Combined members for '+step:'Combined members'}</h3>
        {result.schema==='airk.combined-verification/1'?<p class="note">Dated saved-source checks retain each member's complete receipt and original reference associations. Viewing them performs no new check.</p>:<p class="note">Each selected index runs once. Member publications describe an observation interval; they do not form one atomic snapshot.</p>}
        <pre>{canonical({selection:result.selection,publication_vector:result.publication_vector,rank_policy:result.rank_policy,partial:result.partial,truncated:result.truncated,error:result.error,scope_identity:result.scope_identity,binding_basis:result.binding_basis})}</pre>
        {state.capabilityDetails?.[turn.id]?.[step]?.state==='unavailable'&&<p class="warning">Shared capability fields could not be validated. Inspect the complete original response.</p>}
        {(Array.isArray(result.members)?result.members:[]).map((raw,i)=><CombinedMemberDetails key={i} member={object(raw)} display={state.capabilityDetails?.[turn.id]?.[step]}/>)}
    </section>)}{turn.envelope?.scope_observation!==undefined&&<details><summary>Recorded scope observation</summary><p class="note">Authorization identity for the returned subset; current access and publication freshness remain separate.</p><pre>{canonical(turn.envelope.scope_observation)}</pre></details>}{turn.envelope?.source_verification&&<details open><summary>{verificationLabel(turn.envelope.source_verification)}</summary><p class="note">Dated saved-byte agreement; viewing this receipt performs no new check. Unsaved editor buffers, extraction accuracy and search completeness are not certified.</p><pre>{canonical(turn.envelope.source_verification)}</pre></details>}{details.map(step=><section class="discovery-details" aria-label={`${step.tool} discovery details`} key={step.id}>
        {step.indexId&&<p class="note">Index: <code>{step.indexId}</code> | Selected Projects: {step.projectIds?.length?step.projectIds.join(", "):"not observed"}</p>}
        {step.sourceVerification&&<details open><summary>{verificationLabel(step.sourceVerification)}</summary><p class="note">Saved disk bytes only, at the original observation time. Extraction, coverage, relevance and unsaved buffers remain qualified.</p><pre>{canonical(step.sourceVerification)}</pre></details>}
        {step.scopeObservation&&<details><summary>Recorded scope observation</summary><p class="note">Authorization identity for this returned subset. This record does not establish current access or publication freshness.</p><pre>{canonical({scope_observation:step.scopeObservation})}</pre></details>}
        {step.execution&&<details open><summary>Search execution</summary>{searchExecutionLabel(step.execution)&&<p class={step.execution.incomplete===true?'warning':'note'}>{searchExecutionLabel(step.execution)}</p>}<pre>{canonical(step.execution)}</pre></details>}
        {step.readError&&<details open><summary>Read refusal</summary><pre>{canonical({error:step.readError,...(step.requestedMode!==undefined?{requested_mode:step.requestedMode}:{}),...(step.publication!==undefined?{publication:step.publication}:{})})}</pre></details>}
        {(step.semanticReadiness||step.legacyAdoption||step.discoveryReadiness)&&<details><summary>Indexed coverage observations</summary><p class="note">These observations describe the retained index and are independent of this search's execution outcome.</p><pre>{canonical({...(step.semanticReadiness?{semantic_readiness:step.semanticReadiness}:{}),...(step.legacyAdoption?{legacy_adoption:step.legacyAdoption}:{}),...(step.discoveryReadiness?{discovery_readiness:step.discoveryReadiness}:{})})}</pre></details>}
        {step.replyDetail&&<p class="note">Reply detail: {step.replyDetail==='lean'?'Lean':'Rich'}</p>}
        {step.readGuidance&&<details><summary>Guidance vocabulary and limits</summary><pre>{canonical(step.readGuidance)}</pre></details>}
        {step.profileFamilies&&<details open><summary>Effective profile families (metadata only)</summary><p class="note">Support, retention eligibility and reply inclusion are separate observations. Unavailable collection settings and unknown pending state remain unknown. This report does not establish fact counts, completeness or live-source equality.</p><pre>{canonical(step.profileFamilies)}</pre></details>}
        {step.recommendations&&<details open><summary>Recommendations and scope instructions</summary><pre>{canonical(step.recommendations)}</pre></details>}
        {step.guidance&&<details open><summary>Evidence guidance</summary><ul>{(Array.isArray(step.guidance.observations)?step.guidance.observations:[]).map((raw,i)=>{const row=object(raw);return <li key={i}><strong>{String(row.reason).replaceAll('_',' ')} ({String(row.subject).replaceAll('_',' ')}): </strong>{String(row.message)} <small>Next read: {String(row.next_read).replaceAll('_',' ')}. Basis: {String(row.basis)}.</small></li>;})}</ul>{step.guidance.truncated===true&&<p class="note">Additional guidance was omitted. Original status and coverage remain in the full response.</p>}<p class="note">Suggestions do not run tools or change indexing. Keep the original authorized scope.</p></details>}
        {!step.canFollow&&(step.definitions.length>0||step.suggestions.length>0)&&<p class="note">Re-run this investigation to enable follow-up actions from completed, publication-matched evidence.</p>}
        {step.count&&<p class="counts">{countLabel(step.count,step.tool==='references'?(step.countUnit??'matching_lines').replaceAll('_',' '):'records')}</p>}
        {step.coverage?.query_complete===false&&<p class="warning">Reference coverage is limited to verified lexical candidates. The whole-query total is unknown; identifier tokens split across indexed chunk boundaries can be missed.</p>}
        {step.tool==='references'&&step.coverage===undefined&&<p class="warning">Textual candidate matches do not establish complete reference coverage; the whole-query total is unknown.</p>}
        {step.coverage?.line_completeness==='includes_unverified_fragments'&&<p class="warning">Some extracted-text matches are fragments whose completeness as original source lines is unverified.</p>}
        {step.incompleteReason&&<p class="warning">Discovery is incomplete: {step.incompleteReason.replaceAll('_',' ')}.</p>}
        {step.more&&<p class="note">More scanning remains. Use Fetch next page when a continuation is available.</p>}
        {step.requiredRecordBytes!==undefined&&<p class="note">The next complete record needs {step.requiredRecordBytes} bytes.{!step.more?' No continuation is available; use a scoped source read or inspect the reported coverage limit.':''}</p>}
        {step.files.length>0&&<details><summary>Files in this page</summary><ul>{step.files.map(file=><li key={file.path}>{file.path}: {file.count} {(step.countUnit??'matching_lines').replaceAll('_',' ')}</li>)}</ul>{(step.filesTruncated||step.omittedFiles>0)&&<p class="warning">The file summary is incomplete. Inspect the full export and continuation coverage.</p>}</details>}
        {step.files.length===0&&step.filesTruncated&&<p class="warning">The file summary is incomplete at this budget. Inspect the reported continuation and coverage.</p>}
        {step.definitions.length>0&&<details open><summary>Definition pointers</summary><p class="note">Definitions are candidates from this same indexed publication. Only a bounded set of pointers is shown.</p>{step.definitions.map((hint,i)=><div key={i}><p>{String(hint.name??'Identifier')}: {countLabel(hint,'definition records')}</p>{(Array.isArray(hint.matches)?hint.matches:[]).map((raw,j)=>{const citation=object(object(raw).citation);return typeof hint.name==='string'&&typeof citation.path==='string'&&typeof object(raw).symbol_id==='string'&&String(object(raw).symbol_id).length>0?<button key={j} disabled={state.busy||!step.canFollow} onClick={()=>send({type:'followDefinition',turn:turn.id,step:step.id,name:String(hint.name),path:String(citation.path)})}>Inspect {hint.name} — {citation.path}</button>:null;})}</div>)}{step.omittedDefinitions>0&&<p class="note">Additional pointers remain in the full export.</p>}</details>}
        {step.suggestions.length>0&&<details open><summary>Written method targets</summary><p class="note">Follow a target for textual call candidates. These are not compiler-resolved callers.</p>{step.suggestions.map((target,i)=><div key={i}><button disabled={state.busy||!step.canFollow} onClick={()=>send({type:'followTarget',turn:turn.id,step:step.id,target:target.target})}>Find callers of {target.target}</button>{target.path&&<small>{target.path}</small>}{target.coverage&&<p class="note">{target.coverage}</p>}</div>)}{step.omittedSuggestions>0&&<p class="note">Additional targets remain in the full export.</p>}</details>}
    </section>)}</>;
}
function SelectAll({count,checked,mixed,onChange}:{count:number;checked:boolean;mixed:boolean;onChange:(checked:boolean)=>void}){
    const input=useRef<HTMLInputElement>(null);
    useLayoutEffect(()=>{if(input.current){input.current.indeterminate=mixed;}},[mixed]);
    return <label class="select-all" title="Select all matching results in this response"><input ref={input} type="checkbox" checked={checked} aria-checked={mixed?'mixed':checked} disabled={count===0} onChange={e=>onChange(e.currentTarget.checked)}/>Select all {count}</label>;
}
function Turn({turn,state}:{turn:WorkbenchTurn;state:WorkbenchState}){
    const [format,setFormat]=useState<'structured'|'json'|'markdown'>(turn.format),[show,setShow]=useState(20),[filter,setFilter]=useState(''),[selected,setSelected]=useState<string[]>([]),[edit,setEdit]=useState(false),[draft,setDraft]=useState(''),[issue,setIssue]=useState(''),[group,setGroup]=useState(false);
    const envelope=turn.envelope??{},plan=object(envelope.plan),cards=state.cards[turn.id]??[];
    const rows=useMemo(()=>{const matching=cards.filter(c=>`${c.path} ${c.text}`.toLowerCase().includes(filter.toLowerCase()));if(group)matching.sort((a,b)=>a.path.localeCompare(b.path)||a.start-b.start);return matching;},[cards,filter,group]);
    const matchingIds=new Set(rows.map(card=>card.id)),selectedMatches=rows.filter(card=>selected.includes(card.id)).length;
    const allSelected=rows.length>0&&selectedMatches===rows.length,mixedSelection=selectedMatches>0&&!allSelected;
    const selectMatching=(checked:boolean)=>setSelected(previous=>checked?[...new Set([...previous,...matchingIds])]:previous.filter(id=>!matchingIds.has(id)));
    const copyFormat=format==='json'?'json':'markdown',copySelection:WorkbenchMessage={type:'copy',turn:turn.id,format:copyFormat,cards:selected};
    const copySelectionAllowed=selected.length>0&&!!parseWorkbenchMessage(copySelection);
    const selectionTooLarge=selected.length>0&&!copySelectionAllowed;
    const copySelectionLabel=`Copy ${selected.length} selected results as ${copyFormat==='json'?'JSON':'Markdown'}`;
    const copySelectionTitle=selectionTooLarge?'Select fewer results or use Save export':copySelectionLabel;
    const selectionUi=format==='structured'&&cards.length>0;
    const selectionRow=()=><div class="selection-toolbar"><SelectAll count={rows.length} checked={allSelected} mixed={mixedSelection} onChange={selectMatching}/><button title={copySelectionTitle} aria-label={copySelectionLabel} disabled={!copySelectionAllowed} onClick={()=>send(copySelection)}>Copy selected ({selected.length})</button></div>;
    const planText=useMemo(()=>canonical(plan),[turn.envelope]);
    const formatted=useMemo(()=>format==='json'?canonical(envelope):format==='markdown'?markdown(turn,undefined,state.metadataViews?.[turn.id]??turn.envelope):'', [format,turn]);
    const publicationNotice=publicationRelationLabel(state.publicationRelations?.[turn.id]??'unknown');
    const agentView=agentFactViewOfTurn(turn.request,state.metadataViews?.[turn.id]??turn.envelope);
    const runPlan=(prepare:boolean)=>{try{const parsed=JSON.parse(draft);if(prepare){parsed.digest='';}send({type:'run',input:turn.input,prepare,plan:parsed});setIssue('');}catch{setIssue('Enter a valid JSON plan.');}};
    return <article class="turn">
        <div class="input">{turn.input}</div><time>{new Date(turn.at).toLocaleTimeString()}</time>
        {turn.selection&&<p class="note">Read named indexes and index sets: <code>{openSelectionArgv(turn.selection).join(' ')}</code></p>}
        {publicationNotice&&<p class="warning">{publicationNotice}</p>}
        {turn.error&&<p class="error" role="alert">{turn.error}</p>}
        {turn.trimmed&&<p class="warning">Saved result trimmed. Re-run to collect current evidence.</p>}
        {turn.request && <details><summary>Complete original request</summary><pre>{canonical(turn.request)}</pre></details>}

        {!!turn.nativeFailure&&<section class="result" aria-label="Original native refusal">
            <details class="complete-response"><summary>Complete original native refusal</summary><p class="note">Captured native response from this attempt. It does not certify current authorization or publication freshness.</p><pre>{canonical(turn.nativeFailure)}</pre></details>
            <footer><button onClick={()=>send({type:'copy',turn:turn.id,format:'json'})}>Copy JSON</button><button onClick={()=>send({type:'copy',turn:turn.id,format:'markdown'})}>Copy Markdown</button><button onClick={()=>send({type:'export',turn:turn.id,format:'json'})}>Save JSON export...</button><button onClick={()=>send({type:'export',turn:turn.id,format:'markdown'})}>Save Markdown export...</button></footer>
        </section>}

        {agentView&&<section class="result" aria-label="Agent facts result">
            <AgentFacts view={agentView}/>
            <footer><button disabled={state.busy} onClick={()=>send({type:'rerun',turn:turn.id})}>Read again with current evidence</button>
                <button onClick={()=>send({type:'copy',turn:turn.id,format:'json'})}>Copy JSON</button><button onClick={()=>send({type:'copy',turn:turn.id,format:'markdown'})}>Copy Markdown</button>
                <button onClick={()=>send({type:'export',turn:turn.id,format:'json'})}>Save JSON export…</button><button onClick={()=>send({type:'export',turn:turn.id,format:'markdown'})}>Save Markdown export…</button></footer>
        </section>}
        {!!turn.envelope&&!agentView&&<>
            <details><summary>Plan and evidence details</summary><button disabled={state.busy} onClick={()=>send({type:'rerun',turn:turn.id})}>Re-run with current evidence</button><pre>{planText}</pre><button onClick={()=>{setEdit(!edit);setDraft(planText);}}>Edit plan</button><button onClick={()=>send({type:'remember',turn:turn.id})}>Remember accepted inputs</button><button onClick={()=>send({type:'saveStrategy',turn:turn.id})}>Save compatible inputs to Strategies…</button></details>
            {Array.isArray(plan.steps)&&plan.steps.length>0&&['prepared','needs_input'].includes(String(envelope.status))&&<button disabled={state.busy} onClick={()=>{setEdit(true);setDraft(planText);}}>Review proposed plan</button>}
            {edit&&<div class="editor"><label>Plan JSON<textarea value={draft} onInput={e=>setDraft(e.currentTarget.value)} spellcheck={false}/></label><button onClick={()=>runPlan(true)}>Prepare edited plan</button><button disabled={state.busy} onClick={()=>runPlan(false)}>Run plan</button>{issue&&<p role="alert">{issue}</p>}</div>}
            {Array.isArray(envelope.requires_input)&&envelope.requires_input.length>0&&<div class="warning"><p>{envelope.requires_input.map(r=>String(object(r).reason??r)).join(' · ')}</p>{envelope.requires_input.flatMap(raw=>{const requirement=object(raw);return Array.isArray(requirement.choices)&&['name','path'].includes(String(requirement.field))?requirement.choices.map(choice=><button disabled={state.busy} onClick={()=>{const revised=JSON.parse(planText);revised.digest='';const target=revised.steps.find((s:any)=>s.id===requirement.step);if(target){if(requirement.field==='path'){const source=revised.steps.find((s:any)=>s.id===target.bind?.[0]?.from);if(source){source.args.path=choice;}}else{target.args.name=choice;}send({type:'run',input:turn.input,prepare:false,plan:revised});}}}>Use {String(choice)}</button>):[];})}<button disabled={state.busy} onClick={()=>send({type:'run',input:`/search ${JSON.stringify(turn.input)}`,prepare:true})}>Prepare text search</button><button disabled={state.busy} onClick={()=>send({type:'run',input:'/status',prepare:false})}>Index status</button><button disabled={state.busy} onClick={()=>send({type:'run',input:'/diagnostics',prepare:false})}>Diagnostics</button></div>}
            <section class="result"><header><span>{envelope.schema===ANSWER_SCHEMA?answerStatusLine(envelope as unknown as ContextResponseV3):String(envelope.status ?? envelope.stop ?? object(envelope.context).termination ?? 'native result')} · {envelope.schema==='airk.combined-read/1'&&isAnswerEnvelope(envelope)?`${answerPartitions(envelope).length} native members`: `${envelope.schema === ANSWER_SCHEMA && Array.isArray(envelope.records) ? envelope.records.length : cards.length} retained records`}</span><div role="group" aria-label="Output format">{(['structured','json','markdown'] as const).map(f=><button aria-pressed={format===f} onClick={()=>setFormat(f)}>{f}</button>)}</div></header>
                {Array.isArray(envelope.warnings)&&envelope.warnings.map(w=><p class="note">{String(w)}</p>)}
                {Array.isArray(envelope.completeness)&&envelope.completeness.length>0&&<p class="warning">Incomplete: {envelope.completeness.map(String).join('; ')}</p>}
                {format==='structured'?<>
                    {isAnswerEnvelope(envelope)&&<section aria-label="Native Answer partitions">
                        {envelope.schema==='airk.combined-read/1'&&<><h3>Combined Answer</h3><p>Every native member remains separate. Failed, exhausted and unqueried members do not establish coverage. The complete outer result, publication vector and whole-selection accounting remain in Complete response and every full export.</p><details><summary>Whole-selection context accounting</summary><pre>{canonical(envelope.context)}</pre></details></>}
                        {answerPartitions(envelope).map(partition=><section key={partition.member??'local'} aria-label={`Answer partition ${partition.member??'local'}`}>
                            {partition.member!==undefined&&<><h4>Index {partition.indexId??'unavailable'} · member {partition.member} · {partition.outcome}</h4></>}
                            {partition.packet?<AnswerView answer={partition.packet} identity={turn.id} member={partition.member}
                                cards={cards.filter(card=>card.answerMember===partition.member)} disabled={state.busy||partition.member!==undefined&&partition.outcome!=='complete'}/>
                                :<p>No valid locally bound current Answer packet was returned for this member. No local assessment or source authority is inferred.</p>}
                            {partition.member!==undefined&&<details><summary>Complete original member</summary><pre>{canonical(partition.raw)}</pre></details>}
                        </section>)}
                    </section>}
                    <DiscoveryDetails turn={turn} state={state}/>
                    {cards.length>0&&<details class="result-tools"><summary>Filter and group evidence{filter?` · ${rows.length} matches`:''}</summary><label class="filter">Filter retained evidence<input value={filter} onInput={e=>setFilter(e.currentTarget.value)}/></label><button aria-pressed={group} onClick={()=>setGroup(!group)}>Group by file</button><p class="counts">Showing {Math.min(show,rows.length)} of {rows.length} matching retained records.</p></details>}
                    {envelope.truncated===true&&<p class="warning">Upstream or output omissions reported.</p>}
                    {cards.length>0&&selectionRow()}
                    {cards.length>0&&selectionTooLarge&&<p class="note" role="status">Too many selected results to copy together. Select fewer results or use Save export.</p>}
                    {rows.slice(0,show).map(card=><div class="card" key={card.id}>
                        <div class="card-title"><input type="checkbox" aria-label={`Select ${card.path}:${card.start}`} checked={selected.includes(card.id)} onChange={e=>{const checked=e.currentTarget.checked;setSelected(previous=>checked?[...new Set([...previous,card.id])]:previous.filter(id=>id!==card.id));}}/><button class="source" onClick={()=>send({type:'open',turn:turn.id,card:card.id})}>{card.path}:{card.start}–{card.end}</button></div>
                        <pre>{card.text}</pre><details class="source-details"><summary>Source details</summary><small>Step: {card.step}</small><pre>{canonical({index_id:card.indexId,project_ids:card.projectIds,source_root_id:card.sourceRootId,source_relative_path:card.sourceRelativePath,location:card.location,sourceHash:card.hash,publication:card.publication})}</pre></details><button disabled={state.busy} onClick={()=>send({type:'context',turn:turn.id,card:card.id})}>Expand context</button>
                    </div>)}
                    {cards.length>0&&selectionRow()}
                    {rows.length>show&&<button onClick={()=>setShow(show+20)}>Show 20 more retained records</button>}
                    {(state.continuations?.[turn.id]??[]).map(page=><button disabled={state.busy} onClick={()=>send({type:'continue',turn:turn.id,step:page.id})}>Fetch next {page.tool} page · {page.callsRemaining} calls remain{page.requiredRecordBytes!==undefined?` · needs ${page.requiredRecordBytes} bytes`:''}</button>)}
                    <details class="complete-response" open={!cards.length}><summary>Complete response</summary><pre>{canonical(envelope)}</pre></details>
                </>:<pre>{formatted}</pre>}
                <footer>{!selectionUi&&<button onClick={()=>send({type:'copy',turn:turn.id,format:format==='json'?'json':'markdown'})}>Copy {format==='json'?'JSON':'Markdown'}</button>}
                    {!selectionUi&&selected.length>0&&<button title={copySelectionTitle} disabled={!copySelectionAllowed} onClick={()=>send(copySelection)}>Copy selected ({selected.length})</button>}
                    <button onClick={()=>send({type:'export',turn:turn.id,format:format==='json'?'json':'markdown'})}>Save export…</button>
                </footer>
            </section>
        </>}
        {!turn.envelope&&(state.busy&&state.session?.turns.at(-1)?.id===turn.id?<p role="status">{object(turn.request).schema===ANSWER_REQUEST_SCHEMA
            ?`Answer running since ${new Date(turn.at).toLocaleTimeString()}; it waits up to ${Math.round(answerTransportTimeout(object(object(turn.request).budget) as {deadline_ms:number})/1000)} s for the reply. This connection reports no loop stage yet; the reply shows every stage that ran.`
            :'Collecting evidence…'}</p>:<button disabled={state.busy} onClick={()=>send({type:'rerun',turn:turn.id})}>Re-run with current evidence</button>)}
    </article>;
}
/** Step 5.2: the facts AIRK gives agents, as turns of this session (the same reads the Explorer shows). */
function AgentFactsForm({state,onDone}:{state:WorkbenchState;onDone:()=>void}){
    const [read,setRead]=useState<AgentFactRead>('tests'),[path,setPath]=useState(''),[symbol,setSymbol]=useState(''),[change,setChange]=useState(''),[purpose,setPurpose]=useState<RelatedPurpose>('change'),[detail,setDetail]=useState(false),[focus,setFocus]=useState<MapFocus>('full'),[issue,setIssue]=useState('');
    const submit=()=>{
        const trimmed={path:path.trim(),symbol:symbol.trim(),change:change.trim()};
        const message=parseWorkbenchMessage({type:'agentFact',read,
            ...(read==='tests'?{...(trimmed.path?{path:trimmed.path}:{}),...(trimmed.symbol?{symbol:trimmed.symbol}:{})}:{}),
            ...(read==='related'?{...(trimmed.change?{change:trimmed.change}:{...(trimmed.path?{path:trimmed.path}:{}),...(trimmed.symbol?{symbol:trimmed.symbol}:{})}),purpose,...(detail?{detail:true}:{})}:{}),
            ...(read==='map'?{focus}:{})});
        if(!message){setIssue('Review the values: each is a single line within its limit.');return;}
        if(read==='tests'&&!trimmed.path){setIssue('Give the collection-relative indexed path of the code under test.');return;}
        if(read==='related'&&!trimmed.change&&!trimmed.path&&!trimmed.symbol){setIssue('Give a path or a symbol, or describe a change.');return;}
        send(message);setIssue('');onDone();
    };
    return <form onSubmit={e=>{e.preventDefault();submit();}}>
        <label>Read<select aria-label="Agent fact" value={read} onChange={e=>setRead(e.currentTarget.value as AgentFactRead)}>
            <option value="tests">Covering tests of a file or symbol</option><option value="related">What belongs with a file, symbol or change</option>
            <option value="map">Session map of this index</option><option value="sessions">Tracked agent sessions</option></select></label>
        {(read==='tests'||read==='related')&&<label>Path<input aria-label="Indexed path" maxLength={1024} placeholder="src/component/file.ts" value={path} onInput={e=>setPath(e.currentTarget.value)}/></label>}
        {(read==='tests'||read==='related')&&<label>Symbol<input aria-label="Symbol" maxLength={512} placeholder={read==='tests'?'Optional: a name the file defines':'Optional: looked up across the index'} value={symbol} onInput={e=>setSymbol(e.currentTarget.value)}/></label>}
        {read==='related'&&<><label>or Change<input aria-label="Described change" maxLength={1024} placeholder="One or two sentences: what is to be changed" value={change} onInput={e=>setChange(e.currentTarget.value)}/></label>
            <label>Purpose<select aria-label="Purpose" value={purpose} onChange={e=>setPurpose(e.currentTarget.value as RelatedPurpose)}>{RELATED_PURPOSES.map(value=><option value={value}>{value==='trace'?'trace (call path in order)':'change (what belongs together)'}</option>)}</select></label>
            <label>Detail<input type="checkbox" checked={detail} onChange={e=>setDetail(e.currentTarget.checked)}/></label></>}
        {read==='map'&&<label>Focus<select aria-label="Map focus" value={focus} onChange={e=>setFocus(e.currentTarget.value as MapFocus)}>{MAP_FOCI.map(value=><option value={value}>{value}</option>)}</select></label>}
        <p class="note">{read==='sessions'?'Read only: the sessions AIRK tracks are not specific to an index.':'Sent through the same session as every other read; the reply and every cut it reports are kept in this turn.'}</p>
        <button type="submit" class="context-submit" disabled={!state.project||state.busy}>{state.busy?'Reading…':'Read'}</button>
        {issue&&<p role="alert">{issue}</p>}
    </form>;
}
type Menu = 'history' | 'settings' | 'add' | 'selection' | 'context' | 'options' | 'forms' | 'agent';
/** (U105) Choose explicitly named indexes and index sets (read whole, as a union) instead of the window's search scope. */
function SelectionPicker({state,onDone}:{state:WorkbenchState;onDone:()=>void}){
    const choices=state.scopeChoices,current=state.openSelection;
    const known=(kind:'indexes'|'sets',id:string)=>!!(kind==='indexes'?choices?.indexes:choices?.sets)?.some(row=>row.id===id);
    const [picked,setPicked]=useState(()=>({indexes:(current?.indexes??[]).filter(id=>known('indexes',id)),sets:(current?.sets??[]).filter(id=>known('sets',id))}));
    const [typedIndexes,setTypedIndexes]=useState(()=>(current?.indexes??[]).filter(id=>!known('indexes',id)).join('\n'));
    const [typedSets,setTypedSets]=useState(()=>(current?.sets??[]).filter(id=>!known('sets',id)).join('\n'));
    const [issue,setIssue]=useState('');
    const toggle=(kind:'indexes'|'sets',id:string,checked:boolean)=>setPicked(prior=>({...prior,[kind]:checked?[...new Set([...prior[kind],id])]:prior[kind].filter(value=>value!==id)}));
    const submit=()=>{
        try{const selection=validateOpenSelection({indexes:[...picked.indexes,...openSelectionLines(typedIndexes)],sets:[...picked.sets,...openSelectionLines(typedSets)]});
            send({type:'openSelection',indexes:selection.indexes,sets:selection.sets});setIssue('');onDone();}
        catch(error){setIssue(error instanceof Error?error.message:'Review the named indexes and index sets.');}
    };
    const list=(kind:'indexes'|'sets',legend:string)=>{const rows=kind==='indexes'?choices?.indexes:choices?.sets;return rows?.length?<fieldset class="choices"><legend>{legend}</legend>{rows.map(row=><label class="check" key={row.id} title={row.id}><input type="checkbox" checked={picked[kind].includes(row.id)} onChange={e=>toggle(kind,row.id,e.currentTarget.checked)}/>{row.name??row.id}</label>)}</fieldset>:null;};
    return <section class="popover" id="search-selection" aria-label="What reads search"><h2>Search in</h2>
        <p class="note">Reads use the entry chosen in the list beside this button: a project, this window's search scope (the default), or named indexes and index sets. Name indexes and index sets here to read them whole, as a union, instead of the search scope.</p>
        {!choices?.loaded&&<button type="button" disabled={state.busy} onClick={()=>send({type:'scopeChoices'})}>Load index and index set names</button>}
        {list('sets','Index sets')}{list('indexes','Indexes')}
        <label>Other indexes (id or name, one per line)<textarea rows={2} spellcheck={false} value={typedIndexes} onInput={e=>setTypedIndexes(e.currentTarget.value)}/></label>
        <label>Other index sets (id or name, one per line)<textarea rows={2} spellcheck={false} value={typedSets} onInput={e=>setTypedSets(e.currentTarget.value)}/></label>
        {issue&&<p role="alert">{issue}</p>}
        <button type="button" disabled={state.busy} onClick={submit}>Read these indexes and index sets</button>
    </section>;
}
function Icon({name}:{name:'plus'|'history'|'settings'|'new'|'send'|'stop'|'reset'|'scope'}){
    const paths={"plus":"M12 4v16M4 12h16","history":"M5 7 9 3h7l5 5v8l-5 5H8l-5-5M3 6v6h6M12 7v5l4 2","settings":"M3 6h18M3 12h18M3 18h18M7 3l3 3-3 3-3-3zM17 9l3 3-3 3-3-3zM9 15l3 3-3 3-3-3z","new":"M4 21V7l4-4h8l4 4v14zM9 12h6M12 9v6","send":"m6 5 7 7-7 7m7-14 7 7-7 7","stop":"M7 4h10l3 3v10l-3 3H7l-3-3V7z","reset":"M4 11a8 8 0 1 1 2 7M4 5v6h6","scope":"M3 5h18M6 12h12M9 19h6"};
    return <svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter" aria-hidden="true"><path d={paths[name]}/><path class="icon-accent" d={name==='send'?'m17 9 3 3-3 3':'m19 3 2 2-2 2'}/></svg>;
}
function App(){
    const [state,setState]=useState<WorkbenchState>({projects:[],recent:[],cards:{},busy:false,save:'',persistence:true}),[input,setInput]=useState(''),[menu,setMenu]=useState<Menu>(),[history,setHistory]=useState(-1),[title,setTitle]=useState(''),[formIssue,setFormIssue]=useState('');
    const [contextQuestion,setContextQuestion]=useState(''),[contextBudget,setContextBudget]=useState(()=>JSON.stringify(ANSWER_DEFAULT_BUDGET,null,2)),[contextIssue,setContextIssue]=useState('');
    const liveState=useRef(state);liveState.current=state;
    const formDraft=normalizeWorkbenchFormDraft(state.session?.formDraft)??defaultWorkbenchFormDraft(),scope=formDraft.scope,recipe=formDraft.recipe;
    const currentDraft=():WorkbenchFormDraft|undefined=>{
        const current=liveState.current;
        if(!current.session||!state.session||current.session.id!==state.session.id||current.project!==state.project||current.session.project!==current.project||current.sessionEpoch!==state.sessionEpoch||!Number.isSafeInteger(current.sessionEpoch))return;
        return normalizeWorkbenchFormDraft(current.session.formDraft);
    };
    const changeForm=(patch:{tool?:string;field?:{name:string;value:string};scope?:string;recipe?:string},reset=false)=>{
        const current=currentDraft(),owner=liveState.current;
        if(!current||!owner.session||typeof owner.sessionEpoch!=='number'){setFormIssue('Choose the form in the current session.');return;}
        const tool=patch.tool??current.activeTool;
        if((patch.field||reset)&&tool!==current.activeTool){setFormIssue('The active form changed. Use its current controls.');return;}
        const values={...current.values};
        if(reset)delete values[tool];
        else if(patch.field)values[tool]={...values[tool],[patch.field.name]:patch.field.value};
        const nextDraft=normalizeWorkbenchFormDraft({...current,activeTool:tool,values,revision:current.revision+1,...(patch.scope!==undefined?{scope:patch.scope}:{}),...(patch.recipe!==undefined?{recipe:patch.recipe}:{})});
        if(!nextDraft){setFormIssue('These form choices exceed the saved-input limits. Shorten a field or reset an unused form.');return;}
        const fence={sessionId:owner.session.id,project:owner.session.project,epoch:owner.sessionEpoch,revision:nextDraft.revision,tool};
        const message:WorkbenchMessage=reset?{type:'resetForm',...fence}:{type:'formDraft',...fence,...(patch.field?{values:nextDraft.values[tool]}:{}),...(patch.scope!==undefined?{scope:patch.scope}:{}),...(patch.recipe!==undefined?{recipe:patch.recipe}:{})};
        if(!parseWorkbenchMessage(message)){setFormIssue('This form setting is outside the supported input limits.');return;}
        const next={...owner,session:{...owner.session,formDraft:nextDraft}};
        liveState.current=next;setState(next);setFormIssue('');send(message);
    };
    const setScope=(scope:string)=>changeForm({scope}),setRecipe=(recipe:string)=>changeForm({recipe});
    const composer=useRef<HTMLTextAreaElement>(null),transcript=useRef<HTMLDivElement>(null),menuTrigger=useRef<string>(),openMenu=useRef<Menu>();
    const plusOpen=menu==='add'||menu==='context'||menu==='options'||menu==='forms'||menu==='agent';
    const closeMenu=(restore=false)=>{setMenu(undefined);if(restore)requestAnimationFrame(()=>document.querySelector<HTMLButtonElement>(`button[aria-controls="${menuTrigger.current}"]`)?.focus());};
    const showContext=()=>{setContextQuestion(question=>question||input.trim());setContextIssue('');setMenu('context');};
    const gatherContext=(custom=false)=>{
        if(!state.project||state.busy)return;
        try{
            const message=parseWorkbenchMessage({type:'answer',question:contextQuestion,budget:custom?JSON.parse(contextBudget):structuredClone(ANSWER_DEFAULT_BUDGET)});
            if(!message)throw new Error('Provide a nonempty question within 16,384 UTF-8 bytes and every integer native budget field.');
            send(message);setContextIssue('');setContextQuestion('');if(contextQuestion===input.trim())setInput('');closeMenu(true);
        }catch(error){setContextIssue(error instanceof Error?error.message:String(error));}
    };
    const menuKeys=(event:KeyboardEvent)=>{
        const items=[...document.querySelectorAll<HTMLButtonElement>('#evidence-options [role="menuitem"]')].filter(button=>!button.disabled),position=items.indexOf(document.activeElement as HTMLButtonElement);
        if(['ArrowDown','ArrowUp','Home','End'].includes(event.key)&&items.length){event.preventDefault();const next=event.key==='Home'?0:event.key==='End'?items.length-1:event.key==='ArrowDown'?(position+1)%items.length:(position-1+items.length)%items.length;items[next]?.focus();}
        else if(event.key==='Tab'){event.preventDefault();setMenu(undefined);requestAnimationFrame(()=>{const next=event.shiftKey?document.querySelector<HTMLButtonElement>('button[aria-controls="evidence-options"]'):document.querySelector<HTMLButtonElement>('.send-button:not(:disabled)');(next??composer.current)?.focus();});}
    };
    useLayoutEffect(()=>{
        if(!plusOpen)return;
        const panel=document.getElementById('evidence-options'),selector=menu==='add'?'[role="menuitem"]:not(:disabled)':menu==='context'?'[aria-label="Context question"]':menu==='options'?'input':menu==='agent'?'[aria-label="Agent fact"]':'[aria-label="Operation"]';
        (panel?.querySelector<HTMLElement>(selector)??panel?.querySelector<HTMLButtonElement>('button'))?.focus();
    },[menu]);
    const latest=state.session?.turns.at(-1);
    // Reveal each new request from its query, including when results arrive.
    // Keep the question above its timestamp, plan and evidence. Status/save refreshes,
    // output controls and tab switches must leave the reader's position alone.
    useLayoutEffect(()=>{
        const container=transcript.current,turn=container?.lastElementChild;
        if(!container||!latest||!turn){return;}
        const target=turn.querySelector('.input')??turn;
        container.scrollTop+=target.getBoundingClientRect().top-container.getBoundingClientRect().top;
    },[state.session?.id,latest?.id,!!latest?.envelope,latest?.error]);
    openMenu.current=menu;
    const toggle=(next:Menu,event:Event)=>{menuTrigger.current=(event.currentTarget as HTMLElement).getAttribute('aria-controls')??undefined;setMenu(menu===next?undefined:next);setTitle(state.session?.title??'');};
    useEffect(()=>{const listener=(event:MessageEvent)=>{if(['state','status','saved','formDraft'].includes(event.data?.type)){setState(previous=>{const next=applyWorkbenchUpdate(previous,event.data);liveState.current=next;return next;});}else if(event.data?.type==='prefillForm'){menuTrigger.current='evidence-options';setMenu('forms');}else if(event.data?.type==='prefill'&&typeof event.data.input==='string'){setInput(event.data.input);composer.current?.focus();}};window.addEventListener('message',listener);send({type:'ready'});return()=>window.removeEventListener('message',listener);},[]);
    useEffect(()=>{setHistory(-1);setFormIssue('');},[state.session?.id]);
    useEffect(()=>{const escape=(event:KeyboardEvent)=>{if(event.key==='Escape'&&openMenu.current){event.preventDefault();setMenu(undefined);requestAnimationFrame(()=>{document.querySelector<HTMLButtonElement>(`button[aria-controls="${menuTrigger.current}"]`)?.focus();});}},outside=(event:PointerEvent)=>{if(!(event.target as Element).closest('.menu-anchor'))setMenu(undefined);};document.addEventListener('keydown',escape);document.addEventListener('pointerdown',outside);return()=>{document.removeEventListener('keydown',escape);document.removeEventListener('pointerdown',outside);};},[]);
    const run=(prepare=false)=>{const current=currentDraft();if(current&&!state.busy&&(input.trim()||current.recipe)){send({type:'run',input,prepare,pathPrefix:current.scope,...(current.recipe?{recipe:current.recipe}:{})});setInput('');setHistory(-1);setMenu(undefined);}};
    const action=(message:WorkbenchMessage)=>{send(message);if(['new','clear','fork'].includes(message.type))setInput('');setMenu(undefined);};
    return <main>
        <header class="toolbar">
            <select class="project" aria-label="Project" title="Select project" value={state.project??''} onChange={e=>action({type:'project',id:e.currentTarget.value})}><option value="" disabled>Choose project</option>{state.projects.map(p=><option value={p.id}>{p.name}</option>)}</select>
            <div class="menu-anchor"><button class="icon-button scope-button" title="Search in: the search scope, or named indexes and index sets" aria-label="Choose what reads search" aria-expanded={menu==='selection'} aria-controls="search-selection" onClick={e=>toggle('selection',e)}><Icon name="scope"/> Search in</button>
                {menu==='selection'&&<SelectionPicker state={state} onDone={()=>setMenu(undefined)}/>}
            </div>
            <div class="menu-anchor"><button class="icon-button" title="Session history" aria-label="Session history" aria-expanded={menu==='history'} aria-controls="session-history" onClick={e=>toggle('history',e)}><Icon name="history"/></button>
                {menu==='history'&&<section class="popover" id="session-history" aria-label="Session history"><h2>History</h2>{!state.recent.length&&<p>No saved sessions yet.</p>}{state.recent.map(s=><div class="history-row"><button class="history-item" onClick={()=>action({type:'recent',id:s.id})}>{s.title}<small>{s.turns} turns · {new Date(s.updatedAt).toLocaleDateString()}</small></button><button class="icon-button" aria-label={`Delete ${s.title}`} title="Delete session" onClick={()=>action({type:'delete',id:s.id})}>×</button></div>)}</section>}
            </div>
            <div class="menu-anchor"><button class="icon-button" title="Settings and session actions" aria-label="Settings and session actions" aria-expanded={menu==='settings'} aria-controls="session-settings" onClick={e=>toggle('settings',e)}><Icon name="settings"/></button>
                {menu==='settings'&&<section class="popover" id="session-settings" aria-label="Settings and session actions"><h2>Session</h2><label>Title<input maxLength={80} value={title} onInput={e=>setTitle(e.currentTarget.value)}/></label><button onClick={()=>action({type:'rename',title})}>Rename</button><button onClick={()=>action({type:'fork'})}>Fork session</button><button onClick={()=>action({type:'copy',format:'markdown'})}>Copy session as Markdown</button><button onClick={()=>action({type:'copy',format:'json'})}>Copy session as JSON</button><button onClick={()=>action({type:'export',format:'json'})}>Export session…</button>{state.save&&<p class="note">{state.save}</p>}<button onClick={()=>action({type:'retrySave'})}>Retry saving</button><details><summary>Index readiness</summary><button onClick={()=>send({type:'refresh'})}>Refresh readiness</button><p class="note">Dated saved-source checks appear with individual results.</p><pre>{state.status?canonical(state.status):'Readiness not checked'}</pre></details><button onClick={()=>action({type:'manage'})}>Review search scope</button><button onClick={()=>action({type:'help'})}>Workbench help</button><details><summary>Delete sessions</summary>{state.session&&<button onClick={()=>action({type:'delete',id:state.session!.id})}>Delete this session</button>}<button onClick={()=>action({type:'clear'})}>Clear project sessions…</button></details></section>}
            </div>
            <button class="icon-button" title="New session" aria-label="New session" onClick={()=>{action({type:'new'});setInput('');composer.current?.focus();}}><Icon name="new"/></button>
        </header>
        {state.notice&&<p class="notice" role="status">{state.notice}</p>}
        {state.openSelection&&<p class="note">Named indexes and index sets: <code>{openSelectionArgv(state.openSelection).join(' ')}</code></p>}
        {state.sourceOpen&&<details><summary>Complete source-open observation</summary><p>This dated native receipt is separate from the original query and does not promise continued freshness.</p><pre>{canonical(state.sourceOpen.observation)}</pre><button onClick={()=>action({type:'exportSourceOpen',id:state.sourceOpen!.id,format:'copy'})}>Copy complete JSON</button><button onClick={()=>action({type:'exportSourceOpen',id:state.sourceOpen!.id,format:'json'})}>Export JSON...</button></details>}
        <div class="transcript" ref={transcript}>{!state.session?.turns.length?<section class="welcome"><h1>Explore your project</h1><p>Search indexed files and collect cited evidence.</p><div class="suggestions">{['/search retry --mode lexical','/symbols EvidenceClient','/files'].map(example=><button onClick={()=>{setInput(example);composer.current?.focus();}}>{example}</button>)}</div>{!state.projects.length&&<p>No reviewed AIRK Index or Project scope is active in this window. Trust the workspace and finish setup if needed, then review and use a scope in Management. <button onClick={()=>action({type:'manage'})}>Set up an index</button></p>}</section>:state.session.turns.map(turn=><Turn key={turn.id} turn={turn} state={state}/>)}</div>
        <div class="composer">
            <p class="composer-status">{state.project ? <>Reading <strong>{state.projects.find(project=>project.id===state.project)?.name??state.project}</strong></> : 'Choose an index scope to begin.'} · {state.persistence ? state.save || 'Session saving enabled' : 'Session saving off'}</p>
            {(scope||recipe)&&<div class="compose-context">{scope&&<button title="Clear scope" onClick={()=>setScope('')}>{scope} ×</button>}{recipe&&<button title="Clear recipe" onClick={()=>setRecipe('')}>{RECIPES.find(([id])=>id===recipe)?.[1]} ×</button>}</div>}
            {input.startsWith('/')&&!input.includes(' ')&&<div class="commands" aria-label="Commands">{COMMANDS.filter(c=>c.startsWith(input)).map(c=><button onClick={()=>{setInput(`${c} `);composer.current?.focus();}}>{c}</button>)}</div>}
            <textarea ref={composer} maxLength={4096} aria-label="Request indexed evidence" placeholder={recipe?'Enter a name or statement for this recipe':'Ask about this project, or type /'} value={input} onInput={e=>{setInput(e.currentTarget.value);setHistory(-1);}} onKeyDown={e=>{
                if(e.key==='Enter'&&!e.shiftKey&&!e.isComposing){e.preventDefault();run();}
                if(e.key==='ArrowUp'&&!input&&state.session?.turns.length){e.preventDefault();const next=history<0?state.session.turns.length-1:Math.max(0,history-1);setHistory(next);setInput(state.session.turns[next].input);}
            }}/>
            <div class="compose-actions"><div class="menu-anchor add-anchor"><button class="icon-button add-button" title="Evidence options" aria-label="Evidence options" aria-haspopup={menu==='context'||menu==='options'||menu==='forms'||menu==='agent'?'dialog':'menu'} aria-expanded={plusOpen} aria-controls="evidence-options" onClick={e=>plusOpen?closeMenu():toggle('add',e)}><Icon name="plus"/></button>
                {menu==='add'&&<section class="popover above evidence-menu" id="evidence-options" role="menu" aria-label="Evidence options" onKeyDown={menuKeys}>
                    <h2 role="presentation">Evidence options</h2>
                    <div role="group" aria-label="Collect"><h3 role="presentation">Collect</h3>
                        <button type="button" role="menuitem" disabled={!state.project||state.busy} onClick={showContext}>Gather cited context…</button>
                        <button type="button" role="menuitem" disabled={!state.project||state.busy} onClick={()=>{setMenu('forms');send({type:'forms'});}}>Tool forms…</button>
                        <button type="button" role="menuitem" disabled={!state.project||state.busy} onClick={()=>setMenu('agent')}>Agent facts…</button></div>
                    <div role="group" aria-label="Request options"><h3 role="presentation">Request options</h3>
                        <button type="button" role="menuitem" disabled={!state.session} onClick={()=>setMenu('options')}>Scope and recipe…</button>
                        <button type="button" role="menuitem" disabled={!state.project||state.busy||!input.trim()&&!recipe} onClick={()=>run(true)}>Prepare plan before running</button></div>
                    <div role="group" aria-label="Help"><button type="button" role="menuitem" onClick={()=>action({type:'help'})}>Commands and help</button></div>
                </section>}
                {plusOpen&&menu!=='add'&&<section class="popover above evidence-panel" id="evidence-options" role="dialog" aria-label={menu==='context'?'Gather cited context':menu==='options'?'Scope and recipe':menu==='agent'?'Agent facts':'Tool forms'}>
                    <div class="popover-heading"><button type="button" class="icon-button" aria-label="Back to evidence options" title="Back to evidence options" onClick={()=>setMenu('add')}>←</button><h2>{menu==='context'?'Gather cited context':menu==='options'?'Scope and recipe':menu==='agent'?'Agent facts':'Tool forms'}</h2><button type="button" class="icon-button" aria-label="Close evidence options" title="Close" onClick={()=>closeMenu(true)}>×</button></div>
                    {menu==='context'?<>
                        <label>Question<textarea aria-label="Context question" maxLength={16384} value={contextQuestion} onInput={e=>setContextQuestion(e.currentTarget.value)}/></label>
                        <p class="note">Collects cited evidence with bounded canonical reads and reports gaps. Optional Arbiter models require explicit Service enrollment.</p>
                        <button type="button" class="context-submit" disabled={!state.project||state.busy||!contextQuestion.trim()} onClick={()=>gatherContext()}>{state.busy?'Collecting evidence…':'Gather cited context'}</button>
                        <details><summary>Adjust native budget</summary><label>Native context budget (JSON)<textarea aria-label="Native context budget" maxLength={2048} value={contextBudget} onInput={e=>setContextBudget(e.currentTarget.value)}/></label>
                            <p class="note">The native service validates budget limits. A smaller budget can return gaps or omissions.</p>
                            <button type="button" disabled={!state.project||state.busy||!contextQuestion.trim()} onClick={()=>gatherContext(true)}>Gather with this budget</button></details>
                        {contextIssue&&<p role="alert">{contextIssue}</p>}
                    </>:menu==='options'?<>
                        <label>Scope<input aria-label="Literal collection-relative path prefix" placeholder="Project root, or src/component/" maxLength={1024} value={scope} onInput={e=>setScope(e.currentTarget.value)}/></label>
                        <label>Recipe<select aria-label="Recipe" value={recipe} onChange={e=>setRecipe(e.currentTarget.value)}><option value="">Command or supported request</option>{RECIPES.map(([id,label])=><option value={id}>{label}</option>)}</select></label>
                    </>:menu==='agent'?<AgentFactsForm state={state} onDone={()=>setMenu(undefined)}/>:state.operations?<ToolForm state={state} issue={formIssue} currentDraft={currentDraft} onSelect={tool=>changeForm({tool})} onField={(tool,name,value)=>changeForm({tool,field:{name,value}})} onReset={tool=>changeForm({tool},true)} onIssue={setFormIssue}/>:<><p role="status">Loading tool forms…</p><button type="button" disabled={!state.project||state.busy} onClick={()=>send({type:'forms'})}>Retry tool forms</button></>}
                </section>}
            </div><small title="Requests read the local index.">Sources read-only</small>{state.busy?<button class="icon-button send-button" aria-label="Stop collecting evidence" title="Stop" onClick={()=>send({type:'stop'})}><Icon name="stop"/></button>:<button class="icon-button send-button" aria-label="Run request" title="Run · Enter (Shift+Enter for a new line)" disabled={!state.project||!input.trim()&&!recipe} onClick={()=>run()}><Icon name="send"/></button>}</div>
        </div><div class="sr-only" aria-live="polite">{state.busy?'Collecting evidence':'Ready'}</div>
    </main>;
}
render(<App/>,document.getElementById('root')!);
