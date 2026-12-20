// SPDX-License-Identifier: Apache-2.0
// One list of catalog rows with its filter and continuation, and the status of
// each index, read one at a time.
import { createCatalogRequests, type Item, type CatalogHeader } from './catalogRequests';
import { WorkbenchExportControls } from './WorkbenchExportControls';
import { type JSX } from 'preact';
import { managementHelpLink } from './browserRoutes';
import { useContext, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'preact/hooks';
import { TERMS } from '../../ui/src/terms';
import { call, type CallResult } from './api';
import { indexActivity, indexStatusView, READINESS_LABEL, statusNotRead, type IndexReadiness } from './indexStatus';
import { currentSession } from './session';
import { body, isDigest, OPS, type CatalogKind } from './operations';
import { readableFolderPath } from './folderPicker';
import { PageVisible } from './pageVisibility';
import { Panel, useCall, type CallState } from './render';
import { ui, describe, rec, text, type Rec } from './catalogChange';
import { FolderPath, LoadFailure, MoreDetails, StateLabel, type Tone } from './pageParts';

// ---------------------------------------------------------------------------
// Index status: readiness, file count and semantic status of each index.
//
// Each index takes two reads: `indexes.status`, which `airk index status
// --index` runs and which covers the published index, and `indexes.progress`,
// which reports its jobs and whether it is paused. Indexes go one at a time, so
// a page of 32 never holds more than two of the service's 16 admin request
// slots. A row shows only what its own replies reported; a refreshed row drops
// its earlier numbers first.

type StatusEntry = { phase: 'pending' } | { phase: 'done'; result: CallResult; progress?: CallResult; at: number };
/** A catalog index and its registration, which its jobs are recorded under. */
export type IndexTarget = { id: string; binding: string };
export const indexTarget = (value: Rec): IndexTarget => ({ id: text(value.id), binding: text(rec(value.backing)?.binding) });
export type IndexStatuses = { entries: ReadonlyMap<string, StatusEntry>; check: (id: string) => void };

/** How long a "service starting" row waits before it is read again. */
const STARTING_RECHECK_MS = 5_000;
/** How long an indexing row waits before its progress is read again. */
const INDEXING_RECHECK_MS = 10_000;
/** The same wait when one index is all there is to follow. */
const ONE_INDEX_RECHECK_MS = 3_000;
/** The pauses before a read that never reached its index is made again. After the last one its failure is shown. */
const NOT_READ_PAUSES_MS = [500, 1_000, 2_000];

export function useIndexStatuses(targets: readonly IndexTarget[], session: unknown, reload: number, read: (id: string) => Promise<CallResult>): IndexStatuses {
  const [entries, setEntries] = useState<ReadonlyMap<string, StatusEntry>>(() => new Map());
  const owner = useRef({
    epoch: 0, queued: [] as string[], busy: false, requested: new Set<string>(), eligible: new Set<string>(),
  });
  const ids = targets.map(target => target.id);
  const bindings = useRef(new Map<string, string>());
  for (const { id, binding } of targets) bindings.current.set(id, binding);
  const pageVisible = useContext(PageVisible);
  const readStatus = async (id: string, epoch: number): Promise<CallResult> => {
    let result = await read(id);
    for (const pause of NOT_READ_PAUSES_MS) {
      if (epoch !== owner.current.epoch || !statusNotRead(result)) break;
      await new Promise(resolve => window.setTimeout(resolve, pause));
      if (epoch !== owner.current.epoch) break;
      result = await read(id);
    }
    return result;
  };
  const pump = async (): Promise<void> => {
    const state = owner.current;
    if (state.busy) return;
    state.busy = true;
    const epoch = state.epoch;
    try {
      while (epoch === state.epoch) {
        const id = state.queued.shift();
        if (id === undefined) break;
        if (!state.eligible.has(id)) {
          state.requested.delete(id);
          continue;
        }
        const binding = bindings.current.get(id) ?? '';
        const work = () => isDigest(binding) ? call(OPS.indexesProgress, body.indexesProgress(binding)) : undefined;
        const [result, observed] = await Promise.all([readStatus(id, epoch), work()]);
        // A refused status can take longer than the jobs that explain it, so they are read again.
        const progress = epoch === state.epoch && (result.kind === 'failed' || statusNotRead(result)) ? await work() : observed;
        if (epoch !== state.epoch) break;
        setEntries((previous) => new Map(previous).set(id, { phase: 'done', result, progress, at: Date.now() }));
      }
    } finally {
      state.busy = false;
      if (epoch !== state.epoch && state.queued.length > 0) void pump();
    }
  };
  const enqueue = (id: string): void => {
    const state = owner.current;
    if (!state.eligible.has(id)) return;
    if (!state.queued.includes(id)) state.queued.push(id);
    void pump();
  };
  // Another session, or a reload of the library, discards every earlier reply.
  useLayoutEffect(() => {
    const state = owner.current;
    state.epoch += 1;
    state.queued = [];
    state.requested = new Set();
    setEntries(new Map());
    return () => {
      state.epoch += 1;
      state.queued = [];
    };
  }, [session, reload]);
  const key = ids.join(',');
  useLayoutEffect(() => {
    owner.current.eligible = new Set(ids);
  }, [key]);
  useEffect(() => {
    const state = owner.current;
    for (const id of ids) {
      if (state.requested.has(id)) continue;
      state.requested.add(id);
      enqueue(id);
    }
  }, [key, session, reload]);
  // Startup, memory admission and indexing finish without user action. Keep the
  // current state in view while a fresh status request checks it.
  useEffect(() => {
    if (!pageVisible) return;
    let starting = false;
    const waiting = [...entries].flatMap(([id, entry]) => {
      if (!ids.includes(id) || entry.phase !== 'done') return [];
      const view = indexStatusView(entry.result, entry.progress);
      const soon = view.readiness === 'starting' || view.readiness === 'waiting_memory';
      starting ||= view.retryable && soon;
      // Some jobs, such as a saved setting, run while indexing is paused.
      return view.retryable && (soon || view.readiness === 'indexing')
        || indexActivity(entry.result, entry.progress).work !== null ? [id] : [];
    });
    if (waiting.length === 0) return;
    const timer = window.setTimeout(() => waiting.forEach(enqueue), starting ? STARTING_RECHECK_MS : ids.length === 1 ? ONE_INDEX_RECHECK_MS : INDEXING_RECHECK_MS);
    return () => window.clearTimeout(timer);
  }, [entries, pageVisible, key]);
  const check = (id: string): void => {
    if (!owner.current.eligible.has(id)) return;
    setEntries((previous) => new Map(previous).set(id, { phase: 'pending' }));
    enqueue(id);
  };
  return { entries, check };
}

/** One word for an index, with how much it needs the reader's attention. */
const TONE: Readonly<Record<IndexReadiness, Tone>> = {
  ready: '', indexing: 'busy', starting: 'busy', waiting_memory: 'busy', paused: 'warn', attention: 'warn', failed: 'warn', unavailable: 'warn',
};

/** The state of one index, with a link only when there is something to do. */
export function IndexState({ id, statuses, retired = false, repair }: {
  id: string; statuses: IndexStatuses; retired?: boolean; repair?(): void;
}): JSX.Element {
  const entry = statuses.entries.get(id);
  const view = entry?.phase === 'done' ? indexStatusView(entry.result, entry.progress) : null;
  return <span class="index-state" data-index-id={id} data-index-status={view?.readiness ?? 'pending'}>
    {retired ? <span class="muted">Retired</span> : view === null ? <span class="muted">Checking…</span>
      : <StateLabel tone={TONE[view.readiness]}>{view.reindexRequired ? 'Rebuild required' : READINESS_LABEL[view.readiness]}</StateLabel>}
    {!retired && view?.reindexRequired && repair && <>{' '}<button type="button" class="link" onClick={repair}>View rebuild options</button></>}
    {!retired && view?.retryable && view.readiness !== 'indexing' &&
      <>{' '}<button type="button" class="link" onClick={() => statuses.check(id)}>Check again</button></>}
  </span>;
}

/** Whether a readable index accounts for the saved files. It stands beside the state, which does not say so. */
export function IndexFreshness({ id, statuses }: { id: string; statuses: IndexStatuses }): JSX.Element | null {
  const entry = statuses.entries.get(id);
  const text = entry?.phase === 'done' ? indexStatusView(entry.result, entry.progress).freshness : undefined;
  return text === undefined ? null : <span class="muted" data-field="freshness">{text}</span>;
}

/** Files in the published index, or a dash while none were reported. */
export function indexedFiles(id: string, statuses: IndexStatuses): string {
  const entry = statuses.entries.get(id);
  return entry?.phase === 'done' ? indexStatusView(entry.result, entry.progress).files?.toLocaleString('en-US') ?? '—' : '—';
}

/** Where an index keeps its original files. */
export function sourceFolder(index: Item | undefined): JSX.Element | string {
  const [folder] = index ? describe(index).facts : [];
  return folder ? <FolderPath value={readableFolderPath(folder)} /> : 'Folder unavailable';
}

// ---------------------------------------------------------------------------
// Catalog pages with continuation.

type PagesRequest = {
  kind: CatalogKind;
  indexId?: string | null;
  projectId?: string | null;
  reload: number;
  onRevision: (revision: number, namespace?: string) => void;
  /** Every row read so far; `complete` once no continuation remains. */
  onItems?: (items: Item[], complete: boolean, header?: CatalogHeader) => void;
  /** Read every page, up to `MAX_PAGES`, without waiting for Load more. */
  all?: boolean;
  /** Nothing is selected yet, so there is nothing to read. */
  skip?: boolean;
};

/** 64 pages of 32 rows. A longer list keeps its Load more button. */
const MAX_PAGES = 64;

/** One catalog list, with its rows, continuation and failure. */
export function useCatalogPages(props: PagesRequest) {
  const [state, run] = useCall();
  const [, setItems] = useState<Item[]>([]);
  const [, setCursor] = useState<unknown>(null);
  const [, setHeader] = useState<{ namespace: string; revision: number } | null>(null);
  const [, changed] = useState(0);
  const model = useRef<ReturnType<typeof createCatalogRequests> | null>(null);
  model.current ??= createCatalogRequests({ run, setItems, setCursor, setHeader, currentContext: currentSession,
    changed: () => changed(value => value + 1) });
  const requests = model.current;
  const context = requests.bind({ kind: props.kind, indexId: props.indexId ?? null, projectId: props.projectId ?? null,
    reload: props.reload, session: currentSession() });
  const { items, cursor, header, capturedPages, problem, callCurrent } = requests.view(context);
  const exportPages = useMemo(() => capturedPages.map(page => ({ request: page.input, response: page.output })), [capturedPages]);
  const visibleState: CallState = callCurrent ? state : { phase: 'idle' };
  const load = (after: unknown): Promise<void> => requests.load(after, props, context);
  useLayoutEffect(() => () => requests.dispose(), [requests]);
  useEffect(() => {
    if (!props.skip) void load(null);
  }, [context, props.skip]);
  const failed = visibleState.phase === 'done' && visibleState.result.kind !== 'ok';
  // A reply can be drawn before its page is accepted. The list has ended only with an accepted page.
  const settled = visibleState.phase === 'done' && !failed && problem === null && header !== null;
  const more = props.all === true && settled && cursor !== null && capturedPages.length < MAX_PAGES;
  useEffect(() => {
    // Between a reply and its redraw, `cursor` can still name the page that has just arrived.
    if (more && requests.view(context).cursor === cursor) void load(cursor);
  }, [more, cursor]);
  return { items, cursor, header, problem, failed, state: visibleState, exportPages, load,
    /** The last read succeeded, and no further page follows by itself. */
    settled: settled && !more,
    /** The read ended, and the list has no rows. */
    empty: items.length === 0 && cursor === null && settled };
}

/** The same list, which keeps its last complete rows while it is read again. */
export function useKeptPages(request: Omit<PagesRequest, 'all'>) {
  const pages = useCatalogPages({ ...request, all: true });
  const kept = useRef<{ items: Item[]; revision: number } | null>(null);
  if (pages.settled && pages.header) kept.current = { items: pages.items, revision: pages.header.revision };
  return { ...pages, rows: kept.current?.items ?? null, revision: kept.current?.revision ?? null };
}

/** Every index, its folder and its state. An index's name opens its page. */
export function IndexList(props: Pick<PagesRequest, 'reload' | 'onRevision' | 'onItems'> & {
  statuses: IndexStatuses; openIndex(id: string): void; onRetry(): void; onAddFolder(): void; onSetupGuide?(): void;
  /** Whether the list is in view, and not its empty state or its failure. */
  onListed(listed: boolean): void;
}): JSX.Element {
  const { items, cursor, problem, failed, empty, state, exportPages, load } = useCatalogPages({ kind: 'indexes', ...props });
  const [query, setQuery] = useState('');
  const needle = query.trim().toLowerCase();
  const shown = needle ? items.filter(item => describe(item).name.toLowerCase().includes(needle)) : items;
  const broken = problem !== null || failed;
  const listed = !empty && !(broken && items.length === 0);
  useEffect(() => props.onListed(listed), [listed]);
  if (broken && items.length === 0) return <LoadFailure what="indexes" state={state} problem={problem} retry={props.onRetry} />;
  if (empty) return <section class="airk-empty-state">
    <h3>Add your first folder</h3>
    <p>AIRK indexes the folder so you can search it. Your original files stay in place.</p>
    <div class="actions">
      <button type="button" onClick={props.onAddFolder}>{TERMS.addFolder}</button>
      {props.onSetupGuide ? <button type="button" class="link" onClick={props.onSetupGuide}>Open the setup guide</button>
        : <a href={managementHelpLink('workbench-manage-indexes', { installed: true })}>Open the setup guide</a>}
    </div>
  </section>;
  return <Panel title="Indexes">
    {items.length === 0 ? <p role="status">Loading indexes…</p> : <>
      <div class="actions filter-row">
        <label>Filter <input type="search" value={query} onInput={event => setQuery(event.currentTarget.value)} /></label>
        <span class="muted">{needle ? shown.length + ' of ' : ''}{items.length} {cursor !== null ? 'loaded' : items.length === 1 ? 'index' : 'indexes'}</span>
        {cursor !== null && <button type="button" class="secondary" disabled={state.phase === 'pending'} onClick={() => void load(cursor)}>Load more</button>}
      </div>
      {broken && <p class="error" role="alert">{problem ?? 'AIRK could not read more of the index list.'}</p>}
      {shown.length > 0 ? ui.CompactTable({ label: 'Indexes', rows: shown, key: item => describe(item).id, columns: [
        { label: 'Index', cell: item => <button type="button" class="link" onClick={() => props.openIndex(describe(item).id)}>{describe(item).name}</button> },
        { label: 'Source folder', cell: sourceFolder },
        { label: 'Status', cell: item => <><IndexState id={describe(item).id} statuses={props.statuses} retired={describe(item).retired}
          repair={() => props.openIndex(describe(item).id)} />{!describe(item).retired && <>{' '}<IndexFreshness id={describe(item).id} statuses={props.statuses} /></>}</> },
        { label: 'Indexed files', cell: item => indexedFiles(describe(item).id, props.statuses) },
      ] }) : ui.EmptyState({ title: 'No index has a name like that',
        description: cursor !== null ? 'Load more indexes to check the rest.' : undefined, action: { label: 'Clear filter', run: () => setQuery('') } })}
    </>}
    {exportPages.length > 0 && <MoreDetails filename="airk-index-list.json" value={{ pages: exportPages }}>
      <WorkbenchExportControls kind="catalog" pages={exportPages} filter={query} />
    </MoreDetails>}
  </Panel>;
}
