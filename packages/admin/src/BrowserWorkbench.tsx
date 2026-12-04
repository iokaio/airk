// SPDX-License-Identifier: Apache-2.0
import { type JSX } from 'preact';
import type { BrowserPreview } from '../../contracts-gen/i3';
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'preact/hooks';
import type { Destination, TreeEntry } from '../../ui/src/workbench/shell';
import { evidenceText, type ContextItem } from '../../ui/src/workbench/composeDraft';
import { CLAIM_ROLES, indexedSourceLabel, type ClaimRole, type ClaimSelection, type SelectionCoverage } from '../../ui/src/workbench/roleReview';
import { combinedRows, originArgs, originatingResult, type QualifiedOrigin } from '../../vscode/src/explorerSearch';
import { continuationOf, evidencePayload } from '../../vscode/src/workbench/evidenceReads';
import { array, fields, relativePath, rootWriteAccess, type WriteAccess } from '../../ui/src/workbench/search';
import { browserPath, PICKER, type BrowserRoute } from './browserRoutes';
import { currentSession, onSessionChange } from './session';
import { PageVisible } from './pageVisibility';
import { CaseReview } from './CaseReview';
import { BrowserComposer } from './BrowserComposer';
import { RunEvidenceReview } from './RunEvidenceReview';
import { runLabels, type RunFlow, type TurnReport } from '../../ui/src/workbench/runReview';
import { EditorialReview } from './EditorialReview';
import { reviewLabels, type ReviewFlow, type ReviewStep } from '../../ui/src/workbench/editorialReview';
import { WorkbenchSearchScreen, type SearchCommand } from './WorkbenchSearchScreen';
import { browserWorkbenchSearch } from './workbenchSearch';
import { workbench } from './graphicalWorkbench';
import { ProjectRecords } from './ProjectRecords';
import type { KnownSpace } from './recordBrowser';

const titles = {
  'Workflow guide': ['Choose a role and a starting question', 'Search the scoped index for evidence to support the next decision.'],
  Search: ['Search the project', 'Find indexed code and documents, inspect a source and choose the evidence for the next message.'],
  'Evidence desk': ['Inspect project evidence', 'Read the indexed publication and check its citation before using it.'],
  Briefs: ['Prepare a brief', 'Review the sources pinned for the next handoff.'],
  Conflicts: ['Resolve conflicting claims', 'Compare the governing passage, the implementation and the recorded reproduction.'],
  'Run activity': ['Review run activity', 'Inspect the witness, command and recorded result for the selected run.'],
  'Change reports': ['Review the change report', 'Compare the requested change with the recorded evidence.'],
  Assignments: ['Review assignments', 'Inspect the available agent sessions and the work they recorded.'],
  'Query records': ['Reopen project records', 'Use an indexed record reference to inspect its source and status.'],
  'Local records': ['Reopen project records', 'Inspect a saved decision, brief or review note in its originating index.'],
  'Local model': ['Local scoring', 'Review the installed model and the optional download.'],
  Conversation: ['Review the next turn', 'Choose an agent and inspect the exact outgoing evidence before sending.'],
} as const;
type Location = keyof typeof titles;
const destinationPath = (space: string, item: Destination) => {
  switch (item) {
    case 'Indexes': return PICKER;
    case 'Service': return browserPath({ space: 'service', area: 'manage', view: 'service' });
    case 'Jobs and logs': return browserPath({ space, area: 'manage', view: 'logs' });
    case 'Agents': case 'Assignments': return browserPath({ space, area: 'manage', view: 'agents' });
    case 'Policy settings': return browserPath({ space, area: 'manage', view: 'agent-settings' });
    case 'Workbench Help': return browserPath({ space, area: 'manage', view: 'help' });
    case 'Workspaces': return browserPath({ space, area: 'manage', view: 'overview' });
    case 'Local records': case 'Query records': return browserPath({ space, area: 'workbench', view: 'records' });
    case 'Conversation': return browserPath({ space, area: 'workbench', view: 'compose' });
    default: return browserPath({ space, area: 'workbench', view: 'search' });
  }
};
const activityFor = (item: Destination): SearchCommand['activity'] => {
  if (item === 'Briefs') return 'Brief';
  if (item === 'Evidence desk') return 'Evidence';
  if (item === 'Run activity' || item === 'Change reports') return 'Run activity';
  return 'Search';
};
const leafName = (path: string) => path.split(/[\\/]/).filter(Boolean).at(-1) || path;
type IndexedFile = { path: string; indexedPath: string; origin: QualifiedOrigin };
type FilePage = { status: string; files: IndexedFile[]; cursor?: string; publication?: string };

