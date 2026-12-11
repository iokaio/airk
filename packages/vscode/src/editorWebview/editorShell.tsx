// SPDX-License-Identifier: Apache-2.0
import { contextScoringLines, searchScoreLabel } from '../scoringPresentation';
import { h, render, type ComponentChildren, type JSX } from 'preact';
import { useLayoutEffect, useRef, useState } from 'preact/hooks';
import { workbenchComponents, type Destination, type WorkbenchTab } from '../../../ui/src/workbench/shell';
import { agentDisplayName, conversationRoots, roleSurfaceComponents, type RoleRoot } from '../../../ui/src/workbench/roleSurface';
import { EditorReview, reviewTitle, type ReviewView } from './editorReviews';
import { editorialComponents } from '../../../ui/src/workbench/editorialReview';
import { confirmedContext, contextSentSummary, recordedActivity, useActivityViewport, turnState } from '../../../ui/src/workbench/turnActivity';
import { reportRoot } from '../../../ui/src/workbench/runReview';
import { snapshotWarningText } from '../../../ui/src/workbench/disposition';
import { searchCounts } from '../../../ui/src/searchCounts';
import { ROLE_GUIDES, searchResultOrder } from '../../../ui/src/workbench/search';
import { projectTree } from '../../../ui/src/workbench/projectTree';
import { CLAIM_ROLES, indexedSourceLabel, roleReviewComponents, selectionCoverage, type ClaimRole, type ClaimSelection } from '../../../ui/src/workbench/roleReview';
import { evidenceText, type ContextItem } from '../../../ui/src/workbench/composeDraft';
import type { ContextDraft, SearchState } from '../workbench/contracts';
import '../../../ui/src/workbench/shell.css';

const element = (tag: string, props: Record<string, unknown> | null, ...children: ComponentChildren[]) => h(tag, props, ...children);
const { ConversationMessage } = editorialComponents<ComponentChildren>(element);
const { Shell, Card, Source, Agent } = workbenchComponents<ComponentChildren>(element);
const { Boundaries, Composer, Summary, SearchForm, SearchResult, OmissionRecord, PacketSummary } = roleSurfaceComponents<ComponentChildren>(element);
const { ContextItems, Claims, Packet, Selection, LocalSearch } = roleReviewComponents<ComponentChildren>(element);
const lookup = (id: string) => document.getElementById(id)!;
export { agentDisplayName, searchScoreLabel };
const leaf = (path: string) => path.split(/[\\/]/).filter(Boolean).at(-1) ?? path;
type Send = (message: Record<string, unknown>) => void;
const commandScreens: Partial<Record<Destination, string>> = {
  Indexes:'indexes', Agents:'agents', Assignments:'agents', 'Policy settings':'agents', Service:'service', 'Jobs and logs':'jobs',
  Workspaces:'workspace', 'Workbench Help':'help', 'Local model':'scoring', 'Query records':'records',
};

// Keep the validated forms connected while a different tab is visible. Their listeners,
// in-progress edits, native receipts and host-owned Send/acknowledgement stay on the same controls.
function Controls({ ids }: { ids: string }) {
  const slot = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const nodes = ids.split(' ').map(lookup);
    const origins = nodes.map(node=>({node,parent:node.parentNode!,next:node.nextSibling}));
    slot.current!.append(...nodes);
    return () => {
      for (const {node,parent,next} of origins.reverse()) parent.insertBefore(node,next?.parentNode===parent?next:null);
    };
  }, [ids]);
  return <div ref={slot} />;
}

function asItem(item: ContextDraft): ContextItem {
  return { key:item.id, title:item.label, sourceHash:item.sourceHash, evidence:{id:item.nativeId, origin:item.origin, lines:item.lines,
    original_text:item.originalText, edit:item.edit === 'edited' ? {replace:item.text} : item.edit === 'trimmed'
      ? {trim:{start:item.trimStart!,end:item.trimEnd!}} : 'original', pinned:item.pinned, removed:item.removed} };
}

