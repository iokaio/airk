// SPDX-License-Identifier: Apache-2.0
// One project in the browser. Search and the conversation stay in the page while another page is on
// view, so a search, its results and a message in progress are still there on the way back.
import { contextScoringLines } from '../../vscode/src/scoringPresentation';
import { Fragment, type JSX } from 'preact';
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'preact/hooks';
import { WORKBENCH_DESTINATIONS, type WorkbenchDestinationId } from '../../ui/src/destinations';
import { projectTree } from '../../ui/src/workbench/projectTree';
import { browserTreeNodes, type TreeFile as IndexedFile, type TreePage as FilePage, type TreeSearch } from './browserProjectTree';
import { contextItem, type ContextItem } from '../../ui/src/workbench/composeDraft';
import { frozenAttachmentRows } from '../../ui/src/workbench/roleReview';
import { snapshotNotice } from '../../ui/src/workbench/disposition';
import type { ReviewExcerpt, ReviewOmission } from '../../ui/src/workbench/searchPage';
import { combinedRows, originArgs, originatingResult } from '../../vscode/src/explorerSearch';
import { continuationOf, evidencePayload } from '../../vscode/src/workbench/evidenceReads';
import { array, fields, indexedVersion, publicationNotice, relativePath, string, type WriteAccess } from '../../ui/src/workbench/search';
import { nativeSavedSourceState } from '../../vscode/src/sourceVerification';
import { workbenchPresentation, workbenchReadProblem } from './WorkbenchPresentation';
import { browserPath, WORKBENCH_REVIEW_ANCHOR, type BrowserRoute } from './browserRoutes';
import { workbenchDestination, workbenchPath } from './browserProjectNavigation';
import { conversationCollapsed, rememberConversation } from './projectSpace';
import { currentSession, onSessionChange } from './session';
import { BrowserContextPage } from './BrowserContextPage';
import { CaseReview } from './CaseReview';
import { BrowserComposer, type OutgoingReview } from './BrowserComposer';
import { RunEvidenceReview } from './RunEvidenceReview';
import { runLabels, type RunFlow, type TurnReport } from '../../ui/src/workbench/runReview';
import { EditorialReview } from './EditorialReview';
import { reviewLabels, type ReviewFlow, type ReviewStep } from '../../ui/src/workbench/editorialReview';
import { WorkbenchEvidenceScreen } from './WorkbenchEvidenceScreen';
import { AddFolderCard, BrowserSearch, type SearchCommand } from './BrowserSearch';
import { BrowserImpact } from './impact/BrowserImpact';
import { browserWorkbenchSearch, type WorkbenchSearchResult } from './workbenchSearch';
import { workbench } from './graphicalWorkbench';
import { ProjectRecords } from './ProjectRecords';
import type { KnownSpace } from './recordBrowser';

const pageTitle = (id: WorkbenchDestinationId) => WORKBENCH_DESTINATIONS.find(entry => entry.id === id)!.label;

/** A review opened from Records or Context. It keeps what was entered while another page is on view. */
type OpenReview = { kind: 'case' } | { kind: 'run'; flow: RunFlow } | { kind: 'editorial'; flow: ReviewFlow; step: ReviewStep };
const reviewPage = (review: OpenReview): WorkbenchDestinationId =>
  review.kind === 'editorial' && review.flow === 'architecture' ? 'context' : 'records';

