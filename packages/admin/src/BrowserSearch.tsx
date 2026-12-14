// SPDX-License-Identifier: Apache-2.0
// Browser Workbench Search: one form, one list of results, per-row open/add state,
// and closed Details holding coverage, outline groups, local scoring status, export and raw replies.
import type { JSX } from 'preact';
import type { QualifiedOrigin, WorkbenchScoringStatus } from '../../contracts-gen/i3';
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'preact/hooks';
import { contextItem, type ContextItem } from '../../ui/src/workbench/composeDraft';
import {
  fields, indexedVersion, partialCoverageLine, searchDetailsLabel, searchFailure,
  searchNoteGroups, searchQuery, searchResultOrder, searchStatusLine, string,
  type SearchCitation, type SearchCoverage, type SearchKind,
} from '../../ui/src/workbench/search';
import type { ResultRow } from '../../ui/src/workbench/searchPage';
import { nativeScoringStatus, searchScoreLabel, searchScoringSummary } from '../../vscode/src/scoringPresentation';
import { scoringStatusLines } from '../../vscode/src/explorerSearch';
import { observeBrowserScoring } from './api';
import { browserPath } from './browserRoutes';
import type { TreeSearch } from './browserProjectTree';
import { workbench } from './graphicalWorkbench';
import type { KnownSpace } from './recordBrowser';
import { currentSession, onSessionChange } from './session';
import { evidenceExportPages } from './WorkbenchEvidenceScreen';
import { WorkbenchExportControls } from './WorkbenchExportControls';
import { copyCommand, workbenchReadProblem } from './WorkbenchPresentation';
import { browserWorkbenchSearch, withOutlines, type NativePacket, type WorkbenchSearchResult } from './workbenchSearch';

export type SearchCommand = { tree?: TreeSearch; sequence: number };

type OpenedPassage = {
  text: string;
  truncated?: boolean;
  origin?: QualifiedOrigin;
  native?: NativePacket;
};

type RowAction = 'open' | 'add';

type RowError = {
  message: string;
  refused?: boolean;
  native?: NativePacket;
};

/** Opening and adding are separate: each has its own progress and its own message. */
type RowState = {
  opening?: boolean;
  adding?: boolean;
  open?: OpenedPassage;
  errors?: Partial<Record<RowAction, RowError>>;
};

/** Where the keyboard goes next. `settled` says that an answer arrived, which must not take the keyboard from elsewhere. */
type FocusRequest = { key: string; to: RowAction | 'passage'; settled?: RowAction };

type SearchFailureState = {
  query: string;
  kind: SearchKind;
  scope: string;
  cause: { code?: string; message?: string; transport?: boolean };
  result?: WorkbenchSearchResult;
};

const SCORING_SETTINGS_PATH = '/admin/spaces/service/manage/scoring';

function retainedKey(citation: SearchCitation): string {
  return JSON.stringify([
    citation.indexId, citation.rootId, citation.relative, citation.revision,
    citation.range.start, citation.range.end, citation.hash ?? null,
  ]);
}

function formatLocatorLabel(label: string): string {
  return label.replace(/^Line(s?) /, 'line$1 ');
}

function formatRowError(raw?: string): string {
  if (!raw || raw === 'not_found' || raw.includes('The indexed text for this exact citation is unavailable')) {
    return 'The indexed text for this result is unavailable. Search again to find the current one.';
  }
  if (/^[a-z][a-z0-9_]+$/.test(raw)) {
    return workbenchReadProblem(new Error(raw), 'opening the indexed passage');
  }
  return raw;
}

function extractFailureCause(error: unknown): { code?: string; message?: string; transport?: boolean } {
  if (!(error instanceof Error)) return {};
  const cause = fields(error.cause);
  if (cause.transport === true) return { transport: true };
  const code = string(cause.code) || undefined;
  const message = string(cause.message) || undefined;
  if (code || message) return { code, message };
  const matched = /^([a-z][a-z0-9_]+)(?:\s|$)/.exec(error.message)?.[1];
  return matched ? { code: matched } : { message: error.message || undefined };
}