export function BrowserWorkbench(props: { scopeKey: string; notice?: JSX.Element; project: KnownSpace; route: Extract<BrowserRoute,{area:'workbench'}>;
  items: ContextItem[]; onContext(item: ContextItem): boolean; updateItem(item: ContextItem): void;
  showIndexes(root?: string): void; showExistingIndex?(id: string): void; setup?: JSX.Element; projectTools?: JSX.Element; changeRoute(route: BrowserRoute): void }): JSX.Element {
  const { project, route } = props;
  const initial = route.view === 'records' ? 'Local records' : route.view === 'compose' ? 'Conversation' : 'Search';
  const [selected, select] = useState<Location>(initial);
  const [packetView,setPacket] = useState<{value:BrowserPreview;prompt:string}>();
  const packet=packetView?.value;
  const [editSelection,setEditSelection] = useState(0);
  const [command, issue] = useState<SearchCommand>();
  const [selection, setSelection] = useState<SelectionCoverage>();
  const [role, setRole] = useState('');
  const [caseOpen, setCaseOpen] = useState(false);
  const [caseActivity, setCaseActivity] = useState<JSX.Element>();
  const [review,setReview] = useState<{flow:ReviewFlow;step:ReviewStep}>();
  const [runFlow,setRunFlow] = useState<RunFlow>();
  const [turnReport,setTurnReport] = useState<TurnReport>();
  const [reviewVisible,showReview] = useState(false);
  const [reviewOwner,setReviewOwner] = useState('');
  function openReview(flow:ReviewFlow, step:ReviewStep) {
    setPacket(undefined);setRunFlow(undefined);setReview({flow,step});showReview(true);
  }
  function openRun(flow:RunFlow) {
    setPacket(undefined);setReview(undefined);setRunFlow(flow);showReview(true);
  }
  const [claims, assignClaims] = useState<ClaimSelection>({});
  const [claimRole, setClaimRole] = useState<ClaimRole>('policy');
  const [statements, setStatements] = useState<Partial<Record<ClaimRole,string>>>({});
  const [inspect, setInspect] = useState(false);
  const [access, setAccess] = useState<WriteAccess>({folder:'',enforced:false,readOnly:false});
  const claim = props.items.find(item=>item.key===claims[claimRole] && !item.evidence.removed);
  function rootLabel(item: ContextItem) {
    const origin = item.evidence.origin;
    return 'screen_context' in origin ? 'Screen context' : project.members.find(member=>member.id===origin.index_id)?.name ?? 'Indexed source';
  }
  function showClaim(role: ClaimRole) { setClaimRole(role);setInspect(true); }
  const [pages, setPages] = useState<Record<string, FilePage>>({});
  const [source, setSource] = useState<{title:string; text:string}>();
  const sequence = useRef(0), serial = useRef(0), mounted = useRef(false);
  const loads = useRef(new Set<string>());
  const pageKey = (indexId: string) => JSON.stringify([props.scopeKey,indexId]);
  const scope = useRef(props.scopeKey);
  scope.current = props.scopeKey;
  const port = useMemo(() => browserWorkbenchSearch(project), [project]);
  const globalInput = useRef<HTMLInputElement>(null);
  const [globalQuery, setGlobalQuery] = useState('');
  useLayoutEffect(() => {
    mounted.current = true;
    return () => { mounted.current = false; serial.current++; };
  }, []);
  useLayoutEffect(() => {
    const reset = () => {
      serial.current++;
      sequence.current++;
      loads.current.clear();
      setSelection(undefined);
      setCaseOpen(false);setCaseActivity(undefined);
      setPages({});
      setSource(undefined);
      setPacket(undefined);
      setReview(undefined);setReviewOwner('');setRunFlow(undefined);setTurnReport(undefined);
      showReview(false);
      assignClaims({});
      setStatements({});
      setInspect(false);
    };
    reset();
    return onSessionChange(reset);
  }, [props.scopeKey]);
  useEffect(() => {
    const focus = (event: KeyboardEvent) => {
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'k') {
        event.preventDefault(); globalInput.current?.focus(); globalInput.current?.select();
      }
    };
    window.addEventListener('keydown', focus);
    return () => window.removeEventListener('keydown', focus);
  }, []);
  function go(item: Destination, query?: string) {
    setPacket(undefined);showReview(false);setCaseOpen(false);
    if (item === 'Indexes') { props.showIndexes(); return; }
    const path = destinationPath(project.id,item);
    if (path !== window.location.pathname) {
      if (['Service','Jobs and logs','Agents','Policy settings','Workbench Help','Workspaces','Assignments'].includes(item)) {
        window.location.assign(path); return;
      }
      window.history.pushState(null,'',path);
    }
    const view = item === 'Local records' || item === 'Query records' ? 'records' : item === 'Conversation' ? 'compose' : 'search';
    props.changeRoute({ space: project.id, area:'workbench', view });
    select(item in titles ? item as Location : 'Search');
    issue({ sequence: ++sequence.current, activity: activityFor(item), query, destination: item });
  }
  function currentCheck() {
    const session = currentSession(), generation = serial.current, selectedScope = props.scopeKey;
    return () => {
      if (!mounted.current || session !== currentSession() || generation !== serial.current || scope.current !== selectedScope) throw Error('The project changed.');
    };
  }
  async function loadFiles(indexId: string, more = false) {
    const key = pageKey(indexId);
    const previous = pages[key];
    if (loads.current.has(key) || (more && !previous?.cursor)) return;
    const check = currentCheck();
    loads.current.add(key);
    try {
      const capture = await port.captureEvidence(check);
      const { payload } = await capture.read({ tool:'airk_list_files',
        arguments:{ index_ids:[indexId], prefix:'',limit:100, ...(more ? {cursor:previous.cursor} : {}) } }, check, () => {}, true);
      check();
      const rows = combinedRows(payload);
      if (!rows) throw Error('The service omitted the indexed origins.');
      const publication = JSON.stringify(payload.publication_vector);
      if (more && previous.publication !== publication) throw Error('The index publication changed. Reopen the listing.');
      const files = new Map<string,IndexedFile>();
      for (const file of more ? previous.files : []) files.set(JSON.stringify([file.origin.source_root_id,file.path]),file);
      for (const {row,origin} of rows) {
        const path = relativePath(origin.source_relative_path);
        const indexedPath = relativePath(row.path ?? fields(row.citation).path);
        if (!path || !indexedPath || origin.index_id !== indexId || !origin.project_ids.includes(project.id)) throw Error('An indexed file has a different origin.');
        files.set(JSON.stringify([origin.source_root_id,path]),{path,indexedPath,origin});
      }
      const cursor = continuationOf(payload);
      const partial = payload.truncated || payload.partial || payload.cursor != null || fields(payload.page).cursor != null
        || payload.continuation_unavailable || array(payload.members).some(value=>{
          const member = fields(value);
          const body = fields(fields(member.result).structuredContent ?? evidencePayload(member.result));
          return member.outcome !== 'complete' || member.is_error || member.truncated || member.cutoff || member.continuation_unavailable
            || body?.truncated || body?.cursor != null || body?.continuation_unavailable || fields(body?.page).cursor != null;
        });
      const status = cursor ? 'Truncated · more available' : partial ? 'Partial listing · continuation unavailable' : 'Indexed files';
      setPages(prior=>({...prior,[key]:{files:[...files.values()],publication,cursor,status}}));
    } catch (cause) {
      try { check(); } catch { return; }
      setPages(prior=>({...prior,[key]:{files:[],status:cause instanceof Error ? cause.message : 'Index unavailable'}}));
    } finally {
      try { check(); loads.current.delete(key); } catch { /* A new scope owns its own pending reads. */ }
    }
  }
  async function openFile(file: IndexedFile) {
    const check = currentCheck(), ticket = ++sequence.current;
    try {
      const capture = await port.captureEvidence(check);
      const {payload} = await capture.read({tool:'airk_file_info',arguments:{...originArgs(file.origin),path:file.indexedPath}},check,()=>{},true);
      check();
      if (payload.schema !== 'airk.combined-read/1') throw Error('Missing qualified file response.');
      const verified = originatingResult(payload,file.origin);
      if (ticket === sequence.current) setSource({title:file.path,text:JSON.stringify(verified.payload,null,2)});
    } catch (cause) {
      try {check();} catch {return;}
      if (ticket === sequence.current) setSource({title:file.path,text:cause instanceof Error ? cause.message : 'File unavailable'});
    }
  }
  const tree: TreeEntry[] = project.members.map(member => {
    const page = pages[pageKey(member.id)];
    const states = new Set(member.roots.map(root=>rootWriteAccess(root.path,access)));
    const state = states.size === 1 ? [...states][0] : states.has('writable') || states.has('partly writable') ? 'partly writable' : 'indexed';
    return {id:member.id,label:member.name,state,title:member.state,children:member.roots.map(root=>({
      id:root.id,label:leafName(root.path),title:root.path,state:root.missing ? 'Missing' : rootWriteAccess(root.path,access),
      expand:root.missing ? undefined : () => void loadFiles(member.id),
      children:root.missing ? undefined : [
        ...(page?.files ?? []).filter(file=>file.origin.source_root_id===root.id)
          .map(file=>({id:'file:'+file.path,label:file.path,open:()=>void openFile(file)})),
        ...(page ? [{id:'listing-status',label:page.status}] : []),
        ...(page?.cursor ? [{id:'listing-next',label:'Load more files',open:()=>void loadFiles(member.id,true)}] : []),
      ],
    }))};
  });
  const effective = route.view === 'records' && selected !== 'Query records' ? 'Local records'
    : route.view === 'compose' ? 'Conversation' : selected;
  const [pageTitle,subtitle] = packet ? ['Review the evidence going to the agent','Inspect the frozen attachment and its digest before choosing Send.'] : titles[effective];
  const activeCase = caseOpen && !packet && !props.setup && route.view!=='compose';
  const activeRun = !activeCase && !packet && reviewVisible && runFlow && route.view==='search' && !props.setup ? runLabels[runFlow] : undefined;
  const activeReview = activeRun ?? (!activeCase && !packet && reviewVisible && review && route.view==='search' && !props.setup ? reviewLabels(review.flow,review.step) : undefined);
  const destination = activeCase ? 'Change reports' : activeRun?.rail ?? (activeReview && review ? (review.flow==='wording' && review.step==='decision' ? 'Change reports' : 'Conflicts') : effective);
  const ownerName = reviewOwner.split(' · ')[0].trim();
  const visibleSelection = !activeCase && !activeReview && !packet && effective === 'Search' && !props.setup ? selection : undefined;
  const title = activeCase ? 'Reopen the receipt and sign off the tested case' : visibleSelection ? 'Find the definition behind the code' : activeReview ? activeReview.page + (review?.flow==='architecture' && review.step==='decision' && ownerName ? ' for '+ownerName : '') : !packet && effective==='Search' && role ? 'Search the index and add results to the context' : pageTitle;
  const valid = project.revision !== null && project.state !== 'unindexed';
  const content = <>
    {props.setup}
    {valid ? <>
      {packet?.outcome.status==='ready' && <>{workbench.Packet(packetView!.prompt,packet.outcome.attachment_utf8,packet.outcome.receipt.packet_sha256,
        packet.outcome.receipt.attachment_bytes,packet.outcome.receipt.attachment_budget_bytes,packet.outcome.receipt.included_item_ids.length,
        (index,root)=>project.members.find(member=>member.id===index && member.roots.some(row=>row.id===root))?.name ?? root,
        ()=>{setPacket(undefined);setEditSelection(n=>n+1);})}
        <section class="wk-card wk-source" aria-label="Local omission record"><div class="wk-eyebrow">Local omission record</div>
          {packet.outcome.receipt.omissions.length===0 ? <p>No evidence was omitted.</p> : packet.outcome.receipt.omissions.map((omission,i)=>{
            const item=props.items.find(row=>row.evidence.id===omission.item_id);
            return <div key={i}><strong>{item ? rootLabel(item)+' · '+indexedSourceLabel(item) : 'Context item'}</strong>
              <p>{omission.reason==='user_removed' ? 'Removed from this turn' : omission.reason==='budget' ? 'Outside the attachment budget' : 'Sensitive content redacted · '+(omission.secret_rule ?? 'redacted').replaceAll('_',' ')}</p>
              {item && omission.reason==='user_removed' && <button type="button" onClick={()=>props.updateItem({...item,evidence:{...item.evidence,removed:false}})}>Restore removed item</button>}</div>;
          })}</section></>}
      {runFlow && <div class="wk-review-work" hidden={!activeRun}><RunEvidenceReview key={props.scopeKey+runFlow} flow={runFlow} project={project} items={props.items}
        report={turnReport?.scope===props.scopeKey?turnReport:undefined} add={props.onContext} update={props.updateItem} search={()=>go('Search')}/></div>}
      {activeCase && <CaseReview key={props.scopeKey} project={project} items={props.items} search={()=>go('Search')}
        report={setCaseActivity} add={props.onContext} update={props.updateItem}/>}
      {review && <div class="wk-review-work" hidden={!activeReview}><EditorialReview key={props.scopeKey+review.flow} project={project} flow={review.flow}
        step={review.step} ownerChanged={setReviewOwner} items={props.items} update={props.updateItem} add={props.onContext} search={()=>go('Search')}
        next={()=>openReview(review.flow,'decision')}/></div>}
      <div hidden={activeCase || !!activeReview || !!packet || route.view === 'records' || selected === 'Conflicts' || !!props.setup}><PageVisible.Provider value={!activeCase && !activeReview && !packet && route.view !== 'records' && selected !== 'Conflicts' && !props.setup}>
        <WorkbenchSearchScreen project={project} graphical role={role} command={command} chatItems={props.items} onRole={setRole}
          removeFromChat={item=>props.updateItem({...item,evidence:{...item.evidence,removed:true}})} onIndexFolder={props.showIndexes}
          onIndexLibrary={props.showIndexes} onExistingIndex={props.showExistingIndex} reportSelection={setSelection} onChatContext={props.onContext}/>
        {role==='Developer' && <button type="button" class="wk-review-launch" data-run-open="patch" onClick={()=>openRun('patch')}>Review exporter patch →</button>}
        {role==='QA' && <div class="wk-run-links"><button type="button" data-run-open="worksheet" onClick={()=>openRun('worksheet')}>Reopen earlier worksheet</button>
          <button type="button" data-run-open="hold" onClick={()=>openRun('hold')}>Review retest activity</button></div>}
        {role==='QA' && <button type="button" class="wk-review-launch" data-case-action="launch" onClick={()=>setCaseOpen(true)}>Review a witnessed case →</button>}
        {role==='Writer' && <button type="button" class="wk-review-launch" onClick={()=>openReview('wording',review?.flow==='wording'?review.step:'draft')}>Review guide wording →</button>}
      </PageVisible.Provider></div>
      {!activeReview && !packet && selected === 'Conflicts' && !props.setup && <>{workbench.Card(project.name + ' / unresolved claims',
        workbench.Claims({items:props.items,roles:claims,statements,selected:claimRole,inspect:showClaim,
          origin:item=>rootLabel(item)+' · '+indexedSourceLabel(item)}))}
        {workbench.Source(claim?.title ?? 'Select a supporting source',
          <p>{claim ? 'Inspect the selected indexed passage, add it to context or pin it to the brief.' : 'Choose a cited passage to support the selected claim.'}</p>,
          <><div class="wk-source-actions"><button type="button" onClick={()=>setInspect(!inspect)}>Inspect source →</button>
            <button type="button" onClick={()=>claim?props.onContext(claim):go('Search')}>+ Add to context</button>
            <button type="button" disabled={!claim} onClick={()=>claim && props.updateItem({...claim,evidence:{...claim.evidence,pinned:!claim.evidence.pinned}})}>
              {claim?.evidence.pinned?'Unpin from brief':'Pin to brief'}</button></div>
            {inspect && <section class="wk-inspector"><label>Claim role<select value={claimRole} onChange={e=>setClaimRole(e.currentTarget.value as ClaimRole)}>
              {CLAIM_ROLES.map(role=><option key={role.id} value={role.id}>{role.label}</option>)}</select></label>
              <label>Cited source<select aria-label="Claim cited source" value={claims[claimRole] ?? ''} onChange={e=>{
                const key=e.currentTarget.value;assignClaims(old=>({...old,[claimRole]:key}));setStatements(old=>({...old,[claimRole]:undefined}));
              }}><option value="">Choose from context</option>{props.items.filter(item=>!item.evidence.removed).map(item=><option key={item.key} value={item.key} title={indexedSourceLabel(item)}>{item.title}</option>)}</select></label>
              <label>Claim statement<input value={statements[claimRole] ?? ''} maxLength={256} onInput={e=>{
                const text=e.currentTarget.value;setStatements(old=>({...old,[claimRole]:text}));}}/></label>
              {claim && <><code>{indexedSourceLabel(claim)}</code><pre>{evidenceText(claim.evidence)}</pre></>}
              <button type="button" onClick={()=>setInspect(false)}>Close inspection</button></section>}</>,
          claim ? rootLabel(claim)+' · indexed' : undefined)}
        <button type="button" class="wk-review-launch" onClick={()=>openReview('architecture',review?.flow==='architecture'?review.step:'draft')}>Compare remedies →</button>
      </>}
      {route.view === 'records' && !activeCase && !props.setup && <><ProjectRecords project={project} items={props.items} bookmark={route.record}/>
        <button type="button" class="wk-review-launch" onClick={()=>setCaseOpen(true)}>Reopen a QA Decision →</button></>}
    </> : <section class="wk-card"><h2>Index setup</h2><p>This project has no readable index.</p>
      <button type="button" onClick={()=>props.showIndexes()}>Open Index Library</button></section>}
    {source && workbench.Source(source.title,<details open><summary>Indexed file details</summary><pre>{source.text}</pre></details>,
      <button onClick={()=>setSource(undefined)}>Close source</button>)}
  </>;
  return <>{workbench.Shell({
    notice:props.notice,project:project.name,destination,tree,title,subtitle:activeCase ? 'Open the witnessed output and record a decision for this build and fixture.' : visibleSelection ? 'The header search runs locally. See which project indexes were searched.' : activeReview?.subtitle ?? subtitle,projectTools:props.projectTools,link:item=>destinationPath(project.id,item),onNavigate:go,
    switchProject:<a href={PICKER}>Switch workspace</a>,
    search:<input type="search" aria-label="Global project search" placeholder="Search code and documents in every root…"
      ref={globalInput} value={globalQuery} onInput={event=>setGlobalQuery(event.currentTarget.value)}
      onKeyDown={event=>{if(event.key==='Enter' && globalQuery.trim())go('Search',globalQuery.trim());}}/>,
    content,conversation:<div hidden={!valid || !!props.setup}><BrowserComposer key={route.view==='compose' ? route.record ?? 'current' : 'current'}
      reportTurn={setTurnReport} caseActivity={activeCase ? caseActivity : undefined} localSelection={visibleSelection} reviewSummary={review && activeReview && reviewOwner ? (review?.flow==='architecture'?'Decision owner · ':'Evidence note · ')+reviewOwner : undefined}
      editSelection={editSelection} scopeKey={props.scopeKey} project={project} reportAccess={setAccess} inspectPacket={(value,prompt)=>setPacket(value?{value,prompt:prompt??''}:undefined)} packetOpen={!!packet} attachSource={()=>go('Search')} conversationId={route.view==='compose'?route.record:undefined} visible={valid && !props.setup} items={props.items} onContext={props.updateItem}/></div>,
  })}</>;
}