export function BrowserWorkbench(props: { scopeKey: string; project: KnownSpace; route: BrowserRoute; items: ContextItem[];
  onContext(item: ContextItem): boolean; updateItem(item: ContextItem): void;
  open(route: BrowserRoute): void; navigate(id: WorkbenchDestinationId): void;
  showIndexes(root?: string): void; showExistingIndex(id: string): void;
  projectMenu: JSX.Element; folders: string; notice?: JSX.Element; setup?: JSX.Element;
  /** A project page outside the Workbench, such as Management or Help. */
  other?: { title: string; content: JSX.Element };
  focusSearch: number; mainRef(node: HTMLElement | null): void }): JSX.Element {
  const { project, route } = props;
  const current = workbenchDestination(route), onSearch = current === 'search';
  const [outgoing, setOutgoing] = useState<OutgoingReview>();
  const headingRef = useRef<HTMLHeadingElement | null>(null);
  const wasReviewing = useRef(false);
  const [focusAfterReview, setFocusAfterReview] = useState(0);
  const [editSelection,setEditSelection] = useState(0);
  const [collapsed, setCollapsed] = useState(conversationCollapsed);
  const [waiting, setWaiting] = useState({ draft: false, permission: false });
  const pane = useRef<HTMLDivElement>(null), chat = useRef<HTMLButtonElement>(null), moveFocus = useRef(false);
  /** The person's own choice is remembered. Opening for a permission request or for the selection is not. */
  function collapse(next: boolean) {
    rememberConversation(next);
    moveFocus.current = true;
    setCollapsed(next);
  }
  const [command, issue] = useState<SearchCommand>();
  const [result, setResult] = useState<WorkbenchSearchResult>();
  const [review, setReview] = useState<OpenReview>();
  const [reviewShown, showReview] = useState(false);
  const [caseActivity, setCaseActivity] = useState<JSX.Element>();
  const [turnReport,setTurnReport] = useState<TurnReport>();
  const [reviewOwner,setReviewOwner] = useState('');
  const [facts, setFacts] = useState(false);
  const [access, setAccess] = useState<WriteAccess>({folder:'',enforced:false,readOnly:false});
  const [filesOpen, openFiles] = useState(false);
  const conversation = useRef<string>();
  if (route.area === 'workbench' && route.view === 'compose' && route.record) conversation.current = route.record;
  function sourceName(item: ContextItem) {
    const origin = item.evidence.origin;
    return 'screen_context' in origin ? 'Screen context' : project.members.find(member=>member.id===origin.index_id)?.name ?? 'Indexed source';
  }
  const [pages, setPages] = useState<Record<string, FilePage>>({});
  const [openedIndexes,setOpenedIndexes] = useState<ReadonlySet<string>>(new Set());
  const [watch,setWatch] = useState<Record<string,string>>({});
  const [watchError,setWatchError] = useState('');
  const treeProject=useRef(project);
  const [source, setSource] = useState<{title:string; text:string; excerpt?:string; location?:string; technical?:unknown}>();
  const sequence = useRef(0), serial = useRef(0), mounted = useRef(false);
  const loads = useRef(new Set<string>());
  const pageKey = (indexId: string) => JSON.stringify([props.scopeKey,indexId]);
  const scope = useRef(props.scopeKey);
  scope.current = props.scopeKey;
  const port = useMemo(() => browserWorkbenchSearch(project), [project]);
  const searchBox = useRef<HTMLInputElement>(null);
  useLayoutEffect(() => {
    mounted.current = true;
    return () => { mounted.current = false; serial.current++; };
  }, []);
  useLayoutEffect(() => {
    const reset = () => {
      serial.current++;
      sequence.current++;
      loads.current.clear();
      issue(undefined);setOpenedIndexes(new Set());setWatch({});setWatchError('');setResult(undefined);
      setPages({});
      setSource(undefined);
      setOutgoing(undefined);
      setReview(undefined);showReview(false);setReviewOwner('');setCaseActivity(undefined);setTurnReport(undefined);
    };
    reset();
    return onSessionChange(reset);
  }, [props.scopeKey]);
  // A page opened from the menu, from a link or with Back starts on that page, not in a review of it.
  useLayoutEffect(() => {
    setOutgoing(undefined);showReview(false);
    setFacts(current === 'activity' && window.location.hash === WORKBENCH_REVIEW_ANCHOR);
  }, [route]);
  useLayoutEffect(() => {
    const open = Boolean(outgoing && route.area === 'workbench' && !props.setup);
    if (open && !wasReviewing.current) headingRef.current?.focus();
    wasReviewing.current = open;
  }, [outgoing, route.area, props.setup]);
  useLayoutEffect(() => {
    if (!focusAfterReview) return;
    searchBox.current?.focus();
  }, [focusAfterReview]);
  useLayoutEffect(() => {
    if (!props.focusSearch) return;
    setOutgoing(undefined);
    searchBox.current?.focus();
    searchBox.current?.select();
  }, [props.focusSearch]);
  function toSearch(tree?: TreeSearch) {
    setOutgoing(undefined);
    props.navigate('search');
    if (tree) issue({ sequence: ++sequence.current, tree });
  }
  function openReview(next: OpenReview) {
    setOutgoing(undefined);setReview(next);showReview(true);
  }
  useLayoutEffect(()=>{
    if(treeProject.current===project)return;
    treeProject.current=project;
    serial.current++;sequence.current++;loads.current.clear();
    if(command?.tree)issue({sequence:sequence.current});
    setPages({});setSource(undefined);setWatch({});setWatchError('');setOpenedIndexes(new Set());
  },[project]);
  useEffect(()=>{
    if(!openedIndexes.size || props.setup || !currentSession())return;
    const check=currentCheck();
    let active=true;
    setWatchError('');
    void port.treeWatch(check).then(states => {
      check();
      if (active) setWatch(Object.fromEntries(Object.entries(states).map(([id, label]) => [pageKey(id), label])));
    }).catch(error=>{
      try {check();} catch {return;}
      if(active){
        setWatch(Object.fromEntries(project.members.map(member => [pageKey(member.id), 'Watch unavailable'])));
        setWatchError(error instanceof Error ? error.message : 'Watch status unavailable.');
      }
    });
    return ()=>{active=false;};
  },[props.scopeKey,port,!!props.setup,openedIndexes.size>0]);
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
    setPages(prior=>({...prior,[key]:{...previous,files:previous?.files ?? [],status:previous?.status ?? 'Loading indexed files',problem:undefined,loading:true}}));
    try {
      const capture = await port.captureEvidence(check);
      const { payload } = await capture.read({ tool:'airk_list_files',
        arguments:{ index_ids:[indexId], prefix:'',limit:32,max_bytes:32768, ...(more ? {cursor:previous.cursor} : {}) } }, check, () => {}, true);
      check();
      const rows = combinedRows(payload);
      if (!rows) throw Error('The service omitted the indexed origins.');
      const vector = fields(payload.publication_vector);
      const vectorMembers = array(vector.members);
      const vectorMember = fields(vectorMembers[0]);
      const notice = publicationNotice(vectorMember);
      if (notice) throw Error('Index publication · ' + notice);
      const token = vectorMembers.length === 1 && vectorMember.index_id === indexId
        ? fields(vectorMember.publication).token : undefined;
      if (typeof token !== 'string') throw Error('The service did not return the indexed version.');
      const publication = token;
      if (more && previous.publication !== publication) throw Error('The index publication changed. Reopen the listing.');
      const files = new Map<string,IndexedFile>();
      for (const file of more ? previous.files : []) files.set(JSON.stringify([file.origin.source_root_id,file.path]),file);
      for (const {row,origin} of rows) {
        const path = relativePath(origin.source_relative_path);
        const indexedPath = relativePath(row.path ?? fields(row.citation).path);
        const member=project.members.find(item=>item.id===indexId);
        if (!path || !indexedPath || origin.publication.token !== token
          || origin.index_id!==indexId || origin.project_ids.length!==1 || origin.project_ids[0]!==project.id
          || !member?.roots.some(root=>!root.missing && root.id===origin.source_root_id)) throw Error('An indexed file has a different origin.');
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
      const status = cursor ? 'More indexed files are available' : partial ? 'Only some indexed files could be listed' : 'Indexed files';
      setPages(prior=>({...prior,[key]:{files:[...files.values()],publication,cursor,status,partial:!!partial}}));
    } catch (cause) {
      try { check(); } catch { return; }
      const problem=workbenchReadProblem(cause, 'listing files in the selected folder');
      setPages(prior=>({...prior,[key]:{files:[],status:'Listing unavailable',partial:true,problem}}));
    } finally {
      try { check(); loads.current.delete(key); } catch { /* A new scope owns its own pending reads. */ }
    }
  }
  async function openFile(file: IndexedFile) {
    const check = currentCheck(), ticket = ++sequence.current;
    try {
      const capture = await port.captureEvidence(check);
      const {payload, observation} = await capture.read({tool:'airk_file_info',arguments:{...originArgs(file.origin),path:file.indexedPath,verification:'report'}},check,()=>{},true);
      check();
      if (payload.schema !== 'airk.combined-read/1') throw Error('Missing qualified file response.');
      const verified = originatingResult(payload,file.origin);
      const state = nativeSavedSourceState(verified.payload, string(verified.payload.content_hash), verified.publication);
      const excerpt = await port.treeExcerpt(file, check).catch(() => undefined);
      check();
      const folder = project.members.find(member => member.id === file.origin.index_id)?.roots.find(root => root.id === file.origin.source_root_id);
      const status = state === 'matches_index' ? 'Original matches the indexed copy'
        : state === 'changed_since_index' ? 'Original changed since indexing'
        : state === 'missing' ? 'Original file is missing' : 'Original file could not be verified';
      if (ticket === sequence.current) setSource({ title: file.path, text: status + ' · ' + indexedVersion(verified.publication),
        excerpt: excerpt?.text, location: [folder?.path, file.path].filter(Boolean).join(' / '), technical: observation });
    } catch (cause) {
      try {check();} catch {return;}
      if (ticket === sequence.current) setSource({title:file.path,text:'The indexed file could not be opened. Refresh the project tree and try again.'});
    }
  }
  const {nodes,branches} = browserTreeNodes(project, access, index => pages[pageKey(index)], index => watch[pageKey(index)], openedIndexes, result?.coverage);
  const rendered = currentCheck();
  const branch = (id:string) => {
    try { rendered(); } catch { return; }
    return branches.get(id);
  };
  async function addFile(file:IndexedFile) {
    const check=currentCheck(), ticket=++sequence.current;
    try {
      const {origin,text,sourceHash}=await port.treeExcerpt(file,check);
      check();
      if(ticket!==sequence.current)return;
      const key=JSON.stringify([origin.index_id,origin.source_root_id,file.path,origin.publication.token,1,1,sourceHash ?? null]);
      const item=contextItem(key,file.path,origin,text,{first:1,last:1});
      const kept=props.onContext({...item,sourceHash,excerpt:text});
      setSource({title:file.path,text:kept?'Added the first indexed line to context.':'Agent chat context holds up to 128 items.'});
    } catch(error) {
      try { check(); } catch { return; }
      if(ticket===sequence.current)setSource({title:file.path,text:error instanceof Error?error.message:'Indexed excerpt unavailable.'});
    }
  }
  const tree = projectTree(nodes,access,{
    expand(id,more) {
      const target=branch(id);
      if(!target)return;
      if(!target.root)setOpenedIndexes(previous=>new Set(previous).add(target.index));
      else if(!target.missing)void loadFiles(target.index,more);
    },
    open(id) { const file=branch(id)?.file; if(file){toSearch();void openFile(file);} },
    context(id) { const file=branch(id)?.file; if(file){toSearch();void addFile(file);} },
    search(id) {
      const target=branch(id);
      if (!target) return;
      if (target.missing) {setSource({title:target.label,text:'This tree item is unavailable in the current project.'});return;}
      toSearch(target);
    },
    manage(id,screen) {
      const target=branch(id);
      if(!target)return;
      if(screen==='jobs')props.open({space:project.id,area:'manage',view:'logs'});
      else props.showExistingIndex(target.index);
    },
  });
  const valid = project.revision !== null && project.state !== 'unindexed';
  const inWorkbench = route.area === 'workbench' && !props.setup;
  const showingOutgoing = Boolean(inWorkbench && outgoing && outgoing.preview.outcome.status === 'ready');
  const shown = review && reviewShown && inWorkbench && !showingOutgoing && reviewPage(review) === current ? review : undefined;
  const reviewing = shown?.kind === 'run' ? runLabels[shown.flow] : shown?.kind === 'editorial' ? reviewLabels(shown.flow,shown.step) : undefined;
  const owner = shown?.kind === 'editorial' && reviewOwner ? reviewOwner : undefined;
  const ownerName = shown?.kind === 'editorial' && shown.flow === 'architecture' && shown.step === 'decision' ? owner?.split(' · ')[0].trim() : undefined;
  const title = props.setup ? 'Add a folder' : props.other?.title ?? (showingOutgoing ? 'Review outgoing message'
    : shown?.kind === 'case' ? 'Reopen the receipt and sign off the tested case'
    : reviewing ? reviewing.page + (ownerName ? ' for ' + ownerName : '') : pageTitle(current));
  const plain = inWorkbench && !showingOutgoing && !shown;
  const formatLines = (lines: ContextItem['evidence']['lines']) =>
    lines ? (lines.first === lines.last ? 'line ' + lines.first : 'lines ' + lines.first + '–' + lines.last) : undefined;
  const outgoingView = showingOutgoing && outgoing && outgoing.preview.outcome.status === 'ready' ? (() => {
    const { preview } = outgoing;
    if (preview.outcome.status !== 'ready') return null;
    const { receipt, attachment_utf8 } = preview.outcome;
    const byId = new Map(outgoing.items.map(item => [item.evidence.id, item]));
    const rows = frozenAttachmentRows(attachment_utf8);
    const attached = rows?.length === receipt.included_item_ids.length ? rows : undefined;
    const excerpts: ReviewExcerpt[] = receipt.included_item_ids.map((id, position) => {
      const item = byId.get(id);
      const origin = item?.evidence.origin;
      const warning = snapshotNotice(preview.evidence_warnings?.find(row => row.item_id === id)?.status);
      const text = attached?.[position].text;
      if (!origin) return { key: id, source: item?.title ?? 'Context item', warning, text };
      if ('screen_context' in origin) return { key: id, source: item?.title ?? 'Context item', path: 'From this screen', warning, text };
      return { key: id, source: sourceName(item!), path: origin.source_relative_path, lines: formatLines(item!.evidence.lines), warning, text };
    });
    const omissions: ReviewOmission[] = receipt.omissions.map((omission, at) => {
      const item = byId.get(omission.item_id);
      const liveItem = props.items.find(row => row.evidence.id === omission.item_id) ?? item;
      const origin = item?.evidence.origin;
      const source = item ? ('screen_context' in item.evidence.origin ? item.title : sourceName(item)) : (omission.reason === 'secret_redaction' ? undefined : 'Context item');
      const path = origin ? ('screen_context' in origin ? 'From this screen' : origin.source_relative_path) : undefined;
      const lines = item ? formatLines(item.evidence.lines) : undefined;
      const reason = omission.reason === 'user_removed' ? 'You removed it'
        : omission.reason === 'budget' ? 'Outside the attachment budget'
        : 'Sensitive content · ' + (omission.secret_rule ?? 'redacted').replaceAll('_', ' ');
      return {
        key: omission.item_id + '-' + at,
        source, path, lines, reason,
        restore: omission.reason === 'user_removed' && liveItem?.evidence.removed
          ? () => props.updateItem({ ...liveItem, evidence: { ...liveItem.evidence, removed: false } })
          : undefined,
      };
    });
    return workbench.Review({
      stale: outgoing.stale,
      message: outgoing.prompt,
      history: outgoing.history.map(row => ({ role: row.entry.role === 'user' ? 'You' : 'Assistant', text: row.entry.text })),
      scoringLines: contextScoringLines(preview.screen_context_scoring, id => byId.get(id)?.title),
      bytes: receipt.attachment_bytes,
      budget: receipt.attachment_budget_bytes,
      excerpts,
      prepared: attached ? undefined : attachment_utf8,
      omissions,
      details: <details>
        <summary>Details</summary>
        <dl class="reviewed">
          <dt>Packet ID</dt><dd><code>{receipt.packet_id}</code></dd>
          <dt>Digest</dt><dd><code>{receipt.packet_sha256}</code></dd>
          <dt>Draft revision</dt><dd><code>{receipt.draft_revision}</code></dd>
          {attached?.map((row, at) => row.revision && <Fragment key={at}><dt>{row.title}</dt><dd>{indexedVersion(row.revision)}</dd></Fragment>)}
        </dl>
        {outgoing.instruction ? <><h3>Outgoing instructions</h3><pre>{outgoing.instruction.text}</pre></> : null}
        {workbenchPresentation.TechnicalDetails({ value: preview, filename: 'airk-outgoing-preview.json', label: 'Prepared message as JSON' })}
      </details>,
      editSelection: () => { setOutgoing(undefined); setCollapsed(false); setEditSelection(n => n + 1); },
      back: () => { toSearch(); setFocusAfterReview(n => n + 1); },
    });
  })() : null;
  // The keys keep the search and its results when the page beside them in the document changes.
  const work = <>
    {props.setup}
    {!props.setup && props.other && <Fragment key="other">{props.other.content}</Fragment>}
    {valid ? <Fragment key="project">
      {outgoingView}
      {review?.kind === 'run' && <div class="wk-review-work" hidden={shown !== review}><RunEvidenceReview key={props.scopeKey+review.flow} flow={review.flow} project={project} items={props.items}
        report={turnReport?.scope===props.scopeKey?turnReport:undefined} add={props.onContext} update={props.updateItem} search={()=>toSearch()}/></div>}
      {review?.kind === 'case' && <div class="wk-review-work" hidden={shown !== review}><CaseReview key={props.scopeKey} project={project} items={props.items} search={()=>toSearch()}
        report={setCaseActivity} add={props.onContext} update={props.updateItem}/></div>}
      {review?.kind === 'editorial' && <div class="wk-review-work" hidden={shown !== review}><EditorialReview key={props.scopeKey+review.flow} project={project} flow={review.flow}
        step={review.step} ownerChanged={setReviewOwner} items={props.items} update={props.updateItem} add={props.onContext} search={()=>toSearch()}
        next={()=>openReview({ ...review, step: 'decision' })}/></div>}
      <div class="wk-work" hidden={!plain || !onSearch}>
        <BrowserSearch project={project} command={command} chatItems={props.items} inputRef={searchBox}
          updateChatItem={props.updateItem} onIndexFolder={props.showIndexes}
          onManageProject={() => props.navigate('management')}
          reportResult={setResult} onChatContext={props.onContext}/>
        {source && workbench.Source(source.title,<section aria-label="Indexed file details">
          {source.location && <p>{source.location}</p>}
          <p>{source.text}</p>
          {source.excerpt !== undefined ? <><h3>First indexed line</h3><pre>{source.excerpt}</pre></> : null}
          {source.technical !== undefined && workbenchPresentation.TechnicalDetails({ value: source.technical, filename: 'airk-indexed-file.json' })}
        </section>, <button type="button" onClick={()=>setSource(undefined)}>Close source</button>)}
      </div>
      {plain && current === 'evidence' && workbench.Card('Evidence desk',
        <WorkbenchEvidenceScreen port={port} project={project.id} passages={result?.citations ?? []} showHeading={false}/>)}
      <div class="wk-work" hidden={!plain || current !== 'context'}><BrowserContextPage key={props.scopeKey} items={props.items}
        sourceName={sourceName} update={props.updateItem} search={()=>toSearch()}
        compare={()=>openReview({ kind: 'editorial', flow: 'architecture', step: review?.kind === 'editorial' && review.flow === 'architecture' ? review.step : 'draft' })}/></div>
      {plain && current === 'activity' && <section class="wk-card wk-task">
        <div class="row-actions">{([['Run activity', false], ['Impact and agent facts', true]] as const).map(([label, value]) =>
          <button key={label} type="button" aria-pressed={facts === value} onClick={() => {
            window.history.replaceState(null, '', workbenchPath(project.id, 'activity') + (value ? WORKBENCH_REVIEW_ANCHOR : ''));
            setFacts(value);
          }}>{label}</button>)}
          <button type="button" onClick={()=>props.open({space:project.id,area:'manage',view:'agents'})}>Agent sessions</button></div>
        <BrowserImpact key={props.scopeKey + facts} project={project} onContext={props.onContext} showHeading={false} initialScreen={facts ? 'changes' : 'trail'}/>
      </section>}
      {plain && route.view === 'records' && <><ProjectRecords project={project} items={props.items} bookmark={route.record}/>
        <details class="wk-card"><summary>New review</summary><div class="row-actions">
          <button type="button" class="wk-review-launch" data-run-open="patch" onClick={()=>openReview({kind:'run',flow:'patch'})}>Review exporter patch →</button>
          <button type="button" data-run-open="worksheet" onClick={()=>openReview({kind:'run',flow:'worksheet'})}>Reopen earlier worksheet</button>
          <button type="button" data-run-open="hold" onClick={()=>openReview({kind:'run',flow:'hold'})}>Review retest activity</button>
          <button type="button" class="wk-review-launch" data-case-action="launch" onClick={()=>openReview({kind:'case'})}>Reopen a QA decision →</button>
          <button type="button" class="wk-review-launch" onClick={()=>openReview({kind:'editorial',flow:'wording',step:review?.kind==='editorial' && review.flow==='wording'?review.step:'draft'})}>Review guide wording →</button>
        </div></details></>}
    </Fragment> : inWorkbench && <>
      {onSearch && workbench.SearchForm({
        query: '', kind: 'passages', scope: '', scopes: [{ id: '', label: 'Entire project' }],
        busy: false, unavailable: 'Index this project to search',
        type() {}, search() {}, chooseKind() {}, chooseScope() {},
      })}
      <AddFolderCard project={project.name} add={()=>props.showIndexes()} manage={()=>props.navigate('management')}/>
    </>}
  </>;
  const beside = inWorkbench && (valid || project.state === 'unindexed');
  useLayoutEffect(() => {
    if (!waiting.permission) return;
    moveFocus.current = document.activeElement === chat.current;
    setCollapsed(false);
  }, [waiting.permission]);
  useLayoutEffect(() => {
    if (!moveFocus.current) return;
    moveFocus.current = false;
    if (collapsed) chat.current?.focus();
    else pane.current?.querySelector<HTMLElement>('.wk-agent-heading button')?.focus();
  }, [collapsed]);
  return <>{workbench.Page({
    project: props.projectMenu, folders: props.folders, title, mainRef: props.mainRef, headingRef: node => { headingRef.current = node; }, notice: props.notice,
    current: showingOutgoing ? 'context' : current,
    counts: { context: props.items.filter(item=>!item.evidence.removed).length },
    link: id => workbenchPath(project.id, id),
    navigate: id => { setOutgoing(undefined); props.navigate(id); },
    files: <><button type="button" aria-expanded={filesOpen} onClick={()=>openFiles(!filesOpen)}>{filesOpen ? 'Hide files' : 'Browse files'}</button>
      {filesOpen && workbench.Tree(tree)}{filesOpen && watchError && <p role="status" data-tree-watch-problem>{watchError}</p>}</>,
    work, beside,
    collapsed: beside && collapsed ? <span class="chat-closed"><button type="button" ref={chat} onClick={() => collapse(false)}>
      {(waiting.permission || waiting.draft) && <span class="dot" />}{waiting.permission ? 'Chat · permission requested' : waiting.draft ? 'Chat · draft' : 'Chat'}</button></span> : undefined,
    conversation: <div ref={pane} hidden={!beside || collapsed}><BrowserComposer key={conversation.current ?? 'current'}
      reportTurn={setTurnReport} caseActivity={shown?.kind==='case' ? caseActivity : undefined}
      reviewSummary={owner && shown?.kind === 'editorial' ? (shown.flow==='architecture'?'Decision owner · ':'Evidence note · ')+owner : undefined}
      collapse={() => collapse(true)} onWaiting={setWaiting}
      editSelection={editSelection} scopeKey={props.scopeKey} project={project} reportAccess={setAccess}
      reviewOpen={showingOutgoing} onReview={setOutgoing} shown={beside}
      openAgents={()=>{window.open(browserPath({space:'service',area:'manage',view:'agents'}),'_blank','noopener');}} openProfiles={()=>props.open({space:project.id,area:'manage',view:'agent-settings'})}
      conversationId={conversation.current} visible={valid || project.state === 'unindexed'} items={props.items} onContext={props.updateItem}/></div>,
  })}</>;
}