/** What a project without a searchable folder shows in place of its pages. */
export function AddFolderCard(props: { project: string; add(): void; manage(): void }): JSX.Element {
  return <section class="wk-card empty">
    <h2>Add a folder to search</h2>
    <p>{props.project} has no indexed folder yet. AIRK indexes a folder so you can search it, and your files stay in place.</p>
    <div class="row-actions">
      <button type="button" class="wk-primary" onClick={props.add}>Add a folder</button>
      <button type="button" onClick={props.manage}>Open this project in Management</button>
    </div>
  </section>;
}

export function BrowserSearch(props: {
  project: KnownSpace;
  command?: SearchCommand;
  chatItems: readonly ContextItem[];
  inputRef?: { current: HTMLInputElement | null };
  updateChatItem(item: ContextItem): void;
  onIndexFolder(path?: string): void;
  onManageProject(): void;
  aboveResults?: JSX.Element;
  reportResult?(result?: WorkbenchSearchResult): void;
  /** Gives the reason if the passage cannot be added. `asked` is the time of the person's request, from `performance.now()`. */
  onChatContext(item: ContextItem, asked: number): string | undefined;
  /** Says what was not added, and why, when its row is no longer on view. */
  onNotAdded(passage: string, index: string, folder: string, reason: string): void;
}): JSX.Element {
  const readable = useMemo(
    () => props.project.members.filter(member => member.roots.length > 0),
    [props.project.members],
  );
  const scopeIdentity = JSON.stringify([
    props.project.id, props.project.namespace, props.project.revision,
    props.project.state, props.project.members, props.project.truncated,
  ]);
  const [query, setQuery] = useState('');
  const [kind, setKind] = useState<SearchKind>('passages');
  const [scope, setScope] = useState('');
  const [treeFilter, setTreeFilter] = useState<TreeSearch>();
  const [busy, setBusy] = useState(false);
  const [busyCount, setBusyCount] = useState(0);
  // The question that is being asked. Another question can be asked before its answer comes.
  const [asking, setAsking] = useState('');
  const [loadingMore, setLoadingMore] = useState(false);
  const [moreError, setMoreError] = useState<string>();
  const [validation, setValidation] = useState('');
  const [result, setResult] = useState<WorkbenchSearchResult>();
  const [failure, setFailure] = useState<SearchFailureState>();
  const [copied, setCopied] = useState<{ failure: SearchFailureState; said: string }>();
  const [rows, setRows] = useState<Record<string, RowState>>({});
  const [ordinaryOrder, setOrdinaryOrder] = useState(false);
  const [scoringStatus, setScoringStatus] = useState<WorkbenchScoringStatus>();
  const [indexingJobs, setIndexingJobs] = useState<ReadonlyMap<string, string>>(new Map());
  const [focus, setFocus] = useState<FocusRequest>();

  const localInput = useRef<HTMLInputElement | null>(null);
  const inputRef = props.inputRef ?? localInput;
  const titleButtons = useRef(new Map<string, HTMLButtonElement>());
  const addButtons = useRef(new Map<string, HTMLButtonElement>());
  const passageHeadings = useRef(new Map<string, HTMLHeadingElement>());
  const mounted = useRef(false);
  const session = useRef(currentSession());
  const serial = useRef(0);
  const rowSerial = useRef(new Map<string, number>());
  const progressChecked = useRef(0);
  const resultRef = useRef<WorkbenchSearchResult>();
  resultRef.current = result;
  const queryRef = useRef(query);
  queryRef.current = query;
  const kindRef = useRef(kind);
  kindRef.current = kind;
  const scopeRef = useRef(scope);
  scopeRef.current = scope;
  const treeRef = useRef(treeFilter);
  treeRef.current = treeFilter;

  const port = useMemo(() => browserWorkbenchSearch(props.project), [props.project]);
  const exportPages = useMemo(() => evidenceExportPages(result?.native ?? []), [result?.native]);
  const current = (ticket: number) => mounted.current && ticket === serial.current && session.current === currentSession();

  useLayoutEffect(() => {
    mounted.current = true;
    return () => { mounted.current = false; serial.current++; };
  }, []);

  useLayoutEffect(() => {
    const reset = () => {
      serial.current++;
      session.current = currentSession();
      rowSerial.current.clear();
      setTreeFilter(undefined);
      setScope('');
      setBusy(false);
      setLoadingMore(false);
      setMoreError(undefined);
      setValidation('');
      setResult(undefined);
      setFailure(undefined);
      setRows({});
      setOrdinaryOrder(false);
      setScoringStatus(undefined);
      setIndexingJobs(new Map());
      progressChecked.current = 0;
    };
    reset();
    return onSessionChange(reset);
  }, [scopeIdentity]);

  useLayoutEffect(() => {
    props.reportResult?.(result);
  }, [props.reportResult, result]);

  useLayoutEffect(() => {
    if (!focus) return;
    const buttons = { open: titleButtons, add: addButtons, passage: passageHeadings };
    // A control that is at work is disabled, and the browser then drops the keyboard to the page.
    const at = document.activeElement;
    if (focus.settled && at && at !== document.body && at !== buttons[focus.settled].current.get(focus.key)) return;
    buttons[focus.to].current.get(focus.key)?.focus();
  }, [focus]);

  useLayoutEffect(() => {
    const command = props.command;
    if (!command) return;
    setTreeFilter(command.tree);
    if (command.tree || treeRef.current) {
      serial.current++;
      rowSerial.current.clear();
      setBusy(false);
      setLoadingMore(false);
      setMoreError(undefined);
      setValidation('');
      setResult(undefined);
      setFailure(undefined);
      setRows({});
      setIndexingJobs(new Map());
      progressChecked.current = 0;
    }
    if (command.tree) inputRef.current?.focus();
  }, [props.command]);

  useEffect(() => {
    if (!result) return;
    const readSession = currentSession();
    let live = true;
    let reading = false;
    const refresh = async () => {
      if (!live || reading) return;
      reading = true;
      const reply = await observeBrowserScoring().finally(() => { reading = false; });
      if (!live || !mounted.current || currentSession() !== readSession) return;
      const observed = reply.kind === 'ok'
        ? (reply.envelope.result as { scoring?: WorkbenchScoringStatus } | undefined)?.scoring
        : undefined;
      setScoringStatus(nativeScoringStatus(observed));
    };
    const focused = () => { void refresh(); };
    window.addEventListener('focus', focused);
    void refresh();
    return () => { live = false; window.removeEventListener('focus', focused); };
  }, [result?.native, scopeIdentity]);

  async function runSearch(
    overrideQuery = queryRef.current,
    overrideKind: SearchKind = kindRef.current,
    overrideScope = scopeRef.current,
  ) {
    const within = treeRef.current;
    const requested = searchQuery(overrideQuery);
    if (!requested) {
      setValidation('Enter a search query of up to 4,096 bytes.');
      inputRef.current?.focus();
      return;
    }
    const effectiveKind: SearchKind = within ? 'passages' : overrideKind;
    const effectiveScope = within?.index ?? (overrideScope || undefined);
    const ticket = ++serial.current;
    const check = () => { if (!current(ticket)) throw Error('Search was superseded.'); };
    rowSerial.current.clear();
    setValidation('');
    setBusy(true);
    setAsking(requested);
    setBusyCount(effectiveScope ? 1 : readable.length || props.project.members.length || 1);
    setLoadingMore(false);
    setMoreError(undefined);
    setResult(undefined);
    setFailure(undefined);
    setRows({});
    setOrdinaryOrder(false);
    setIndexingJobs(new Map());
    progressChecked.current = 0;
    const checkUnpublished = (coverage: readonly SearchCoverage[]) => {
      if (progressChecked.current === ticket) return;
      progressChecked.current = ticket;
      const pending = [...new Set(coverage
        .filter(row => row.state !== 'complete' && row.reasons.includes('unpublished'))
        .map(row => row.indexId))];
      for (const indexId of pending) {
        void port.indexingJob(indexId, check).then(jobId => {
          if (!current(ticket) || !jobId) return;
          setIndexingJobs(previous => {
            if (previous.get(indexId) === jobId) return previous;
            const updated = new Map(previous);
            updated.set(indexId, jobId);
            return updated;
          });
        }).catch(() => { /* Leave the reason that the search gave. */ });
      }
    };
    // The outlines can arrive after a later page. They do not take that page away.
    const keepPages = (found: WorkbenchSearchResult) => setResult(shown =>
      shown && shown.native.length > found.native.length ? withOutlines(shown, found) : found);
    try {
      const next = await port.search(requested, check, effectiveScope, effectiveKind, within, snapshot => {
        if (current(ticket)) {
          keepPages(snapshot);
          setBusy(false);
          checkUnpublished(snapshot.coverage);
        }
      });
      if (current(ticket)) {
        keepPages(next);
        setBusy(false);
        checkUnpublished(next.coverage);
      }
    } catch (error) {
      if (!current(ticket)) return;
      const partialResult = error instanceof Error && 'result' in error
        ? (error as { result?: WorkbenchSearchResult }).result
        : undefined;
      setFailure({
        query: requested,
        kind: effectiveKind,
        scope: overrideScope,
        cause: extractFailureCause(error),
        result: partialResult,
      });
      setBusy(false);
    }
  }

  async function loadMore() {
    const active = resultRef.current;
    if (!active || active.rest !== 'more' || busy || loadingMore) return;
    const ticket = serial.current;
    const check = () => { if (!current(ticket)) throw Error('Search was superseded.'); };
    setLoadingMore(true);
    setMoreError(undefined);
    try {
      const next = await port.more(active, check);
      if (current(ticket)) setResult(shown => shown && shown !== active ? withOutlines(next, shown) : next);
    } catch (error) {
      if (!current(ticket)) return;
      const info = searchFailure(extractFailureCause(error));
      setMoreError(info.message);
    } finally {
      if (current(ticket)) setLoadingMore(false);
    }
  }

  function updateRow(key: string, change: (previous: RowState) => RowState) {
    setRows(previous => ({ ...previous, [key]: change(previous[key] ?? {}) }));
  }

  const settleRow = (key: string, action: RowAction, change: Partial<RowState>, error?: RowError) =>
    updateRow(key, previous => ({ ...previous, ...change, errors: { ...previous.errors, [action]: error } }));

  /** Starts one action on a row. After a newer one of the same kind, or another search, the row no longer shows its answer. */
  function startRow(key: string, action: RowAction) {
    const name = action + ':' + key, searchTicket = serial.current, ticket = (rowSerial.current.get(name) ?? 0) + 1;
    rowSerial.current.set(name, ticket);
    const alive = () => current(searchTicket) && rowSerial.current.get(name) === ticket;
    return { alive, check: () => { if (!alive()) throw Error('Row read superseded.'); } };
  }

  function closeRow(key: string) {
    startRow(key, 'open');
    updateRow(key, previous => ({ ...previous, opening: false, open: undefined }));
    setFocus({ key, to: 'open' });
  }

  function dismissRowError(key: string, action: RowAction) {
    settleRow(key, action, {});
    setFocus({ key, to: action });
  }

  async function openRow(citation: SearchCitation, forceOpen = false) {
    const active = resultRef.current;
    if (!active) return;
    const key = citation.key;
    if (!forceOpen && rows[key]?.open) {
      closeRow(key);
      return;
    }
    const currentHit = active.citations.find(row => row.key === key) ?? citation;
    const { alive, check } = startRow(key, 'open');
    settleRow(key, 'open', { opening: true });
    let content: OpenedPassage | undefined, error: RowError | undefined;
    try {
      const next = await port.open(active, currentHit, check);
      if (next.content) content = { text: next.content.text, truncated: next.content.truncated, origin: next.origin, native: next.native };
      else error = { message: formatRowError(next.error), native: next.native };
    } catch (problem) {
      error = { message: formatRowError(problem instanceof Error ? problem.message : undefined) };
    }
    if (!alive()) return;
    settleRow(key, 'open', { opening: false, ...(content && { open: content }) }, error);
    setFocus({ key, to: content ? 'passage' : 'open', settled: 'open' });
  }

  async function toggleContext(citation: SearchCitation) {
    const active = resultRef.current;
    if (!active) return;
    const key = citation.key;
    const currentHit = active.citations.find(row => row.key === key) ?? citation;
    const collected = props.chatItems.find(row => row.key === retainedKey(currentHit) && !row.evidence.removed);
    if (collected) {
      props.updateChatItem({ ...collected, evidence: { ...collected.evidence, removed: true } });
      settleRow(key, 'add', {});
      return;
    }
    const asked = performance.now();
    const keep = (origin: QualifiedOrigin, text: string): RowError | undefined => {
      const item = contextItem(
        retainedKey(currentHit), currentHit.title, origin, text,
        { first: currentHit.range.start, last: currentHit.range.end },
      );
      const refused = props.onChatContext({ ...item, excerpt: currentHit.excerpt, sourceHash: currentHit.hash }, asked);
      return refused ? { refused: true, message: refused } : undefined;
    };
    const opened = rows[key]?.open;
    if (opened?.origin) {
      settleRow(key, 'add', {}, keep(opened.origin, opened.text));
      return;
    }
    // The person asked for this passage. Another search or project scope takes the row away, but does not cancel the add.
    const { alive } = startRow(key, 'add'), session = currentSession();
    const check = () => { if (session !== currentSession()) throw Error('The session ended.'); };
    settleRow(key, 'add', { adding: true });
    let error: RowError | undefined;
    try {
      const next = await port.open(active, currentHit, check);
      check();
      if (next.refused) error = { refused: true, message: next.refused, native: next.native };
      else if (next.content && next.origin) error = keep(next.origin, next.content.text);
      else error = { message: formatRowError(next.error), native: next.native };
    } catch (problem) {
      error = { message: formatRowError(problem instanceof Error ? problem.message : undefined) };
    }
    if (session !== currentSession()) return;
    if (!alive()) {
      if (error) props.onNotAdded(`${currentHit.relative}, ${formatLocatorLabel(currentHit.label)}`, currentHit.indexId, currentHit.rootId, error.message);
      return;
    }
    settleRow(key, 'add', { adding: false }, error);
    setFocus({ key, to: 'add', settled: 'add' });
  }

  function togglePin(citation: SearchCitation, opened: OpenedPassage) {
    const collected = props.chatItems.find(row => row.key === retainedKey(citation) && !row.evidence.removed);
    if (collected?.evidence.pinned) {
      props.updateChatItem({ ...collected, evidence: { ...collected.evidence, pinned: false } });
      return;
    }
    if (collected) {
      props.updateChatItem({ ...collected, evidence: { ...collected.evidence, pinned: true, removed: false } });
      return;
    }
    if (!opened.origin) return;
    const item = contextItem(
      retainedKey(citation), citation.title, opened.origin, opened.text,
      { first: citation.range.start, last: citation.range.end }, true,
    );
    const refused = props.onChatContext({ ...item, excerpt: citation.excerpt, sourceHash: citation.hash }, performance.now());
    if (refused) settleRow(citation.key, 'add', {}, { refused: true, message: refused });
  }

  const scopes = useMemo(() => {
    const entries = [{ id: '', label: 'Entire project' }];
    if (scope && !readable.some(member => member.id === scope)) {
      entries.push({ id: scope, label: 'Previously selected index unavailable' });
    }
    for (const member of readable) entries.push({ id: member.id, label: member.name });
    return entries;
  }, [readable, scope]);

  const unavailable = readable.length === 0 ? 'Index this project to search' : undefined;

  const form = workbench.SearchForm({
    query,
    kind: treeFilter ? 'passages' : kind,
    scope: treeFilter?.index ?? scope,
    scopes,
    busy: busy && (searchQuery(query) ?? asking) === asking,
    unavailable,
    scopeLocked: !!treeFilter,
    inputRef: node => { inputRef.current = node; },
    type: value => {
      setValidation('');
      setQuery(value);
    },
    search: () => { void runSearch(); },
    chooseKind: nextKind => {
      setKind(nextKind);
      kindRef.current = nextKind;
      if (resultRef.current || failure || busy) {
        void runSearch(resultRef.current?.query ?? failure?.query ?? queryRef.current, nextKind, scopeRef.current);
      }
    },
    chooseScope: nextScope => {
      setScope(nextScope);
      scopeRef.current = nextScope;
      if (resultRef.current || failure || busy) {
        void runSearch(resultRef.current?.query ?? failure?.query ?? queryRef.current, kindRef.current, nextScope);
      }
    },
  });

  if (unavailable) {
    return <>
      {form}
      <AddFolderCard project={props.project.name} add={() => props.onIndexFolder()} manage={props.onManageProject}/>
    </>;
  }

  const treeBanner = treeFilter && workbench.Notice(
    `Searching within ${treeFilter.label}`,
    <button type="button" onClick={() => {
      serial.current++;
      rowSerial.current.clear();
      setBusy(false);
      setTreeFilter(undefined);
      treeRef.current = undefined;
      setScope('');
      scopeRef.current = '';
      setResult(undefined);
      setFailure(undefined);
      setRows({});
      setValidation('');
      inputRef.current?.focus();
    }}>Search whole project</button>,
  );

  // Ordering keeps local scoring tied to the first page and leaves later pages in service order.
  const scoredSlice = result
    ? (result.scoredCount !== undefined ? result.citations.slice(0, result.scoredCount) : result.citations)
    : [];
  const tailSlice = result && result.scoredCount !== undefined ? result.citations.slice(result.scoredCount) : [];
  const firstOrder = result
    ? searchResultOrder(scoredSlice, row => row.key, result.scoring, result.scoredCodeIds, ordinaryOrder)
    : undefined;
  const orderedCitations = firstOrder ? [...firstOrder.ordered, ...tailSlice] : [];

  const indexingSet = new Set(indexingJobs.keys());
  // An index that was searched in part was searched: its matches are on view, and the coverage line names it.
  const searchedIndexes = result ? result.coverage.filter(row => row.state === 'complete' || row.state === 'partial').length : 0;
  const totalIndexes = result ? (result.coverage.length || busyCount || readable.length) : busyCount;

  const resultRows: ResultRow<JSX.Element>[] = orderedCitations.map(citation => {
    const state = rows[citation.key] ?? {};
    const collected = props.chatItems.find(row => row.key === retainedKey(citation) && !row.evidence.removed);
    const pinned = !!collected?.evidence.pinned;
    const ranked = firstOrder?.scores.get(citation.key);
    const score = ranked ? { label: 'Score ' + ranked.score.toFixed(2), title: searchScoreLabel(ranked, 2) } : undefined;
    const locator = citation.indexName + ' · ' + citation.relative + ' · ' + formatLocatorLabel(citation.label)
      + (citation.sourceState === 'moved'
        ? ' · Original moved'
        : ['indexed_only', 'unchecked'].includes(citation.sourceState) ? ' · Original not verified' : '');

    const problems = (['open', 'add'] as const).flatMap(action => {
      const error = state.errors?.[action];
      return error ? [<div key={action}>
        <div class="alert" role="alert">
          <p><strong>{action === 'add' ? 'Could not add this passage.' : 'Could not open this passage.'}</strong> {error.message}</p>
          <div class="row-actions">
            {!error.refused && <button type="button" onClick={() => {
              if (action === 'add') void toggleContext(citation);
              else void openRow(citation, true);
            }}>Try again</button>}
            {!error.refused && <button type="button" onClick={() => void runSearch()}>Search again</button>}
            <button type="button" class="wk-link" onClick={() => dismissRowError(citation.key, action)}>Close</button>
          </div>
        </div>
        {error.native && <details>
          <summary>Details</summary>
          <p>{citation.indexName} · <code>{citation.relative}</code> · {indexedVersion(citation.revision)}</p>
          <pre>{JSON.stringify(error.native, null, 2)}</pre>
        </details>}
      </div>] : [];
    });

    const opened = state.open ? <>
      <div class="passage-head">
        <h3 tabIndex={-1} ref={node => { if (node) passageHeadings.current.set(citation.key, node); else passageHeadings.current.delete(citation.key); }}>Indexed passage</h3>
        <button type="button" class="wk-link" onClick={() => closeRow(citation.key)}>Close</button>
      </div>
      {citation.liveRange && citation.sourceState === 'moved' && <p class="muted">
        Working source moved to lines {citation.liveRange.start}–{citation.liveRange.end}.
      </p>}
      {state.open.truncated && <p class="muted">Only part of the cited span fits the response budget.</p>}
      <pre>{state.open.text}</pre>
      <div class="row-actions">
        {state.open.origin && <button type="button" data-help-action="pin-to-brief" onClick={() => togglePin(citation, state.open!)}>
          {pinned ? 'Unpin from brief' : 'Pin to brief'}
        </button>}
        <span class="muted">Read from the indexed version.</span>
      </div>
      <details>
        <summary>Details</summary>
        <p>{citation.indexName} · <code>{citation.relative}</code> · {indexedVersion(citation.revision)}</p>
        {state.open.native && <details>
          <summary>Raw result</summary>
          <pre>{JSON.stringify({ revision: citation.revision, result: state.open.native }, null, 2)}</pre>
        </details>}
      </details>
    </> : undefined;

    return {
      key: citation.key,
      tag: citation.relative.split('.').at(-1)?.toUpperCase() || citation.kind,
      title: citation.title,
      locator,
      excerpt: citation.excerpt || citation.text || undefined,
      score,
      added: !!collected,
      opening: state.opening,
      adding: state.adding,
      opened,
      problem: problems.length ? <>{problems}</> : undefined,
      titleRef: node => {
        if (node) titleButtons.current.set(citation.key, node);
        else titleButtons.current.delete(citation.key);
      },
      addRef: node => {
        if (node) addButtons.current.set(citation.key, node);
        else addButtons.current.delete(citation.key);
      },
      open: () => { void openRow(citation); },
      close: () => { closeRow(citation.key); },
      toggle: () => { void toggleContext(citation); },
    };
  });

  const notices: JSX.Element[] = [];
  if (result) {
    const partialText = partialCoverageLine(result.coverage, indexingSet);
    if (partialText) {
      const links = [...indexingJobs.entries()].map(([id, job]) => (
        <a key={id} href={browserPath({ space: 'service', area: 'manage', view: 'activity' }) + '#activity?job=' + encodeURIComponent(job)}
          target="_blank" rel="noopener">
          {indexingJobs.size === 1 ? 'View progress' : 'View progress (' + (result.coverage.find(row => row.indexId === id)?.name ?? 'index') + ')'}
        </a>
      ));
      notices.push(workbench.Notice(partialText, links.length ? <>{links}</> : undefined) as JSX.Element);
    }
    if (result.rest === 'cut') {
      notices.push(workbench.Notice('Results were cut short; narrow the search.') as JSX.Element);
    }
    if (moreError) {
      notices.push(<div key="more-error" class="alert" role="alert">
        <p><strong>Could not load more results.</strong> {moreError}</p>
        <div class="row-actions">
          <button type="button" onClick={() => void loadMore()}>Try again</button>
        </div>
      </div>);
    }
  }

  const noteGroups = result ? searchNoteGroups(result.notices) : undefined;
  const countsByIndex = new Map<string, number>();
  for (const citation of result?.citations ?? []) countsByIndex.set(citation.indexId, (countsByIndex.get(citation.indexId) ?? 0) + 1);

  const detailsBlock = result ? <details>
    <summary>{searchDetailsLabel({
      indexes: totalIndexes,
      searched: searchedIndexes,
      indexing: indexingSet.size,
      notes: result.notices,
    })}</summary>
    <ul class="detail-list">
      {result.coverage.map(row => {
        const count = countsByIndex.get(row.indexId) ?? 0;
        const matches = count + (count === 1 ? ' match' : ' matches');
        const detail = row.summary ?? (row.name + ' · ' + (row.state === 'complete' ? 'searched' : row.state));
        return <li key={row.kind + row.indexId}>{detail} · {matches}</li>;
      })}
      {noteGroups?.groups.map(group => <li key={group.title}>
        {group.title}: {group.files.map((file, at) => <>{at ? ', ' : ''}<code>{file}</code></>)}
      </li>)}
      {noteGroups?.other.map(note => <li key={note}>{note}</li>)}
      {result.scoring && <li>{searchScoringSummary(result.scoring)}</li>}
    </ul>
    {scoringStatus && <section aria-label="Local scoring">
      {scoringStatusLines(scoringStatus).map(line => <p key={line}>{line}</p>)}
      <p><a href={SCORING_SETTINGS_PATH} target="_blank" rel="noopener">Open Local scoring settings</a></p>
    </section>}
    {result.native.length > 0 && <details>
      <summary>Raw result</summary>
      <pre>{JSON.stringify({ search: result.native, outlines: result.titleReads ?? [], localScoring: result.scoring }, null, 2)}</pre>
    </details>}
    {exportPages.length > 0 && <WorkbenchExportControls project={props.project.id} kind="evidence" label="Export…" pages={exportPages} />}
  </details> : null;

  const orderControl = result && firstOrder?.canToggle
    ? <>
      {!ordinaryOrder && firstOrder.scores.size > 0 ? ' · Locally scored' : ''}
      {' · '}
      <button type="button" class="wk-link" data-help-action="show-order" aria-pressed={ordinaryOrder} onClick={() => setOrdinaryOrder(!ordinaryOrder)}>
        {ordinaryOrder ? 'Show scored order' : 'Show ordinary order'}
      </button>
    </>
    : null;

  const emptyMatches = result && !result.citations.length ? <div class="empty">
    <p>Nothing in {props.project.name} matches “{result.query}”.</p>
    <p class="muted">{(treeFilter ? 'passages' : kind) === 'passages'
      ? 'Try fewer words, or change Type to Code to look for an exact name.'
      : 'Try fewer words, or change Type to Passages to search by words or meaning.'}</p>
  </div> : null;

  const moreButton = result?.rest === 'more' ? <button type="button" data-help-action="load-more-results" disabled={loadingMore} onClick={() => void loadMore()}>
    {loadingMore ? 'Loading more…' : 'Load more results'}
  </button> : null;

  const failureView = failure ? (() => {
    const info = searchFailure(failure.cause);
    return workbench.Results({
      status: '',
      rows: [],
      empty: <>
        <div class="alert" role="alert">
          <p><strong>{info.title}</strong> {info.message}</p>
          {info.command && <>
            <p>Run this in a terminal, then try again. In VS Code, use Start AIRK Service.</p>
            <code class="command">{info.command}</code>
          </>}
          <div class="row-actions">
            <button type="button" class="wk-primary" onClick={() => void runSearch(failure.query, failure.kind, failure.scope)}>Try again</button>
            {info.command && <button type="button" onClick={event => {
              void copyCommand(info.command!, event).then(said => setCopied({ failure, said }));
            }}>Copy command</button>}
            {copied?.failure === failure && <span class="muted" role="status">{copied.said}</span>}
          </div>
        </div>
        <details>
          <summary>Details</summary>
          {info.code && <p>Code: <code>{info.code}</code></p>}
          {failure.result?.native.length ? <details>
            <summary>Raw result</summary>
            <pre>{JSON.stringify(failure.result.native, null, 2)}</pre>
          </details> : null}
        </details>
      </>,
    });
  })() : null;

  return <>
    {form}
    {treeBanner}
    {validation && <div class="alert" role="alert"><p>{validation}</p></div>}
    {props.aboveResults}
    {busy && !result && workbench.Results({
      status: searchStatusLine({ matches: 0, searched: 0, indexes: busyCount || readable.length || 1, busy: true }),
      rows: [],
    })}
    {!busy && failureView}
    {result && workbench.Results({
      status: searchStatusLine({
        matches: result.citations.length,
        searched: searchedIndexes,
        indexes: totalIndexes,
        rest: result.rest,
      }),
      order: orderControl,
      notices,
      details: detailsBlock,
      rows: resultRows,
      empty: emptyMatches,
      more: moreButton,
    })}
    {!busy && !result && !failure && <section class="wk-card empty">
      <p class="muted">Search for a name, a setting or a question. Results show the file and lines they come from.</p>
    </section>}
  </>;
}