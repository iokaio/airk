// SPDX-License-Identifier: Apache-2.0
import type { JSX, RefObject } from 'preact';
import type { QualifiedOrigin, WorkbenchScoringStatus } from '../../contracts-gen/i3';
import { contextItem, type ContextItem } from '../../ui/src/workbench/composeDraft';
import { useContext, useLayoutEffect, useMemo, useRef, useState } from 'preact/hooks';
import { searchResultOrder, searchQuery, absoluteRoot, type SearchCitation } from '../../ui/src/workbench/search';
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
import { WorkbenchExportControls } from './WorkbenchExportControls';
import { evidenceExportPages } from './WorkbenchEvidenceScreen';
import { workbench } from './graphicalWorkbench';
import type { TreeSearch } from './browserProjectTree';

export type SearchCommand = { sequence: number; tree?: TreeSearch };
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
  chatItems: readonly ContextItem[];
  inputRef: RefObject<HTMLInputElement>;
  updateChatItem(item: ContextItem): void;
  onIndexFolder(path?: string): void;
  onExistingIndex(id: string): void;
  reportResult(result?: WorkbenchSearchResult): void;
  onChatContext(item: ContextItem): boolean;
}): JSX.Element {
  const [query, setQuery] = useState('');
  const [treeFilter,setTreeFilter] = useState<TreeSearch>();
  const [kind, setKind] = useState<'code' | 'documents' | 'passages'>('code');
  const [workspace, setWorkspace] = useState<string>();
  const [index, setIndex] = useState('');
  const [picker, setPicker] = useState(false);
  const impactScope = JSON.stringify([props.project.id, props.project.namespace, props.project.revision, props.project.state, props.project.members, props.project.truncated]);
  const [busy, setBusy] = useState(false);
  const [ordinaryOrder, setOrdinaryOrder] = useState(false);
  const [scoringStatus, setScoringStatus] = useState<WorkbenchScoringStatus>();
  const [result, setResult] = useState<WorkbenchSearchResult>();
  useLayoutEffect(() => { props.reportResult(result); }, [result]);
  const [problem, setProblem] = useState('');
  const [viewer, setViewer] = useState<Viewer>();
  const exportPages = useMemo(() => evidenceExportPages(result?.native ?? []), [result?.native]);
  const sourceExportPages = useMemo(() => evidenceExportPages(viewer?.native ? [viewer.native] : []), [viewer]);
  const [chatNote, setChatNote] = useState('');
  const input = props.inputRef;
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
      setViewer(undefined);
      setBusy(false);
      setResult(undefined);
      setProblem('');
      setChatNote('');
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
      serial.current++;
      setBusy(false);
      setViewer(undefined);
    }
    return () => { serial.current++; };
  }, [visible]);

  useLayoutEffect(() => {
    if (viewer) viewerTitle.current?.focus();
  }, [viewer?.citation.key]);

  useLayoutEffect(() => {
    if (!result || !visible) return;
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
  }, [result?.native, visible, impactScope, index, workspace, kind]);

  useLayoutEffect(() => {
    const command = props.command;
    if (!command) return;
    setTreeFilter(command.tree);
    if (command.tree || treeFilter) { serial.current++; setBusy(false); setResult(undefined); setProblem(''); setViewer(undefined); }
    if (command.tree) input.current?.focus();
  }, [props.command]);

  async function search() {
    const within = treeFilter;
    if (busy || !active.current) return;
    const requested = searchQuery(query);
    if (!requested) {
      setProblem('Enter a search query of up to 4,096 bytes.');
      input.current?.focus();
      return;
    }
    const ticket = ++serial.current;
    const check = () => { if (!current(ticket)) throw Error('Search was superseded.'); };
    setBusy(true);
    setProblem('');
    setViewer(undefined);
    setResult(undefined);
    try {
      setOrdinaryOrder(false);
      const next = await port.search(requested, workspace, check, within?.index ?? (index || undefined),
        within ? 'passages' : kind, within, snapshot => {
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
        if (collect && next.content && next.origin) {
          const item = contextItem(retainedKey(citation),citation.title,next.origin,next.content.text,
            {first:citation.range.start,last:citation.range.end});
          if (!props.onChatContext({...item,excerpt:citation.excerpt,sourceHash:citation.hash})) setChatNote('Agent chat context holds up to 128 items.');
        }
      }
    } catch (error) {
      if (viewing()) setViewer({ citation, status: 'error', error: error instanceof Error ? error.message : 'The source viewer is unavailable.' });
    }
  }

  function addToChat(pinned: boolean) {
    if (!viewer?.origin || viewer.text === undefined) return;
    const { citation, text, origin } = viewer;
    const kept = props.onChatContext({...contextItem(retainedKey(citation), citation.title, origin, text,
      { first: citation.range.start, last: citation.range.end }, pinned),excerpt:citation.excerpt,sourceHash:citation.hash});
    setChatNote(kept ? (pinned ? 'Pinned in agent chat context.' : 'Added to agent chat context.') : 'Agent chat context holds up to 128 items.');
  }

  function closeViewer() {
    viewerSerial.current++;
    setViewer(undefined);
    if (opener.current?.isConnected) opener.current.focus();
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
    const found = result?.citations.find(value => value.key === citation.key);
    const ranked = order?.scores.get(citation.key);
      const collected = props.chatItems.find(row => row.key === retainedKey(citation) && !row.evidence.removed);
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
            props.updateChatItem({ ...collected, evidence: { ...collected.evidence, removed: true } });
          } else if (found) void open(found, trigger(event), true);
        },
      });
  }

  const searchOptions = <div class="wb-scope">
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
          <button type="button" class="secondary" data-help-action="index-library" onClick={() => props.onIndexFolder()}>Index library</button>
        </div>
      </div>;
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
      {sourceStatus}
      {viewer.text !== undefined ? <pre>{viewer.text}</pre> : null}

      {viewer.origin ? <div class="wb-actions">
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
  const resultOptions = result && <div class="wk-scoring-status">
      {scoringStatus && <details><summary>Local scoring</summary>
        {scoringStatusLines(scoringStatus).map(line => <p key={line}>{line}</p>)}
        <a href={scoringSettingsLink} target="_blank" rel="noopener">Open Local scoring settings</a>
        {workbenchPresentation.TechnicalDetails({ value: scoringStatus, filename: 'airk-local-scoring.json' })}
      </details>}
      {result.scoring && <p role="status">{searchScoringSummary(result.scoring)}</p>}
      {order?.canToggle && <button type="button" class="secondary" aria-pressed={ordinaryOrder}
        onClick={() => setOrdinaryOrder(!ordinaryOrder)}>{ordinaryOrder ? 'Show scored order' : 'Show ordinary order'}</button>}</div>;
  const queryInput = <input id="wb-query" placeholder="Search the index" ref={input} type="search" autocomplete="off" value={query}
            onInput={event => setQuery(event.currentTarget.value)} />;
  return workbench.Card('Search the indexed project', <section class="wb-search" aria-label="Search and evidence">
    {workbench.SearchForm({ input: <><label class="wk-sr" for="wb-query">Search project indexes</label>{queryInput}</>,
      scored: !!order?.scores.size, busy, submit: () => { void search(); } })}
    {treeFilter && <p class="wk-scoring-status">Searching within {treeFilter.label} <button type="button" onClick={()=>{
      serial.current++;setBusy(false);setTreeFilter(undefined);setIndex('');setResult(undefined);setViewer(undefined);setProblem('');input.current?.focus();
    }}>Search whole project</button></p>}
    <details class="wk-search-options"><summary>Search options</summary>{readKind}{searchOptions}</details>
    {picker ? <FolderPicker title="Choose a workspace folder" initial={workspace ?? ''} readListing={browseWorkbenchFolders} onPick={chooseWorkspace}
      onClose={() => setPicker(false)} /> : null}
    {problem ? <p role="alert" class="error">{problem}</p> : null}
    <p class="wb-status" role="status">{searchSummary({ busy, completed: !!result, failed: !!problem,
      partial: !!result?.partial, matches: result?.citations.length ?? 0,
      folders: result?.coverage.map(row => ({ id: row.indexId, state: row.state })) ?? [] })}</p>
    {coverage}{resultOptions}
    {sourceView}
    {result ? <section aria-labelledby="wb-results">
      <h2 id="wb-results" class="wk-sr">Search results</h2>
      {exportPages.length ? <WorkbenchExportControls project={props.project.id} kind="evidence" pages={exportPages}/> : null}
      {order?.ordered.length ? <ul class="wb-citations">{order.ordered.map(card)}</ul> : null}
      {!!result.outlineEntries?.length && workbench.Outlines(result.outlineEntries)}
      {result.native.length ? workbenchPresentation.TechnicalDetails({
        value: { search: result.native, outlines: result.titleReads ?? [], localScoring: result.scoring }, filename: 'airk-search-evidence.json',
      }) : null}
    </section> : null}
  </section>) as JSX.Element;
}
