// SPDX-License-Identifier: Apache-2.0
import type { JSX } from 'preact';
import type { QualifiedOrigin, WorkbenchScoringConfirmation, WorkbenchScoringDownload, WorkbenchScoringStatus } from '../../contracts-gen/i3';
import { contextItem, evidenceText, type ContextItem } from '../../ui/src/workbench/composeDraft';
import { useContext, useLayoutEffect, useMemo, useRef, useState } from 'preact/hooks';
import { ROLE_GUIDES, searchQuery, absoluteRoot, type SearchCoverage, type SearchCitation } from '../../ui/src/workbench/search';
import { searchCounts } from '../../ui/src/searchCounts';
import { FolderPicker } from './folderPicker';
import { PageVisible } from './pageVisibility';
import { currentSession, onSessionChange } from './session';
import { callProject, observeBrowserScoring } from './api';
import { orderSearchHits, scoringMessage, VERIFIED_SCORING_LABEL } from '../../vscode/src/explorerSearch';
import type { KnownSpace } from './recordBrowser';
import { browseWorkbenchFolders, browserWorkbenchSearch, type WorkbenchSearchResult, type NativePacket } from './workbenchSearch';
import { WorkbenchRecordTransfer } from './WorkbenchRecordTransfer';
import { WorkbenchRecipes } from './WorkbenchRecipes';
import { WorkbenchExportControls } from './WorkbenchExportControls';
import { evidenceExportPages, WorkbenchEvidenceScreen } from './WorkbenchEvidenceScreen';
import { BrowserImpact } from './impact/BrowserImpact';
import type { Destination } from '../../ui/src/workbench/shell';
import { workbench } from './graphicalWorkbench';
import { indexedSourceLabel, selectionCoverage, type SelectionCoverage } from '../../ui/src/workbench/roleReview';

type Activity = 'Search' | 'Evidence' | 'Context' | 'Brief' | 'Run activity' | 'Records';
type Curation = 'Context' | 'Brief';
import type { TreeSearch } from './browserProjectTree';
export type SearchCommand = { tree?:TreeSearch; sequence: number; activity: Activity; destination: Destination; query?: string };
type Viewer = {
  citation: SearchCitation;
  status: 'loading' | 'ready' | 'error';
  text?: string;
  error?: string;
  truncated?: boolean;
  native?: NativePacket;
  origin?: QualifiedOrigin;
};

