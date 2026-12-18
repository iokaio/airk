// SPDX-License-Identifier: Apache-2.0
// One project in the browser. Search and the conversation stay in the page while another page is on
// view, so a search, its results and a message in progress are still there on the way back.
import { contextScoringLines } from '../../vscode/src/scoringPresentation';
import { Fragment, type JSX } from 'preact';
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'preact/hooks';
import { WORKBENCH_DESTINATIONS, type WorkbenchDestinationId } from '../../ui/src/destinations';
import { projectTree } from '../../ui/src/workbench/projectTree';
import { browserTreeNodes, type TreeFile as IndexedFile, type TreePage as FilePage, type TreeSearch } from './browserProjectTree';
import { contextItem, withheldReason, type ContextItem } from '../../ui/src/workbench/composeDraft';
import { CONTEXT_FULL, type ContextChange } from '../../ui/src/workbench/contextList';
import { contextNotice, excerptNotice, forgottenNotice, initialContextView, originalLocation, pinNotice, type ContextOverLimit } from '../../ui/src/workbench/contextPage';
import { reviewRows } from '../../ui/src/workbench/searchPage';
import { combinedRows, originArgs, originatingResult } from '../../vscode/src/explorerSearch';
import { continuationOf, evidencePayload } from '../../vscode/src/workbench/evidenceReads';
import { nativeSavedSourceState } from '../../vscode/src/sourceVerification';
import { array, fields, indexedVersion, OPEN_CURRENT_VERSION, publicationNotice, relativePath, string, type WriteAccess } from '../../ui/src/workbench/search';
import { workbenchPresentation, workbenchReadFailure, workbenchReadProblem } from './WorkbenchPresentation';
import type { ReadFailure } from '../../vscode/src/explorerErrors';
import { browserPath, RECORD_SETTINGS, WORKBENCH_REVIEW_ANCHOR, type BrowserRoute } from './browserRoutes';
import { workbenchDestination, workbenchPath } from './browserProjectNavigation';
import { conversationCollapsed, projectHolds, rememberConversation } from './projectSpace';
import { currentSession, onSessionChange } from './session';
import { CaseReview } from './CaseReview';
import { BrowserComposer, type BrowserConversationChoice, type HeldBrowserTurn, type OutgoingReview } from './BrowserComposer';
import { FolderPicker } from './folderPicker';
import { RunEvidenceReview } from './RunEvidenceReview';
import { runLabels, type RunFlow, type TurnReport } from '../../ui/src/workbench/runReview';
import { EditorialReview } from './EditorialReview';
import { reviewLabels, type ReviewFlow, type ReviewStep } from '../../ui/src/workbench/editorialReview';
import { WorkbenchEvidenceScreen } from './WorkbenchEvidenceScreen';
import { AddFolderCard, BrowserSearch, type SearchCommand } from './BrowserSearch';
import { BrowserImpact } from './impact/BrowserImpact';
import { browseWorkbenchFolders, browserWorkbenchSearch, FILE_SUPERSEDED, LineRangeError, SupersededFileError, type FolderCandidate, type WorkbenchSearchResult } from './workbenchSearch';
import { workbench } from './graphicalWorkbench';
import { ProjectRecords } from './ProjectRecords';
import { ProjectRunActivity } from './ProjectRunActivity';

const reviewMode = (hash: string): 'impact' | 'tests' | 'changes' => hash === '#review/impact' ? 'impact' : hash === '#review/tests' ? 'tests' : 'changes';
import type { KnownSpace } from './recordBrowser';
import { admittedReviewItems } from './recordReads';
import type { QualifiedOrigin } from '../../contracts-gen/i3';

const pageTitle = (id: WorkbenchDestinationId) => WORKBENCH_DESTINATIONS.find(entry => entry.id === id)!.label;

/** A review opened from Records or Context. It keeps what was entered while another page is on view. */
type OpenReview = { kind: 'case' } | { kind: 'run'; flow: RunFlow } | { kind: 'editorial'; flow: ReviewFlow; step: ReviewStep; fromRecords?: boolean };
const reviewKey = (review: OpenReview) => review.kind === 'case' ? review.kind : review.flow;
const reviewPage = (review: OpenReview): WorkbenchDestinationId =>
  review.kind === 'editorial' && review.flow === 'architecture' && !review.fromRecords ? 'context' : 'records';

type FilePlace = 'search' | 'evidence' | 'context' | 'activity';
type OpenedFileState = {
  /** The page that opened the file. It stays there, and its Back button returns to what was on that page. */
  page: FilePlace;
  treeId: string;
  file: IndexedFile;
  indexName: string;
  loading: boolean;
  loadingMore?: boolean;
  indexedLines?: number;
  lines: string[];
  /** The lines that a citation names. The first read starts a little before them. */
  cited?: { first: number; last: number };
  loadedStart: number;
  loadedEnd: number;
  /** One line alone is longer than a read may be. */
  cutLines: readonly number[];
  /** What the service says about the original file, the indexed version and the packet it said it in. */
  facts?: { state: string; version: string; folder?: string; text: boolean; unchecked?: string; observation: unknown };
  error?: 'info' | 'lines' | 'more' | 'earlier' | 'document';
  /** The current version of the file, after the one on view can no longer be read. It opens only when the person asks for it. */
  newer?: IndexedFile;
  problem?: ReadFailure;
  from: string;
  to: string;
  adding?: boolean;
  addMessage?: string;
  addError?: ReadFailure;
  focusSeq: number;
};

type UnindexedState = {
  workspace: string;
  loading?: boolean;
  missing?: FolderCandidate[];
  partial?: boolean;
  error?: string;
};

const FILE_CHUNK_LINES = 200;
const ORIGINAL_CHANGED = 'Original changed since indexing';
/** The lines that are shown before a cited passage. */
const LINES_BEFORE = 20;
const HELD_REASONS = {
  folder_gone: 'Its folder is no longer in this project.',
  file_gone: 'Its file is no longer in this project.',
  unchecked: 'AIRK could not read the folders of this project. Refresh the project, then add it again.',
} as const;


/** Why AIRK does not know whether an original file still matches its indexed copy. */
function notCompared(verification: unknown): string {
  const states = array(fields(verification).sources).map(source => string(fields(source).state));
  return states.includes('unreadable') ? 'AIRK could not read the original file to compare it.'
    : states.includes('changed_during_check') ? 'The original file changed while AIRK compared it.'
    : states.includes('budget_exhausted') ? 'AIRK stopped at its limit before it compared the original file.'
    : 'AIRK has not compared the original file with this version.';
}