function EditorTurnActivity({activity, phase, summary, send}:{
  activity?:SearchState['turnActivity']; phase:string; summary?:string; send:Send;
}) {
  const refresh=(activity?.version ?? 0)+'/'+phase;
  const block=useActivityViewport({useRef,useLayoutEffect},refresh,activity?.page,activity?.notice);
  return recordedActivity(element,{ref:block,refresh,page:activity?.page,notice:activity?.notice,sent:summary,
    controls:<button class="wk-link" onClick={()=>send({type:'turn.activity'})}>Refresh</button>});
}

export function resultOrder(state: SearchState, ordinary: boolean) {
  return searchResultOrder(state.results, row => row.id, state.codeScoring, state.scoredCodeIds, ordinary);
}

function Editor({ state, send, order }: { state: SearchState; send: Send; order: ReturnType<typeof resultOrder> }) {
  const [destination, navigate] = useState<Destination>('Search');
  const [tab, setTab] = useState<WorkbenchTab>('Conversation');
  const [role, setRole] = useState('');
  const [review, setReview] = useState<ReviewView>();
  const [reviewOpen, showReview] = useState(false);
  const [projectId, selectProject] = useState('');
  const [reviewOwner, setReviewOwner] = useState('');
  const [caseActivity, setCaseActivity] = useState<JSX.Element>();
  const projects=state.reviewProjects ?? [], project=projects.find(row=>row.id===projectId) ?? projects[0];
  function openReview(view:ReviewView) {
    setHeaderSearch(false); showPreview(false); setReview(view); showReview(true); setTab('Conversation');
    navigate(view.page==='records'?'Local records':view.page==='case'?'Change reports':view.page==='run'
      ? view.flow==='patch'?'Change reports':'Run activity' : view.flow==='wording'&&view.step==='decision'?'Change reports':'Conflicts');
  }
  const [curating, setCurating] = useState(false);
  useLayoutEffect(()=>{if(state.tree?.binding) send({type:'tree.overview'});},[state.tree?.binding]);
  const [claimRole, setClaimRole] = useState<ClaimRole>('policy');
  const [claimInspection, showClaimInspection] = useState(false);
  function inspect(role: ClaimRole) { setClaimRole(role); showClaimInspection(true); }
  const [claims, setClaims] = useState<ClaimSelection>({});
  const [statements, setStatements] = useState<Partial<Record<ClaimRole,string>>>({});
  const [contextKey, inspectContext] = useState<string>();
  const [node, selectNode] = useState<string>();
  const [searchKind, chooseKind] = useState<'passages'|'code'>('passages');
  const [term, setTerm] = useState(state.query);
  useLayoutEffect(() => setTerm(state.query), [state.query]);
  const [headerSearch, setHeaderSearch] = useState(false);
  function search(value: string, fromHeader = false) {
    if (!value.trim()) return;
    showReview(false); setHeaderSearch(fromHeader && !node); setTerm(value); navigate('Search'); inspectContext(undefined); showPreview(false);
    send(node ? {type:'tree.search', id:node, query:value} :
      {type:'search', query:value, ...((fromHeader || searchKind === 'passages') && {kind:'passages'})});
  }
  const [preview, showPreview] = useState(false);
  const packetId = state.composer.preview?.request?.packet_id;
  useLayoutEffect(() => { showPreview(!!packetId); }, [packetId]);
  const query = useRef<HTMLInputElement>(null);
  useLayoutEffect(() => {
    setReviewOwner(''); setCaseActivity(undefined); selectProject('');
    selectNode(undefined); setClaims({}); setStatements({}); inspectContext(undefined); showClaimInspection(false); showPreview(false);
  }, [state.tree?.binding]);
  useLayoutEffect(() => {
    const focus = (e: KeyboardEvent) => { if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') {
      e.preventDefault(); query.current?.focus(); query.current?.select();
    } };
    window.addEventListener('keydown',focus);
    return () => window.removeEventListener('keydown',focus);
  }, []);
  const c = state.composer, client = c.clients.find(row => row.id === c.selectedClient);
  const level = c.helpChat ? 'Read only' : c.permission?.effective === 'full_access' ? 'Full access'
    : c.permission?.effective === 'ask_before_editing' || !c.permission && c.askBeforeEditing ? 'Ask before editing'
    : c.permission?.acknowledgement_required ? 'Acknowledgement required' : client ? 'Auto' : 'No agent selected';
  const access = { folder:client?.workingDirectory ?? '', enforced:!!client?.writeRootEnforced, readOnly:c.helpChat };
  const items = c.items.map(asItem);
  const indexName = (id: string) => state.roots.find(root => root.id === id)?.name;
  const rootName = (item: ContextItem) => {
    const origin = item.evidence.origin;
    return 'screen_context' in origin ? 'From this screen' : indexName(origin.index_id) ?? origin.index_id;
  };
  function go(next: Destination) {
    if (next==='Change reports') {openReview({page:'run',flow:'patch'});return;}
    if (next==='Run activity') {openReview({page:'run',flow:'hold'});return;}
    if (next==='Local records') {openReview({page:'records'});return;}
    showReview(false);
    const screen = commandScreens[next];
    if (screen) { send({type:'management.open',screen}); return; }
    navigate(next); showPreview(false);
    setHeaderSearch(false);
    if (next === 'Conversation') setTab('Conversation');
  }
  const tools = <><Controls ids="help openFeedback" /><button onClick={()=>send({type:'tree.refresh'})}>Refresh project tree</button><button onClick={()=>send({type:'impact.open'})}>Open Management Impact</button></>;
  const projectNodes=state.tree?.nodes ?? [];
  const roots:RoleRoot[] = projectNodes.flatMap(project=>(project.children ?? []).flatMap(index=>(index.children ?? [])
    .filter(root=>root.kind==='root' && root.path).map(root=>({id:root.id,name:index.children?.length===1 && !index.more?index.label:root.label,path:root.path!}))));
  const writeName=conversationRoots(roots,access).writeName;
  const agentName=client ? agentDisplayName(client.id) : '';
  const single=projectNodes.length===1 && projectNodes[0].children && !projectNodes[0].partial && !projectNodes[0].more && !projectNodes[0].problem;
  const tree = projectTree(single ? projectNodes[0].children! : projectNodes,access,{
    expand:(id,more)=>send({type:'tree.expand',id,more}),readStatus:id=>send({type:'tree.status',id}),
    search:id=>{selectNode(id);navigate('Search');query.current?.focus();},
    open:id=>send({type:'open',id}),context:id=>send({type:'context',id}),
    manage:(id,screen)=>send({type:'tree.manage',id,screen}),
  });
  const title = destination === 'Conflicts' ? 'Resolve conflicting claims' : destination === 'Workflow guide' ? 'Choose a role and a starting question'
    : destination === 'Search' ? role ? 'Search the index and add results to the context' : 'Search the project'
    : destination === 'Briefs' ? 'Prepare a brief' : destination === 'Evidence desk' ? 'Inspect project evidence' : 'Review the next turn';
  const source = state.sourceOpen?.citation, item = c.items.filter(row=>!row.removed).at(-1);
  const guide = ROLE_GUIDES.find(row=>row.role===role);
  const retained = items.find(row => row.key === contextKey && !row.evidence.removed);
  const activeClaim = items.find(row => row.key === claims[claimRole] && !row.evidence.removed);
  const context = ContextItems(items, row=>{ setTab('Context'); inspectContext(row.key); },rootName);
  const packet = preview && c.preview?.request;
  const hits = state.results.map(row=>({key:row.id,indexId:row.indexId,kind:row.role,relative:row.origin.source_relative_path,label:row.name}));
  const selection = headerSearch && destination === 'Search' && state.initialized && !state.busy && !state.error
    ? selectionCoverage(state.query,state.coverage.map(row=>({...row,state:row.coverage})),hits,hits.find(row=>row.key===source?.id)) : undefined;
  const activeReview=reviewOpen && !packet && review ? review : undefined;
  const reviewLabels=activeReview && reviewTitle(activeReview);
  const reviewControls=role==='Writer' ? <button type="button" class="wk-review-launch" onClick={()=>openReview({page:'editorial',flow:'wording',step:'draft'})}>Review guide wording →</button>
    : role==='Developer' ? <button type="button" class="wk-review-launch" data-run-open="patch" onClick={()=>openReview({page:'run',flow:'patch'})}>Review exporter patch →</button>
    : role==='QA' ? <><div class="wk-run-links"><button data-run-open="worksheet" onClick={()=>openReview({page:'run',flow:'worksheet'})}>Reopen earlier worksheet</button>
      <button data-run-open="hold" onClick={()=>openReview({page:'run',flow:'hold'})}>Review retest activity</button></div>
      <button class="wk-review-launch" data-case-action="launch" onClick={()=>openReview({page:'case'})}>Review a witnessed case →</button></> : null;
  const previewIds = (c.preview?.receipt as {included_item_ids?:string[]})?.included_item_ids ?? [];
  const task = packet ? Packet(packet.prompt,packet.attachment_utf8,packet.packet_sha256,new TextEncoder().encode(packet.attachment_utf8).length,
    packet.attachment_budget_bytes,previewIds.length,
    (index,root)=>indexName(index) ?? root,()=>{showPreview(false);setTab('Context');},
    position=>c.preview?.evidenceWarnings?.find(warning=>warning.item_id===previewIds[position])?.status)
    : selection ? <>{Selection({observation:selection,project:state.tree?.label ?? 'Project',busy:state.busy,
      search:()=>search(state.query,true),open:id=>send({type:'open',id,target:'source'}),
      setup:index=>send({type:'index.setup',indexId:index})})}
      <details class="wk-card wk-search-options"><summary>Search options · scope and search tools</summary>
        <button type="button" onClick={()=>setHeaderSearch(false)}>Search the index and add results to context</button></details></>
    : destination === 'Conflicts' ? Card((state.tree?.label ?? 'Project')+' / unresolved claims',Claims({items, roles:claims, statements, origin:item=>rootName(item)+' · '+indexedSourceLabel(item), selected:claimRole,inspect}))
    : destination === 'Workflow guide' ? Card('Choose a role',<div>{ROLE_GUIDES.map(row=><section key={row.role}><h3>{row.role}</h3><p>{row.question}</p>
      <button onClick={()=>{setRole(row.role);navigate(row.role==='Architect'?'Conflicts':'Search');setTerm(row.query);send({type:'search',kind:'passages',query:row.query});}}>Use {row.role} search</button></section>)}</div>)
    : destination === 'Evidence desk' ? Card('Evidence',<Controls ids="evidenceDesk" />)
    : destination === 'Briefs' ? Card('Pinned evidence',ContextItems(items.filter(row=>row.evidence.pinned),row=>send({type:'open',id:row.key}),rootName))
    : Card(guide ? ({QA:'QA · find what the retest must show',Developer:'Developer · find the code to change',Writer:'Writer · find what the guide may claim',Architect:'Architect · find the governing requirement'}[guide.role]) : 'Search the indexed project',
      <section class="wb-search">{SearchForm({input:<input aria-label="Search project indexes" type="search" autocomplete="off" placeholder="Search the index" value={term}
        onInput={e=>setTerm(e.currentTarget.value)}/>,busy:state.busy,scored:order.scores.size > 0,submit:()=>{if(!state.busy)search(term);}})}
        <details class="wk-search-options"><summary>Search options · scope and search tools</summary>
          {node ? <button type="button" onClick={()=>selectNode(undefined)}>Search the whole project</button> :
            <label>Search for <select value={searchKind} onChange={e=>chooseKind(e.currentTarget.value === 'code' ? 'code' : 'passages')}>
              <option value="passages">Passages</option><option value="code">Code</option></select></label>}
          <label>Role <select value={role} onChange={e=>{const guide=ROLE_GUIDES.find(g=>g.role===e.currentTarget.value);
            setRole(guide?.role ?? '');if(guide)setTerm(guide.query);}}><option value="">Choose a role</option>
            {ROLE_GUIDES.map(g=><option value={g.role}>{g.role}</option>)}</select></label>
        </details>
        {state.initialized && !state.busy && <p class="wb-status" role="status" data-query={state.query}>{state.resultStale?'Out of date · ':''}{state.partial?'Partial coverage':'Complete coverage'} · {searchCounts(state.results.length, new Set(state.results.map(row=>row.origin.source_root_id)).size)} for “{state.query}”</p>}
        {state.searchLimitNote && !state.busy && <p>{state.searchLimitNote}</p>}
        {state.scoringWithheld && !state.busy && <p>{state.scoringWithheld}</p>}
        {state.coverage.length>0 && <details><summary>Coverage by index</summary><ul>{state.coverage.map(row=><li key={row.indexId}>{row.name} · {row.coverage}{row.reasons.length?' · '+row.reasons.join(', '):''}</li>)}</ul>
          {state.outlineNotes?.map(note=><p key={note}>{note}</p>)}</details>}
        <Controls ids="missing scoringControl scoringProgress codeScoring codeOrder"/>
        <ul class="wb-citations wb-results" aria-label="Search results" tabindex={0}>{order.ordered.map(row=>{
          const position = order.scores.get(row.id);
          const collected=state.context.includes(row.id);
          const extension=leaf(row.relative).split('.').at(-1)?.toUpperCase();
          return SearchResult({id:row.id,title:row.name,fileKind:extension ?? row.role,
            locator:row.indexName+' · '+row.origin.source_relative_path+' · '+(row.locator ?? ('Lines '+row.startLine+'–'+row.endLine)),
            excerpt:row.text||row.role,collected,disabled:state.busy,
            score:position && searchScoreLabel(position, 2),
            open:()=>{inspectContext(undefined);send({type:'open',id:row.id,target:'source'});},
            context:()=>send({type:'context',id:row.id})});})}</ul>
        <Controls ids="searchReceipt"/>
        {!!state.titleReads?.length && <details><summary>Indexed source outlines</summary><pre>{JSON.stringify(state.titleReads,null,2)}</pre></details>}
        {state.initialized && !state.busy && !state.results.length && <p>No results for this search.</p>}
        <details><summary>Result order and pin controls</summary><Controls ids="results"/></details></section>);
  const current = packet ? OmissionRecord((c.preview?.receipt as {omissions?:unknown})?.omissions,items,rootName,
    row=>send({type:'composer.item',id:row.key,action:'restore'})) : destination === 'Conflicts' ? Source(activeClaim?.title ?? 'Select a supporting source',
    <p>{activeClaim ? 'Inspect the selected indexed passage, add it to context or pin it to the brief.' : 'Choose a cited passage to support the selected claim.'}</p>,
    <><div class="wk-source-actions"><button onClick={()=>showClaimInspection(!claimInspection)}>Inspect source →</button>
      <button onClick={()=>activeClaim ? setTab('Context') : go('Search')}>+ Add to context</button>
      <button disabled={!activeClaim} onClick={()=>activeClaim && send({type:'composer.item',action:'pin',id:activeClaim.key})}>{activeClaim?.evidence.pinned?'Unpin from brief':'Pin to brief'}</button></div>
    {claimInspection && <section class="wk-inspector">
      <label>Claim role <select value={claimRole} onChange={e=>setClaimRole(e.currentTarget.value as ClaimRole)}>
        {CLAIM_ROLES.map(row=><option key={row.id} value={row.id}>{row.label}</option>)}
      </select></label>
      <label>Cited source <select aria-label="Claim cited source" value={claims[claimRole] ?? ''}
        onChange={e=>{setClaims({...claims,[claimRole]:e.currentTarget.value});setStatements({...statements,[claimRole]:''});}}>
        <option value="">Choose cited evidence</option>{items.filter(row=>!row.evidence.removed).map(row=>
          <option key={row.key} value={row.key} title={indexedSourceLabel(row)}>{rootName(row)} · {indexedSourceLabel(row)}</option>)}
      </select></label>
      {activeClaim && <><label>Claim statement <input maxLength={256} value={statements[claimRole] ?? ''}
        onInput={e=>setStatements({...statements,[claimRole]:e.currentTarget.value})}/></label>
        <blockquote>{activeClaim.evidence.original_text}</blockquote><code>{indexedSourceLabel(activeClaim)}</code></>}
      <button onClick={()=>showClaimInspection(false)}>Close inspection</button>
    </section>}</>,activeClaim ? rootName(activeClaim)+' · indexed' : undefined) : retained ? Source(retained.title,<><code>{rootName(retained)} · {indexedSourceLabel(retained)}</code>
      <blockquote>{retained.evidence.original_text}</blockquote></>,<button onClick={()=>inspectContext(undefined)}>Close source</button>)
    : Source(source?.name ?? item?.label ?? 'Select an indexed source',<>
    {source ? <><p class="wb-locator">{source.indexName} · {source.origin.source_relative_path}:{source.startLine}–{source.endLine}</p><p class="wk-current-excerpt">{source.text}</p></>
      : item && !('screen_context' in item.origin) ? <><p class="wb-locator">{item.origin.source_relative_path}</p><p class="wk-current-excerpt">{item.text}</p></>
      : <p>Open a cited file or select a passage from the indexed project.</p>}
    <Controls ids="sourceReceipt" /></>, source ? <div class="wk-source-actions"><button onClick={()=>send({type:'context',id:source.id})}>{state.context.includes(source.id)?'Remove from context':'Add to context'}</button><button onClick={()=>send({type:'open',id:source.id})}>Open file</button></div> : null,source?.sourceState);
  const included=items.filter(row=>!row.evidence.removed);
  const measured=new TextEncoder();
  const bytes=c.preview?.request ? measured.encode(c.preview.request.attachment_utf8).length.toLocaleString()+' bytes'
    : included.reduce((sum,row)=>sum+measured.encode(evidenceText(row.evidence)).length,0).toLocaleString()+' source bytes';
  const turn=c.turn, receipt=turn?.receipt, sent=c.submission?.preview;
  const admissionWarnings=c.admissionWarnings ?? turn?.snapshot_warnings;
  const live=!!turn && !!project && receipt?.read_scope_id===project.binding;
  const sentAgent=c.submission?.client ? agentDisplayName(c.submission.client.id):agentName;
  const readyReply=live && turn.phase==='terminal' && turn.terminal_kind==='completed' && !c.transcript?.gap && c.transcript?.text;
  const report=readyReply && project ? {scope:project.binding,click:turn!.receipt.click_id,text:readyReply,agent:sentAgent,
    root:reportRoot(project.members,c.submission?.client.workingDirectory)}:undefined;
  const activity=live && state.turnActivity?.click===receipt?.click_id ? state.turnActivity:undefined;
  const frozen=sent?.receipt as {included_item_ids?:unknown;packet_id?:string;packet_sha256?:string}|undefined;
  const sentPacket=sent?.request, address=sent?.receiptAddress;
  const label=sentPacket && frozen?.packet_id===sentPacket.packet_id && frozen.packet_sha256===sentPacket.packet_sha256
    && Array.isArray(frozen.included_item_ids) ? contextSentSummary(sentPacket.attachment_utf8,frozen.included_item_ids.length) : undefined;
  const summary=live && sentPacket && label && address && sentPacket.read_scope_id===project.binding
    ? confirmedContext({...address,packetId:sentPacket.packet_id,digest:sentPacket.packet_sha256,summary:label},address,turn,project.binding) : undefined;
  useLayoutEffect(()=>{if(live) send({type:'turn.activity'});},[project?.binding,receipt?.click_id,turn?.phase,turn?.terminal_kind]);
  const conversation=live && turn && <section aria-label="Current turn"><h2 class="wk-sr">Current turn</h2><p role="status">{turnState(turn)}</p>
    {c.transcript?.gap && <p role="status">Some earlier reply output is unavailable.</p>}
    {tab==='Conversation' && sent?.request && ConversationMessage('user',sent.request.prompt,sentAgent)}
    {tab==='Conversation' && ConversationMessage('assistant',c.transcript?.text ?? '',sentAgent)}
    <EditorTurnActivity activity={activity} phase={turn.phase} summary={summary} send={send} />
    <Controls ids="approvalPanel" /></section>;
  const permission=<details class="wk-permissions"><summary>{level}</summary><Controls ids="permissionSettings askMode" /></details>;
  const instructions=<details><summary>Client, folder and instructions</summary><Controls ids="clientTools instructions" /></details>;
  const contextView=<><h3>Context for the next message</h3><p>{included.length} items added from search · {bytes}</p>{context}
    <details><summary>Edit context and history</summary><Controls ids="composerContext" /></details></>;
  const agent = Agent({picker:<div class="wb-compose-controls wk-client-picker"><Controls ids="client" /></div>,
    boundaries:Boundaries({permission,access,roots,client:!!client,help:c.helpChat}),
    active:tab, select:next=>{setTab(next);showPreview(false);},curate:<button type="button" class="wk-curate" aria-expanded={curating} onClick={()=>setCurating(!curating)}>Curate messages</button>,
    body:<>{curating && <section><h3>Curate messages</h3><Controls ids="historySummary history" /></section>}
      {activeReview?.page==='case' && tab==='Tool activity' && caseActivity ? caseActivity : packet?PacketSummary(packet,agentName,client?.billingMode):tab==='Context'?contextView:conversation?conversation:tab==='Tool activity'?<><h3>Tool activity</h3><p>{c.turn?.phase ?? 'No recorded turn'}</p><Controls ids="approvalPanel" /></>
      :selection?LocalSearch(selection):Summary(agentName,c.skillName||role,c.contextEnabled?included.length+' selected items':'Excluded',c.preview?.request?bytes:'Preview to measure the attachment',!c.turn)}</>,
    composer:Composer({prompt:<Controls ids="prompt feedbackPosting" />,context:<Controls ids="sendContext" />,bytes,
      edit:()=>setTab('Context'),attach:()=>{navigate('Search');requestAnimationFrame(()=>document.querySelector<HTMLInputElement>('.wb-search-input input')?.focus());},
      instructions,folder:<div class="wk-composer-scope"><span>{c.helpChat?'Read only':access.enforced?'Edits go to':'Intended folder'} · <strong title={access.folder}>{writeName||'Choose a folder'}</strong></span>
      <label title="Sub-agents are off for editor turns"><input type="checkbox" disabled/> Allow sub-agents</label></div>,
      permission:level,boundary:client && !c.helpChat && !access.enforced?'This client can write elsewhere.':'',actions:<Controls ids="turnActions"/>}),
    status:<span>Native CLI permissions · {turn?(turn.recording_address?'Recorded activity':'Recording unavailable')+' · '+turnState(turn): 'Recording starts with Send · No turn recorded'}</span>});
  const reviewScreen=review && project && <div class="wk-review-work" hidden={!activeReview}>
    {projects.length>1 && <label>Project <select value={project.id} onChange={event=>{selectProject(event.currentTarget.value);setCaseActivity(undefined);}}>
      {projects.map(row=><option value={row.id}>{row.name || row.id}</option>)}</select></label>}
    <EditorReview key={project.binding+project.id+review.page+(review.page==='editorial'||review.page==='run'?review.flow:'')} view={review}
      project={project} items={items} report={report || undefined} send={message=>send({...message})} search={()=>go('Search')}
      owner={setReviewOwner} activity={setCaseActivity} next={()=>{if(review.page==='editorial')openReview({...review,step:'decision'});}}
      add={item=>{if(!items.some(row=>row.key===item.key && !row.evidence.removed))return false;setTab('Context');return true;}}
      update={item=>send({type:'composer.item',id:item.key,action:item.evidence.removed?'remove':'pin'})}/>
  </div>;
  return <>{Shell({project:state.tree?.label ?? 'Select a workspace',destination,title:packet?'Review the evidence going to the agent':reviewLabels?reviewLabels.page+(activeReview?.page==='editorial' && activeReview.flow==='architecture' && activeReview.step==='decision' && reviewOwner?' for '+reviewOwner.split(' · ')[0]:''):selection?'Find the definition behind the code':title,
    subtitle:packet?'Inspect the frozen attachment and its digest before choosing Send.':reviewLabels?reviewLabels.subtitle:selection?'The header search runs locally. See which project indexes were searched.':destination==='Conflicts'?'Compare the governing passage, the implementation and the recorded reproduction.':guide?.question ?? 'Find indexed code and documents, inspect a source and choose evidence for the next message.',
    tree,projectTools:tools,onNavigate:go,hostTitleBar:true,switchProject:<button onClick={()=>go('Workspaces')}>Switch project</button>,
    search:<input ref={query} aria-label={node?'Search within selected node':'Global project search'} placeholder={node?'Search within selected node':'Search the project'} onKeyDown={e=>{
      if(e.key==='Enter') search(e.currentTarget.value,true);
    }}/>,notice:<><Controls ids="notice feedback" />
      {contextScoringLines(c.preview?.screenContextScoring, id => c.items.find(item => item.nativeId === id)?.label).map(line => <p key={line}>{line}</p>)}
      {c.previewError && <p role="alert">{c.previewError}</p>}
      {!!c.preview?.snapshotWarnings?.length && <p role="status">{snapshotWarningText(c.preview.snapshotWarnings, indexName)}</p>}
      {live && !!admissionWarnings?.length && <p role="status">{snapshotWarningText(admissionWarnings, indexName)}</p>}
      {c.preview?.blocked && <div role="alert">Send blocked · {c.preview.blocked.reason.replaceAll('_',' ')}
        {c.preview.blocked.requiredBytes!==undefined && <p>{c.preview.blocked.requiredBytes} bytes required · {c.preview.blocked.budget??'unknown'} byte budget</p>}
        {!!c.preview.blocked.pinIds.length && <p>Pinned items · {c.preview.blocked.pinIds.join(', ')}</p>}
        {OmissionRecord((c.preview.receipt as {omissions?:unknown})?.omissions,items,rootName,row=>send({type:'composer.item',id:row.key,action:'restore'}))}</div>}{state.tree?.problem && <p role="status">{state.tree.problem}</p>}</>,
    content:<>{reviewScreen}{activeReview ? !project && <p role="status">Choose a project in the current window scope.</p> :
      <>{task}{!packet && !selection && destination==='Search' && reviewControls}{current}
      {!packet && destination==='Conflicts' && <button class="wk-review-launch" onClick={()=>openReview({page:'editorial',flow:'architecture',step:'draft'})}>Compare remedies →</button>}</>}</>,conversation:agent,footer:null})}
  </>;
}

export function present(state:SearchState, send:Send, order:ReturnType<typeof resultOrder>) {
  render(<Editor state={state} send={send} order={order}/>,lookup('editorShell'));
}