export function WorkbenchSearchScreen(props: {
  project: KnownSpace;
  command?: SearchCommand;
  graphical?: boolean; role?: string;
  chatItems?: readonly ContextItem[];
  removeFromChat?(item: ContextItem):void;
  onRole?(role: string):void;
  onIndexFolder(path: string): void;
  onIndexLibrary(): void;
  onExistingIndex?(id: string): void;
  reportSelection?(selection?: SelectionCoverage): void;
  reportCoverage?(coverage?: readonly SearchCoverage[]): void;
  onChatContext?(item: ContextItem): boolean;
}): JSX.Element {
  const options = useRef<HTMLDetailsElement>(null);
  const guide = useRef<HTMLDetailsElement>(null);
  const localModel = props.command?.destination === 'Local model';
  const [inspectSource,setInspectSource] = useState(false);
  const [query, setQuery] = useState('');
  const [treeFilter,setTreeFilter] = useState<TreeSearch>();
  const [kind, setKind] = useState<'code' | 'documents' | 'passages'>('code');
  const [workspace, setWorkspace] = useState<string>();
  const [index, setIndex] = useState('');
  const [picker, setPicker] = useState(false);
  const [activity, setActivity] = useState<Activity>('Search');
  const [impact, setImpact] = useState(false);
  const impactScope = JSON.stringify([props.project.id, props.project.namespace, props.project.revision, props.project.state, props.project.members, props.project.truncated]);
  useLayoutEffect(() => { setImpact(false); }, [impactScope]);
  const [busy, setBusy] = useState(false);
  const [ordinaryOrder, setOrdinaryOrder] = useState(false);
  const [scoringStatus, setScoringStatus] = useState<WorkbenchScoringStatus>();
  const [scoringReview, setScoringReview] = useState<WorkbenchScoringDownload>();
  const [scoringProblem, setScoringProblem] = useState('');
  const [scoringPending, setScoringPending] = useState(false);
  const [scoringRefresh, setScoringRefresh] = useState(0);
  const scoringCall = useRef(0);
  const [result, setResult] = useState<WorkbenchSearchResult>();
  useLayoutEffect(() => { props.reportCoverage?.(result?.coverage); }, [props.reportCoverage, result]);
  const [problem, setProblem] = useState('');
  const [kept, setKept] = useState<Record<Curation, SearchCitation[]>>({ Context: [], Brief: [] });
  const [viewer, setViewer] = useState<Viewer>();
  const [headerSearch, setHeaderSearch] = useState(false);
  const observation = useMemo(() => headerSearch && result && (result.partial || props.role === 'Developer') && activity === 'Search'
    ? selectionCoverage(result.query, result.coverage, result.citations, viewer?.citation) : undefined, [headerSearch, result, activity, props.role, viewer?.citation]);
  useLayoutEffect(() => { props.reportSelection?.(observation); }, [observation]);
  const exportPages = useMemo(() => evidenceExportPages(result?.native ?? []), [result]);
  const sourceExportPages = useMemo(() => evidenceExportPages(viewer?.native ? [viewer.native] : []), [viewer]);
  const [chatNote, setChatNote] = useState('');
  const input = useRef<HTMLInputElement>(null);
  const opener = useRef<HTMLElement>();
  const viewerTitle = useRef<HTMLHeadingElement>(null);
  const session = useRef(currentSession());
  const serial = useRef(0);
  const visible = useContext(PageVisible);
  const active = useRef(visible);
  active.current = visible;
  const port = useMemo(() => browserWorkbenchSearch(props.project), [props.project]);
  const current = (ticket: number) => active.current && ticket === serial.current && session.current === currentSession();
  useLayoutEffect(() => {
    const reset = () => {
      serial.current++;
      session.current = currentSession();
      setTreeFilter(undefined);
      setInspectSource(false);
      setHeaderSearch(false);
      setViewer(undefined);
      setBusy(false);
      setResult(undefined);
      setProblem('');
      setChatNote('');
      setKept({ Context: [], Brief: [] });
      setWorkspace(undefined);
      setPicker(false);
      setScoringStatus(undefined);
      scoringCall.current++;
      setScoringReview(undefined);
      setScoringProblem('');
      setScoringPending(false);
      setOrdinaryOrder(false);
    };
    reset();
    return onSessionChange(reset);
  }, [impactScope, index]);

  useLayoutEffect(() => {
    scoringCall.current++;
    setScoringReview(undefined);
    setScoringProblem('');
    setScoringPending(false);
  }, [workspace, kind, activity]);

  useLayoutEffect(() => {
    if (!visible) {
      setInspectSource(false);
      setHeaderSearch(false);
      serial.current++;
      setBusy(false);
      setViewer(undefined);
      scoringCall.current++;
      setScoringReview(undefined);
      setScoringProblem('');
      setScoringPending(false);
    }
    return () => { serial.current++; };
  }, [visible]);

  useLayoutEffect(() => {
    if (viewer && (inspectSource || !props.graphical)) viewerTitle.current?.focus();
  }, [viewer?.citation.key, inspectSource]);

  useLayoutEffect(() => {
    if ((!result && !localModel) || !visible || activity !== 'Search') return;
    const readSession = currentSession();
    const ticket = serial.current;
    let live = true;
    let reading = false;
    let phase = scoringStatus?.acquisition?.phase;
    let enabled = scoringStatus?.search_enabled;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const refresh = async () => {
      if (!live || reading) return;
      reading = true;
      clearTimeout(timer);
      const reply = await observeBrowserScoring().finally(() => { reading = false; });
      if (!live || currentSession() !== readSession || !active.current) return;
      const observed = reply.kind === 'ok'
        ? (reply.envelope.result as { scoring?: WorkbenchScoringStatus } | undefined)?.scoring : undefined;
      const next = observed?.schema === 'airk.workbench.scoring-status/1' ? observed : undefined;
      setScoringStatus(next);
      const ready = (!enabled || phase !== 'ready') && next?.search_enabled && next.acquisition?.phase === 'ready';
      enabled = next?.search_enabled;
      phase = next?.acquisition?.phase;
      if (phase === 'running') timer = setTimeout(() => { void refresh(); }, 1000);
      if (ready && kind === 'passages' && !viewer && current(ticket) && result && result.query === searchQuery(query) && !result.scoring) {
        void search();
      }
    };
    const focused = () => { void refresh(); };
    window.addEventListener('focus', focused);
    void refresh();
    return () => { live = false; clearTimeout(timer); window.removeEventListener('focus', focused); };
  }, [result, localModel, visible, activity, impactScope, index, workspace, kind, scoringRefresh]);

  async function reviewScoring(): Promise<void> {
    const displayed = scoringStatus?.download;
    if (!active.current || !displayed || scoringPending) return;
    const ticket = ++scoringCall.current, readSession = currentSession();
    setScoringProblem('');
    setScoringPending(true);
    const response = await callProject(props.project.id, 'workbench.scoring.review', {});
    if (ticket !== scoringCall.current || !active.current || readSession !== currentSession()) return;
    setScoringPending(false);
    const offer = response.kind === 'ok' ? response.envelope.result as WorkbenchScoringDownload : undefined;
    if (!offer || offer.profile_id !== displayed.profile_id || offer.bytes !== displayed.bytes
      || offer.model !== displayed.model || offer.adapter !== displayed.adapter || offer.backend !== displayed.backend) {
      setScoringProblem('The local scoring offer changed or the Workbench helper is disconnected. Open Workbench from the owner terminal and review the offer again.');
      setScoringRefresh(value => value + 1);
      return;
    }
    setScoringReview(offer);
  }

  async function downloadScoring(): Promise<void> {
    if (!scoringReview || !active.current || scoringPending) return;
    const ticket = ++scoringCall.current, readSession = currentSession();
    const request: WorkbenchScoringConfirmation = { profile_id: scoringReview.profile_id, confirmed: true };
    setScoringReview(undefined);
    setScoringPending(true);
    const response = await callProject(props.project.id, 'workbench.scoring.download', request);
    if (ticket !== scoringCall.current || !active.current || readSession !== currentSession()) return;
    setScoringPending(false);
    if (response.kind !== 'ok' || (response.envelope.result as { status?: string } | undefined)?.status !== 'scoring_started') {
      setScoringProblem('The helper did not confirm the download. Check local scoring status before trying again.');
    }
    setScoringRefresh(value => value + 1);
  }

  function navigate(next: Activity) {
    setActivity(next);
    setViewer(undefined);
    if (!busy) serial.current++;
  }

  useLayoutEffect(() => {
    const command = props.command;
    if (!command) return;
    navigate(command.activity);
    setTreeFilter(command.tree);
    if(command.tree || treeFilter){serial.current++;setBusy(false);setResult(undefined);setProblem('');setViewer(undefined);}
    if (command.tree) input.current?.focus();
    if (command.query) { setQuery(command.query); void search(command.query, props.graphical, command.tree ?? null); }
  }, [props.command]);
  useLayoutEffect(() => {
    if (props.command?.destination === 'Workflow guide' && activity === 'Search') {
      if (options.current) options.current.open = true;
      if (guide.current) guide.current.open = true;
    }
  }, [props.command,activity]);

  async function search(supplied?: string, fromHeader = false, within:TreeSearch|null=treeFilter ?? null) {
    if (busy || !active.current) return;
    const requested = searchQuery(supplied ?? query);
    if (!requested) {
      setProblem('Enter a search query of up to 4,096 bytes.');
      input.current?.focus();
      return;
    }
    const ticket = ++serial.current;
    const check = () => { if (!current(ticket)) throw Error('Search was superseded.'); };
    setBusy(true);
    setProblem('');
    setHeaderSearch(fromHeader);
    setViewer(undefined);
    setInspectSource(false);
    setResult(undefined);
    try {
      setOrdinaryOrder(false);
      const next = await port.search(requested, workspace, check, within?.index ?? (index || undefined), within ? 'passages' : kind, within ?? undefined);
      if (current(ticket)) setResult(next);
    } catch (error) {
      if (current(ticket)) setProblem(error instanceof Error ? error.message : 'Search is unavailable.');
    } finally {
      if (current(ticket)) setBusy(false);
    }
  }

  function retainedKey(citation: SearchCitation) {
    return JSON.stringify([citation.indexId, citation.rootId, citation.relative, citation.revision,
      citation.range.start, citation.range.end, citation.hash ?? null]);
  }

  async function open(citation: SearchCitation, button: HTMLButtonElement | undefined, collect = false) {
    if (!result || busy || viewer?.status === 'loading') return;
    const ticket = ++serial.current;
    const check = () => { if (!current(ticket)) throw Error('This viewer was closed.'); };
    opener.current = button;
    setChatNote('');
    setViewer({ citation, status: 'loading' });
    try {
      const next = await port.open(result, citation, check);
      if (current(ticket)) {
        setViewer({ citation, status: next.content ? 'ready' : 'error', ...next.content, error: next.error, native: next.native, origin: next.origin });
        if (collect && next.content && next.origin && props.onChatContext) {
          const item = contextItem(retainedKey(citation),citation.title,next.origin,next.content.text,
            {first:citation.range.start,last:citation.range.end});
          if (props.onChatContext({...item,excerpt:citation.excerpt,sourceHash:citation.hash})) setKept(previous=>({...previous,Context:[...previous.Context.filter(row=>row.key!==citation.key),citation]}));
          else setChatNote('Agent chat context holds up to 128 items.');
        }
      }
    } catch (error) {
      if (current(ticket)) setViewer({ citation, status: 'error', error: error instanceof Error ? error.message : 'The source viewer is unavailable.' });
    }
  }

  function addToChat(pinned: boolean) {
    if (!viewer?.origin || viewer.text === undefined || !props.onChatContext) return;
    const { citation, text, origin } = viewer;
    const kept = props.onChatContext({...contextItem(retainedKey(citation), citation.title, origin, text,
      { first: citation.range.start, last: citation.range.end }, pinned),excerpt:citation.excerpt,sourceHash:citation.hash});
    if (kept && props.graphical) {
      const target: Curation = pinned ? 'Brief' : 'Context';
      setKept(previous=>({...previous,[target]:[...previous[target].filter(row=>retainedKey(row)!==retainedKey(citation)),citation]}));
    }
    setChatNote(kept ? (pinned ? 'Pinned in agent chat context.' : 'Added to agent chat context.') : 'Agent chat context holds up to 128 items.');
  }

  function closeViewer() {
    serial.current++;
    setViewer(undefined);
    setInspectSource(false);
    if (opener.current?.isConnected) opener.current.focus();
  }

  function toggle(target: Curation, citation: SearchCitation) {
    setKept(prior => ({
      ...prior,
      [target]: prior[target].some(item => item.key === citation.key)
        ? prior[target].filter(item => item.key !== citation.key) : [...prior[target], citation],
    }));
  }

  function chooseWorkspace(path: string) {
    setPicker(false);
    const chosen = absoluteRoot(path);
    if (!chosen) { setProblem('The service returned an invalid workspace folder.'); return; }
    setWorkspace(chosen);
    setProblem('');
    setResult(undefined);
    setViewer(undefined);
  }

  function card(citation: SearchCitation) {
    const inContext = kept.Context.some(value => value.key === citation.key);
    const pinned = kept.Brief.some(value => value.key === citation.key);
    const found = result?.citations.find(value => value.key === citation.key);
    const ordinaryRank = result && found ? result.citations.indexOf(found) + 1 : 0;
    const score = !ordinaryOrder && result?.scoring?.state === 'scored'
      ? result.scoring.scored.find(row => row.ordinary_rank === ordinaryRank)?.score : undefined;
    if (props.graphical && activity === 'Search') {
      const collected = props.chatItems?.find(row => row.key === retainedKey(citation) && !row.evidence.removed);
      const trigger = (event?: Event) => {
        const element = event?.currentTarget ?? document.activeElement;
        return element instanceof HTMLButtonElement ? element : undefined;
      };
      return workbench.SearchResult({
        id: citation.key, title: citation.title, fileKind: citation.relative.split('.').at(-1)?.toUpperCase() || citation.kind,
        locator: citation.indexName + ' · ' + citation.relative + ' · ' + citation.label
          + (['moved', 'indexed_only', 'unchecked'].includes(citation.sourceState) ? ' · ' + citation.sourceState.replaceAll('_', ' ') : ''),
        excerpt: citation.excerpt || citation.text || citation.kind, collected: !!collected,
        disabled: !found || busy || viewer?.status === 'loading',
        score: score === undefined ? undefined : 'Score ' + score.toFixed(2) + ' · ordinary rank ' + ordinaryRank,
        open: (event?: Event) => { if (found) void open(found, trigger(event)); },
        context: (event?: Event) => {
          if (collected) {
            props.removeFromChat?.(collected);
            setKept(previous => ({...previous, Context: previous.Context.filter(row => row.key !== citation.key)}));
          } else if (found) void open(found, trigger(event), true);
        },
      });
    }
    const openCitation = <button type="button" class="secondary" data-help-action="open-citation"
      disabled={!found} aria-disabled={busy || viewer?.status === 'loading' || undefined}
      onClick={event => { if (found) void open(found, event.currentTarget); }}>Open citation</button>;
    return <li class="wb-citation" key={citation.key}>
      <h3>{citation.title}</h3>
      <p class="wb-locator">{citation.indexName} · <code>{citation.relative}</code> · {citation.label}</p>
      <p class="wb-muted">{citation.kind}{citation.sourceState !== 'document' ? ' · ' + citation.sourceState.replaceAll('_', ' ') : ''}</p>
      {score !== undefined && <p class="wb-muted">Score {score.toFixed(3)} · ordinary rank {ordinaryRank}</p>}
      {citation.text ? <pre>{citation.text}</pre> : null}
      <div class="wb-actions">
        {openCitation}
        <button type="button" class="secondary" aria-pressed={inContext} data-help-action="context" onClick={() => toggle('Context', citation)}>
          {inContext ? 'Remove from context' : 'Add to context'}
        </button>
        <button type="button" class="secondary" aria-pressed={pinned} data-help-action="brief" onClick={() => toggle('Brief', citation)}>
          {pinned ? 'Unpin from brief' : 'Pin to brief'}
        </button>
      </div>
      {!found ? <p class="wb-muted">Search again to reopen this indexed citation.</p> : null}
    </li>;
  }

  const lastItem = props.chatItems?.filter(item=>!item.evidence.removed).at(-1);
  const activityNav = <><h1 id="wb-title">AIRK Workbench</h1>
    <div class="wb-activities" role="navigation" aria-label="Workbench activities">
      {(['Search', 'Evidence', 'Context', 'Brief', 'Run activity', 'Records'] as const).map(label =>
        <button key={label} type="button" class={activity === label ? '' : 'secondary'}
          aria-current={activity === label ? 'page' : undefined} onClick={() => navigate(label)}>{label}</button>)}
    </div></>;
  const searchOptions = <>{visible && <WorkbenchRecipes project={props.project} query={query} />}
      <details ref={guide} class="wb-guides">
        <summary>Role guide</summary>
        <ul>{ROLE_GUIDES.map(guide => <li key={guide.role}>
          <strong>{guide.role}</strong>
          <p>{guide.question}</p>
          <button type="button" class="secondary" data-help-action="role-query" onClick={() => { props.onRole?.(guide.role); setQuery(guide.query); input.current?.focus(); }}>
            Use {guide.role} search
          </button>
        </li>)}</ul>
      </details>
      <div class="wb-scope">
        <label for="wb-search-index">Read scope</label>
        <select id="wb-search-index" value={treeFilter?.index ?? index} disabled={!!treeFilter} onChange={event => {
          setProblem('');
          setIndex(event.currentTarget.value);
        }}>
          <option value="">Entire index set</option>
          {index && !props.project.members.some(member => member.id === index && member.roots.length > 0)
            ? <option value={index}>Previously selected index unavailable</option> : null}
          {props.project.members.filter(member => member.roots.length > 0).map(member =>
            <option key={member.id} value={member.id}>{member.name}</option>)}
        </select>
        <p>{workspace ? <>Check for missing indexes in <code>{workspace}</code></>
          : 'Choose a workspace folder to check for missing indexes.'}</p>
        <div class="wb-actions">
          <button type="button" class="secondary" disabled={busy} data-help-action="choose-workspace" onClick={() => setPicker(true)}>
            {workspace ? 'Change workspace folder' : 'Choose workspace folder'}
          </button>
          <button type="button" class="secondary" data-help-action="index-library" onClick={props.onIndexLibrary}>Index library</button>
        </div>
      </div></>;
  const sourceStatus = viewer && <>
      {viewer.citation.liveRange && viewer.citation.sourceState === 'moved'
        ? <p>Working source moved to lines {viewer.citation.liveRange.start}–{viewer.citation.liveRange.end}.</p> : null}
      {viewer.status === 'loading' ? <p role="status">Opening the cited revision…</p> : null}
      {viewer.error ? <p role="alert" class="error">{viewer.error}</p> : null}
      {viewer.truncated ? <p>Only part of the cited span fits the response budget.</p> : null}
    </>;
  const sourceView = viewer ? <section class="wb-viewer" aria-labelledby="wb-viewer-title" onKeyDown={event => {
      if (event.key === 'Escape') { event.stopPropagation(); closeViewer(); }
    }}>
      <div class="wb-viewer-header">
        <h2 id="wb-viewer-title" ref={viewerTitle} tabIndex={-1}>Indexed source</h2>
        <button type="button" class="secondary" data-help-action="close-viewer" onClick={closeViewer}>Close viewer</button>
      </div>
      <p class="wb-locator">{viewer.citation.indexName} · <code>{viewer.citation.relative}</code> · {viewer.citation.label}</p>
      {!props.graphical && sourceStatus}
      {viewer.text !== undefined ? <pre>{viewer.text}</pre> : null}

      {viewer.origin && props.onChatContext ? <div class="wb-actions">
        <button type="button" class="secondary" data-help-action="add-excerpt" onClick={() => addToChat(false)}>Add excerpt to chat</button>
        <button type="button" class="secondary" data-help-action="pin-excerpt" onClick={() => addToChat(true)}>Pin excerpt for chat</button>
        {chatNote ? <span role="status">{chatNote}</span> : null}
      </div> : null}
      {sourceExportPages.length ? <WorkbenchExportControls project={props.project.id} kind="evidence" pages={sourceExportPages} /> : null}
      <details>
        <summary>Indexed publication</summary>
        <code class="wb-locator">{viewer.citation.revision}</code>
        {viewer.native ? <pre>{JSON.stringify(viewer.native, null, 2)}</pre> : null}
      </details>
    </section> : null;
  const readKind = <><label for="wb-search-kind">Search type</label>
        <select id="wb-search-kind" value={treeFilter ? 'passages' : kind} disabled={busy || !!treeFilter}
          onChange={event => {
            const value = event.currentTarget.value;
            serial.current++;
            setViewer(undefined); setResult(undefined); setOrdinaryOrder(false); setProblem('');
            setKind(value === 'documents' || value === 'passages' ? value : 'code');
          }}>
          <option value="code">Code</option>
          <option value="documents">Documents</option>
          <option value="passages">Passages</option>
        </select></>;
  const coverage = result ? <div class="wb-coverage">
        {result.notices.map(notice => <p key={notice}>{notice}</p>)}
        {result.missing.length ? <section aria-labelledby="wb-missing">
          <h2 id="wb-missing">Missing indexes</h2>
          <ul>{result.missing.map(folder => <li key={folder.path}>
            <strong>{folder.name}</strong>
            <button type="button" class="secondary" data-help-action="index-folder" onClick={() => {
              if (active.current && session.current === currentSession()) props.onIndexFolder(folder.path);
            }}>Index this folder</button>
          </li>)}</ul>
        </section> : null}
        {result.coverage.length ? <details open={!props.graphical && result.partial || undefined}>
          <summary>Coverage by index</summary>
          <ul>{result.coverage.map(row => <li key={row.kind + row.indexId}>
            {row.name} · {row.kind} · {row.state}{row.reasons.length ? ' — ' + row.reasons.map(reason => reason.replaceAll('_', ' ')).join(', ') : ''}
          </li>)}</ul>
        </details> : null}
      </div> : null;
  const resultOptions = (result || localModel) && <div class="wk-scoring-status">
      {scoringStatus && !scoringStatus.download && <span role="status">{scoringStatus.search_enabled ? 'Local scoring is on' : 'Local scoring is off'}</span>}
      {localModel && !scoringStatus && <p role="status">Local scoring status is unavailable.</p>}
      {scoringStatus?.acquisition?.phase === 'ready' && <p role="status">{VERIFIED_SCORING_LABEL}</p>}
      {scoringStatus?.acquisition?.phase === 'running' && <p role="status">Downloading local scoring. These results use the ordinary order.</p>}
      {scoringStatus?.download && !scoringStatus.search_enabled && <>
        <button type="button" class="secondary" disabled={scoringPending} onClick={() => void reviewScoring()}>Improve ranking with local scoring</button>
        <button type="button" class="secondary" disabled={scoringPending} onClick={() => void reviewScoring()}>Local scoring is off</button>
        {scoringReview && <section aria-label="Review local scoring download">
          <p>{scoringReview.model} · {scoringReview.bytes.toLocaleString()} bytes</p>
          <p>Optional local scoring may use your GPU. Selected adapter: {scoringReview.adapter}.</p>
          <p>Reranking results may vary with the query, indexed content, and scoring model.</p>
          <button type="button" class="secondary" onClick={() => setScoringReview(undefined)}>Cancel</button>
          <button type="button" onClick={() => void downloadScoring()}>Download</button>
        </section>}
      </>}
      {scoringProblem && <p role="alert">{scoringProblem}</p>}
      {result?.scoring && <p role="status">{scoringMessage(result.scoring)}</p>}
      {result?.scoring?.state === 'scored' && <button type="button" class="secondary" aria-pressed={ordinaryOrder}
        onClick={() => setOrdinaryOrder(!ordinaryOrder)}>{ordinaryOrder ? 'Show scored order' : 'Show ordinary order'}</button>}</div>;
  const queryInput = <input id="wb-query" placeholder="Search the index" ref={input} type="search" autocomplete="off" value={query}
            onInput={event => setQuery(event.currentTarget.value)} />;
  const queryLabel = <label class={props.graphical ? 'wk-sr' : undefined} for="wb-query">Search project indexes</label>;
  const searchContent = <section class="wb-search" aria-labelledby="wb-title">
    {!props.graphical && activityNav}
    {activity === 'Search' ? <>
      {props.graphical ? workbench.SearchForm({
        input: <>{queryLabel}{queryInput}</>, scored: result?.scoring?.state === 'scored' && !ordinaryOrder, busy,
        submit: () => { void search(); },
      }) : <form class="wb-form" onSubmit={event => { event.preventDefault(); void search(); }}>
        {queryLabel}<div class="wb-search-input">{queryInput}
          <button type="submit" data-help-action="search" aria-disabled={busy || undefined}>{busy ? 'Searching…' : 'Search'}</button>
        </div>{readKind}
      </form>}
      {treeFilter && <p class="wk-scoring-status">Searching within {treeFilter.label} <button type="button" onClick={()=>{
        serial.current++;setBusy(false);setTreeFilter(undefined);setIndex('');setResult(undefined);setViewer(undefined);setProblem('');input.current?.focus();
      }}>Search whole project</button></p>}
      {props.graphical ? <details ref={options} class="wk-search-options"><summary>Search options · scope and search tools</summary>{readKind}{searchOptions}{activityNav}</details> : searchOptions}
      {picker ? <FolderPicker title="Choose a workspace folder" initial={workspace ?? ''} readListing={browseWorkbenchFolders} onPick={chooseWorkspace}
        onClose={() => setPicker(false)} /> : null}
      {problem ? <p role="alert" class="error">{problem}</p> : null}
      <p class="wb-status" role="status">{busy ? 'Searching available indexes…' : result
        ? (result.partial ? 'Partial coverage' : 'Complete coverage')+' · '+searchCounts(result.citations.length, new Set(result.citations.map(hit=>hit.rootId)).size)+' for “'+result.query+'”'
        : ''}</p>
      {!observation && <>{coverage}{resultOptions}</>}
    </> : null}
    {props.graphical && activity !== 'Search' && <details class="wk-search-options" open><summary>Workbench activities</summary>{activityNav}</details>}
    {activity === 'Evidence' && visible ? <>
      <button type="button" class="secondary" aria-pressed={impact} onClick={() => setImpact(value => !value)}>
        Impact and agent facts
      </button>
      {impact ? <BrowserImpact key={impactScope} project={props.project} onContext={props.onChatContext} /> : <WorkbenchEvidenceScreen port={port} project={props.project.id} />}
    </> : null}
    {activity === 'Run activity' && visible ? <BrowserImpact key={impactScope} project={props.project} initialScreen="trail" onContext={props.onChatContext} /> : null}
    {!props.graphical && sourceView}
    {activity === 'Search' && result ? <section aria-labelledby="wb-results">
      <h2 id="wb-results" class={props.graphical ? "wk-sr" : undefined}>Search results</h2>
      {exportPages.length ? <WorkbenchExportControls project={props.project.id} kind="evidence" pages={exportPages}/> : null}
      {result.citations.length ? <ul class="wb-citations">{orderSearchHits(result.citations, result.scoring, ordinaryOrder).map(card)}</ul> : <p>No cited locations were returned.</p>}
      {result.titleReads?.length ? <details><summary>Indexed source outlines</summary><pre>{JSON.stringify(result.titleReads,null,2)}</pre></details> : null}
      {result.native.length ? <details><summary>Complete native search responses</summary>
        <pre>{JSON.stringify(result.native, null, 2)}</pre>
      </details> : null}
    </section> : null}
    {activity === 'Records' && visible ? <WorkbenchRecordTransfer /> : null}
    {activity === 'Brief' || activity === 'Context' ? <section aria-label={activity}>
      <h2>{activity === 'Brief' ? 'Pinned to brief' : 'Selected context'}</h2>
      {kept[activity].length ? <ul class="wb-citations">{kept[activity].map(card)}</ul>
        : <p>{activity === 'Brief' ? 'Pin a search result to keep it in this brief.' : 'Add a search result to keep it in this context.'}</p>}
    </section> : null}
  </section>;
  return props.graphical ? <>
    {observation && activity === 'Search' ? <>
      {workbench.Selection({observation, project:props.project.name, busy, search:()=>void search(observation.query,true), open:key=>{
        const hit=result?.citations.find(citation=>citation.key===key);
        if (hit) void open(hit, undefined);
      }, setup:id=>{
        if (active.current && session.current === currentSession() && props.project.members.some(member=>member.id===id)) props.onExistingIndex?.(id);
      }})}
      <div class="wk-selection-state" role="status"><strong>{result?.partial ? 'Partial coverage' : 'Complete coverage'}</strong>{coverage}{resultOptions}</div>
    </> : workbench.Card(activity === 'Search' ? ({QA:'QA · find what the retest must show', Developer:'Developer · find the code to change', Writer:'Writer · find what the guide may claim', Architect:'Architect · find the governing requirement'}[props.role ?? ''] ?? 'Search the indexed project') : activity, searchContent)}
    {workbench.Source(viewer?.citation.title ?? lastItem?.title ?? 'Select an indexed source',
      <><p>{viewer ? viewer.citation.indexName+' · '+viewer.citation.relative+' · '+viewer.citation.label :
        lastItem ? indexedSourceLabel(lastItem) : 'Open a search result to inspect its indexed revision.'}</p>{(viewer?.citation.excerpt || (!viewer && lastItem?.excerpt)) && <p class="wk-current-excerpt">{viewer?.citation.excerpt ?? lastItem?.excerpt}</p>}</>,
      <>{sourceStatus}<div class="wk-source-actions"><button disabled={!viewer && !lastItem} onClick={()=>setInspectSource(!inspectSource)}>Inspect source →</button>
        <button data-help-action="graphical-add" disabled={viewer ? !viewer.origin : !lastItem} onClick={()=>viewer?addToChat(false):lastItem && props.onChatContext?.(lastItem)}>+ Add to context</button>
        <button disabled={viewer ? !viewer.origin : !lastItem} onClick={()=>viewer?addToChat(true):lastItem && props.onChatContext?.({...lastItem,evidence:{...lastItem.evidence,pinned:true}})}>Pin to brief</button>
        {chatNote && <small role="status">{chatNote}</small>}</div>
        {inspectSource && (sourceView ?? (lastItem && <pre>{evidenceText(lastItem.evidence)}</pre>))}</>,
      viewer?.citation.indexName ?? (lastItem ? 'Indexed source' : undefined))}
    {observation && activity === 'Search' && <details class="wk-search-options wk-card"><summary>Search results and tools</summary>{searchContent}</details>}
  </> : searchContent;
}
