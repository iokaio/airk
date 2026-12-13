// SPDX-License-Identifier: Apache-2.0
// One list of catalog rows with its filter and continuation, and the status of
// each index, read one at a time.
import { createCatalogRequests, type Item, type CatalogHeader } from './catalogRequests';
import { WorkbenchExportControls } from './WorkbenchExportControls';
import { type ComponentChildren, type JSX } from 'preact';
import { browserPath } from './browserRoutes';
import { useContext, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'preact/hooks';
import { INDEX_STATUS_OPERATION, type CallResult } from './api';
import { indexStatusView, READINESS_LABEL } from './indexStatus';
import { currentSession } from './session';
import { type CatalogKind } from './operations';
import { folderLabels, readableFolderPath } from './folderPicker';
import { ReindexAction } from './CatalogProjectSettings';
import { PageVisible } from './pageVisibility';
import { Text, useCall, type CallState } from './render';
import { ui, describe, ItemView } from './catalogChange';

// ---------------------------------------------------------------------------
// Index status: readiness, file count and semantic status of each index.
//
// One `indexes.status` read per index, the read `airk index status --index`
// runs. Reads go one at a time, so a page of 32 indexes never holds more than
// one of the service's 16 admin request slots. A row shows only what its own
// reply reported; a refreshed row drops its earlier numbers first.

type StatusEntry = { phase: 'pending' } | { phase: 'done'; result: CallResult; at: number };
export type IndexStatuses = { entries: ReadonlyMap<string, StatusEntry>; check: (id: string) => void };

/** How long a "service starting" row waits before it is read again. */
const STARTING_RECHECK_MS = 5_000;

export function useIndexStatuses(ids: readonly string[], session: unknown, reload: number, read: (id: string) => Promise<CallResult>): IndexStatuses {
  const [entries, setEntries] = useState<ReadonlyMap<string, StatusEntry>>(() => new Map());
  const owner = useRef({
    epoch: 0, queued: [] as string[], busy: false, requested: new Set<string>(), eligible: new Set<string>(),
  });
  const pageVisible = useContext(PageVisible);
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
        const result = await read(id);
        if (epoch !== state.epoch) break;
        setEntries((previous) => new Map(previous).set(id, { phase: 'done', result, at: Date.now() }));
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
  // Startup and memory admission can resolve without user action. Keep the
  // current progress label while a fresh status request checks for readiness.
  useEffect(() => {
    if (!pageVisible) return;
    const waiting = [...entries].flatMap(([id, entry]) => {
      if (!ids.includes(id) || entry.phase !== 'done') return [];
      const view = indexStatusView(entry.result);
      return view.retryable && (view.readiness === 'starting' || view.readiness === 'waiting_memory') ? [id] : [];
    });
    if (waiting.length === 0) return;
    const timer = window.setTimeout(() => waiting.forEach(enqueue), STARTING_RECHECK_MS);
    return () => window.clearTimeout(timer);
  }, [entries, pageVisible, key]);
  const check = (id: string): void => {
    if (!owner.current.eligible.has(id)) return;
    setEntries((previous) => new Map(previous).set(id, { phase: 'pending' }));
    enqueue(id);
  };
  return { entries, check };
}

export function IndexStatusFacts(props: { id: string; name: string; project: string; statuses: IndexStatuses; onActivity(job?: string): void }): JSX.Element {
  const entry = props.statuses.entries.get(props.id);
  if (entry === undefined || entry.phase === 'pending') {
    return (
      <div class="index-status" data-index-id={props.id} data-index-status="pending">
        <div class="facts" role="status">
          <span class="fact" data-field="readiness">Reading status…</span>
        </div>
      </div>
    );
  }
  const view = indexStatusView(entry.result);
  const observed = view.readiness !== 'starting' && view.readiness !== 'unavailable';
  return (
    <div class="index-status" data-index-id={props.id} data-index-status={view.readiness}>
      <div class="facts" role="status">
        <span class="fact wk-badge" data-field="readiness">{READINESS_LABEL[view.readiness]}</span>
        {view.files !== null ? (
          <span class="fact" data-field="files" data-value={String(view.files)}>
            Files: {view.files.toLocaleString('en-US')}
          </span>
        ) : observed ? (
          <span class="fact" data-field="files" data-value="">Files: not reported</span>
        ) : null}
        {view.semantic !== null ? (
          <span class="fact" data-field="semantic" data-value={view.semanticState ?? ''}>
            Semantic: <Text value={view.semantic} />
          </span>
        ) : null}
        {view.reason !== null ? (
          <p class="fact" data-field="reason">
            <Text value={view.reindexRequired ? `Rebuild ${props.name} to search it again.` : view.reason} />
          </p>
        ) : null}
      </div>
      <div class="row">
        {view.reindexRequired && <ReindexAction project={props.project} name={props.name} onActivity={props.onActivity} />}
        <button type="button" class="small secondary" onClick={() => props.statuses.check(props.id)}>
          Check status
        </button>
      </div>
      {ui.TechnicalDetails({ filename: 'airk-index-status.json', value: {
        operation: INDEX_STATUS_OPERATION, input: { index_id: props.id }, result: entry.result, observedAt: entry.at,
      } })}
    </div>
  );
}

// ---------------------------------------------------------------------------
// Catalog pages with continuation.

type IndexRow = { id: string; label: string; folder?: string; retired: boolean; status: ReturnType<typeof indexStatusView> | null };
function IndexTable({ items, statuses, open }: {
  items: readonly Item[]; statuses: IndexStatuses; open?(id: string): void;
}): JSX.Element {
  const rows: IndexRow[] = items.map(item => {
    const { id, name, facts, retired } = describe(item);
    const entry = statuses.entries.get(id);
    return { id, label: name, folder: facts[0] && readableFolderPath(facts[0]), retired,
      status: entry?.phase === 'done' ? indexStatusView(entry.result) : null };
  });
  const folders = folderLabels(rows.flatMap(row => row.folder ? [row.folder] : []));
  return ui.CompactTable({
    label: 'Index library', rows, key: row => row.id,
    columns: [
      { label: 'Index', cell: row => <button type="button" class="link" onClick={() => open?.(row.id)}>{row.label}</button> },
      { label: 'Source folder', cell: row => row.folder ? <details class="airk-source-path">
        <summary aria-label={'Show source folder for ' + row.label}>{folders.get(row.folder)}</summary>
        <p>{row.folder}</p>
      </details> : 'Folder unavailable' },
      { label: 'Status', cell: row => <span data-index-id={row.id} data-index-status={row.status?.readiness ?? 'pending'}>
        {row.retired ? 'Retired' : row.status?.reindexRequired ? 'Rebuild required' : row.status ? READINESS_LABEL[row.status.readiness] : 'Checking…'}
      </span> },
      { label: 'Indexed files', cell: row => row.status?.files?.toLocaleString() ?? '—' },
      { label: 'Action', cell: row => row.status?.retryable && row.status.readiness === 'starting'
        ? <button type="button" class="link" onClick={() => statuses.check(row.id)}>Check again</button>
        : <button type="button" class="link" onClick={() => open?.(row.id)}>{row.status?.reindexRequired ? 'View rebuild options' : 'Open details'}</button> },
    ],
  });
}

export function CatalogList(props: {
  kind: CatalogKind;
  indexId?: string | null;
  projectId?: string | null;
  reload: number;
  onRevision: (revision: number, namespace?: string) => void;
  /** Every row read so far; `complete` once no continuation remains. */
  onItems?: (items: Item[], complete: boolean, header?: CatalogHeader) => void;
  actions?: (item: Item) => ComponentChildren;
  displayName?(item: Item): string | undefined;
  statuses?: IndexStatuses;
  openIndex?(id: string): void;
  onEmptyAction?(): void;
  onSetupGuide?(): void;
  empty: string;
}): JSX.Element {
  const [state, run] = useCall();
  const [, setItems] = useState<Item[]>([]);
  const [, setCursor] = useState<unknown>(null);
  const [, setHeader] = useState<{ namespace: string; revision: number } | null>(null);
  const [, changed] = useState(0);
  const filter = { indexId: props.indexId ?? null, projectId: props.projectId ?? null };
  const model = useRef<ReturnType<typeof createCatalogRequests> | null>(null);
  model.current ??= createCatalogRequests({ run, setItems, setCursor, setHeader, currentContext: currentSession,
    changed: () => changed(value => value + 1) });
  const catalogRequests = model.current;
  const context = catalogRequests.bind({ kind: props.kind, ...filter, reload: props.reload, session: currentSession() });
  const { items, cursor, capturedPages, problem, callCurrent } = catalogRequests.view(context);
  const exportPages = useMemo(() => capturedPages.map(page => ({ request: page.input, response: page.output })), [capturedPages]);
  const [query, setQuery] = useState('');
  const searchable = props.kind === 'indexes' || props.kind === 'projects';
  const needle = query.trim().toLowerCase();
  const shown = !searchable || !needle ? items : items.filter(item => {
    const { name } = describe(item);
    return name.toLowerCase().includes(needle);
  });
  const visibleState: CallState = callCurrent ? state : { phase: 'idle' };
  const load = (after: unknown): Promise<void> => catalogRequests.load(after, props, context);
  useLayoutEffect(() => () => catalogRequests.dispose(), [catalogRequests]);
  useEffect(() => {
    void load(null);
  }, [context]);
  const failed = visibleState.phase === 'done' && visibleState.result.kind !== 'ok';
  const empty = items.length === 0 && cursor === null && visibleState.phase === 'done' && !failed && problem === null;
  return (
    <div class="catalog-list">
      {searchable && items.length > 0 && <label class="row">Filter loaded {props.kind === 'indexes' ? 'indexes' : 'index sets'}
        <input type="search" value={query} onInput={event => setQuery(event.currentTarget.value)} />
      </label>}
      <div class="row">
        <button type="button" class="secondary" onClick={() => void load(null)}>
          Reload
        </button>
        {cursor !== null && <button type="button" class="secondary" onClick={() => void load(cursor)}>Load more</button>}
        {items.length > 0 && <span class="muted">
          {shown.length} shown{needle && searchable ? ` of ${items.length} loaded` : ''}{cursor !== null ? ', more available' : ''}
        </span>}
      </div>
      {problem !== null ? <p class="error" role="alert"><Text value={problem} /></p> : null}
      {visibleState.phase === 'pending' && ui.LoadingState({ message: props.kind === 'indexes' ? 'Checking your indexes…' : 'Checking the catalog…' })}
      {empty && <>
        {ui.EmptyState({
          title: props.empty,
          description: props.onEmptyAction ? 'AIRK indexes the folder so you can search it. Your original files stay in place.' : undefined,
          action: props.onEmptyAction ? { label: 'Add a folder', run: props.onEmptyAction } : undefined,
        })}
        {props.onEmptyAction && (props.onSetupGuide
          ? <button type="button" class="link" onClick={props.onSetupGuide}>Open the setup guide</button>
          : <a href={currentSession()?.kind === 'browser' ? browserPath({ space: 'service', area: 'manage', view: 'help' }) : '#help?guide=workbench-manage-indexes'}>Open the setup guide</a>)}
      </>}
      {props.kind === 'indexes' && props.statuses ? shown.length > 0 && <IndexTable items={shown} statuses={props.statuses} open={props.openIndex} />
        : <ul class="items">{shown.map(item => <ItemView key={`${item.kind}:${describe(item).id}`} item={item} name={props.displayName?.(item)}>{props.actions?.(item)}</ItemView>)}</ul>}
      {needle && searchable && items.length > 0 && shown.length === 0 && ui.EmptyState({
        title: 'No matching entries',
        description: cursor !== null ? 'Load more entries to check the rest of the catalog.' : undefined,
        action: { label: 'Clear filter', run: () => setQuery('') },
      })}
      {failed && <p role="alert">{props.kind === 'indexes' ? 'AIRK could not read the index list.' : 'AIRK could not read this catalog page.'}</p>}
      {visibleState.phase === 'done' && ui.TechnicalDetails({ filename: 'airk-catalog-page.json', value: { pages: exportPages, last: visibleState } })}
      {items.length > 0 && exportPages.length > 0 && <WorkbenchExportControls kind="catalog" pages={exportPages} filter={query} />}
    </div>
  );
}
