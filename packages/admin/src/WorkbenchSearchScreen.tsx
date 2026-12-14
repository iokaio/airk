// SPDX-License-Identifier: Apache-2.0
import type { JSX } from 'preact';
import type { QualifiedOrigin, WorkbenchScoringStatus } from '../../contracts-gen/i3';
import { contextItem, evidenceText, type ContextItem } from '../../ui/src/workbench/composeDraft';
import { useContext, useLayoutEffect, useMemo, useRef, useState } from 'preact/hooks';
import { searchResultOrder, ROLE_GUIDES, searchQuery, absoluteRoot, type SearchCoverage, type SearchCitation } from '../../ui/src/workbench/search';
import { fields, indexedVersion, nativeReadRefusal, searchMemberSummary, searchSummary } from '../../ui/src/workbench/search';
import { workbenchPresentation, workbenchReadProblem } from './WorkbenchPresentation';
import { presentError } from '../../ui/src/errorCatalog';
import { FolderPicker } from './folderPicker';
import { PageVisible } from './pageVisibility';
import { currentSession, onSessionChange } from './session';
import { observeBrowserScoring } from './api';
import { nativeScoringStatus, searchScoringSummary, searchScoreLabel } from '../../vscode/src/scoringPresentation';
import { scoringStatusLines } from '../../vscode/src/explorerSearch';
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
export type SearchCommand = { tree?:TreeSearch; sequence: number; activity: Activity; destination: Destination; query?: string; reviewBookmark?: boolean };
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
  updateChatItem?(item: ContextItem): void;
  onRole?(role: string):void;
  reportActivity?(activity: Activity): void;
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
  const [activity, setActivity] = useState<Activity>(props.command?.activity ?? 'Search');
  const [impact, setImpact] = useState(props.command?.reviewBookmark === true);
  const impactScope = JSON.stringify([props.project.id, props.project.namespace, props.project.revision, props.project.state, props.project.members, props.project.truncated]);
  useLayoutEffect(() => { setImpact(props.command?.reviewBookmark === true); }, [impactScope]);
  const [busy, setBusy] = useState(false);
  const [ordinaryOrder, setOrdinaryOrder] = useState(false);
  const [scoringStatus, setScoringStatus] = useState<WorkbenchScoringStatus>();
  const [result, setResult] = useState<WorkbenchSearchResult>();
  useLayoutEffect(() => { props.reportCoverage?.(result?.coverage); }, [props.reportCoverage, result?.coverage]);
  const [problem, setProblem] = useState('');
  const [kept, setKept] = useState<Record<Curation, SearchCitation[]>>({ Context: [], Brief: [] });
  const [viewer, setViewer] = useState<Viewer>();
  const [headerSearch, setHeaderSearch] = useState(false);
  const observation = useMemo(() => headerSearch && result && (result.partial || props.role === 'Developer') && activity === 'Search'
    ? selectionCoverage(result.query, result.coverage, result.citations, viewer?.citation) : undefined, [headerSearch, result, activity, props.role, viewer?.citation]);
  useLayoutEffect(() => { props.reportSelection?.(observation); }, [observation]);
  const exportPages = useMemo(() => evidenceExportPages(result?.native ?? []), [result?.native]);
  const sourceExportPages = useMemo(() => evidenceExportPages(viewer?.native ? [viewer.native] : []), [viewer]);
  const [chatNote, setChatNote] = useState('');
  const input = useRef<HTMLInputElement>(null);
  const opener = useRef<HTMLElement>();
  const viewerTitle = useRef<HTMLHeadingElement>(null);
  const session = useRef(currentSession());
  const serial = useRef(0);
  const viewerSerial = useRef(0);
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
      setOrdinaryOrder(false);
    };
    reset();
    return onSessionChange(reset);
  }, [impactScope, index]);

  useLayoutEffect(() => {
    if (!visible) {
      setInspectSource(false);
      setHeaderSearch(false);
      serial.current++;
      setBusy(false);
      setViewer(undefined);
    }
    return () => { serial.current++; };
  }, [visible]);

  useLayoutEffect(() => {
    if (viewer && (inspectSource || !props.graphical)) viewerTitle.current?.focus();
  }, [viewer?.citation.key, inspectSource]);

  useLayoutEffect(() => {
    if ((!result && !localModel) || !visible || activity !== 'Search') return;
    const readSession = currentSession();
    let live = true;
    let reading = false;
    const refresh = async () => {
      if (!live || reading) return;
      reading = true;
      const reply = await observeBrowserScoring().finally(() => { reading = false; });
      if (!live || currentSession() !== readSession || !active.current) return;
      const observed = reply.kind === 'ok'
        ? (reply.envelope.result as { scoring?: WorkbenchScoringStatus } | undefined)?.scoring : undefined;
      setScoringStatus(nativeScoringStatus(observed));
    };
    const focused = () => { void refresh(); };
    window.addEventListener('focus', focused);
    void refresh();
    return () => { live = false; window.removeEventListener('focus', focused); };
  }, [result?.native, localModel, visible, activity, impactScope, index, workspace, kind]);

  function navigate(next: Activity, report = true) {
    setActivity(next);
    if (report) props.reportActivity?.(next);
    setViewer(undefined);
    if (!busy) serial.current++;
  }

  useLayoutEffect(() => {
    const command = props.command;
    if (!command) return;
    navigate(command.activity, false);
    if (command.reviewBookmark) setImpact(true);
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
      const next = await port.search(requested, workspace, check, within?.index ?? (index || undefined),
        within ? 'passages' : kind, within ?? undefined, snapshot => {
          if (current(ticket)) {
            setResult(snapshot);
            setBusy(false);
          }
        });
      if (current(ticket)) setResult(next);
    } catch (error) {
      if (current(ticket)) {
        const diagnostic = fields(error instanceof Error ? error.cause : undefined);
        if (diagnostic.code === 'registry_busy' || diagnostic.code === 'vector_engine_reindex_required') {
          const guidance = nativeReadRefusal(diagnostic);
          if (guidance) {
            setProblem(guidance);
            return;
          }
        }
        const code = error instanceof Error ? /^([a-z][a-z0-9_]+)(?:\s|$)/.exec(error.message)?.[1] : undefined;
        const problem = code && code !== 'workbench_search_unavailable'
          ? presentError({ code }, { action: 'searching the selected folders', target: 'the selected folders', dispatch: 'read' })
          : { message: 'Couldn\u2019t search the selected folders.', nextStep: 'Check your folders in Search options, then select Search again.' };
        setProblem(problem.message + ' ' + problem.nextStep);
      }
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
    const searchTicket = serial.current;
    const ticket = ++viewerSerial.current;
    const viewing = () => current(searchTicket) && ticket === viewerSerial.current;
    const check = () => { if (!viewing()) throw Error('This viewer was closed.'); };
    opener.current = button;
    setChatNote('');
    setViewer({ citation, status: 'loading' });
    try {
      const next = await port.open(result, citation, check);
      if (viewing()) {
        setViewer({ citation, status: next.content ? 'ready' : 'error', ...next.content, error: next.error, native: next.native, origin: next.origin });
        if (collect && next.content && next.origin && props.onChatContext) {
          const item = contextItem(retainedKey(citation),citation.title,next.origin,next.content.text,
            {first:citation.range.start,last:citation.range.end});
          if (props.onChatContext({...item,excerpt:citation.excerpt,sourceHash:citation.hash})) setKept(previous=>({...previous,Context:[...previous.Context.filter(row=>row.key!==citation.key),citation]}));
          else setChatNote('Agent chat context holds up to 128 items.');
        }
      }
    } catch (error) {
      if (viewing()) setViewer({ citation, status: 'error', error: error instanceof Error ? error.message : 'The source viewer is unavailable.' });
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
    viewerSerial.current++;
    setViewer(undefined);
    setInspectSource(false);
    if (opener.current?.isConnected) opener.current.focus();
  }

  const activePins = props.graphical ? props.chatItems?.filter(item => item.evidence.pinned && !item.evidence.removed) : undefined;

  function toggle(target: Curation, citation: SearchCitation) {
    if (target === 'Brief' && activePins) {
      const item = props.chatItems?.find(row => row.key === retainedKey(citation));
      if (item) {
        props.updateChatItem?.({ ...item, evidence: { ...item.evidence, removed: false, pinned: item.evidence.removed || !item.evidence.pinned } });
        return;
      }
    }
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

  const order = result && searchResultOrder(result.citations, row => row.key, result.scoring, result.scoredCodeIds, ordinaryOrder);

  function card(citation: SearchCitation) {
    const inContext = kept.Context.some(value => value.key === citation.key);
    const pinned = activePins ? activePins.some(item => item.key === retainedKey(citation)) : kept.Brief.some(value => value.key === citation.key);
    const found = result?.citations.find(value => value.key === citation.key);
    const ranked = order?.scores.get(citation.key);
    if (props.graphical && activity === 'Search') {
      const collected = props.chatItems?.find(row => row.key === retainedKey(citation) && !row.evidence.removed);
      const trigger = (event?: Event) => {
        const element = event?.currentTarget ?? document.activeElement;
        return element instanceof HTMLButtonElement ? element : undefined;
      };
      return workbench.SearchResult({
        id: citation.key, title: citation.title, fileKind: citation.relative.split('.').at(-1)?.toUpperCase() || citation.kind,
        locator: citation.indexName + ' · ' + citation.relative + ' · ' + citation.label
          + (citation.sourceState === 'moved' ? ' · Original moved' : ['indexed_only', 'unchecked'].includes(citation.sourceState) ? ' · Original not verified' : ''),
        excerpt: citation.excerpt || citation.text || citation.kind, collected: !!collected, selected: viewer?.citation.key === citation.key,
        disabled: !found || busy || viewer?.status === 'loading',
        score: ranked && searchScoreLabel(ranked, 2),
        open: (event?: Event) => { if (found) void open(found, trigger(event)); },
        context: (event?: Event) => {
          if (collected) {
            props.updateChatItem?.({ ...collected, evidence: { ...collected.evidence, removed: true } });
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
      {ranked && <p class="wb-muted">{searchScoreLabel(ranked, 3)}</p>}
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

  const briefRows = activity === 'Brief' ? activePins?.map(item => {
    const citation = [...kept.Brief, ...kept.Context].find(row => retainedKey(row) === item.key);
    return citation ? card(citation) : <li class="wb-citation" key={item.key}>
      <h3>{item.title}</h3>
      <p class="wb-locator">{indexedSourceLabel(item)}</p>
      <pre>{evidenceText(item.evidence)}</pre>
      <button type="button" class="secondary" onClick={() =>
        props.updateChatItem?.({ ...item, evidence: { ...item.evidence, pinned: false } })}>Unpin from brief</button>
    </li>;
  }) ?? kept.Brief.map(card) : [];
  const lastItem = props.chatItems?.filter(item=>!item.evidence.removed).at(-1);
  const activityNav = <>{!props.graphical && <h1 id="wb-title">AIRK Workbench</h1>}
    <div class="wb-activities" role="navigation" aria-label="Workbench activities">
      {(['Search', 'Evidence', 'Context', 'Brief', 'Run activity', 'Records'] as const).map(label =>
        <button key={label} type="button" class={activity === label ? '' : 'secondary'}
          aria-current={activity === label ? 'page' : undefined} onClick={() => navigate(label)}>{label}</button>)}
    </div></>;
  const searchOptions = <>{visible && <WorkbenchRecipes project={props.project} query={query} allowTransfer={!props.graphical} />}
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
      {viewer.error ? <p role="alert" class="error">{workbenchReadProblem(new Error(viewer.error), 'opening the indexed passage')}</p> : null}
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
      <p class="wb-locator">{indexedVersion(viewer.citation.revision)}</p>
      {workbenchPresentation.TechnicalDetails({ value: { revision: viewer.citation.revision, result: viewer.native }, filename: 'airk-source-evidence.json' })}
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
        {result.coverage.length ? <ul class="wb-member-summaries" aria-label="Searched and skipped folders">
          {result.coverage.map(row => <li key={row.kind + row.indexId}>
            {row.summary ?? searchMemberSummary(row.name, {}, {}, undefined, { state: row.state, reasons: row.reasons })}
          </li>)}
        </ul> : null}
      </div> : null;
  const scoringSettingsLink = '/admin/spaces/service/manage/scoring';
  const resultOptions = (result || localModel) && <div class="wk-scoring-status">
      {scoringStatus && <details open={localModel}><summary>Local scoring</summary>
        {scoringStatusLines(scoringStatus).map(line => <p key={line}>{line}</p>)}
        <a href={scoringSettingsLink}>Open Local scoring settings</a>
        {workbenchPresentation.TechnicalDetails({ value: scoringStatus, filename: 'airk-local-scoring.json' })}
      </details>}
      {localModel && !scoringStatus && <p role="status">Local scoring status is unavailable.</p>}
      {result?.scoring && <p role="status">{searchScoringSummary(result.scoring)}</p>}
      {order?.canToggle && <button type="button" class="secondary" aria-pressed={ordinaryOrder}
        onClick={() => setOrdinaryOrder(!ordinaryOrder)}>{ordinaryOrder ? 'Show scored order' : 'Show ordinary order'}</button>}</div>;
  const queryInput = <input id="wb-query" placeholder="Search the index" ref={input} type="search" autocomplete="off" value={query}
            onInput={event => setQuery(event.currentTarget.value)} />;
  const queryLabel = <label class={props.graphical ? 'wk-sr' : undefined} for="wb-query">Search project indexes</label>;
  const impactProps = { project: props.project, onContext: props.onChatContext, showHeading: !props.graphical };
  const searchContent = <section class="wb-search" aria-label={props.graphical ? 'Search and evidence' : undefined} aria-labelledby={props.graphical ? undefined : 'wb-title'}>
    {!props.graphical && activityNav}
    {activity === 'Search' ? <>
      {props.graphical ? workbench.SearchForm({
        input: <>{queryLabel}{queryInput}</>, scored: !!order?.scores.size, busy,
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
      <p class="wb-status" role="status">{searchSummary({ busy, completed: !!result, failed: !!problem,
        partial: !!result?.partial, matches: result?.citations.length ?? 0,
        folders: result?.coverage.map(row => ({ id: row.indexId, state: row.state })) ?? [] })}</p>
      {!observation && <>{coverage}{resultOptions}</>}
    </> : null}
    {activity === 'Evidence' && visible ? <>
      <button type="button" class="secondary" aria-pressed={impact} onClick={() => setImpact(value => !value)}>
        Impact and agent facts
      </button>
      {impact ? <BrowserImpact key={impactScope} {...impactProps} /> : <WorkbenchEvidenceScreen port={port} project={props.project.id} passages={result?.citations ?? []} showHeading={!props.graphical} />}
    </> : null}
    {activity === 'Run activity' && visible ? <BrowserImpact key={impactScope} {...impactProps} initialScreen="trail" /> : null}
    {!props.graphical && sourceView}
    {activity === 'Search' && result ? <section aria-labelledby="wb-results">
      <h2 id="wb-results" class={props.graphical ? "wk-sr" : undefined}>Search results</h2>
      {exportPages.length ? <WorkbenchExportControls project={props.project.id} kind="evidence" pages={exportPages}/> : null}
      {order?.ordered.length ? <ul class="wb-citations">{order.ordered.map(card)}</ul> : null}
      {!!result.outlineEntries?.length && workbench.Outlines(result.outlineEntries)}
      {result.native.length ? workbenchPresentation.TechnicalDetails({
        value: { search: result.native, outlines: result.titleReads ?? [], localScoring: result.scoring }, filename: 'airk-search-evidence.json',
      }) : null}
    </section> : null}
    {activity === 'Records' && visible ? <WorkbenchRecordTransfer key={impactScope} project={props.project} /> : null}
    {activity === 'Brief' ? <section aria-label="Brief">
      <h2>Pinned evidence</h2>
      {briefRows.length ? <ul class="wb-citations">{briefRows}</ul>
        : workbench.EmptyBrief(() => navigate('Search'))}
    </section> : null}
    {activity === 'Context' ? <section aria-label="Context">
      <h2>Selected context</h2>
      {kept.Context.length ? <ul class="wb-citations">{kept.Context.map(card)}</ul>
        : <p>Add a search result to keep it in this context.</p>}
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
      <div class="wk-selection-state" role="status"><strong>{result?.partial ? 'Some folders or results could not be included' : 'All selected folders searched'}</strong>{coverage}{resultOptions}</div>
    </> : activity === 'Evidence' || activity === 'Run activity' ? <div class="wk-card wk-task">{searchContent}</div>
      : workbench.Card(activity === 'Search' ? ({QA:'QA · find what the retest must show', Developer:'Developer · find the code to change', Writer:'Writer · find what the guide may claim', Architect:'Architect · find the governing requirement'}[props.role ?? ''] ?? 'Search the indexed project') : activity, searchContent)}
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