export function BrowserWorkbench(props: { scopeKey: string; project: KnownSpace;
  /** Changes each time that the person has the project read again. */
  refreshed: number; route: BrowserRoute; items: ContextItem[];
  conversationChoice: { current: BrowserConversationChoice | undefined };
  retainedTurn?: HeldBrowserTurn;
  onTurn?(turn: HeldBrowserTurn, running: boolean): void;
  onContext(item: ContextItem): ContextChange<ContextItem>; updateItem(item: ContextItem): ContextChange<ContextItem>; forgetRemoved(): number;
  /** Whether the person removed this item after `asked`, a time of `performance.now()`. */
  removedSince(key: string, asked: number): boolean;
  onWaiting?(waiting: { message: boolean; items: number; runningAgent?: string }): void;
  /** Excerpts stay hidden while the folders of the project are read again, and after that failed. */
  foldersCheck?: 'checking' | 'failed';
  open(route: BrowserRoute, logIndex?: string): void; navigate(id: WorkbenchDestinationId): void;
  showIndexes(root?: string): void; showExistingIndex(id: string): void;
  projectMenu: JSX.Element; folders: string; notice?: JSX.Element; setup?: JSX.Element;
  /** A project page outside the Workbench, such as Management or Help. */
  other?: { title: string; content: JSX.Element };
  focusSearch: number; mainRef(node: HTMLElement | null): void }): JSX.Element {
  const { project, route, foldersCheck } = props;
  /** The items as the pages may draw them. What is sent or saved comes from `props.items`. */
  const shownItems = useMemo(() => foldersCheck ? props.items.map((item): ContextItem => ({ ...item, withheld: 'project' })) : props.items, [props.items, foldersCheck]);
  const current = workbenchDestination(route), onSearch = current === 'search';
  const [outgoing, setOutgoing] = useState<OutgoingReview>();
  const headingRef = useRef<HTMLHeadingElement | null>(null);
  const wasReviewing = useRef(false);
  const [focusAfterReview, setFocusAfterReview] = useState(0);
  const [contextView, showContext] = useState(initialContextView);
  const [attached, setAttached] = useState(true);
  const [overLimit, setOverLimit] = useState<ContextOverLimit>();
  const contextHeading = useRef<HTMLElement | null>(null), contextEntries = useRef(new Map<string, HTMLElement>());
  /** What takes the keyboard on the Context page once it is drawn: an item, or the heading. */
  const [contextFocus, focusContext] = useState<{ key?: string }>();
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
  const [reviewHistory, retainReview] = useState<Record<string, OpenReview>>({});
  const [reviewShown, showReview] = useState(false);
  const [caseActivity, setCaseActivity] = useState<JSX.Element>();
  const [recordType, setRecordType] = useState<{ type: 'review_note' | 'decision'; sequence: number }>();
  const [turnReport,setTurnReport] = useState<TurnReport>();
  const [reviewOwner,setReviewOwner] = useState('');
  const [facts, setFacts] = useState(() =>
    current === 'activity' && [WORKBENCH_REVIEW_ANCHOR, '#review/impact', '#review/tests'].includes(window.location.hash));
  const [impactMode, setImpactMode] = useState(() => reviewMode(window.location.hash));
  const [access, setAccess] = useState<WriteAccess>({folder:'',enforced:false,readOnly:false});
  /** Impact is read inside Evidence. It keeps its inputs while the person is back on the page. */
  const [evidenceImpact, setEvidenceImpact] = useState<'shown' | 'hidden'>();
  const [filesOpen, openFiles] = useState(false);
  const [findingFolders, setFindingFolders] = useState(false);
  const [unindexed, setUnindexed] = useState<UnindexedState>();
  const [fileView, setFileView] = useState<OpenedFileState>();
  const fileHeadingRef = useRef<HTMLHeadingElement | null>(null);
  const fileOpener = useRef<HTMLElement | null>(null), citedLine = useRef<HTMLDivElement>(null);
  const fileTicket = useRef(0), folderTicket = useRef(0);
  function sourceName(item: ContextItem) {
    const origin = item.evidence.origin;
    return 'screen_context' in origin ? 'Screen context' : project.members.find(member=>member.id===origin.index_id)?.name ?? 'Indexed source';
  }
  const [pages, setPages] = useState<Record<string, FilePage>>({});
  const [openedIndexes,setOpenedIndexes] = useState<ReadonlySet<string>>(new Set());
  const [watch,setWatch] = useState<Record<string,string>>({});
  const [watchError,setWatchError] = useState('');
  const treeRead = useRef(props.refreshed);
  const liveProject = useRef(project);
  liveProject.current = project;
  /** What the person asked to add, and could not be added after its place on the page had gone. */
  const [notAdded, setNotAdded] = useState<readonly string[]>([]);
  const say = (text: string) => setNotAdded(prior => [...prior.filter(row => row !== text), text]);
  const refusedPlace = (source: Parameters<typeof projectHolds>[1]): string | undefined => {
    const held = projectHolds(liveProject.current, source);
    return held === 'held' ? undefined : HELD_REASONS[held];
  };
  const reportNotAdded = (passage: string, source: Parameters<typeof projectHolds>[1], reason: string) =>
    say(`Not added to context: ${passage}. ${refusedPlace(source) ?? reason}`);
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
    return () => { mounted.current = false; serial.current++; fileTicket.current++; folderTicket.current++; };
  }, []);
  useLayoutEffect(() => {
    const reset = () => {
      serial.current++;
      sequence.current++;
      fileTicket.current++;
      folderTicket.current++;
      loads.current.clear();
      issue(undefined);setOpenedIndexes(new Set());setWatch({});setWatchError('');setResult(undefined);
      setPages({});
      setSource(undefined);
      setFileView(undefined);
      setUnindexed(undefined);
      setFindingFolders(false);
      setOutgoing(undefined);
      showContext(initialContextView);setOverLimit(undefined);
      setCaseActivity(undefined);setTurnReport(undefined);setEvidenceImpact(undefined);
    };
    reset();
    return onSessionChange(() => {
      reset();
      setReview(undefined);retainReview({});showReview(false);setReviewOwner('');
    });
  }, [props.scopeKey]);
  useLayoutEffect(() => {
    if (!fileView?.focusSeq) return;
    // A file can arrive late. It does not take the keyboard from a person who went on elsewhere.
    const at = document.activeElement;
    if (!at || at === document.body || at === fileOpener.current || at.matches('main')) fileHeadingRef.current?.focus();
    const line = citedLine.current, region = line?.parentElement;
    if (line && region) region.scrollTop = Math.max(0, line.offsetTop - region.offsetTop - 24);
  }, [fileView?.focusSeq]);
  useLayoutEffect(() => {
    if (!contextFocus) return;
    (contextFocus.key && contextEntries.current.get(contextFocus.key) || contextHeading.current)?.focus();
  }, [contextFocus]);
  // The measure was of another list.
  useLayoutEffect(() => { setOverLimit(shown => shown && { ...shown, changed: true }); }, [props.items]);
  // A page opened from the menu, from a link or with Back starts on that page, not in a review of it.
  useLayoutEffect(() => {
    setOutgoing(undefined);showReview(false);
    const hash = window.location.hash;
    setFacts(current === 'activity' && [WORKBENCH_REVIEW_ANCHOR, '#review/impact', '#review/tests'].includes(hash));
    setImpactMode(reviewMode(hash));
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
  function openSavedRecord(record?: string) { props.open({ space: project.id, area: 'workbench', view: 'records', record }); }
  function openReview(next: OpenReview) {
    const key = reviewKey(next), previous = reviewHistory[key];
    const selected = next.kind === 'editorial' && previous?.kind === 'editorial' && previous.step === 'decision' ? previous : next;
    retainReview(prior => ({ ...prior, [key]: selected }));
    setOutgoing(undefined);setReview(selected);showReview(true);
  }
  function findDecisions() {
    setRecordType(previous => ({ type: 'decision', sequence: (previous?.sequence ?? 0) + 1 }));
    showReview(false);
    openSavedRecord();
  }
  useLayoutEffect(()=>{
    if(treeRead.current===props.refreshed)return;
    treeRead.current=props.refreshed;
    serial.current++;sequence.current++;fileTicket.current++;folderTicket.current++;loads.current.clear();
    if(command?.tree)issue({sequence:sequence.current});
    setPages({});setSource(undefined);setFileView(undefined);setUnindexed(undefined);setFindingFolders(false);setWatch({});setWatchError('');setOpenedIndexes(new Set());
  },[props.refreshed]);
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
  /** Adds what the person asked for at `asked`, however late it was read, or gives the reason why it cannot be added.
   * An item that the person removed after that stays removed, and needs no reason. */
  function addToContext(item: ContextItem, asked: number): string | undefined {
    if (props.removedSince(item.key, asked)) return undefined;
    const { origin } = item.evidence;
    const gone = 'index_id' in origin ? refusedPlace(origin) : undefined;
    return gone ?? (props.onContext(item).outcome === 'full' ? CONTEXT_FULL : undefined);
  }
  /** Writes one item from any page. A refusal is said where every page shows it. */
  function updateItem(item: ContextItem) {
    const change = props.updateItem(item);
    if (change.outcome === 'full') say(CONTEXT_FULL);
    return change;
  }
  const setRemoved = (item: ContextItem, removed: boolean): ContextItem => ({ ...item, evidence: { ...item.evidence, removed } });
  function toContext(key?: string) {
    setOutgoing(undefined);
    props.navigate('context');
    focusContext({ key });
  }
  /** The context button of a source card: it shows the item where it is, or brings it back first. */
  function showSource(item: ContextItem): boolean {
    const held = props.items.find(row => row.key === item.key);
    const change = !held ? props.onContext(item) : held.evidence.removed ? props.updateItem(setRemoved(held, false)) : undefined;
    if (change?.outcome === 'full') {
      say(CONTEXT_FULL);
      return false;
    }
    showContext(change ? contextNotice(change, item.title, initialContextView) : initialContextView);
    toContext(item.key);
    return true;
  }
  /** A change on the Context page, with what it says when it is done. */
  function changeContext(change: ContextChange<ContextItem>, title: string, notice?: string) {
    showContext(shown => notice && change.outcome === 'present' ? { ...shown, editor: undefined, notice: { text: notice } } : contextNotice(change, title, shown));
    return change;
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
    setPages(prior=>({...prior,[key]:{...previous,files:previous?.files ?? [],status:previous?.status ?? 'Loading indexed files',problem:undefined,loading:true}}));
    try {
      const capture = await port.captureEvidence(check);
      const { payload } = await capture.read({ tool:'airk_list_files',
        arguments:{ index_ids:[indexId], prefix:'',limit:32,max_bytes:32768, ...(more ? {cursor:previous.cursor} : {}) } }, check, () => {}, true);
      check();
      const rows = combinedRows(payload);
      if (!rows) throw Error('AIRK gave an answer that this page cannot use. Open the folder again.');
      const vector = fields(payload.publication_vector);
      const vectorMembers = array(vector.members);
      const vectorMember = fields(vectorMembers[0]);
      const notice = publicationNotice(vectorMember);
      if (notice) throw Error('AIRK cannot list these files now: ' + notice);
      const token = vectorMembers.length === 1 && vectorMember.index_id === indexId
        ? fields(vectorMember.publication).token : undefined;
      if (typeof token !== 'string') throw Error('AIRK did not say which version it listed. Open the folder again.');
      const publication = token;
      if (more && previous.publication !== publication) throw Error('The index changed while its files were listed. Open the folder again.');
      const files = new Map<string,IndexedFile>();
      for (const file of more ? previous.files : []) files.set(JSON.stringify([file.origin.source_root_id,file.path]),file);
      for (const {row,origin} of rows) {
        const path = relativePath(origin.source_relative_path);
        const indexedPath = relativePath(row.path ?? fields(row.citation).path);
        const member=project.members.find(item=>item.id===indexId);
        if (!path || !indexedPath || origin.publication.token !== token
          || origin.index_id!==indexId || origin.project_ids.length!==1 || origin.project_ids[0]!==project.id
          || !member?.roots.some(root=>!root.missing && root.id===origin.source_root_id)) throw Error('AIRK listed a file from another folder. Open the folder again.');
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
  async function readInitialLines(ticket: number, file: IndexedFile, indexedLines: number, check: () => void, cited?: OpenedFileState['cited']) {
    if (indexedLines === 0) {
      setFileView(prev => prev && fileTicket.current === ticket
        ? { ...prev, loading: false, indexedLines: 0, lines: [], loadedStart: 1, loadedEnd: 0, error: undefined, from: '1', to: '1', focusSeq: prev.focusSeq + 1 }
        : prev);
      return;
    }
    const start = cited && cited.first <= indexedLines ? Math.max(1, cited.first - LINES_BEFORE) : 1;
    const end = Math.min(indexedLines, start + FILE_CHUNK_LINES - 1);
    try {
      const chunk = await port.treeLines(file, start, end, check, true);
      check();
      if (fileTicket.current !== ticket) return;
      setFileView(prev => prev && fileTicket.current === ticket
        ? {
            ...prev, file: { ...file, origin: chunk.origin, hash: chunk.sourceHash ?? file.hash }, loading: false, indexedLines, lines: chunk.lines, loadedStart: start, loadedEnd: chunk.end,
            cutLines: chunk.cut ? [chunk.end] : [], error: undefined, from: String(cited?.first ?? start), to: String(cited ? Math.min(cited.last, indexedLines) : chunk.end),
            focusSeq: prev.focusSeq + 1,
          }
        : prev);
    } catch (cause) {
      try { check(); } catch { return; }
      if (fileTicket.current !== ticket) return;
      if (superseded(ticket, cause)) return;
      setFileView(prev => prev && fileTicket.current === ticket
        ? { ...prev, loading: false, indexedLines, problem: workbenchReadFailure(cause, 'opening this file'),
            error: cause instanceof LineRangeError && prev.facts?.text === false ? 'document' : 'lines' }
        : prev);
    }
  }
  /** The version on view can no longer be read. What is on view stays, and the current version is a step of its own. */
  function superseded(ticket: number, cause: unknown): boolean {
    if (!(cause instanceof SupersededFileError)) return false;
    setFileView(prev => prev && fileTicket.current === ticket
      ? { ...prev, loading: false, loadingMore: false, error: undefined, problem: undefined, newer: cause.newer } : prev);
    return true;
  }
  async function openIndexedFile(treeId: string, file: IndexedFile, page: FilePlace = 'search', cited?: OpenedFileState['cited']) {
    const check = currentCheck(), ticket = ++fileTicket.current;
    const member = project.members.find(item => item.id === file.origin.index_id);
    const indexName = member?.name ?? 'Indexed source';
    setFileView({ page, cited, treeId, file, indexName, loading: true, lines: [], loadedStart: 1, loadedEnd: 0, cutLines: [], from: '1', to: '1', focusSeq: 0 });
    try {
      const capture = await port.captureEvidence(check);
      const { payload, observation } = await capture.read({ tool: 'airk_file_info', arguments: { ...originArgs(file.origin), path: file.indexedPath, verification: 'report' } }, check, () => {}, true);
      check();
      if (fileTicket.current !== ticket) return;
      if (payload.schema !== 'airk.combined-read/1') throw Error('AIRK gave an answer that this page cannot use. Try again.');
      const verified = originatingResult(payload, file.origin);
      const indexedLines = Number(verified.payload.indexed_lines);
      if (!Number.isSafeInteger(indexedLines) || indexedLines < 0) throw Error('AIRK did not say how many lines this file has. Try again.');
      const state = nativeSavedSourceState(verified.payload, string(verified.payload.content_hash), verified.publication);
      file = { ...file, hash: string(verified.payload.content_hash) || file.hash };
      const facts = {
        state: state === 'matches_index' ? 'Original matches the indexed copy'
          : state === 'changed_since_index' ? ORIGINAL_CHANGED
          : state === 'missing' ? 'Original file is missing' : 'Read from the indexed version.',
        version: indexedVersion(verified.publication),
        folder: member?.roots.find(root => root.id === file.origin.source_root_id)?.path,
        unchecked: state === 'unchecked' ? notCompared(verified.payload.source_verification) : undefined,
        text: verified.payload.extraction_method === 'utf8', observation,
      };
      setFileView(prev => prev && fileTicket.current === ticket ? { ...prev, file, facts } : prev);
      await readInitialLines(ticket, file, indexedLines, check, cited);
    } catch (cause) {
      try { check(); } catch { return; }
      if (fileTicket.current !== ticket) return;
      const newer = await port.currentFile(file, check).catch(() => undefined);
      try { check(); } catch { return; }
      if (fileTicket.current !== ticket) return;
      if (newer) {
        // The tree names a file and no text of it, and a file that did not change holds what the person chose.
        if (treeId || file.hash === newer.hash) { void openIndexedFile(treeId, newer, page, cited); return; }
        superseded(ticket, new SupersededFileError(newer));
        return;
      }
      setFileView(prev => prev && fileTicket.current === ticket
        ? { ...prev, loading: false, error: 'info', problem: workbenchReadFailure(cause, 'opening this file') } : prev);
    }
  }
  function retryOpenFile() {
    if (!fileView) return;
    if (fileView.error === 'lines' && fileView.indexedLines !== undefined) {
      const check = currentCheck(), ticket = ++fileTicket.current;
      const { file, indexedLines } = fileView;
      setFileView(prev => prev ? { ...prev, loading: true, error: undefined, problem: undefined } : prev);
      void readInitialLines(ticket, file, indexedLines, check, fileView.cited);
      return;
    }
    void openIndexedFile(fileView.treeId, fileView.file, fileView.page, fileView.cited);
  }
  async function loadMoreLines() {
    if (!fileView || fileView.indexedLines === undefined || fileView.loadingMore || fileView.loadedEnd >= fileView.indexedLines) return;
    const ticket = fileTicket.current, check = currentCheck();
    const start = fileView.loadedEnd + 1;
    const end = Math.min(fileView.indexedLines, fileView.loadedEnd + FILE_CHUNK_LINES);
    const file = fileView.file;
    setFileView(prev => prev ? { ...prev, loadingMore: true, error: undefined } : prev);
    try {
      const chunk = await port.treeLines(file, start, end, check, true);
      check();
      if (fileTicket.current !== ticket) return;
      setFileView(prev => prev && fileTicket.current === ticket
        ? { ...prev, file: { ...prev.file, origin: chunk.origin }, loadingMore: false, lines: [...prev.lines, ...chunk.lines], loadedEnd: chunk.end, error: undefined,
            cutLines: chunk.cut ? [...prev.cutLines, chunk.end] : prev.cutLines,
            // A range that the person has not changed covers every line on view.
            to: prev.to === String(prev.loadedEnd) ? String(chunk.end) : prev.to }
        : prev);
    } catch (cause) {
      try { check(); } catch { return; }
      if (fileTicket.current !== ticket || superseded(ticket, cause)) return;
      setFileView(prev => prev && fileTicket.current === ticket
        ? { ...prev, loadingMore: false, error: 'more', problem: workbenchReadFailure(cause, 'reading more lines') } : prev);
    }
  }
  /** Reads the lines before those on view, when a citation opened the file part of the way down. */
  async function loadEarlierLines() {
    if (!fileView || fileView.loadingMore || fileView.loadedStart <= 1) return;
    const ticket = fileTicket.current, check = currentCheck(), { file, loadedStart } = fileView;
    const start = Math.max(1, loadedStart - FILE_CHUNK_LINES);
    setFileView(prev => prev ? { ...prev, loadingMore: true, error: undefined } : prev);
    try {
      const lines: string[] = [], cut: number[] = [];
      // One read can hold fewer lines than asked for, and the new lines must join the ones on view.
      for (let next = start; next < loadedStart;) {
        const chunk = await port.treeLines(file, next, loadedStart - 1, check, true);
        check();
        if (chunk.end < next) throw Error('AIRK returned no lines. Try again.');
        lines.push(...chunk.lines);
        if (chunk.cut) cut.push(chunk.end);
        next = chunk.end + 1;
      }
      if (fileTicket.current !== ticket) return;
      setFileView(prev => prev && { ...prev, loadingMore: false, lines: [...lines, ...prev.lines], loadedStart: start, cutLines: [...cut, ...prev.cutLines] });
    } catch (cause) {
      try { check(); } catch { return; }
      if (fileTicket.current !== ticket || superseded(ticket, cause)) return;
      setFileView(prev => prev && { ...prev, loadingMore: false, error: 'earlier', problem: workbenchReadFailure(cause, 'reading earlier lines') });
    }
  }
  function closeFile() {
    const treeId = fileView?.treeId;
    fileTicket.current++;
    setFileView(undefined);
    if (!treeId && fileOpener.current?.isConnected) {
      const opener = fileOpener.current;
      requestAnimationFrame(() => opener.focus());
    }
    if (treeId) {
      const target = document.querySelector<HTMLElement>('aside[aria-label="Workbench menu"] button[data-tree-id=' + JSON.stringify(treeId) + ']')
        ?? (fileOpener.current?.isConnected ? fileOpener.current : null);
      target?.focus();
    }
  }
  /** The person asked for these lines, so only the end of the session cancels the add. */
  async function addSelectedLines(fromLine: number, toLine: number) {
    if (!fileView || fileView.adding) return;
    const ticket = fileTicket.current, session = currentSession(), asked = performance.now();
    const check = () => { if (session !== currentSession()) throw Error('The session ended.'); };
    const { file, lines, loadedStart, loadedEnd, cutLines } = fileView;
    const named = fromLine === toLine ? `Line ${fromLine}` : `Lines ${fromLine}–${toLine}`, one = fromLine === toLine;
    const settle = (addMessage?: string, addError?: ReadFailure) => {
      if (fileTicket.current === ticket) setFileView(prev => prev && { ...prev, adding: false, addMessage, addError });
      else if (addError) reportNotAdded(`${file.path}, ${named.toLowerCase()}`, file.origin, addError.message);
    };
    const keep = (origin: QualifiedOrigin, text: string, sourceHash: string | undefined, note = '') => {
      const key = JSON.stringify([origin.index_id, origin.source_root_id, file.path, origin.publication.token, fromLine, toLine, sourceHash ?? null]);
      const item = contextItem(key, file.path, origin, text, { first: fromLine, last: toLine });
      const refused = addToContext({ ...item, sourceHash, excerpt: text, indexedPath: file.indexedPath }, asked);
      settle(refused || props.removedSince(key, asked) ? undefined : `${named} ${one ? 'is' : 'are'} in context.${note}`, refused ? { message: refused } : undefined);
    };
    setFileView(prev => prev ? { ...prev, adding: true, addMessage: undefined, addError: undefined } : prev);
    try {
      const { origin, text, sourceHash } = await port.treeLines(file, fromLine, toLine, check);
      check();
      keep(origin, text, sourceHash);
    } catch (error) {
      try { check(); } catch { return; }
      if (error instanceof SupersededFileError) {
        superseded(ticket, error);
        // The lines on view are the ones that the person chose. Lines that were not loaded are gone with their version.
        const held = fromLine >= loadedStart && toLine <= loadedEnd && !cutLines.some(line => line >= fromLine && line <= toLine);
        if (held) keep(file.origin as unknown as QualifiedOrigin, lines.slice(fromLine - loadedStart, toLine - loadedStart + 1).join('\n'), file.hash, ` ${one ? 'It' : 'They'} may be out of date.`);
        else settle(undefined, { message: 'AIRK can no longer read these lines from the version on view. Choose lines that are on view, or open the current version.' });
        return;
      }
      settle(undefined, workbenchReadFailure(error, 'adding these lines'));
    }
  }
  async function checkUnindexedFolders(workspace: string) {
    const ticket = ++folderTicket.current, check = currentCheck();
    setUnindexed({ workspace, loading: true });
    try {
      const found = await port.missingFolders(workspace, check);
      check();
      if (folderTicket.current !== ticket) return;
      setUnindexed({ workspace, missing: found.missing, partial: found.partial });
    } catch (error) {
      try { check(); } catch { return; }
      if (folderTicket.current !== ticket) return;
      setUnindexed({ workspace, error: workbenchReadProblem(error, 'checking these folders') });
    }
  }
  function closeUnindexed() {
    folderTicket.current++;
    setUnindexed(undefined);
  }
  const {nodes,branches} = browserTreeNodes(project, access, index => pages[pageKey(index)], index => watch[pageKey(index)], openedIndexes, result?.coverage, true);
  const rendered = currentCheck();
  const branch = (id:string) => {
    try { rendered(); } catch { return; }
    return branches.get(id);
  };
  const tree = projectTree(nodes,access,{
    expand(id,more) {
      const target=branch(id);
      if(!target)return;
      setOpenedIndexes(previous=>new Set(previous).add(target.index));
      if(target.root && !target.missing)void loadFiles(target.index,more);
    },
    open(id) {
      const file=branch(id)?.file;
      if(file){
        fileOpener.current = document.activeElement instanceof HTMLElement ? document.activeElement : null;
        toSearch();
        void openIndexedFile(id, file);
      }
    },
    context() {},
    search(id) {
      const target=branch(id);
      if (!target) return;
      if (target.missing) {setSource({title:target.label,text:'This tree item is unavailable in the current project.'});return;}
      toSearch(target);
    },
    manage(id,screen) {
      const target=branch(id);
      if(!target)return;
      if(screen==='jobs')props.open({space:project.id,area:'manage',view:'logs'}, target.index);
      else props.showExistingIndex(target.index);
    },
  }, { directFiles: true });
  const valid = project.revision !== null && project.state !== 'unindexed';
  const inWorkbench = route.area === 'workbench' && !props.setup;
  const showingOutgoing = Boolean(inWorkbench && outgoing && outgoing.preview.outcome.status === 'ready');
  const shown = review && reviewShown && inWorkbench && !showingOutgoing && reviewPage(review) === current ? review : undefined;
  const reviewing = shown?.kind === 'run' ? runLabels[shown.flow] : shown?.kind === 'editorial' ? reviewLabels(shown.flow,shown.step) : undefined;
  const owner = shown?.kind === 'editorial' && reviewOwner ? reviewOwner : undefined;
  const ownerName = shown?.kind === 'editorial' && shown.flow === 'architecture' && shown.step === 'decision' ? owner?.split(' · ')[0].trim() : undefined;
  /** What fills the page beside the conversation. A preview opens only over the place where it was asked for. */
  const place = JSON.stringify([route, !!props.setup, shown?.kind, reviewing]);
  const title = props.setup ? 'Add a folder' : props.other?.title ?? (showingOutgoing ? 'Review outgoing message'
    : shown?.kind === 'case' ? 'Review a witnessed test case'
    : reviewing ? reviewing.page + (ownerName ? ' for ' + ownerName : '') : pageTitle(current));
  const plain = inWorkbench && !showingOutgoing && !shown;
  const outgoingView = showingOutgoing && outgoing && outgoing.preview.outcome.status === 'ready' ? (() => {
    const { preview } = outgoing;
    if (preview.outcome.status !== 'ready') return null;
    const { receipt, attachment_utf8 } = preview.outcome;
    const byId = new Map(outgoing.items.map(item => [item.evidence.id, item]));
    const { excerpts, omissions, attached } = reviewRows({
      attachment: attachment_utf8, included: receipt.included_item_ids, omissions: receipt.omissions, warnings: preview.evidence_warnings,
      items: outgoing.items, live: props.items, source: sourceName,
      restore: item => updateItem(setRemoved(item, false)),
    });
    return workbench.Review({
      stale: outgoing.stale,
      message: outgoing.prompt,
      history: outgoing.history.map(row => ({ role: row.entry.role === 'user' ? 'You' : 'Assistant', text: row.entry.text })),
      scoringLines: contextScoringLines(preview.screen_context_scoring, id => byId.get(id)?.title),
      bytes: receipt.attachment_bytes,
      budget: receipt.attachment_budget_bytes,
      excerpts: foldersCheck ? excerpts.map(row => ({ ...row, text: withheldReason({ withheld: 'project' }) })) : excerpts,
      prepared: attached || foldersCheck ? undefined : attachment_utf8,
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
        {!foldersCheck && workbenchPresentation.TechnicalDetails({ value: preview, filename: 'airk-outgoing-preview.json', label: 'Prepared message as JSON' })}
      </details>,
      editSelection: () => { showContext(initialContextView); toContext(); },
      back: () => { toSearch(); setFocusAfterReview(n => n + 1); },
    });
  })() : null;
  const unindexedBanner = unindexed ? (
    unindexed.loading
      ? workbench.Notice('Looking for unindexed folders in ' + unindexed.workspace + '…', <button type="button" class="wk-link" onClick={closeUnindexed}>Close</button>)
      : unindexed.error
        ? <div class="alert" role="alert">
            <p><strong>Could not check unindexed folders in {unindexed.workspace}.</strong> {unindexed.error}</p>
            <div class="row-actions">
              <button type="button" onClick={() => void checkUnindexedFolders(unindexed.workspace)}>Try again</button>
              <button type="button" class="wk-link" onClick={closeUnindexed}>Close</button>
            </div>
          </div>
      : !unindexed.missing?.length
        ? workbench.Notice(
            <>Every folder in <code>{unindexed.workspace}</code> is indexed.{unindexed.partial ? ' Some folders could not be checked.' : ''}</>,
            <button type="button" class="wk-link" onClick={closeUnindexed}>Close</button>,
          )
      : unindexed.missing.length === 1
        ? workbench.Notice(
            <>1 folder is not indexed · <code>{unindexed.missing[0].path}</code>{unindexed.partial ? ' · Some folders could not be checked.' : ''}</>,
            <span class="row-actions">
              <button type="button" data-help-action="index-folder" onClick={() => props.showIndexes(unindexed.missing![0].path)}>Index this folder</button>
              <button type="button" class="wk-link" onClick={closeUnindexed}>Close</button>
            </span>,
          )
      : <section class="coverage" role="status" aria-label="Unindexed folders">
          <div>
            <p>{unindexed.missing.length} folders in <code>{unindexed.workspace}</code> are not indexed{unindexed.partial ? ' · Some folders could not be checked.' : ''}</p>
            <ul class="wk-unindexed-list">
              {unindexed.missing.map(folder => <li key={folder.path}>
                <code>{folder.path}</code>
                <button type="button" data-help-action="index-folder" onClick={() => props.showIndexes(folder.path)}>Index this folder</button>
              </li>)}
            </ul>
          </div>
          <button type="button" class="wk-link" onClick={closeUnindexed}>Close</button>
        </section>
  ) : null;

  const fileCard = fileView ? (() => {
    const total = fileView.indexedLines;
    const fromMatch = /^[1-9]\d*$/.test(fileView.from.trim()) ? Number(fileView.from.trim()) : NaN;
    const toMatch = /^[1-9]\d*$/.test(fileView.to.trim()) ? Number(fileView.to.trim()) : NaN;
    const rangeValid = total !== undefined && total > 0 && Number.isSafeInteger(fromMatch) && Number.isSafeInteger(toMatch)
      && fromMatch >= 1 && toMatch <= total && fromMatch <= toMatch;
    const hasContent = !fileView.loading && (!fileView.newer || fileView.lines.length > 0) && (!fileView.error || fileView.error === 'more' || fileView.error === 'earlier');
    const onSearchPage = fileView.page === 'search';
    return <section class="wk-card wk-indexed-file" aria-label="Indexed file">
      <div class="wk-file-head">
        <h2 tabIndex={-1} ref={fileHeadingRef}>{workbench.PathText(fileView.file.path)}</h2>
        <div class="row-actions">
          <button type="button" data-help-action="search-inside-file" onClick={() => toSearch({ label: fileView.file.path, index: fileView.file.origin.index_id, root: fileView.file.origin.source_root_id, file: fileView.file })}>Search inside this file</button>
          <button type="button" class={onSearchPage ? 'wk-link' : undefined} onClick={closeFile}>{onSearchPage ? 'Close' : 'Back to ' + pageTitle(fileView.page)}</button>
        </div>
      </div>
      <p class="wk-file-meta">
        {fileView.indexName} · {fileView.file.path}
        {total !== undefined ? ` · ${total} ${total === 1 ? 'line' : 'lines'}` : ''}
        {fileView.facts ? ' · ' + fileView.facts.state : ''}
      </p>
      {fileView.facts?.state === ORIGINAL_CHANGED && workbench.Notice('The current file differs from the indexed version. Read the indexed lines here, or check again after the index updates.',
        <button type="button" disabled={fileView.loading} onClick={() => void openIndexedFile(fileView.treeId, fileView.file, fileView.page, fileView.cited)}>Check again</button>)}
      {fileView.loading && <p role="status">Loading file…</p>}
      {fileView.newer && (() => {
        const openCurrent = <button type="button" onClick={() => void openIndexedFile('', fileView.newer!, fileView.page)}>{OPEN_CURRENT_VERSION}</button>;
        return fileView.lines.length
          ? workbench.Notice('The index has a newer version of this file. These lines are from the older version and may be out of date.', openCurrent)
          : <div class="alert" role="alert">
            <p><strong>Could not open this file.</strong> {FILE_SUPERSEDED}</p>
            <div class="row-actions">{openCurrent}</div>
          </div>;
      })()}
      {(fileView.error === 'info' || fileView.error === 'lines') && <div class="alert" role="alert">
        <p><strong>Could not open this file.</strong> {fileView.problem?.message}</p>
        <div class="row-actions">
          <button type="button" onClick={retryOpenFile}>Try again</button>
        </div>
        {workbenchPresentation.FailureDetails(fileView.problem?.technical)}
      </div>}
      {fileView.error === 'document' && <p>AIRK reads this document one page or section at a time, so it cannot show the whole text here. Search inside this file to find a passage and add it.</p>}
      {hasContent && total === 0 && <p class="muted">This indexed file is empty.</p>}
      {hasContent && total !== undefined && total > 0 && <>
        {fileView.loadedStart > 1 && !fileView.newer && <div class="row-actions">
          <button type="button" data-help-action="show-earlier-lines" disabled={fileView.loadingMore} onClick={() => void loadEarlierLines()}>
            {fileView.loadingMore ? 'Loading lines…' : 'Show earlier lines'}
          </button></div>}
        {fileView.error === 'earlier' && <><p role="alert">{fileView.problem?.message}</p>{workbenchPresentation.FailureDetails(fileView.problem?.technical)}</>}
        <div class="wk-file-lines" role="region" aria-label="File lines">
          {fileView.lines.map((line, index) => {
            const at = fileView.loadedStart + index, cited = fileView.cited && at >= fileView.cited.first && at <= fileView.cited.last;
            return <div class={cited ? 'wk-file-line cited' : 'wk-file-line'} key={at} ref={cited && at === fileView.cited!.first ? citedLine : undefined}>
              <span class="wk-file-num">{at}</span>
              <span class="wk-file-text">{line || ' '}{fileView.cutLines.includes(at) ? '… This line is too long to show whole.' : ''}</span>
            </div>;
          })}
        </div>
        {fileView.loadedEnd < total && !fileView.newer && (fileView.error === 'more'
          ? <div class="alert" role="alert">
              <p><strong>Could not load more lines.</strong> {fileView.problem?.message}</p>
              <div class="row-actions"><button type="button" onClick={() => void loadMoreLines()}>Try again</button></div>
              {workbenchPresentation.FailureDetails(fileView.problem?.technical)}
            </div>
          : <div class="row-actions">
              <button type="button" data-help-action="show-more-lines" disabled={fileView.loadingMore} onClick={() => void loadMoreLines()}>
                {fileView.loadingMore ? 'Loading more lines…' : 'Show more lines'}
              </button>
            </div>)}
        <div class="wk-line-range">
          <label>From line <input type="text" inputMode="numeric" value={fileView.from}
            onInput={event => {
              const value = event.currentTarget.value;
              setFileView(prev => prev ? { ...prev, from: value, addMessage: undefined, addError: undefined } : prev);
            }} /></label>
          <label>To line <input type="text" inputMode="numeric" value={fileView.to}
            onInput={event => {
              const value = event.currentTarget.value;
              setFileView(prev => prev ? { ...prev, to: value, addMessage: undefined, addError: undefined } : prev);
            }} /></label>
          <button type="button" data-help-action="add-lines" disabled={!rangeValid || fileView.adding} onClick={() => void addSelectedLines(fromMatch, toMatch)}>
            {fileView.adding ? 'Adding lines…' : '+ Add lines to context'}
          </button>
        </div>
        {!rangeValid && <p role="alert">Choose lines from 1 to {total}.</p>}
        {fileView.addMessage && <p role="status">{fileView.addMessage}</p>}
        {fileView.addError && <><p role="alert">{fileView.addError.message}</p>{workbenchPresentation.FailureDetails(fileView.addError.technical)}</>}
      </>}
      {!fileView.loading && fileView.facts && <details>
        <summary>Details</summary>
        <p>{fileView.facts.folder && <><code>{fileView.facts.folder}</code> · </>}{fileView.facts.version}</p>
        {fileView.facts.unchecked && <p>{fileView.facts.unchecked}</p>}
        {workbenchPresentation.TechnicalDetails({ value: fileView.facts.observation, filename: 'airk-indexed-file.json', label: 'File facts as JSON' })}
      </details>}
    </section>;
  })() : null;

  const searchFile = fileView?.page === 'search' ? fileCard : null;
  const aboveResults = (unindexedBanner || searchFile) ? <>{unindexedBanner}{searchFile}</> : undefined;
  function openCited(page: FilePlace, file: IndexedFile, cited?: { first: number; last: number }, older = false) {
    fileOpener.current = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    if (!older) { void openIndexedFile('', file, page, cited); return; }
    fileTicket.current++;
    setFileView({ page, treeId: '', file, indexName: project.members.find(item => item.id === file.origin.index_id)?.name ?? 'Indexed source',
      newer: file, loading: false, lines: [], loadedStart: 1, loadedEnd: 0, cutLines: [], from: '1', to: '1', focusSeq: 1 });
  }
  /** Where the original file is on this computer, if its folder is still in the project. */
  function originalOf(origin: QualifiedOrigin): string | undefined {
    const folder = project.members.find(member => member.id === origin.index_id)?.roots.find(root => root.id === origin.source_root_id)?.path;
    return folder && originalLocation(folder, origin.source_relative_path);
  }
  const contextPage = workbench.ContextPage({
    items: shownItems, view: contextView, show: showContext, attached, attach: setAttached, limit: 4096,
    over: overLimit, closeOver: () => setOverLimit(undefined), source: sourceName,
    open: item => {
      const { origin, lines } = item.evidence;
      if ('index_id' in origin) openCited('context', { path: origin.source_relative_path, indexedPath: item.indexedPath ?? origin.source_relative_path, origin, hash: item.sourceHash }, lines ?? undefined);
    },
    pin: (item, pinned) => changeContext(props.updateItem({ ...item, evidence: { ...item.evidence, pinned } }), item.title, pinNotice(pinned)),
    remove: item => { changeContext(props.updateItem(setRemoved(item, true)), item.title); focusContext({}); },
    restore: item => { if (changeContext(props.updateItem(setRemoved(item, false)), item.title).outcome === 'restored') focusContext({ key: item.key }); },
    forget: () => {
      const count = props.forgetRemoved();
      showContext(shown => forgottenNotice(count, shown));
      focusContext({});
    },
    change: (item, edit) => {
      changeContext(props.updateItem({ ...item, evidence: { ...item.evidence, edit } }), item.title, excerptNotice(edit));
      focusContext({ key: item.key });
    },
    find: () => props.navigate('evidence'),
    details: item => {
      const { origin } = item.evidence;
      return workbench.ItemDetails(item, { folder: sourceName(item), original: 'index_id' in origin ? originalOf(origin) : undefined, scope: project.name });
    },
    moved: key => focusContext({ key }),
    headingRef: node => { contextHeading.current = node; },
    itemRef: (key, node) => { if (node) contextEntries.current.set(key, node); else contextEntries.current.delete(key); },
  });
  // The keys keep the search and its results when the page beside them in the document changes.
  const work = <>
    {props.setup}
    {!props.setup && props.other && <Fragment key="other">{props.other.content}</Fragment>}
    {valid ? <Fragment key="project">
      {outgoingView}
      {Object.entries(reviewHistory).map(([key, form]) => <div class="wk-review-work" key={key} hidden={shown !== form}>
        {form.kind === 'run' && <RunEvidenceReview flow={form.flow} project={project} items={admittedReviewItems(project, shownItems)}
          report={turnReport?.scope===props.scopeKey?turnReport:undefined} openRecord={openSavedRecord} add={showSource} update={updateItem} search={()=>toSearch()}/>}
        {form.kind === 'case' && <CaseReview active={shown === form} project={project} items={admittedReviewItems(project, shownItems)} search={()=>toSearch()}
          report={setCaseActivity} openRecord={openSavedRecord} findDecisions={findDecisions} add={showSource} update={updateItem}/>}
        {form.kind === 'editorial' && <EditorialReview project={project} flow={form.flow} step={form.step}
          ownerChanged={setReviewOwner} openRecord={openSavedRecord} items={admittedReviewItems(project, shownItems)} update={updateItem} add={showSource} search={()=>toSearch()}
          next={()=>openReview({ ...form, step: 'decision' })}/>}
      </div>)}
      <div class="wk-work" hidden={!plain || !onSearch}>
        <BrowserSearch project={project} command={command} chatItems={props.items} inputRef={searchBox}
          aboveResults={aboveResults}
          updateChatItem={updateItem} onIndexFolder={props.showIndexes}
          onManageProject={() => props.navigate('management')}
          reportResult={setResult} onChatContext={addToContext} onNotAdded={reportNotAdded}/>
        {source && workbench.Source(source.title,<section aria-label="Indexed file details">
          {source.location && <p>{source.location}</p>}
          <p>{source.text}</p>
        </section>, <button type="button" onClick={()=>setSource(undefined)}>Close source</button>)}
      </div>
      <div class="wk-work" hidden={!plain || current !== 'evidence'}>
        {fileView?.page === 'evidence' && fileCard}
        {evidenceImpact && <div hidden={fileView?.page === 'evidence' || evidenceImpact !== 'shown'}>
          <BrowserImpact key={props.scopeKey} initialScreen="impact" project={project} port={port} onContext={item => props.onContext(item).outcome !== 'full'}
            openFile={(...file) => openCited('evidence', ...file)} back={() => setEvidenceImpact('hidden')}/></div>}
        <div hidden={fileView?.page === 'evidence' || evidenceImpact === 'shown'}>
          <WorkbenchEvidenceScreen port={port} project={project} scopeKey={props.scopeKey} citations={result?.citations ?? []} items={props.items}
            bookmark={current === 'evidence' ? window.location.hash : ''} add={addToContext} update={updateItem} notAdded={reportNotAdded}
            openFile={(...file) => openCited('evidence', ...file)} original={originalOf} impact={() => setEvidenceImpact('shown')}
            showProgress={() => props.navigate('management')}/></div>
      </div>
      <div class="wk-work" hidden={!plain || current !== 'context'}>
        {fileView?.page === 'context' && fileCard}
        <div hidden={fileView?.page === 'context'}>
          {foldersCheck === 'checking' && props.items.length > 0 && <p role="status">Checking the folders of this project…</p>}
          {contextPage}</div>
      </div>
      <section class="wk-card wk-task" hidden={!plain || current !== 'activity'}>
        <div class="row-actions">{([['Run activity', false], ['Impact and agent facts', true]] as const).map(([label, value]) =>
          <button key={label} type="button" aria-pressed={facts === value} onClick={() => {
            window.history.replaceState(window.history.state, '', workbenchPath(project.id, 'activity') + (value ? WORKBENCH_REVIEW_ANCHOR : ''));
            setImpactMode('changes');
            setFacts(value);
          }}>{label}</button>)}</div>
        <button type="button" onClick={() => {
          setRecordType(value => ({ type: 'review_note', sequence: (value?.sequence ?? 0) + 1 }));
          props.navigate('records');
        }}>Saved change reviews</button>
        {' '}<a href={RECORD_SETTINGS} target="_blank" rel="noopener">Record settings</a>
        <div hidden={facts}><ProjectRunActivity project={project} visible={plain && current === 'activity' && !facts}/></div>
        {facts && fileView?.page === 'activity' && fileCard}
        {plain && current === 'activity' && facts && <div hidden={fileView?.page === 'activity'}><BrowserImpact key={props.scopeKey} project={project} port={port} onContext={item => props.onContext(item).outcome !== 'full'}
          openFile={(...file) => openCited('activity', ...file)} initialScreen={impactMode}/></div>}
      </section>
      <div class="wk-work" hidden={!plain || route.view !== 'records'}>
        <ProjectRecords project={project} typeRequest={recordType}
          searchQuery={result?.query} add={addToContext} items={props.items} bookmark={route.area === 'workbench' && route.view === 'records' ? route.record : undefined}
          visible={plain && route.area === 'workbench' && route.view === 'records'} open={openSavedRecord}
          reviewLauncher={<details><summary>New review</summary><div class="row-actions">
          <button type="button" class="wk-review-launch" data-run-open="patch" onClick={()=>openReview({kind:'run',flow:'patch'})}>Review a change against its evidence</button>
          <button type="button" data-run-open="worksheet" onClick={()=>openReview({kind:'run',flow:'worksheet'})}>Check expected output</button>
          <button type="button" data-run-open="hold" onClick={()=>openReview({kind:'run',flow:'hold'})}>Check a recorded run’s result</button>
          <button type="button" class="wk-review-launch" data-case-action="launch" onClick={()=>openReview({kind:'case'})}>Review a witnessed test case</button>
          <button type="button" onClick={()=>openReview({kind:'editorial',flow:'architecture',step:'draft',fromRecords:true})}>Compare two options and record a decision</button>
          <button type="button" class="wk-review-launch" onClick={()=>openReview({kind:'editorial',flow:'wording',step:review?.kind==='editorial' && review.flow==='wording'?review.step:'draft'})}>Review documentation wording</button>
        </div></details>}/>
      </div>
    </Fragment> : inWorkbench && <>
      {onSearch && workbench.SearchForm({
        query: '', kind: 'passages', scope: '', scopes: [{ id: '', label: 'Entire project' }],
        busy: false, unavailable: 'Index this project to search',
        type() {}, search() {}, chooseKind() {}, chooseScope() {},
      })}
      {onSearch && unindexedBanner}
      {route.area === 'workbench' && route.view === 'records' && route.record &&
        <section class="wk-card"><p role="status">This record cannot be opened because this project has no readable folders.</p>
          <a href={workbenchPath(project.id, 'records')} onClick={event => {
            if (event.button !== 0 || event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
            event.preventDefault();
            props.navigate('records');
          }}>Back to Records</a>
        </section>}
      <AddFolderCard project={project.name} add={()=>props.showIndexes()} manage={()=>props.navigate('management')}/>
    </>}
  </>;
  const beside = route.area === 'workbench' && (valid || project.state === 'unindexed');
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
  const earlierConversation = route.area === 'workbench' && route.view === 'compose' && Boolean(route.record);
  const pageNotice = (props.notice || earlierConversation || notAdded.length) ? <>
    {props.notice}
    {notAdded.map(text => <Fragment key={text}>{workbench.Notice(<span role="alert">{text}</span>,
      <button type="button" class="wk-link" onClick={() => setNotAdded(prior => prior.filter(row => row !== text))}>Close</button>)}</Fragment>)}
    {earlierConversation && workbench.Notice(
      'This conversation was not saved in this browser. Records has what AIRK kept of it.',
      <a href={workbenchPath(project.id, 'records')} onClick={event => {
        if (event.button !== 0 || event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
        event.preventDefault();
        setOutgoing(undefined);
        props.navigate('records');
      }}>Open Records</a>,
    )}
  </> : undefined;
  return <>{workbench.Page({
    project: props.projectMenu, folders: props.folders, title, mainRef: props.mainRef, headingRef: node => { headingRef.current = node; }, notice: pageNotice,
    current: showingOutgoing ? 'context' : current,
    counts: { context: props.items.filter(item=>!item.evidence.removed).length },
    link: id => workbenchPath(project.id, id),
    navigate: id => { setOutgoing(undefined); props.navigate(id); },
    files: <><button type="button" data-help-action="browse-files" aria-expanded={filesOpen} onClick={()=>openFiles(!filesOpen)}>{filesOpen ? 'Hide files' : 'Browse files'}</button>
      {filesOpen && workbench.Tree(tree)}
      {filesOpen && <button type="button" class="wk-find-folders" data-help-action="find-unindexed-folders" onClick={() => setFindingFolders(true)}>Find unindexed folders…</button>}
      {filesOpen && watchError && <p role="status" data-tree-watch-problem>{watchError}</p>}</>,
    work, beside,
    collapsed: beside && collapsed ? <span class="chat-closed"><button type="button" ref={chat} onClick={() => collapse(false)}>
      {(waiting.permission || waiting.draft) && <span class="dot" />}{waiting.permission ? 'Chat · permission requested' : waiting.draft ? 'Chat · draft' : 'Chat'}</button></span> : undefined,
    conversation: <div ref={pane} hidden={!beside || collapsed}><BrowserComposer key="current" choice={props.conversationChoice}
      retainedTurn={props.retainedTurn} onTurn={props.onTurn}
      reportTurn={setTurnReport} caseActivity={shown?.kind==='case' ? caseActivity : undefined}
      reviewSummary={owner && shown?.kind === 'editorial' ? (shown.flow==='architecture'?'Decision owner · ':'Evidence note · ')+owner : undefined}
      collapse={() => collapse(true)} onWaiting={next => {
        setWaiting({ draft: next.draft, permission: next.permission });
        props.onWaiting?.({ message: next.message, items: next.items, runningAgent: next.runningAgent });
      }}
      attached={attached} onAttach={setAttached} viewEvidence={() => { showContext(initialContextView); toContext(); }}
      openItem={key => { showContext(initialContextView); toContext(key); }}
      onOverLimit={over => { setOverLimit(over); if (over) { showContext(initialContextView); toContext(); } }}
      quiet={plain && current === 'context' && !fileView && workbench.contextOwnsPrimary(props.items, contextView)} scopeKey={props.scopeKey} project={project} reportAccess={setAccess}
      reviewOpen={showingOutgoing} onReview={setOutgoing} shown={beside}
      openAgents={()=>{window.open(browserPath({space:'service',area:'manage',view:'agents'}),'_blank','noopener');}} openProfiles={()=>props.open({space:project.id,area:'manage',view:'agent-settings'})}
      place={place} visible={valid || project.state === 'unindexed'} items={props.items} shownItems={shownItems} foldersCheck={foldersCheck}/></div>,
  })}
  {findingFolders && <FolderPicker
    title="Find unindexed folders"
    description="Choose a folder on this computer. AIRK lists the subfolders that no index covers."
    initial=""
    readListing={browseWorkbenchFolders}
    onPick={workspace => {
      setFindingFolders(false);
      toSearch();
      void checkUnindexedFolders(workspace);
    }}
    onClose={() => setFindingFolders(false)}
  />}</>;
}
