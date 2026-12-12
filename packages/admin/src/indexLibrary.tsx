// SPDX-License-Identifier: Apache-2.0
// Index library (split plan §7.3 "Index library and index sets"; U6, U97, U98).
//
// Index management lives only in these pages. Every change follows the
// service's own review: a draft or preview read (a "generate" row that answers
// a session-held `review` token), the complete review shown as text, then the
// apply as a ReviewedCall carrying that token and, for destructive catalog
// operations, the target's display name typed by the user (contracts §4.3b).
// Fragment routes (`#index-library?root=|index=|set=`) only prefill; they
// never start a call that changes anything.
import { createCatalogRequests, indexDetailValue, setDetailValue, itemOf, type Item, type CatalogHeader } from './catalogRequests';
import { WorkbenchExportControls } from './WorkbenchExportControls';
import { h, type ComponentChildren, type JSX } from 'preact';
import { createNameResolver } from '../../ui/src/nameResolver';
import { browserPath } from './browserRoutes';
import { presentationComponents } from '../../ui/src/presentation';
import { useContext, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'preact/hooks';
import { bindPreparationScope, INDEX_STATUS_OPERATION, isUnknownOutcome, observeBrowserIndexStatus, onPreparationChange, preparationOf, recoverPreparedResult, receiptAcknowledges, recoveryOf, reviewedCall, reviewOf, type CallResult } from './api';
import { indexStatusView, READINESS_LABEL } from './indexStatus';
import { currentSession } from './session';
import {
  body,
  isCatalogId,
  isDigest,
  isIncarnation,
  newProjectId,
  OPS,
  type CatalogKind,
  type CatalogRequestBody,
  type Operation,
  type ScopeAtom,
  type SourceMutationSelection,
} from './operations';
import { browse, folderLabels, FolderPicker, joinPath, readableFolderPath } from './folderPicker';
import { dataLocationOf, dataRootChoice, dataRootShown } from './dataRootDefault';
import { ProgressPanel } from './progress';
import { JOB_STATE } from './activity';
import { CatalogProjectSettings, ReindexAction } from './CatalogProjectSettings';
import { PageVisible } from './pageVisibility';
import { ConcurrencyNote, useQueryConcurrency } from './concurrencyNote';
import { concurrencyNote, setSizeAfterAdd } from './scopeConcurrency';
import { Confirm, Field, Outcome, Panel, resultOf, Text, useCall, type CallState } from './render';

// ---------------------------------------------------------------------------
// Result helpers. Native results are read defensively and always also shown
// complete through Outcome; the readable summaries never replace them.

const ui = presentationComponents<JSX.Element>(h);

type Rec = Record<string, unknown>;

const rec = (value: unknown): Rec | null =>
  typeof value === 'object' && value !== null && !Array.isArray(value) ? (value as Rec) : null;
const str = (value: unknown): string | null => (typeof value === 'string' ? value : null);
const num = (value: unknown): number | null => (typeof value === 'number' && Number.isFinite(value) ? value : null);
const arr = (value: unknown): unknown[] => (Array.isArray(value) ? value : []);
const okResult = (state: CallState): Rec | null => rec(resultOf(state));
const reviewIn = (state: CallState): string | null => (state.phase === 'done' ? reviewOf(state.result) : null);
const unknownIn = (state: CallState): boolean => state.phase === 'done' && isUnknownOutcome(state.result);
const failedCode = (state: CallState): string | null =>
  state.phase === 'done' && state.result.kind === 'failed' ? state.result.envelope.error.code : null;
const text = (value: unknown): string => typeof value === 'string' && value.trim() ? value : 'Name unavailable';

function historicalReply(state: CallState) {
  if (state.phase !== 'done') return undefined;
  const { operation, result, publicInput, at } = state;
  if (result.kind === 'ok' || result.kind === 'failed') {
    const { review: _token, ...envelope } = result.envelope;
    return { operation, input: publicInput, observedAt: new Date(at).toISOString(), response: { ...result, envelope } };
  }
  return { operation, input: publicInput, observedAt: new Date(at).toISOString(), response: result };
}

/** Same rule as airk's `collection_from`: lowercase letters, digits and dashes. */
export function collectionFrom(name: string): string {
  let out = '';
  for (const character of name) {
    if (/^[A-Za-z0-9]$/.test(character)) out += character.toLowerCase();
    else if (out !== '' && !out.endsWith('-')) out += '-';
  }
  const trimmed = out.replace(/-+$/, '').slice(0, 64);
  return trimmed === '' ? 'index' : trimmed;
}

/** The last path component of a Windows or POSIX folder path. */
function folderName(path: string): string {
  const parts = path.split(/[\\/]+/).filter((part) => part.length > 0);
  const last = parts[parts.length - 1] ?? '';
  return /^[A-Za-z]:$/.test(last) ? '' : last;
}

/** `ALIAS=PATH` lines; null marks a line that is neither empty nor valid. */
function parseAdditional(value: string): ({ alias: string; path: string } | null)[] {
  return value
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter((line) => line.length > 0)
    .map((line) => {
      const at = line.indexOf('=');
      if (at <= 0 || at === line.length - 1) return null;
      return { alias: line.slice(0, at).trim(), path: line.slice(at + 1).trim() };
    });
}

/**
 * An alias for an additional root the service accepts (`roots::validate_alias`):
 * 1..32 of [a-z0-9_-], not `primary`, and not already used in the list.
 */
function aliasFor(path: string, existing: ({ alias: string; path: string } | null)[]): string {
  const stem = collectionFrom(folderName(path)).slice(0, 28).replace(/-+$/, '') || 'source';
  const base = stem === 'primary' ? 'primary-root' : stem;
  const used = new Set(existing.flatMap((entry) => (entry === null ? [] : [entry.alias])));
  let alias = base;
  for (let n = 2; used.has(alias); n += 1) alias = `${base}-${n}`;
  return alias;
}


// ---------------------------------------------------------------------------
// Catalog items (CatalogItem: adjacently tagged `{kind, value}`).





type Described = { id: string; name: string; facts: string[]; retired: boolean };

function indexName(value: Rec): string {
  const id = text(value.id);
  const root = str(rec(value.backing)?.root);
  return createNameResolver([{ kind: 'index', id, name: str(value.name) ?? undefined,
    folder: root ? folderName(root) || root : undefined }]).resolve('index', id).label;
}

function describe(item: Item): Described {
  const v = item.value;
  switch (item.kind) {
    case 'index': {
      const root = str(rec(v.backing)?.root);
      return {
        id: text(v.id), name: indexName(v), retired: v.tombstone === true,
        facts: root ? [root] : [],
      };
    }
    case 'project':
      return { id: text(v.id), name: str(v.name) ?? 'Unnamed index set', retired: false, facts: [] };
    case 'membership': {
      const scope = arr(v.scope);
      return {
        id: `${text(v.project_id)}/${text(v.index_id)}`, name: 'Member', retired: false,
        facts: scope.length ? scope.flatMap(atom => {
          const path = str(rec(atom)?.path);
          return path === null ? [] : [path || 'Entire source folder'];
        }) : ['No readable paths'],
      };
    }
    case 'source':
      return {
        id: text(v.id), name: str(v.canonical_path) ?? 'Source folder unavailable', retired: v.enabled !== true,
        facts: [`${v.owner === true ? 'Primary folder' : 'Additional folder'} · ${v.enabled === true ? 'Enabled' : 'Disabled'}`],
      };
    default:
      return { id: text(v.id), name: 'Catalog entry', retired: false, facts: [] };
  }
}

function ItemView(props: { item: Item; name?: string; status?: ComponentChildren; children?: ComponentChildren }): JSX.Element {
  const d = describe(props.item);
  return (
    <li class={d.retired ? 'item retired' : 'item'}>
      <strong><Text value={props.name ?? d.name} /></strong>
      {d.retired && props.item.kind === 'index' && <span class="fact">Retired</span>}
      {d.facts.length > 0 && <div class="facts">
        {d.facts.map((fact, i) => <span key={i} class="fact"><Text value={fact} /></span>)}
      </div>}
      {props.status ?? null}
      {props.children !== undefined && props.children !== null ? <div class="actions">{props.children}</div> : null}
    </li>
  );
}

// ---------------------------------------------------------------------------
// Index status: readiness, file count and semantic status of each index.
//
// One `indexes.status` read per index, the read `airk index status --index`
// runs. Reads go one at a time, so a page of 32 indexes never holds more than
// one of the service's 16 admin request slots. A row shows only what its own
// reply reported; a refreshed row drops its earlier numbers first.

type StatusEntry = { phase: 'pending' } | { phase: 'done'; result: CallResult; at: number };
type IndexStatuses = { entries: ReadonlyMap<string, StatusEntry>; check: (id: string) => void };

/** How long a "service starting" row waits before it is read again. */
const STARTING_RECHECK_MS = 5_000;

function useIndexStatuses(ids: readonly string[], session: unknown, reload: number, read: (id: string) => Promise<CallResult>): IndexStatuses {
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

function IndexStatusFacts(props: { id: string; name: string; project: string; statuses: IndexStatuses; onActivity(job?: string): void }): JSX.Element {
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

function CatalogList(props: {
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

// ---------------------------------------------------------------------------
// Reviewed catalog changes: preview or draft → catalog.apply → catalog.receipt.

type Staged = { request: unknown; previewDigest: string; preview: Rec | null };
type CatalogReview = { title: string; impact: string; before?: string; after?: string; folder?: string; pendingEffect?: 'source' | 'policy' };

function sourceChangeReview(operation: Rec): CatalogReview | undefined {
  const plan = rec(operation.plan);
  const configuration = rec(rec(plan?.configuration)?.configuration);
  const alias = str(configuration?.alias);
  if (!alias) return undefined;
  const before = str(rec(rec(plan?.before)?.aliases)?.[alias]);
  const after = str(rec(rec(plan?.after)?.aliases)?.[alias]);
  if (configuration?.operation === 'add_root' && after) return {
    title: 'Add a source folder', folder: readableFolderPath(after), pendingEffect: 'source', before: 'This folder is outside the index',
    after: 'Included after indexing', impact: 'AIRK can search this folder after the change and indexing finish.',
  };
  if (configuration?.operation === 'remove_root' && before) return {
    title: 'Remove a source folder', folder: readableFolderPath(before), pendingEffect: 'source', before: 'Included in this index',
    after: 'Outside the index', impact: 'Searches through this index will no longer include this folder.',
  };
  return undefined;
}

function catalogReview(staged: Staged, label: string, target?: string): CatalogReview {
  const operation = rec(rec(staged.request)?.operation);
  const named = (items: unknown) => arr(items).map(itemOf).find(item => item?.kind === 'index' || item?.kind === 'project')?.value;
  const beforeName = str(named(staged.preview?.before)?.name);
  const afterName = str(named(staged.preview?.after)?.name) ?? str(operation?.name);
  const subject = target ?? beforeName ?? afterName ?? 'the selected item';
  const source = operation?.operation === 'begin_index_source_change' ? sourceChangeReview(operation) : undefined;
  if (source) return { ...source, title: source.title + ' in ' + subject };
  switch (operation?.operation) {
    case 'rename_index':
    case 'rename_project':
      return { title: label + ' for ' + subject, before: beforeName ?? 'Current name not reported',
        after: afterName ?? 'Proposed name not reported', impact: 'The name changes. The original files stay in place.' };
    case 'create_project':
      return { title: 'Create ' + subject, before: 'No index set', after: 'Empty index set',
        impact: 'Choose the indexes this set can search after creating it.' };
    case 'delete_project':
      return { title: 'Delete ' + subject, before: 'Index set available', after: 'Index set removed',
        impact: 'Its indexes and their data stay. Searches through this set stop.' };
    case 'set_membership':
      return { title: 'Add ' + subject, before: 'Outside this index set', after: 'Included in this index set',
        impact: 'Searches through this set can include the enabled source folders listed above.' };
    case 'remove_membership':
      return { title: 'Remove ' + subject, before: 'Included in this index set', after: 'Outside this index set',
        impact: 'The index remains available outside this set.' };
    case 'retire_index':
      return { title: 'Retire ' + subject, before: 'Index available', after: 'Index retired',
        impact: 'Retirement removes the index from every index set and keeps its history. Original files stay in place.' };
    case 'change_index_policy': {
      const impact = rec(staged.preview?.source_policy_impact);
      const selector = rec(impact?.target);
      const root = str(impact?.canonical_root);
      const path = str(selector?.path);
      const folder = root === null ? undefined : readableFolderPath(path ? joinPath(root, path) : root);
      const excluding = rec(operation.change)?.operation === 'trim';
      const scope = selector?.kind === 'subtree' ? 'the folder and its contents' : 'this path';
      return { title: excluding ? 'Exclude a path from ' + subject : 'Remove an exclusion from ' + subject,
        folder, pendingEffect: 'policy', before: excluding ? 'This exclusion did not exist' : 'Excluded by this rule',
        after: excluding ? 'Excluded by this rule' : 'This exclusion is removed',
        impact: excluding ? 'AIRK will exclude ' + scope + ' from this index. Original files stay in place.'
          : 'AIRK can index ' + scope + ' if the rest of the source policy allows it.' };
    }
    default:
      return { title: label + ' for ' + subject, impact: 'Check the reviewed change before applying it.' };
  }
}

function catalogChangeResult(result: unknown, review: CatalogReview, original: boolean) {
  const value = rec(result);
  const title = (original ? 'Original request · ' : '') + review.title;
  const facts = review.folder ? [{ label: 'Path', value: review.folder }] : [];
  const fence = rec(value?.fence);
  if (value?.status === 'catalog_receipt_unprepared') {
    return { title, facts, status: 'AIRK found the review but found no recorded apply request.' };
  }
  if (fence?.state === 'pending') {
    const unknown = rec(fence.value)?.stage === 'fence_unknown';
    return { title, facts, status: unknown ? 'AIRK recorded the request but could not confirm the change. Check the original request again.'
      : 'AIRK recorded the request. The change is still pending.' };
  }
  if (!rec(value?.receipt)) {
    return { title, facts, status: 'AIRK found no receipt that confirms this change.' };
  }
  if (review.pendingEffect === 'source') {
    return { title, facts, status: 'AIRK recorded the source change. Check the original source change to confirm the folder update.' };
  }
  if (review.pendingEffect === 'policy') {
    return { title, facts, status: 'AIRK saved the source policy change. Check Source policy to see whether it has been applied.' };
  }
  return { title, facts, status: 'AIRK confirmed the catalog change.' };
}

/** A failed reviewed call: what to do next (contracts §4.3b codes). */
function ReviewHint(props: { state: CallState; confirm: string | null; onReviewAgain: () => void }): JSX.Element | null {
  const code = failedCode(props.state);
  if (code === 'admin_review_unknown') {
    return (
      <div class="actions">
        <p class="error">Review expired; run the review again.</p>
        <button type="button" onClick={props.onReviewAgain}>
          Run the review again
        </button>
      </div>
    );
  }
  if (code === 'admin_confirmation_mismatch') {
    return (
      <p class="error">
        The confirmation must equal the target's current display name exactly
        {props.confirm !== null ? (
          <>
            {' '}
            (this page read <code>{props.confirm}</code>)
          </>
        ) : null}
        . The name may have changed since this page read it: reload the details and run the review again.
      </p>
    );
  }
  return null;
}

/** Receipt expiry never offers a generating mutation as a recovery action. */
function ReceiptHint(props: { state: CallState }): JSX.Element | null {
  return failedCode(props.state) === 'admin_review_unknown'
    ? <p class="error">The receipt handle expired. Read status or Activity to inspect the original operation; do not regenerate it.</p>
    : null;
}

type RunCall = (operation: Operation, method: unknown) => Promise<CallResult>;
type HeldGenerated = { method: unknown; receiptMethod: unknown; review: string | null; unresolved: boolean; prepared?: CallResult };

type NavigationCell<T> = { value: T; listeners: Set<() => void>; subscribed: boolean; release: () => void };
let navigationSession = currentSession();
let navigationCells = new Map<string, NavigationCell<unknown>>();

/** Memory-only custody survives navigation, within this exact session object. */
function useNavigationCustody<T>(key: string, create: () => T, outstanding: (value: T) => boolean): NavigationCell<T> {
  const session = currentSession();
  if (navigationSession !== session) {
    navigationSession = session;
    navigationCells = new Map();
  }
  const entries = navigationCells;
  let cell = entries.get(key) as NavigationCell<T> | undefined;
  if (cell === undefined) {
    const created: NavigationCell<T> = { value: create(), listeners: new Set(), subscribed: false, release: () => {
      if (created.subscribed && created.listeners.size === 0 && !outstanding(created.value)
          && entries.get(key) === created) entries.delete(key);
    } };
    entries.set(key, created as NavigationCell<unknown>);
    cell = created;
  }
  const owner = cell;
  const [, render] = useState(0);
  useLayoutEffect(() => {
    const changed = (): void => render(value => value + 1);
    owner.subscribed = true;
    owner.listeners.add(changed);
    // Also observe a reply that settled between render and subscription.
    changed();
    return () => { owner.listeners.delete(changed); owner.release(); };
  }, [owner]);
  return owner;
}

function publishCustody<T>(cell: NavigationCell<T>): void {
  for (const changed of cell.listeners) changed();
  cell.release();
}

type GeneratedCustody = {
  held: HeldGenerated | null;
  sending: { method: unknown; receiptMethod: unknown } | null;
  result: CallState;
  resultInput?: unknown;
  receipt: CallState;
  receiptOwner: unknown;
  receiptInput?: unknown;
  receiptTicket: number;
};

/** The service owns keys; this surviving view owner retains their receipt handle. */
function useGeneratedReceipt(operation: Operation, receiptOperation: Operation, scope: string, run: RunCall, read: RunCall) {
  const session = currentSession();
  const cell = useNavigationCustody<GeneratedCustody>(`${operation}:${scope}`, () => ({
    held: null, sending: null, result: { phase: 'idle' }, receipt: { phase: 'idle' }, receiptOwner: null, receiptTicket: 0,
  }), value => value.sending !== null || value.held?.unresolved === true);
  const custody = cell.value;
  useLayoutEffect(() => onPreparationChange(() => {
    const original = custody.held;
    if (session !== currentSession() || !original?.prepared || !original.unresolved || isUnknownOutcome(original.prepared)) return;
    const observed = preparationOf(original.prepared);
    if (!observed || observed.state !== 'known' || observed.pending) return;
    custody.held = { ...original, unresolved: false };
    custody.receipt = { phase: 'done', operation, result: observed.result, at: Date.now() };
    custody.receiptInput = undefined;
    custody.receiptOwner = original.method;
    publishCustody(cell);
  }), [cell, session]);
  const held = custody.held;
  const generate = async (method: unknown, receiptMethod: unknown): Promise<void> => {
    if (session === null || session !== currentSession() || custody.sending !== null || custody.held?.unresolved) return;
    const submitted = { method, receiptMethod };
    bindPreparationScope(submitted.method, cell);
    custody.sending = submitted;
    custody.result = { phase: 'pending', operation };
    custody.resultInput = submitted.method;
    publishCustody(cell);
    try {
      const result = await run(operation, submitted.method);
      if (session !== currentSession()) return;
      custody.result = { phase: 'done', operation, result, at: Date.now() };
      if (isUnknownOutcome(result)) {
        custody.held = { ...submitted, review: recoveryOf(result), unresolved: true,
          ...(preparationOf(result) ? { prepared: result } : {}) };
      } else if (result.kind === 'ok') {
        custody.held = { ...submitted, review: reviewOf(result), unresolved: false };
      }
      // Known no-effect refusals, including review capacity, preserve prior custody.
    } finally {
      if (custody.sending === submitted) {
        custody.sending = null;
        if (session === currentSession()) publishCustody(cell);
      }
    }
  };
  const receipt = async (): Promise<void> => {
    if (session === null || session !== currentSession()) return;
    const original = custody.held;
    if (!original || original.review === null && !original.prepared) return;
    const ticket = ++custody.receiptTicket;
    custody.receipt = { phase: 'pending', operation: receiptOperation };
    publishCustody(cell);
    let sentOperation = receiptOperation;
    let sentInput: unknown;
    let result: CallResult;
    if (original.prepared) {
      result = await recoverPreparedResult(original.prepared, (op, request) => { sentOperation = op; sentInput = request; });
    } else {
      sentInput = reviewedCall(original.receiptMethod, original.review);
      result = await read(receiptOperation, sentInput);
    }
    if (session !== currentSession() || ticket !== custody.receiptTicket || custody.held?.method !== original.method) return;
    custody.receipt = { phase: 'done', operation: sentOperation, result, at: Date.now() };
    custody.receiptInput = sentInput;
    custody.receiptOwner = original.method;
    if (custody.held === original && (original.prepared ? !isUnknownOutcome(result)
      : receiptAcknowledges(result, operation, original.method))) {
      custody.held = { ...original, unresolved: false };
    }
    publishCustody(cell);
  };
  // With no held caption, preserve standalone receipt errors. Once an intent
  // is held, show only receipts observed for that same immutable method.
  const visibleReceipt = (held === null || custody.receiptOwner === held.method) && session === currentSession();
  return { held, visibleReceipt, result: custody.result, resultInput: custody.resultInput, receiptState: custody.receipt, receiptInput: custody.receiptInput,
    locked: custody.sending !== null || held?.unresolved === true, generate, receipt };
}

function ApplyCatalog(props: {
  token: string;
  staged: Staged;
  confirm: string | null;
  label: string;
  danger?: boolean;
  onApplied?: (result: Rec) => void;
  onReviewAgain: () => void;
  review?: CatalogReview;
  resolvedSource?: string;
}): JSX.Element {
  const review = props.review ?? catalogReview(props.staged, props.label);
  const [apply, runApply] = useCall();
  const [receipt, runReceipt] = useCall();
  const go = async (): Promise<void> => {
    const method = body.catalogApply(props.staged.request, props.staged.previewDigest);
    const result = await runApply(OPS.catalogApply, reviewedCall(method, props.token, props.confirm), { publicInput: method });
    if (result.kind === 'ok') props.onApplied?.(rec(result.envelope.result) ?? {});
  };
  const applied = apply.phase === 'done' && apply.result.kind === 'ok';
  const previous = props.resolvedSource !== undefined && props.resolvedSource === rec(okResult(apply)?.receipt)?.operation_id;
  if (previous) return <>{ui.TechnicalDetails({ filename: 'airk-source-request-history.json',
    description: 'Earlier source change responses.', value: { apply: historicalReply(apply), receipt: historicalReply(receipt) } })}</>;
  return (
    <div class="apply">
      {props.confirm !== null ? (
        <Confirm phrase={props.confirm} action={props.label} danger={props.danger ?? true} onConfirm={() => void go()} />
      ) : (
        <button type="button" disabled={apply.phase === 'pending'} onClick={() => void go()}>
          {props.label}
        </button>
      )}
      <Outcome state={apply} description={{
        title: review.title, pending: 'Submitting the reviewed change…',
        submitted: () => ({ title: review.title, status: 'Request sent. AIRK has yet to confirm the change.' }),
        accepted: () => ({ title: review.title, status: 'AIRK accepted the request. Completion is still pending.' }),
        success: result => catalogChangeResult(result, review, false),
      }} />
      <ReviewHint state={apply} confirm={props.confirm} onReviewAgain={props.onReviewAgain} />
      {applied || unknownIn(apply) ? (
        <div class="row">
          <button
            type="button"
            class="secondary"
            onClick={() => void runReceipt(OPS.catalogReceipt, reviewedCall(body.catalogReceipt(), props.token))}
          >
            Check original request
          </button>
        </div>
      ) : null}
      <Outcome state={receipt} receiptOnly description={{
        title: 'Check the original request for ' + review.title.toLowerCase(), pending: 'Checking the original request…',
        success: result => catalogChangeResult(result, review, true),
      }} />
      <ReceiptHint state={receipt} />
    </div>
  );
}

/**
 * One reviewed catalog change. `makeDraft` returns the generate-row method body
 * (catalog.preview or catalog.source_draft), or null when
 * the form is incomplete; `extract` finds the request and preview digest the
 * apply must repeat.
 */
function ReviewedChange(props: {
  reviewLabel: string;
  disabled?: boolean;
  draftOperation: Operation;
  makeDraft: () => unknown;
  extract: (result: Rec, sent: unknown) => Staged | null;
  confirm: string | null;
  applyLabel: string;
  target?: string;
  resolvedSource?: string;
  danger?: boolean;
  onApplied?: (result: Rec) => void;
}): JSX.Element {
  const [draft, runDraft] = useCall();
  const [sent, setSent] = useState<{ method: unknown; target?: string; resolvedSource?: string }>();
  const review = async (): Promise<void> => {
    const method = props.makeDraft();
    if (method === null) return;
    setSent({ method, target: props.target, resolvedSource: props.resolvedSource });
    await runDraft(props.draftOperation, method, { publicInput: method });
  };
  const token = reviewIn(draft);
  const result = okResult(draft);
  const staged = result !== null && token !== null && sent ? props.extract(result, sent.method) : null;
  const summary = staged && catalogReview(staged, props.applyLabel, sent?.target);
  const historical = staged !== null && props.resolvedSource !== undefined && props.resolvedSource !== sent?.resolvedSource;
  return (
    <div class="reviewed">
      <button type="button" class="secondary" disabled={props.disabled ?? false} onClick={() => void review()}>
        {props.reviewLabel}
      </button>
      {historical ? ui.TechnicalDetails({ filename: 'airk-source-review-history.json',
        description: 'Earlier source change review.', value: historicalReply(draft) }) :
        <Outcome state={draft} description={{
          title: 'Prepare a catalog change', pending: 'Preparing the review…',
          success: () => ({ title: summary?.title ?? props.reviewLabel, status: summary?.impact ?? '' }),
        }} />}
      {!historical && summary && (summary.folder || summary.before || summary.after) && <dl class="summary">
        {summary.folder && <><dt>Path</dt><dd>{summary.folder}</dd></>}
        {summary.before && <><dt>Current</dt><dd>{summary.before}</dd></>}
        {summary.after && <><dt>Proposed</dt><dd>{summary.after}</dd></>}
      </dl>}
      {result !== null && token === null ? (
        <p class="error">AIRK could not prepare this change. Check the selected item and review again.</p>
      ) : null}
      {result !== null && token !== null && staged === null ? (
        <p class="error">AIRK could not prepare this change. Check the selected item and review again.</p>
      ) : null}
      {staged !== null && token !== null ? (
        <ApplyCatalog
          key={token}
          token={token}
          staged={staged}
          review={summary ?? undefined}
          resolvedSource={props.resolvedSource}
          confirm={props.confirm}
          label={props.applyLabel}
          danger={props.danger ?? props.confirm !== null}
          onApplied={props.onApplied}
          onReviewAgain={() => void review()}
        />
      ) : null}
    </div>
  );
}

/** catalog.preview: the apply repeats the previewed request and its digest. */
function fromPreview(result: Rec, sent: unknown): Staged | null {
  const request = rec(rec(sent)?.catalog_preview)?.request;
  const digest = str(result.preview_digest);
  return request !== undefined && digest !== null ? { request, previewDigest: digest, preview: rec(result.preview) } : null;
}

/** catalog.source_draft: the draft's request (identity removed) and digest. */
function fromDraft(result: Rec): Staged | null {
  const draft = rec(result.draft);
  const digest = str(draft?.preview_digest);
  return draft !== null && draft.request !== undefined && digest !== null
    ? { request: draft.request, previewDigest: digest, preview: rec(draft.preview) }
    : null;
}

function previewOf(revision: number | null, operation: CatalogRequestBody['operation']): unknown {
  if (revision === null) return null;
  return body.catalogPreview({ expected_catalog_revision: revision, operation });
}

// ---------------------------------------------------------------------------
// Set up an index: index_setup_draft → full draft → index_setup_apply → receipt.

const DATA_ROOT_HINT =
  "AIRK creates a storage folder for the index. You can use the default or choose an empty folder.";

/** Readable reasons for definitive setup refusals. */
const SETUP_FAILURES: Record<string, string> = {
  index_name_conflict: 'An existing index already uses this name. Choose a different name.',
  catalog_revision_changed: 'The index library changed after review. Refresh the library and review the setup again.',
  index_setup_already_registered: 'This storage is already registered. Refresh the library to find the existing index.',
  index_setup_path_missing:
    "A folder does not exist: the folder to index, or the data root's parent folder. Check the paths, or use Browse….",
  index_setup_paths_overlap:
    "The folders overlap: the folder to index, the additional folders and the data root must not contain each other or AIRK's own service folders.",
  index_setup_storage_occupied:
    'The data root already holds files that belong to something else. Choose an empty or new folder (the default does this).',
  index_setup_path_redirected:
    'A path goes through a link or junction. Choose the real folder instead.',
  index_setup_path_not_a_folder: 'A path names a file, not a folder.',
  index_setup_alias_unavailable:
    "An additional folder's alias is already taken inside the folder to index (it holds a folder named @alias). Change the alias.",
};

function setupFailure(state: CallState): string | undefined {
  if (state.phase !== 'done' || state.result.kind !== 'failed') return undefined;
  const { code } = state.result.envelope.error;
  return SETUP_FAILURES[code];
}

function DraftSummary(props: { draft: Rec }): JSX.Element {
  const request = rec(props.draft.request);
  const registration = rec(request?.registration);
  const folder = str(registration?.root);
  const storage = str(registration?.data_root);
  const sources = arr(request?.sources).flatMap(value => {
    const source = rec(value);
    const path = str(source?.canonical_path);
    return path && source?.owner !== true ? [path] : [];
  });
  return <>
    <h3>Review {str(request?.name) ?? 'the folder'}</h3>
    <dl class="summary">
      {folder && <><dt>Folder</dt><dd>{folder}</dd></>}
      {storage && <><dt>Index storage</dt><dd>{storage}</dd></>}
      {sources.length > 0 && <><dt>Additional folders</dt><dd><ul>{sources.map(path => <li key={path}>{path}</li>)}</ul></dd></>}
      <dt>Update after file changes</dt><dd>{request?.setup_watch === true ? 'On' : 'Off'}</dd>
    </dl>
    <p>AIRK will add this folder to the index library. Your original files stay in place.</p>
  </>;
}

function ApplySetup(props: {
  token: string;
  draft: Rec;
  onRefresh: () => void;
  onActivity: (job?: string) => void;
  onIndex: (id: string) => void;
  onReviewAgain: () => void;
  onCancel: () => void;
  onChooseFolder?(): void;
}): JSX.Element {
  const [apply, runApply] = useCall();
  const [receipt, runReceipt] = useCall();
  const confirmButton = useRef<HTMLButtonElement>(null);
  useLayoutEffect(() => confirmButton.current?.focus(), []);
  const applied = okResult(apply);
  const refusal = setupFailure(apply);
  const saved = rec(okResult(receipt)?.receipt);
  const originalConfirmed = saved?.stage === 'ready' && isCatalogId('idx_', str(saved.index_id) ?? '');
  const unresolved = unknownIn(apply) && !originalConfirmed;
  const request = rec(props.draft.request);
  const submittedDraft = body.indexSetupApply(props.draft);
  const name = str(request?.name) ?? 'The folder';
  const indexId = str(applied?.index_id) ?? str(rec(applied?.receipt)?.index_id) ?? (originalConfirmed ? str(saved.index_id) : null);
  const checkOriginal = () => void runReceipt(OPS.catalogIndexSetupReceipt,
    reviewedCall(body.indexSetupReceipt(), props.token), { publicInput: { folder: rec(request?.registration)?.root } });
  const setupResult = (result: unknown, original: boolean) => {
    const stage = rec(rec(result)?.receipt)?.stage;
    const title = original ? 'Original folder request for ' + name : 'Add ' + name;
    if (stage === 'ready') return { title: original ? title : 'Folder added',
      status: name + ' was added. Follow indexing in Jobs and logs.' };
    if (stage === 'reserved' || stage === 'prepared') return {
      title: original ? title : 'Folder request accepted',
      status: stage === 'reserved' ? 'AIRK reserved a place for ' + name + '. Setup is still pending.'
        : 'AIRK prepared setup for ' + name + '. The folder registration has yet to complete.',
    };
    return { title, status: 'AIRK found no receipt that confirms that ' + name + ' was added.' };
  };
  const resultDescription = {
    title: 'Add a folder', pending: `Adding ${name}…`,
    submitted: () => ({ title: 'Folder request sent', status: `Waiting for AIRK to confirm the request for ${name}.` }),
    accepted: () => ({ title: 'Indexing request accepted', status: `AIRK accepted the request for ${name}. Follow it in Jobs and logs.` }),
    success: (result: unknown) => setupResult(result, false),
    errorTitle: (diagnostic: { code?: string }) => diagnostic.code === 'folder_not_readable' || diagnostic.code?.startsWith('index_setup_path_')
      ? 'Folder could not be read' : undefined,
    recover: (diagnostic: { code?: string }) => props.onChooseFolder && (diagnostic.code === 'folder_not_readable' || diagnostic.code?.startsWith('index_setup_path_'))
      ? { label: 'Choose another folder', run: props.onChooseFolder } : undefined,
  };
  return (
    <section class="panel apply">
      <DraftSummary draft={props.draft} />
      <div class="actions">
        <button ref={confirmButton} type="button" disabled={apply.phase === 'pending' || applied !== null || unknownIn(apply)} onClick={() =>
          void runApply(OPS.catalogIndexSetupApply, reviewedCall(submittedDraft, props.token),
            { publicInput: submittedDraft })
        }>Add folder</button>
        <button type="button" class="secondary" onClick={props.onCancel} disabled={apply.phase === 'pending' || unresolved}>
          {applied !== null || originalConfirmed ? 'Back to folder setup' : 'Cancel'}
        </button>
      </div>
      {refusal !== undefined && <p class="error" role="alert">{refusal}</p>}
      {originalConfirmed && unknownIn(apply) ? ui.TechnicalDetails({
        filename: 'airk-earlier-folder-response.json', description: 'Earlier response before the original receipt confirmed setup.',
        value: historicalReply(apply),
      }) : <>
        <Outcome state={apply} description={resultDescription} checkOriginalRequest={{ label: 'Check original request', run: checkOriginal }} />
        <ReviewHint state={apply} confirm={null} onReviewAgain={props.onReviewAgain} />
      </>}
      {(applied !== null || originalConfirmed) && <div class="actions">
        {!originalConfirmed && <button type="button" class="secondary" onClick={checkOriginal}>Check original request</button>}
        <button type="button" class="secondary" onClick={props.onRefresh}>Check index library</button>
        {indexId !== null && isCatalogId('idx_', indexId) && <button type="button" onClick={() => props.onIndex(indexId)}>View index details</button>}
        <button type="button" class="secondary" onClick={() => props.onActivity()}>Open Jobs and logs</button>
      </div>}
      <Outcome state={receipt} receiptOnly description={{
        title: 'Check the original folder request for ' + name, pending: 'Checking the folder request…',
        success: result => setupResult(result, true),
      }} />
      <ReceiptHint state={receipt} />
    </section>
  );
}

function SetupIndex(props: {
  revision: number | null;
  root: string | null;
  seq: number;
  onRefresh: () => void;
  onActivity: (job?: string) => void;
  onIndex: (id: string) => void;
}): JSX.Element {
  const [name, setName] = useState('');
  const [primary, setPrimary] = useState('');
  const [dataRoot, setDataRoot] = useState('');
  const [collection, setCollection] = useState('');
  const [additional, setAdditional] = useState('');
  const [watch, setWatch] = useState(true);
  const [nameTouched, setNameTouched] = useState(false);
  const [dataTouched, setDataTouched] = useState(false);
  // The installation's data location (M24 starting list), the default parent.
  const [dataBase, setDataBase] = useState<string | null>(null);
  const [picking, setPicking] = useState<'primary' | 'data' | 'additional' | null>(null);
  const [draft, runDraft] = useCall();
  const [models, runModels] = useCall();
  const [cancelled, setCancelled] = useState(false);
  const reviewControl = useRef<HTMLButtonElement>(null);
  useLayoutEffect(() => { if (cancelled) reviewControl.current?.focus(); }, [cancelled]);
  const refusal = setupFailure(draft);

  const applyRoot = (root: string, force: boolean): void => {
    setPrimary(root);
    const folder = folderName(root);
    if (force || !nameTouched) setName(folder);
    setCollection(collectionFrom(folder));
    if (force) {
      setNameTouched(false);
    }
  };
  useEffect(() => {
    if (props.root !== null && props.root !== '') applyRoot(props.root, true);
  }, [props.seq]);

  const extra = parseAdditional(additional);
  const extraValid = extra.every((entry) => entry !== null);
  const collectionValid = /^[A-Za-z0-9._-]{1,128}$/.test(collection) && collection !== '.' && collection !== '..';
  const [lookupError, setLookupError] = useState<string | null>(null);
  // The installation's data location, from the native starting list. A
  // failed or early lookup (before the session is ready) is retried when the
  // catalog loads, from Try again, and by Review itself.
  const lookupDataBase = async (): Promise<string | null> => {
    const starts = await browse(null, false, null);
    if (!('listing' in starts)) {
      setLookupError(starts.error);
      return null;
    }
    const found = dataLocationOf(starts.listing);
    if (found === null) {
      setLookupError('the service listed no data location');
      return null;
    }
    setLookupError(null);
    setDataBase(found);
    return found;
  };
  useEffect(() => {
    if (dataBase === null) void lookupDataBase();
  }, [props.revision, props.seq]);
  // Until the user types or picks one, the data root follows the collection.
  const shownDataRoot = dataRootShown({ typed: dataRoot, touched: dataTouched, dataBase, collection, collectionValid });
  const choice = dataRootChoice({
    typed: dataTouched ? dataRoot : '',
    dataBase,
    lookupError,
    collection,
    collectionValid,
  });
  const ready =
    props.revision !== null &&
    name.trim() !== '' &&
    primary.trim() !== '' &&
    collectionValid &&
    extraValid;
  const review = async (): Promise<void> => {
    if (!ready || props.revision === null) return;
    setCancelled(false);
    let root = 'root' in choice ? choice.root : null;
    if (root === null) {
      // The default was not known yet: look the data location up now.
      const base = await lookupDataBase();
      if (base === null) return;
      root = joinPath(base, collection);
    }
    void runDraft(
      OPS.catalogIndexSetupDraft,
      body.indexSetupDraft({
        expected_catalog_revision: props.revision,
        name: name.trim(),
        primary_root: primary.trim(),
        data_root: root,
        collection,
        additional_roots: extra.filter((entry): entry is { alias: string; path: string } => entry !== null),
        setup_watch: watch,
      }),
    );
  };
  const result = okResult(draft);
  const draftValue = rec(result?.draft);
  const token = reviewIn(draft);
  const reviewing = draftValue !== null && token !== null && !cancelled;
  return (
    <>
      <form hidden={reviewing}
        onSubmit={(event) => {
          event.preventDefault();
          void review();
        }}
      >
        <div class="row">
          <Field
            label="Folder to index"
            wide
            value={primary}
            onInput={(value) => applyRoot(value, false)}
          />
          <button type="button" class="secondary" onClick={() => setPicking('primary')}>
            Browse…
          </button>
        </div>
        <div class="row">
          <Field
            label="Name"
            value={name}
            onInput={(value) => {
              setName(value);
              setNameTouched(true);
            }}
          />
        </div>
        <div class="row">
          <Field
            label="Index storage folder"
            wide
            value={shownDataRoot}
            onInput={(value) => {
              setDataRoot(value);
              // Clearing the field returns to the default.
              setDataTouched(value.trim() !== '');
            }}
          />
          <button type="button" class="secondary" onClick={() => setPicking('data')}>
            Browse…
          </button>
        </div>
        <p class="muted">{DATA_ROOT_HINT}</p>
        {'pending' in choice ? (
          <p class="muted">
            AIRK will check the default storage folder when you review.
          </p>
        ) : null}
        {'missing' in choice && collectionValid ? (
          <p class="error">
            {choice.missing}{' '}
            <button type="button" class="secondary" onClick={() => void lookupDataBase()}>
              Try again
            </button>
          </p>
        ) : null}
        <div class="row">
          <button type="button" class="secondary" onClick={() => setPicking('additional')}>Add another source folder</button>
        </div>
        {extra.length > 0 && <ul aria-label="Additional folders">{extra.map(entry => entry && <li key={entry.alias}>
          {entry.path} <button type="button" class="secondary" onClick={() => setAdditional(current =>
            parseAdditional(current).filter(folder => folder?.alias !== entry.alias && folder !== null)
              .map(folder => `${folder!.alias}=${folder!.path}`).join('\n')
          )}>Remove</button>
        </li>)}</ul>}
        <div class="row">
          <label class="check">
            <input type="checkbox" checked={watch} onChange={(event) => setWatch(event.currentTarget.checked)} />
            Keep the index current after edits (watch sources)
          </label>
        </div>
        <p class="muted">
          {props.revision === null ? 'Check the index library before reviewing setup.' : ''}
        </p>
        <button ref={reviewControl} type="submit" disabled={!ready || draft.phase === 'pending'}>
          Review setup
        </button>
      </form>
      <details hidden={reviewing}><summary>Check local models</summary>
        <button type="button" class="secondary" onClick={() => void runModels('models.catalog', { model_catalog: {} })}>Read model catalog</button>
        <Outcome state={models} description={{
          title: 'Local models', pending: 'Checking local models…',
          success: value => {
            const document = rec(rec(value)?.document);
            const manifest = rec(rec(document?.bundled_model)?.manifest);
            return { title: 'Local model information is available',
              status: 'Open Local scoring status to review how AIRK uses scoring.',
              facts: typeof manifest?.name === 'string' ? [{ label: 'Bundled model', value: manifest.name }] : undefined };
          },
        }} />
      </details>
      {picking !== null ? (
        <FolderPicker
          title={
            picking === 'primary'
              ? 'Choose the folder to index'
              : picking === 'data'
                ? "Choose where this index's storage goes"
                : 'Choose an additional folder to index'
          }
          initial={picking === 'primary' ? primary : picking === 'data' ? shownDataRoot || (dataBase ?? '') : ''}
          allowNew={picking === 'data'}
          onClose={() => setPicking(null)}
          onPick={(chosen) => {
            if (picking === 'primary') applyRoot(chosen, false);
            else if (picking === 'data') {
              setDataRoot(chosen);
              setDataTouched(true);
            } else {
              setAdditional((current) => {
                const alias = aliasFor(chosen, parseAdditional(current));
                return `${current.trim() === '' ? '' : `${current.trimEnd()}\n`}${alias}=${chosen}`;
              });
            }
            setPicking(null);
          }}
        />
      ) : null}
      {refusal !== undefined ? <p class="error">{refusal}</p> : null}
      {!reviewing && <Outcome state={draft} description={{
        title: 'Review the folder', pending: 'Checking the folder…',
        success: () => ({ title: 'Folder reviewed', status: 'Review the folder again to make a change.' }),
      }} />}
      {result !== null && token === null ? (
        <p class="error">AIRK could not prepare this folder. Check the folder and review again.</p>
      ) : null}
      {reviewing ? (
        <ApplySetup
          key={token}
          token={token}
          draft={draftValue}
          onRefresh={props.onRefresh}
          onActivity={props.onActivity}
          onIndex={props.onIndex}
          onReviewAgain={review}
          onCancel={() => setCancelled(true)}
          onChooseFolder={() => { setCancelled(true); setPicking('primary'); }}
        />
      ) : null}
      {reviewing && ui.TechnicalDetails({ filename: 'airk-folder-review.json', value: draftValue })}
    </>
  );
}

// ---------------------------------------------------------------------------
// Index sets.

function CreateSet(props: { revision: number | null; onApplied: () => void }): JSX.Element {
  const [name, setName] = useState('');
  return (
    <>
      <div class="row">
        <Field label="Index set name" wide value={name} onInput={setName} />
      </div>
      <ReviewedChange
        reviewLabel="Review new index set"
        disabled={props.revision === null || name.trim() === ''}
        draftOperation={OPS.catalogPreview}
        makeDraft={() =>
          previewOf(props.revision, { operation: 'create_project', id: newProjectId(), name: name.trim() })
        }
        extract={fromPreview}
        confirm={null}
        applyLabel="Create index set"
        onApplied={props.onApplied}
      />
    </>
  );
}

function AddMember(props: {
  project: Rec;
  revision: number | null;
  indexes: Item[];
  /** (U108) The set's member index ids read so far, and whether every page was read. */
  members: { ids: string[]; complete: boolean } | null;
  concurrency: number | null;
  onApplied: () => void;
}): JSX.Element {
  const [indexId, setIndexId] = useState('');
  const [readIndex, setReadIndex] = useState('');
  const [sources, runSources] = useCall();
  const valid = isCatalogId('idx_', indexId);
  const page = readIndex === indexId ? rec(okResult(sources)?.page) : null;
  const index = props.indexes.find(item => item.value.id === indexId);
  const memberName = index ? indexName(index.value) : 'the selected index';
  const setName = str(props.project.name) ?? 'the selected index set';
  const sourceItems = arr(page?.items)
    .map(itemOf)
    .filter((item): item is Item => item !== null && item.kind === 'source');
  const enabledSources = sourceItems.filter(item => item.value.enabled === true && item.value.index_id === indexId);
  const scope: ScopeAtom[] = enabledSources.map(item => ({ source_root_id: text(item.value.id), kind: 'subtree', path: '' }));
  const projectId = text(props.project.id);
  const scopeRevision = num(props.project.scope_revision);
  const pageRevision = num(page?.revision);
  const truncated = page !== null && page.continuation !== null && page.continuation !== undefined;
  // (U108) Informational only: adding stays available whatever the note says.
  const after = valid && props.members !== null ? setSizeAfterAdd(props.members.ids, props.members.complete, indexId) : null;
  const note =
    after === null
      ? null
      : concurrencyNote({ indexes: after.count, atLeast: !after.exact, concurrency: props.concurrency, subject: 'set' });
  return (
    <>
      <div class="row">
        <label class="field wide">
          Index to add
          <select
            value={indexId}
            onChange={(event) => {
              setIndexId(event.currentTarget.value);
              setReadIndex('');
            }}
          >
            <option value="">Choose an index…</option>
            {props.indexes
              .filter((item) => item.kind === 'index' && item.value.tombstone !== true)
              .map((item) => (
                <option value={text(item.value.id)}>{indexName(item.value)}</option>
              ))}
          </select>
        </label>
        <button
          type="button"
          class="secondary"
          disabled={!valid}
          onClick={() => {
            setReadIndex(indexId);
            void runSources(OPS.catalogPage, body.catalogPage('sources', { indexId }, null, props.revision));
          }}
        >
          Read its sources
        </button>
      </div>
      {page && (enabledSources.length > 0 ? <>
        <p>Adding {memberName} lets {setName} search these enabled source folders and their contents, subject to their source policies.</p>
        <ul aria-label="Folders this index set can search">{enabledSources.map(item =>
          <li key={text(item.value.id)}>{typeof item.value.canonical_path === 'string'
            ? readableFolderPath(item.value.canonical_path) : 'Folder path unavailable'}</li>)}</ul>
      </> : <p>No enabled source folders were found on this page for {memberName}.</p>)}
      {readIndex === indexId && <Outcome state={sources} description={{
        title: 'Check source folders for ' + memberName, pending: 'Checking source folders…',
        success: () => ({ title: 'Source folders checked for ' + memberName, status: '' }),
      }} />}
      {truncated ? <p class="error">The index has more sources than one page; add it with airk.</p> : null}
      <ConcurrencyNote text={note} />
      <ReviewedChange
        key={indexId}
        reviewLabel="Review adding this index"
        disabled={!valid || scope.length === 0 || truncated || scopeRevision === null || pageRevision === null}
        draftOperation={OPS.catalogPreview}
        makeDraft={() =>
          scopeRevision === null
            ? null
            : previewOf(pageRevision ?? props.revision, {
                operation: 'set_membership',
                membership: { project_id: projectId, index_id: indexId, revision: 1, scope },
                expected_scope_revision: scopeRevision,
                expected_membership_revision: null,
              })
        }
        extract={fromPreview}
        confirm={null}
        applyLabel="Add to index set"
        target={memberName + ' to ' + setName}
        onApplied={props.onApplied}
      />
    </>
  );
}

function SetDetail(props: {
  id: string;
  namespace?: string | null;
  reload: number;
  revision: number | null;
  indexes: Item[];
  concurrency: number | null;
  onRevision: (revision: number, namespace?: string) => void;
  onChanged: () => void;
  onOpenIndex: (id: string) => void;
}): JSX.Element {
  const [detail, runDetail] = useCall();
  const [newName, setNewName] = useState('');
  const [members, setMembers] = useState<{ ids: string[]; complete: boolean } | null>(null);
  useEffect(() => setMembers(null), [props.id]);
  const load = (): void => void runDetail(OPS.catalogDetail, body.catalogDetail({ kind: 'project', id: props.id }, null));
  useEffect(load, [props.id, props.reload]);
  const retained = useRef<{ id: string; detail: Rec } | null>(null);
  const d = setDetailValue(props, detail, rec(okResult(detail)?.detail), retained);
  const item = itemOf(d?.item);
  const project = item !== null && item.kind === 'project' ? item.value : null;
  const revision = num(d?.revision);
  useEffect(() => {
    if (revision !== null) props.onRevision(revision, str(d?.namespace) ?? undefined);
  }, [revision, d?.namespace]);
  const name = project !== null ? text(project.name) : null;
  return (
    <Panel title={name ? `Index set · ${name}` : 'Selected index set'}>
      <div class="row">
        <button type="button" class="secondary" onClick={load}>
          Reload details
        </button>
      </div>
      {d !== null && d.item === null ? <p class="error">This index set does not exist at this revision.</p> : null}
      {item !== null ? (
        <ul class="items">
          <ItemView item={item} />
        </ul>
      ) : null}
      {project !== null && detail.phase === 'done' && detail.result.kind === 'ok'
        ? ui.TechnicalDetails({ filename: 'airk-index-set.json', description: 'Details for ' + name, value: historicalReply(detail) })
        : <Outcome state={detail} />}
      {project !== null && revision !== null ? (
        <>
          <h3>Member indexes</h3>
          <CatalogList
            kind="memberships"
            projectId={props.id}
            reload={props.reload}
            onRevision={props.onRevision}
            onItems={(items, complete) =>
              setMembers({
                ids: items.flatMap((item) => (item.kind === 'membership' ? [text(item.value.index_id)] : [])),
                complete,
              })
            }
            empty="No member indexes."
            displayName={member => {
              const index = props.indexes.find(row => row.value.id === member.value.index_id);
              return index ? indexName(index.value) : 'Index name unavailable';
            }}
            actions={(member) => {
              const index = props.indexes.find(row => row.value.id === member.value.index_id);
              const memberName = index ? indexName(index.value) : 'the selected index';
              return (
              <>
                <button type="button" class="small" onClick={() => props.onOpenIndex(text(member.value.index_id))}>
                  Open index
                </button>
                <details>
                  <summary>Remove from this set</summary>
                  <ReviewedChange
                    reviewLabel="Review removal"
                    draftOperation={OPS.catalogPreview}
                    makeDraft={() =>
                      previewOf(revision, {
                        operation: 'remove_membership',
                        project_id: props.id,
                        index_id: text(member.value.index_id),
                        expected_scope_revision: num(project.scope_revision),
                        expected_membership_revision: num(member.value.revision),
                      })
                    }
                    extract={fromPreview}
                    confirm={name}
                    applyLabel="Remove member"
                    target={memberName + ' from ' + name}
                    onApplied={props.onChanged}
                  />
                </details>
              </>);
            }}
          />
          <h3>Add an index</h3>
          <AddMember
            project={project}
            revision={revision}
            indexes={props.indexes}
            members={members}
            concurrency={props.concurrency}
            onApplied={props.onChanged}
          />
          <h3>Rename</h3>
          <div class="row">
            <Field label="New name" wide value={newName} onInput={setNewName} />
          </div>
          <ReviewedChange
            reviewLabel="Review rename"
            disabled={newName.trim() === ''}
            draftOperation={OPS.catalogPreview}
            makeDraft={() =>
              previewOf(revision, {
                operation: 'rename_project',
                id: props.id,
                expected_definition_revision: num(project.definition_revision),
                name: newName.trim(),
              })
            }
            extract={fromPreview}
            confirm={null}
            applyLabel="Rename index set"
            onApplied={props.onChanged}
          />
          <h3>Delete</h3>
          <p>Deleting an index set removes the set and its memberships. Its indexes and their data stay.</p>
          <ReviewedChange
            reviewLabel="Review deletion"
            draftOperation={OPS.catalogPreview}
            makeDraft={() =>
              previewOf(revision, {
                operation: 'delete_project',
                id: props.id,
                expected_definition_revision: num(project.definition_revision),
                expected_scope_revision: num(project.scope_revision),
                expected_defaults_revision: num(project.defaults_revision),
              })
            }
            extract={fromPreview}
            confirm={name}
            applyLabel="Delete index set"
            onApplied={props.onChanged}
          />
        </>
      ) : null}
    </Panel>
  );
}

// ---------------------------------------------------------------------------
// Make readable (U103): an index outside every index set gets a set named after
// it and a whole-source membership, through the same catalog.preview →
// catalog.apply review the Index sets panel uses. One click runs both reviewed
// changes; neither needs a typed confirmation in that panel either.

/** Index-set pages read while looking for a set with the index's name. */
const MAX_SET_PAGES = 16;

/** The refusal code of a failed call, for the step's message. */
function MakeReadable(props: { index: Rec; memberCount: number | null; sourcePaths?: readonly string[]; onChanged: () => void }): JSX.Element {
  const session = currentSession();
  const indexId = text(props.index.id);
  const name = indexName(props.index);
  const [sources, runSources] = useCall();
  const [sets, runSets] = useCall();
  const [createPreview, runCreatePreview] = useCall();
  const [createApply, runCreateApply] = useCall();
  const [setRead, runSetRead] = useCall();
  const [memberPreview, runMemberPreview] = useCall();
  const [memberApply, runMemberApply] = useCall();
  const [receipt, runReceipt] = useCall();
  const [steps, setSteps] = useState<{ message: string; folders?: string[] }[]>([]);
  const [problem, setProblem] = useState<string | null>(null);
  const [running, setRunning] = useState(false);
  const [finished, setFinished] = useState(false);
  type HeldStep = { step: 'create' | 'member'; token: string; requestDigest: string; indexId: string };
  type Tokens = { create: string | null; member: string | null };
  type ReadableCustody = { waiting: HeldStep | null; active: boolean; completed: boolean; tokens: Tokens;
    applyStep: 'create' | 'member' | null; apply: CallState; receipt: CallState; receiptTicket: number };
  const cell = useNavigationCustody<ReadableCustody>(`make-readable:${indexId}`, () => ({
    waiting: null, active: false, completed: false, tokens: { create: null, member: null },
    applyStep: null, apply: { phase: 'idle' }, receipt: { phase: 'idle' }, receiptTicket: 0,
  }), value => value.active || value.waiting !== null);
  const custody = cell.value;
  const unresolved = custody.waiting;
  const tokens = custody.tokens;
  const setTokens = (next: Tokens | ((previous: Tokens) => Tokens)): void => {
    custody.tokens = typeof next === 'function' ? next(custody.tokens) : next;
    publishCustody(cell);
  };
  const hold = (value: HeldStep | null): void => { custody.waiting = value; publishCustody(cell); };
  // Unmount stops the remaining chain; a sent apply still updates session custody.
  const ticket = useRef(0);
  useLayoutEffect(
    () => () => {
      ticket.current++;
    },
    [indexId],
  );

  const go = async (): Promise<void> => {
    if (session === null || session !== currentSession() || custody.active || custody.waiting !== null || custody.completed) return;
    custody.active = true;
    custody.applyStep = null;
    custody.apply = { phase: 'idle' };
    custody.receipt = { phase: 'idle' };
    custody.receiptTicket++;
    publishCustody(cell);
    const mine = ++ticket.current;
    const live = (): boolean => mine === ticket.current && session === currentSession();
    setRunning(true);
    setSteps([]);
    setProblem(null);
    setFinished(false);
    setTokens({ create: null, member: null });
    const note = (message: string, folders?: string[]): void => setSteps(current => [...current, { message, folders }]);
    const stop = (why: string): void => {
      if (live()) setProblem(why);
    };
    try {
      // 1. Every enabled source root of the index, whole.
      const sourceResult = await runSources(OPS.catalogPage, body.catalogPage('sources', { indexId }, null, null));
      if (!live()) return;
      const sourcePage = sourceResult.kind === 'ok' ? rec(rec(sourceResult.envelope.result)?.page) : null;
      let revision = num(sourcePage?.revision);
      if (sourcePage === null || revision === null) return stop("The index's sources could not be read.");
      if (sourcePage.continuation !== null && sourcePage.continuation !== undefined) {
        return stop('The index has more source roots than one catalog page; add it to an index set with airk.');
      }
      const enabledSources = arr(sourcePage.items)
        .map(itemOf)
        .filter((item): item is Item => item !== null && item.kind === 'source')
        .filter((item) => item.value.enabled === true && str(item.value.index_id) === indexId);
      const scope: ScopeAtom[] = enabledSources.map(item => ({ source_root_id: text(item.value.id), kind: 'subtree', path: '' }));
      if (scope.length === 0) return stop('The index has no enabled source root, so a membership would grant nothing.');
      note(`${scope.length} enabled source folder${scope.length === 1 ? '' : 's'} found.`, enabledSources.map(item => describe(item).name));

      // 2. Only an empty index set named after the index is reused: one an
      //    interrupted Make readable left behind. A set that already holds
      //    indexes (another index's own set may share the name) is never merged.
      let after: unknown = null;
      let pages = 0;
      const named: Rec[] = [];
      do {
        const setResult = await runSets(OPS.catalogPage, body.catalogPage('projects', {}, after, revision));
        if (!live()) return;
        const page = setResult.kind === 'ok' ? rec(rec(setResult.envelope.result)?.page) : null;
        if (page === null) return stop('The index sets could not be read.');
        for (const item of arr(page.items).map(itemOf)) {
          if (item !== null && item.kind === 'project' && str(item.value.name) === name) named.push(item.value);
        }
        after = page.continuation ?? null;
        pages++;
      } while (after !== null && pages < MAX_SET_PAGES);
      let found: Rec | null = null;
      for (const candidate of named) {
        const members = await runSets(
          OPS.catalogPage,
          body.catalogPage('memberships', { projectId: text(candidate.id) }, null, revision),
        );
        if (!live()) return;
        const page = members.kind === 'ok' ? rec(rec(members.envelope.result)?.page) : null;
        if (page === null) return stop('The index sets could not be read.');
        if (arr(page.items).length === 0 && (page.continuation === null || page.continuation === undefined)) {
          found = candidate;
          break;
        }
      }

      // 3. Otherwise a new set with the index's name.
      let projectId: string;
      if (found !== null) {
        projectId = text(found.id);
        note(`Using the empty index set "${name}" left by an earlier attempt.`);
      } else {
        projectId = newProjectId();
        const method = previewOf(revision, { operation: 'create_project', id: projectId, name });
        const preview = await runCreatePreview(OPS.catalogPreview, method);
        if (!live()) return;
        const token = reviewOf(preview);
        const staged = preview.kind === 'ok' ? fromPreview(rec(preview.envelope.result) ?? {}, method) : null;
        const requestDigest = preview.kind === 'ok' ? str(rec(rec(preview.envelope.result)?.preview)?.request_digest) : null;
        if (token === null || staged === null || requestDigest === null || !isDigest(requestDigest)) {
          return stop(`The review of a new index set "${name}" was refused or incomplete.`);
        }
        setTokens((current) => ({ ...current, create: token }));
        custody.applyStep = 'create';
        custody.apply = { phase: 'pending', operation: OPS.catalogApply };
        publishCustody(cell);
        const applied = await runCreateApply(
          OPS.catalogApply,
          reviewedCall(body.catalogApply(staged.request, staged.previewDigest), token, null),
        );
        if (session === currentSession()) {
          custody.apply = { phase: 'done', operation: OPS.catalogApply, result: applied, at: Date.now() };
          if (isUnknownOutcome(applied)) hold({ step: 'create', token, requestDigest, indexId });
          publishCustody(cell);
        }
        if (!live()) return;
        if (applied.kind !== 'ok') {
          return stop(`Creating the index set "${name}" did not complete.`);
        }
        note(`Created the index set "${name}".`);
      }

      // 4. The set's current scope revision.
      const detailResult = await runSetRead(
        OPS.catalogDetail,
        body.catalogDetail({ kind: 'project', id: projectId }, null),
      );
      if (!live()) return;
      const detail = detailResult.kind === 'ok' ? rec(rec(detailResult.envelope.result)?.detail) : null;
      const project = itemOf(detail?.item);
      const scopeRevision = project !== null && project.kind === 'project' ? num(project.value.scope_revision) : null;
      revision = num(detail?.revision);
      if (scopeRevision === null || revision === null) return stop('The index set could not be read back.');

      // 5. The whole-source membership (a first membership has revision 1).
      const method = previewOf(revision, {
        operation: 'set_membership',
        membership: { project_id: projectId, index_id: indexId, revision: 1, scope },
        expected_scope_revision: scopeRevision,
        expected_membership_revision: null,
      });
      const preview = await runMemberPreview(OPS.catalogPreview, method);
      if (!live()) return;
      const token = reviewOf(preview);
      const staged = preview.kind === 'ok' ? fromPreview(rec(preview.envelope.result) ?? {}, method) : null;
      const requestDigest = preview.kind === 'ok' ? str(rec(rec(preview.envelope.result)?.preview)?.request_digest) : null;
      if (token === null || staged === null || requestDigest === null || !isDigest(requestDigest)) return stop('The review of the membership was refused or incomplete.');
      setTokens((current) => ({ ...current, member: token }));
      custody.applyStep = 'member';
      custody.apply = { phase: 'pending', operation: OPS.catalogApply };
      publishCustody(cell);
      const applied = await runMemberApply(
        OPS.catalogApply,
        reviewedCall(body.catalogApply(staged.request, staged.previewDigest), token, null),
      );
      if (session === currentSession()) {
        custody.apply = { phase: 'done', operation: OPS.catalogApply, result: applied, at: Date.now() };
        if (isUnknownOutcome(applied)) hold({ step: 'member', token, requestDigest, indexId });
        if (applied.kind === 'ok') custody.completed = true;
        publishCustody(cell);
      }
      if (!live()) return;
      if (applied.kind !== 'ok') {
        return stop('Adding the index to the index set did not complete.');
      }
      note(`Added the enabled folders to "${name}". Workbench and agents can search them using this index set.`);
      setFinished(true);
      props.onChanged();
    } finally {
      custody.active = false;
      if (session === currentSession()) publishCustody(cell);
      if (live()) setRunning(false);
    }
  };

  const readReceipt = async (step: 'create' | 'member', token: string): Promise<void> => {
    if (session === null || session !== currentSession()) return;
    const original = custody.waiting;
    const mine = ticket.current;
    const receiptTicket = ++custody.receiptTicket;
    custody.receipt = { phase: 'pending', operation: OPS.catalogReceipt };
    publishCustody(cell);
    const result = await runReceipt(OPS.catalogReceipt, reviewedCall(body.catalogReceipt(), token));
    if (session !== currentSession() || receiptTicket !== custody.receiptTicket) return;
    custody.receipt = { phase: 'done', operation: OPS.catalogReceipt, result, at: Date.now() };
    publishCustody(cell);
    if (!original || custody.waiting !== original || original.step !== step || original.token !== token || result.kind !== 'ok') return;
    const native = rec(result.envelope.result);
    const acknowledgment = rec(native?.receipt);
    if (native?.status !== 'catalog_receipt' || acknowledgment?.schema !== 1
        || acknowledgment.request_digest !== original.requestDigest) return;
    hold(null);
    if (step === 'member') custody.completed = true;
    publishCustody(cell);
    if (mine !== ticket.current) return;
    if (original.indexId === indexId) {
      setProblem(null);
      setSteps(current => [...current, { message: step === 'create'
        ? 'The original index set creation is acknowledged. Choose Make readable to review the remaining membership.'
        : 'The original membership change is acknowledged by its receipt.' }]);
    }
    if (step === 'member' && original.indexId === indexId) {
      setFinished(true);
      props.onChanged();
    }
  };
  const shownCreate = custody.applyStep === 'create' ? custody.apply : createApply;
  const shownMember = custody.applyStep === 'member' ? custody.apply : memberApply;
  const shownReceipt = custody.receipt.phase === 'idle' ? receipt : custody.receipt;
  const outcomeUnknown = unknownIn(shownCreate) || unknownIn(shownMember);
  const calls: [string, CallState][] = [
    ['Sources', sources],
    ['Index sets', sets],
    ['New index set: review', createPreview],
    ['New index set: apply', shownCreate],
    ['Index set read back', setRead],
    ['Membership: review', memberPreview],
    ['Membership: apply', shownMember],
    ['Receipt', shownReceipt],
  ];
  const started = calls.some(([, state]) => state.phase !== 'idle');
  const failedStep = calls.find(([, state]) => state.phase === 'done' && state.result.kind !== 'ok');
  return (
    <div class="make-readable">
      {props.memberCount === null ? (
        <p class="muted">Reading the index sets that contain it…</p>
      ) : props.memberCount > 0 ? (
        <p class="muted">
          It belongs to {props.memberCount} index set{props.memberCount === 1 ? '' : 's'}, so it is readable.
        </p>
      ) : (
        <>
          <p>
            Add the enabled folders in this index to the <strong><Text value={name} /></strong> index set.
            Workbench and agents that select that set will be able to search these folders.
          </p>
          {props.sourcePaths && props.sourcePaths.length > 0 &&
            <ul aria-label="Enabled source folders currently listed">{props.sourcePaths.map(path => <li key={path}>{path}</li>)}</ul>}
          <button type="button" disabled={running || custody.active || unresolved !== null || finished || custody.completed} onClick={() => void go()}>
            Make readable
          </button>
        </>
      )}
      {steps.length > 0 || running ? (
        <ul class="summary-lines" role="status" aria-live="polite">
          {steps.map(({ message, folders }) => (
            <li key={message}>
              <Text value={message} />
              {folders && <ul aria-label="Enabled source folders">{folders.map((folder, i) =>
                <li key={i}><Text value={folder} /></li>)}</ul>}
            </li>
          ))}
          {running ? <li class="muted">Working…</li> : null}
        </ul>
      ) : null}
      {problem !== null ? (
        <p class="error" role="alert">
          <Text value={problem} />
          {failedStep ? ' ' + failedStep[0] + ' could not be completed. ' : ' '}
          {unresolved !== null ? 'Read the matching receipt before starting another Make readable operation.' : 'Running Make readable again reuses an index set it already created.'}
        </p>
      ) : null}
      {finished || custody.completed ? (
        <p>
          The index is readable through the index set <Text value={`"${name}"`} />.
        </p>
      ) : null}
      <ReviewHint state={shownCreate} confirm={null} onReviewAgain={() => void go()} />
      <ReviewHint state={shownMember} confirm={null} onReviewAgain={() => void go()} />
      {finished || custody.completed || outcomeUnknown ? (
        <div class="row">
          {tokens.create !== null ? (
            <button
              type="button"
              class="secondary"
              onClick={() => { if (tokens.create !== null) void readReceipt('create', tokens.create); }}
            >
              Read index set receipt
            </button>
          ) : null}
          {tokens.member !== null ? (
            <button
              type="button"
              class="secondary"
              onClick={() => { if (tokens.member !== null) void readReceipt('member', tokens.member); }}
            >
              Read membership receipt
            </button>
          ) : null}
        </div>
      ) : null}
      <ReceiptHint state={shownReceipt} />
      {started ? (
        <details class="complete">
          <summary>Technical details</summary>
          {calls
            .filter(([, state]) => state.phase !== 'idle')
            .map(([label, state]) => (
              <div key={label}>
                <h4>{label}</h4>
                <Outcome state={state} receiptOnly={label === 'Receipt'} />
              </div>
            ))}
        </details>
      ) : null}
    </div>
  );
}


// ---------------------------------------------------------------------------
// Index detail: rename, sources, retire, policy.

function SourceChange(props: { index: Rec; revision: number; sources: readonly Item[]; policy: Rec | null; resolvedSource?: string; onApplied: (result: Rec) => void }): JSX.Element {
  const [mode, setMode] = useState<'add_root' | 'remove_root' | 'trim_path' | 'unblock_path'>('add_root');
  const [alias, setAlias] = useState('');
  const [path, setPath] = useState('');
  const [rootId, setRootId] = useState('');
  const [kind, setKind] = useState<'exact' | 'subtree'>('subtree');
  const [ruleId, setRuleId] = useState('');
  const indexId = text(props.index.id);
  const roots = props.sources.filter(item => item.kind === 'source' && item.value.enabled === true);
  const exclusions = arr(props.policy?.denies).flatMap(value => {
    const item = rec(value);
    const id = str(item?.rule_id), relative = str(item?.path);
    const root = roots.find(row => row.value.id === item?.source_root_id);
    const folder = str(root?.value.canonical_path);
    return id && isCatalogId('deny_', id) && folder && relative !== null
      ? [{ id, label: relative ? `${folder} / ${relative}` : folder }] : [];
  });
  const aliases = roots.filter(item => item.value.owner !== true).flatMap(item => {
    const path = str(item.value.canonical_path);
    return path ? arr(item.value.aliases).flatMap(alias => typeof alias === 'string' ? [{ name: alias, path }] : []) : [];
  });
  let change: SourceMutationSelection | null = null;
  if (mode === 'add_root' && alias !== '' && path !== '') change = { operation: 'add_root', alias, path };
  if (mode === 'remove_root' && aliases.some(item => item.name === alias)) change = { operation: 'remove_root', alias };
  if (mode === 'trim_path' && isCatalogId('src_', rootId) && roots.some(item => item.value.id === rootId) && path !== '')
    change = { operation: 'trim_path', source_root_id: rootId, kind, path };
  if (mode === 'unblock_path' && exclusions.some(item => item.id === ruleId)) change = { operation: 'unblock_path', rule_id: ruleId };
  return (
    <>
      <div class="row">
        <label class="field">
          Change
          <select
            value={mode}
            onChange={(event) => {
              const value = event.currentTarget.value;
              if (value === 'add_root' || value === 'remove_root' || value === 'trim_path' || value === 'unblock_path')
                setMode(value);
            }}
          >
            <option value="add_root">Add a source folder</option>
            <option value="remove_root">Remove a source folder</option>
            <option value="trim_path">Exclude a path</option>
            <option value="unblock_path">Remove an exclusion</option>
          </select>
        </label>
        {mode === 'add_root' && <Field label="Folder name in this index" value={alias} onInput={setAlias} />}
        {mode === 'remove_root' && <label class="field">Source folder
          <select value={alias} onChange={event => setAlias(event.currentTarget.value)}>
            <option value="">Choose an additional folder</option>
            {aliases.map(item => <option key={item.name} value={item.name}>{item.path} · {item.name}</option>)}
          </select>
        </label>}
        {mode === 'trim_path' ? (
          <>
            <label class="field">Source folder
              <select value={rootId} onChange={event => setRootId(event.currentTarget.value)}>
                <option value="">Choose a source folder</option>
                {roots.map(item => <option key={text(item.value.id)} value={text(item.value.id)}>
                  {str(item.value.canonical_path) ?? 'Folder path unavailable'}
                </option>)}
              </select>
            </label>
            <label class="field narrow">
              Scope
              <select
                value={kind}
                onChange={(event) => setKind(event.currentTarget.value === 'exact' ? 'exact' : 'subtree')}
              >
                <option value="subtree">Folder and its contents</option>
                <option value="exact">Only this path</option>
              </select>
            </label>
          </>
        ) : null}
        {mode === 'add_root' || mode === 'trim_path' ? (
          <Field
            label={mode === 'add_root' ? 'Folder path' : 'Path inside the root'}
            wide
            value={path}
            onInput={setPath}
          />
        ) : null}
        {mode === 'unblock_path' ? (
          <label class="field">Excluded path
            <select value={ruleId} onChange={event => setRuleId(event.currentTarget.value)}>
              <option value="">{exclusions.length ? 'Choose an excluded path' : 'Check source policy for exclusions'}</option>
              {exclusions.map(item => <option key={item.id} value={item.id}>{item.label}</option>)}
            </select>
          </label>
        ) : null}
      </div>
      <ReviewedChange
        reviewLabel="Review source change"
        disabled={change === null}
        draftOperation={OPS.catalogSourceDraft}
        makeDraft={() => (change === null ? null : body.sourceDraft(props.revision, indexId, change))}
        extract={(result) => fromDraft(result)}
        confirm={indexName(props.index)}
        applyLabel="Apply source change"
        target={indexName(props.index)}
        resolvedSource={props.resolvedSource}
        onApplied={props.onApplied}
      />
    </>
  );
}

function sourceChangeObservation(value: unknown, name: string) {
  const observation = rec(value);
  if (!observation) return { title: 'Pending source change for ' + name, status: 'No pending source change was reported.' };
  const operation = rec(rec(rec(observation.begin)?.request)?.operation);
  const review = operation ? sourceChangeReview(operation) : undefined;
  const state = str(rec(observation.job)?.state);
  const phase = state ? JOB_STATE[state]?.text : undefined;
  const title = (review?.title ?? 'Source change') + ' in ' + name;
  const status = rec(observation.completion) ? 'AIRK confirmed the folder update.'
    : state === 'succeeded' ? 'The configuration job finished. The folder update has yet to be confirmed.'
    : phase ? 'Configuration job: ' + phase + '.' : 'AIRK found a source change. Its configuration status was not reported.';
  return { title, status, facts: review?.folder ? [{ label: 'Source folder', value: review.folder }] : [] };
}

function PendingSource(props: { indexId: string; name: string; original?: string; onResolved(id: string): void }): JSX.Element {
  const [pending, runPending] = useCall();
  const [observation, runObservation] = useCall();
  const [resolve, runResolve] = useCall();
  const valueOf = (state: CallState) => rec(okResult(state)?.observation ??
    (state.phase === 'done' && state.result.kind === 'failed' ? rec(state.result.envelope.error.native)?.observation : null));
  const operationOf = (value: Rec | null) => str(rec(rec(value?.begin)?.metadata)?.operation_id);
  const calls = [resolve, observation, pending];
  const finished = calls.flatMap(call => call.phase === 'done' ? [call] : []).sort((a, b) => b.at - a.at);
  const inFlight = calls.find(call => call.phase === 'pending');
  const current = inFlight ?? finished.at(0) ?? pending;
  const latest = valueOf(current);
  const begin = operationOf(latest) ?? operationOf(valueOf(pending)) ?? props.original ?? operationOf(valueOf(resolve)) ?? '';
  const valid = isIncarnation(begin);
  const completed = finished.some(call => {
    const value = valueOf(call);
    return operationOf(value) === begin && rec(value?.completion) !== null;
  });
  useLayoutEffect(() => {
    if (valid && completed) props.onResolved(begin);
  }, [begin, valid, completed]);
  const checkOriginal = () => void runObservation(OPS.catalogSourceObservation, body.sourceObservation(begin));
  const history = finished.filter(call => call !== current).map(historicalReply);
  const operation = current.phase === 'idle' ? undefined : current.operation;
  const title = operation === OPS.catalogSourceResolve ? 'Resolve the source change for ' + props.name :
    operation === OPS.catalogSourceObservation ? 'Check the original source change for ' + props.name
      : 'Check pending source changes for ' + props.name;
  return (
    <>
      <div class="row">
        <button type="button" class="secondary" disabled={inFlight !== undefined}
          onClick={() => void runPending(OPS.catalogPendingSource, body.pendingSource(props.indexId))}>
          Check for a pending source change
        </button>
        <button type="button" class="secondary" disabled={!valid || inFlight !== undefined} onClick={checkOriginal}>
          Check original source change
        </button>
        {!completed && <button type="button" disabled={!valid || inFlight !== undefined}
          onClick={() => void runResolve(OPS.catalogSourceResolve, body.sourceResolve(begin))}>Resolve</button>}
      </div>
      {current === resolve && resolve.phase === 'done' && resolve.result.kind === 'failed' && latest !== null && <p>
        Last observed for {props.name}. {sourceChangeObservation(latest, props.name).status}
      </p>}
      <Outcome state={current} description={{
        title, pending: title + '…',
        success: result => sourceChangeObservation(rec(result)?.observation, props.name),
      }} checkOriginalRequest={valid ? { label: 'Check original source change', run: checkOriginal } : undefined} />
      {history.length > 0 && ui.TechnicalDetails({ filename: 'airk-source-observation-history.json',
        description: 'Earlier observations for this source change.', value: history })}
    </>
  );
}

function RetireIndex(props: { index: Rec; revision: number; onApplied: () => void }): JSX.Element {
  const [evidence, runEvidence] = useCall();
  const indexId = text(props.index.id);
  const read = evidence.phase === 'done' && evidence.result.kind === 'ok';
  const name = indexName(props.index);
  return (
    <>
      <p>
        Retiring this index removes it from every index set and keeps its history.
      </p>
      <div class="row">
        <button
          type="button"
          class="secondary"
          onClick={() => void runEvidence(OPS.catalogRetirementEvidence, body.retirementEvidence(indexId))}
        >
          Check what will change
        </button>
      </div>
      <Outcome state={evidence} description={{
        title: 'Check retirement for ' + name, pending: 'Checking the retirement record…',
        success: result => {
          const record = rec(rec(result)?.evidence);
          const operation = rec(rec(rec(record?.retirement)?.request)?.operation);
          const retired = rec(record?.index)?.tombstone === true;
          const reason = rec(operation?.reason)?.reason;
          return {
            title: retired ? 'Retirement confirmed for ' + name : 'Retirement check for ' + name,
            status: retired ? 'AIRK retained the retirement record. This index is outside every index set.'
              : 'No prior retirement was reported for this index. Retiring it leaves the original files in place.',
            facts: retired && (reason === 'confirmed_missing_source' || reason === 'explicit')
              ? [{ label: 'Recorded reason', value: reason === 'explicit' ? 'Retirement requested' : 'Source folder was confirmed missing' }] : [],
          };
        },
      }} />
      <ReviewedChange
        reviewLabel="Review retirement"
        disabled={!read}
        draftOperation={OPS.catalogSourceDraft}
        makeDraft={() => body.sourceDraft(props.revision, indexId, { operation: 'retire_index' })}
        extract={(result) => fromDraft(result)}
        confirm={indexName(props.index)}
        applyLabel="Retire index"
        target={indexName(props.index)}
        onApplied={props.onApplied}
      />
    </>
  );
}

function policyPaths(policy: Rec, selectors: unknown[]) {
  return selectors.flatMap(value => {
    const selector = rec(value);
    const root = arr(policy.roots).map(rec).find(item => item?.id === selector?.source_root_id);
    const folder = str(root?.canonical_path);
    const relative = str(selector?.path);
    if (relative === null || (selector?.kind !== 'exact' && selector?.kind !== 'subtree')) return [];
    const path = folder ? readableFolderPath(relative ? joinPath(folder, relative) : folder) : relative || 'Source folder unavailable';
    const scope = selector.kind === 'subtree' ? 'Folder and its contents' : 'Only this path';
    return [{ path, scope }];
  });
}

function PolicyScope({ policy }: { policy: Rec }) {
  const includes = policyPaths(policy, arr(policy.positive_includes));
  const exclusions = policyPaths(policy, arr(policy.denies));
  return <section aria-label="Observed source policy">
    <h4>Included paths</h4>
    {policy.positive_includes === null ? <p>All configured source folders are eligible, subject to the exclusions below.</p>
      : includes.length > 0 ? <ul>{includes.map(({ path, scope }) => <li key={path + scope}>{path} · {scope}</li>)}</ul>
      : <p>{Array.isArray(policy.positive_includes) && policy.positive_includes.length === 0 ? 'No paths are included.' : 'Included paths were not reported.'}</p>}
    <h4>Excluded paths</h4>
    {exclusions.length > 0 ? <ul>{exclusions.map(({ path, scope }) => <li key={path + scope}>{path} · {scope}</li>)}</ul>
      : <p>{Array.isArray(policy.denies) && policy.denies.length === 0 ? 'No exclusions were reported.' : 'Excluded paths were unavailable.'}</p>}
  </section>;
}

function policyStage(job: unknown, application: unknown): string {
  const applied = rec(application);
  const state = str(rec(job)?.state);
  const phase = state && JOB_STATE[state]?.text;
  if (applied) {
    if (applied.no_index === true) return 'The policy was applied. No published index required cleanup.';
    return applied.physical_cleanup_pending === true ? 'The policy was applied. Storage cleanup is still pending.' : 'The policy was applied.';
  }
  if (state === 'succeeded') return 'The configuration job finished. Policy publication was not reported.';
  return phase ? 'Policy job: ' + phase + '.' : 'The policy application status was not reported.';
}

function PolicyPanel(props: { indexId: string; name?: string; onSnapshot?(policy: Rec | null): void }): JSX.Element {
  const [status, runStatus] = useCall();
  const [resume, runResume] = useCall();
  const [receipt, runReceipt] = useCall();
  const [dismissed, setDismissed] = useState(false);
  const [showCurrentStatus, setShowCurrentStatus] = useState(true);
  const observed = okResult(status);
  const snapshot = observed?.index_id === props.indexId ? rec(observed.snapshot) : null;
  const policy = rec(snapshot?.policy);
  useEffect(() => { props.onSnapshot?.(policy); }, [policy]);
  const operationId = str(snapshot?.operation_id) ?? '';
  const application = rec(snapshot?.application);
  const cleanupPending = application?.physical_cleanup_pending === true;
  const jobState = rec(observed?.job)?.state;
  const canResume = isIncarnation(operationId) && (snapshot?.application === null || cleanupPending) &&
    (jobState === 'failed' || jobState === 'canceled' || cleanupPending && jobState === 'succeeded');
  const latestComplete = showCurrentStatus && application?.physical_cleanup_pending === false;
  const name = props.name ?? 'the selected folder';
  const generated = useGeneratedReceipt(OPS.catalogPolicyResume, OPS.catalogPolicyResumeReceipt, props.indexId, runResume, runReceipt);
  const resumeNow = (): void => {
    if (!canResume || dismissed) return;
    setShowCurrentStatus(false);
    void generated.generate(body.policyResume(props.indexId, operationId), body.policyResumeReceipt(props.indexId, operationId));
  };
  const checkOriginal = () => void generated.receipt();
  const original = generated.held?.method;
  const retainedReceipt = generated.receiptState.phase === 'idle' ? receipt : generated.receiptState;
  const shownReceipt: CallState = generated.visibleReceipt || retainedReceipt.phase === 'pending' ? retainedReceipt : { phase: 'idle' };
  const shownResume = generated.result.phase === 'idle' ? resume : generated.result;
  const originalScope = rec(rec(original)?.catalog_policy_resume);
  const observedReceipt = okResult(shownReceipt);
  const originalReceipt = observedReceipt?.status === 'catalog_policy_resume_receipt' && observedReceipt.expired === false &&
    observedReceipt.index_id === props.indexId && observedReceipt.operation_id === originalScope?.operation_id
    ? rec(observedReceipt.receipt) : null;
  const savedJob = rec(originalReceipt?.job);
  const previous = savedJob !== null;
  const supersededResume = previous && generated.resultInput === original;
  return (
    <section aria-label="Source policy actions">
      <div class="row">
        <button
          type="button"
          class="secondary"
          onClick={() => {
            setDismissed(false);
            setShowCurrentStatus(true);
            void runStatus(OPS.catalogPolicyStatus, body.policyStatus(props.indexId));
          }}
        >
          Check source policy
        </button>
      </div>
      {policy && <PolicyScope policy={policy} />}
      {previous && !showCurrentStatus && status.phase === 'done' && status.result.kind === 'ok'
        ? ui.TechnicalDetails({ filename: 'airk-previous-source-policy-check.json', description: 'Earlier source policy check.', value: historicalReply(status) })
        : <Outcome state={status} description={{
          title: 'Check source policy for ' + name, pending: 'Checking source policy…',
          success: result => ({ title: (previous ? 'Current source policy for ' : 'Source policy for ') + name, status: snapshot
            ? policyStage(rec(result)?.job, snapshot.application) : 'No source policy change was reported.' }),
        }} />}
      {canResume && !dismissed && <p>Review resuming the saved source policy change for {name}.</p>}
      <div class="row">
        {canResume && <button
          type="button"
          disabled={dismissed || shownResume.phase === 'pending' || generated.locked}
          onClick={resumeNow}
        >
          Resume policy change
        </button>}
        <button
          type="button"
          class="secondary"
          disabled={generated.held?.review == null && !generated.held?.prepared}
          onClick={checkOriginal}
        >
          Check original request
        </button>
        {canResume && !dismissed && !generated.locked && <button type="button" class="secondary" onClick={() => setDismissed(true)}>Cancel</button>}
      </div>
      {original ? <p class="muted">Original source policy request for {name}. {generated.held?.unresolved ? 'Check this request before making another change.' : ''}</p> : null}
      {original !== undefined && ui.TechnicalDetails({ filename: 'airk-original-source-policy-request.json',
        value: { input: original, earlierResponse: supersededResume ? historicalReply(shownResume) : undefined } })}
      {!supersededResume && <Outcome state={shownResume} description={{
        title: 'Resume the source policy change for ' + name, pending: 'Requesting a policy resume…',
        submitted: () => ({ title: 'Policy resume sent for ' + name, status: 'AIRK has yet to confirm the request.' }),
        accepted: () => ({ title: 'Policy resume accepted for ' + name, status: 'Check the original request for progress.' }),
        success: result => {
          const value = rec(result);
          const job = rec(value?.job);
          return str(value?.accepted_job_id) !== null && value?.accepted_job_id === job?.id
            ? { title: 'Policy resume for ' + name, status: policyStage(job, rec(value?.snapshot)?.application) }
            : { title: 'Policy resume for ' + name, status: 'Check the original request for the recorded job status.' };
        },
      }} checkOriginalRequest={generated.held?.review != null || generated.held?.prepared
        ? { label: 'Check original request', run: checkOriginal } : undefined} />}
      <Outcome state={shownReceipt} receiptOnly description={{
        title: 'Check the original policy request for ' + name, pending: 'Checking the policy request…',
        success: result => {
          const value = rec(result);
          const report = rec(originalReceipt?.result);
          const application = typeof report?.no_index === 'boolean' && typeof report?.physical_cleanup_pending === 'boolean' ? report : null;
          return { title: 'Original policy request for ' + name, status: savedJob
            ? savedJob.state === 'failed' ? 'The resumed policy job failed.' + (latestComplete ? '' : ' Check the current source policy before trying again.')
              : policyStage(savedJob, application)
            : value?.expired === true ? 'The original record has expired. Check the current source policy before trying again.'
              : 'No saved result was found for the original request.' };

        },
      }} />
      <ReceiptHint state={shownReceipt} />
    </section>
  );
}

type IndexStatusTarget = { id: string; namespace: string; revision: number; live: boolean };

function IndexDetail(props: {
  id: string;
  namespace?: string | null;
  reload: number;
  onRevision: (revision: number, namespace?: string) => void;
  onChanged: () => void;
  startAtProgress?: boolean;
  onUseScope?(id: string): void;
  onActivity(job?: string): void;
  onStatusTarget(target: IndexStatusTarget, reload: number): void;
  statuses: IndexStatuses;
}): JSX.Element {
  const [detail, runDetail] = useCall();
  const [newName, setNewName] = useState('');
  const pageVisible = useContext(PageVisible);
  const [section, setSection] = useState<'overview' | 'sources' | 'access' | 'settings' | 'progress' | 'maintenance'>(props.startAtProgress ? 'progress' : 'overview');
  const [memberCount, setMemberCount] = useState<number | null>(null);
  const [sourceItems, setSourceItems] = useState<Item[]>([]);
  const [sourcePolicy, setSourcePolicy] = useState<Rec | null>(null);
  const [sourceChange, setSourceChange] = useState<string>();
  const [resolvedSource, setResolvedSource] = useState<string>();
  const requestedReload = useRef(props.reload);
  const load = (): void => {
    requestedReload.current = props.reload;
    void runDetail(OPS.catalogDetail, body.catalogDetail({ kind: 'index', id: props.id }, null));
  };
  useLayoutEffect(load, [props.id, props.reload]);
  useEffect(() => setMemberCount(null), [props.id]);
  // While a reload of the same index is pending, the last loaded details stay
  // shown, so the panels below (progress, running reviews) keep their state.
  const lastGood = useRef<{ id: string; detail: Rec } | null>(null);
  const loaded = rec(okResult(detail)?.detail);
  const d = indexDetailValue(props, detail, loaded, lastGood);
  const item = itemOf(d?.item);
  const index = item !== null && item.kind === 'index' ? item.value : null;
  const revision = num(d?.revision);
  useEffect(() => {
    if (revision !== null) props.onRevision(revision, str(d?.namespace) ?? undefined);
  }, [revision, d?.namespace]);
  const statusReload = requestedReload.current;
  useEffect(() => {
    // Retained details can stay visible during a reload. They do not authorize status reads.
    const namespace = str(d?.namespace);
    if (d !== null && d === loaded && namespace !== null && revision !== null) {
      props.onStatusTarget({ id: props.id, namespace, revision, live: index !== null && index.tombstone !== true }, statusReload);
    }
  }, [d, loaded, statusReload]);
  const name = index !== null ? indexName(index) : null;
  return (
    <Panel title={name ? `Selected index · ${name}` : 'Selected index'}>
      {props.onUseScope && index !== null && index.tombstone !== true && <button type="button" class="secondary"
        onClick={() => props.onUseScope?.(props.id)}>Open Workbench</button>}
      {index !== null && <div class="actions" aria-label="Index details views">
        {([['overview', 'Overview'], ['sources', 'Sources'], ['access', 'Access'], ['settings', 'Settings'],
          ['progress', 'Progress'], ['maintenance', 'Maintenance']] as const).map(([id, label]) =>
          <button type="button" class={section === id ? 'wk-primary' : 'secondary'} aria-pressed={section === id}
            disabled={index.tombstone === true && (id === 'settings' || id === 'progress' || id === 'maintenance')}
            onClick={() => setSection(id)}>{label}</button>)}
      </div>}
      <div class="row">
        <button type="button" class="secondary" onClick={load}>
          Reload details
        </button>
      </div>
      {d !== null && d.item === null ? <p class="error">This index does not exist at this revision.</p> : null}
      {item !== null && section === 'overview' ? (
        <ul class="items">
          <ItemView item={item} status={index !== null && index.tombstone !== true ? <IndexStatusFacts id={props.id} name={name ?? 'this folder'} project={text(rec(index.backing)?.binding)}
            statuses={props.statuses} onActivity={props.onActivity} /> : null} />
        </ul>
      ) : null}
      {detail.phase === 'done' && detail.result.kind === 'ok' ? ui.TechnicalDetails({
        filename: 'airk-index-details.json', value: { input: { index: props.id }, result: detail.result },
      }) : <Outcome state={detail} />}
      {index !== null && revision !== null ? (
        <>
          <section hidden={section !== 'sources'}>
            <h3>Sources</h3>
            <CatalogList
              kind="sources"
              indexId={props.id}
              reload={props.reload}
              onRevision={props.onRevision}
              onItems={setSourceItems}
              empty="No sources listed."
            />
          </section>
          <section hidden={section !== 'access'}>
            <h3>Index sets containing it</h3>
            <CatalogList
              kind="memberships"
              indexId={props.id}
              reload={props.reload}
              onRevision={props.onRevision}
              onItems={(items) => setMemberCount(items.length)}
              empty="It is not a member of any index set."
            />
          </section>
          {index.tombstone === true ? (
            <p class="muted">This index is retired; it can no longer be changed.</p>
          ) : (
            <>
              <section hidden={section !== 'overview'}>
                <h3>Make readable</h3>
                <MakeReadable index={index} memberCount={memberCount}
                  sourcePaths={sourceItems.flatMap(item => {
                    const path = str(item.value.canonical_path);
                    return item.value.enabled === true && path ? [path] : [];
                  })} onChanged={props.onChanged} />
              </section>
              <section hidden={section !== 'progress'}>
                <h3>Indexing progress</h3>
                <PageVisible.Provider value={pageVisible && section === 'progress'}>
                  <ProgressPanel binding={text(rec(index.backing)?.binding)} />
                </PageVisible.Provider>
              </section>
              <section hidden={section !== 'settings'}>
                <CatalogProjectSettings key={props.id + ':' + text(rec(index.backing)?.binding)} project={text(rec(index.backing)?.binding)} name={name ?? 'this index'} onActivity={props.onActivity} />
                <h3>Rename</h3>
                <div class="row">
                  <Field label="New name" wide value={newName} onInput={setNewName} />
                </div>
                <ReviewedChange
                  reviewLabel="Review rename"
                  disabled={newName.trim() === ''}
                  draftOperation={OPS.catalogPreview}
                  makeDraft={() =>
                    previewOf(revision, {
                      operation: 'rename_index',
                      id: props.id,
                      expected_definition_revision: num(index.definition_revision),
                      name: newName.trim(),
                    })
                  }
                  extract={fromPreview}
                  confirm={null}
                  applyLabel="Rename index"
                  onApplied={props.onChanged}
                />
              </section>
              <section hidden={section !== 'sources'}>
                <h3>Change sources</h3>
                <SourceChange index={index} revision={revision} sources={sourceItems} policy={sourcePolicy} resolvedSource={resolvedSource} onApplied={result => {
                  const id = str(rec(result.receipt)?.operation_id);
                  if (id !== null && isIncarnation(id)) setSourceChange(id);
                  props.onChanged();
                }} />
                <h4>Pending source change</h4>
                <PendingSource indexId={props.id} name={name ?? 'the selected index'} original={sourceChange} onResolved={setResolvedSource} />
                <h3>Source policy</h3>
                <PolicyPanel indexId={props.id} name={name ?? undefined} onSnapshot={setSourcePolicy} />
              </section>
              <section hidden={section !== 'maintenance'}>
                <h3>Retire</h3>
                <RetireIndex index={index} revision={revision} onApplied={props.onChanged} />
              </section>
            </>
          )}
        </>
      ) : null}
    </Panel>
  );
}

// ---------------------------------------------------------------------------
// The page.

export function IndexLibrary(props: { params: URLSearchParams; seq: number; onActivity: (job?: string) => void;
  onOpenItem?(selection?: { index?: string; set?: string }): void; onUseScope?(id: string): void; onSetupGuide?(): void;
  readIndexStatus?(id: string): Promise<CallResult> }): JSX.Element {
  const session = currentSession();
  const sessionScope = useRef({ session, generation: 0 });
  if (sessionScope.current.session !== session) sessionScope.current = { session, generation: sessionScope.current.generation + 1 };
  const [observation, setObservation] = useState<{ session: unknown; revision: number; namespace: string | null } | null>(null);
  const accepted = observation?.session === session ? observation : null;
  const revision = accepted?.revision ?? null, namespace = accepted?.namespace ?? null;
  const [reload, setReload] = useState(0);
  const [indexRows, setIndexRows] = useState<{ session: unknown; reload: number; header: CatalogHeader; items: Item[]; complete: boolean } | null>(null);
  const currentRows = indexRows?.session === session && indexRows.reload === reload && indexRows.header.namespace === namespace ? indexRows : null;
  const indexItems = currentRows?.items ?? [];
  const [openIndex, setOpenIndex] = useState<string | null>(null);
  const [detailTarget, setDetailTarget] = useState<{ session: unknown; reload: number; target: IndexStatusTarget } | null>(null);
  useLayoutEffect(() => setDetailTarget(null), [openIndex, session, reload]);
  const [progressIndex, setProgressIndex] = useState<string | null>(null);
  const [openSet, setOpenSet] = useState<string | null>(null);
  const [view, setView] = useState<'indexes' | 'create' | 'sets'>(() => props.params.has('root') ? 'create' : props.params.has('set') ? 'sets' : 'indexes');
  const concurrency = useQueryConcurrency();
  const pageVisible = useContext(PageVisible);
  // Only a current catalog page or detail may supply a status target.
  const statusIds = useMemo(() => {
    if (!pageVisible || view !== 'indexes') return [];
    const detail = detailTarget?.session === session && detailTarget.reload === reload &&
      detailTarget.target.id === openIndex && detailTarget.target.namespace === namespace ? detailTarget.target : null;
    const listed = new Set(indexItems
      .filter((item) => item.kind === 'index' && item.value.tombstone !== true)
      .map((item) => text(item.value.id)));
    const listKnowsDetail = detail !== null && currentRows !== null &&
      (currentRows.complete || currentRows.items.some(item => item.kind === 'index' && item.value.id === detail.id));
    if (detail !== null && (!listKnowsDetail || detail.revision >= currentRows.header.revision)) {
      if (detail.live) listed.add(detail.id);
      else listed.delete(detail.id);
    }
    return [...listed];
  }, [indexItems, currentRows, detailTarget, session, reload, openIndex, namespace, pageVisible, view]);
  const statuses = useIndexStatuses(statusIds, session, reload, props.readIndexStatus ?? observeBrowserIndexStatus);

  useEffect(() => {
    const index = props.params.get('index');
    const set = props.params.get('set');
    if (index !== null && isCatalogId('idx_', index)) setOpenIndex(index);
    else if (props.onOpenItem) setOpenIndex(null);
    if (set !== null && isCatalogId('prj_', set)) setOpenSet(set);
    else if (props.onOpenItem) setOpenSet(null);
    if (props.params.has('root')) setView('create');
    else if (set !== null) setView('sets');
    else if (index !== null) setView('indexes');
  }, [props.seq]);

  const openItem = (kind: 'index' | 'set', id: string | null) => {
    setProgressIndex(null);
    if (kind === 'index') setOpenIndex(id);
    else setOpenSet(id);
    props.onOpenItem?.(id === null ? undefined : { [kind]: id });
  };
  const refresh = (): void => setReload((n) => n + 1);
  // The revision of the latest catalog read; drafts and previews are reviewed against it.
  const onRevision = (next: number, named?: string): void => {
    if (session !== currentSession()) return;
    setObservation(previous => {
      if (previous === null || previous.session !== session) return { session, revision: next, namespace: named ?? null };
      if (named !== undefined && previous.namespace !== null && previous.namespace !== named) return previous;
      return { session, revision: Math.max(previous.revision, next), namespace: previous.namespace ?? named ?? null };
    });
  };

  return (
    <>
      <div class="actions" aria-label="Index library views">
        {([['indexes', 'Indexes'], ['create', 'Add a folder'], ['sets', 'Index sets']] as const).map(([id, label]) =>
          <button type="button" class={view === id ? 'wk-primary' : 'secondary'} aria-pressed={view === id} onClick={() => setView(id)}>{label}</button>)}
      </div>
      <div hidden={view !== 'indexes'}>
      <Panel title="Indexes">
        <CatalogList
          kind="indexes"
          reload={reload}
          onRevision={onRevision}
          onItems={(items, complete, header) => {
            if (header !== undefined) setIndexRows({ session, reload, header, items, complete });
          }}
          empty="Add your first folder"
          statuses={statuses}
          openIndex={id => openItem('index', id)}
          onEmptyAction={() => setView('create')}
          onSetupGuide={props.onSetupGuide}
        />
      </Panel>
      {openIndex !== null ? (
        <>
          <div class="row">
            <button type="button" class="small secondary" onClick={() => openItem('index', null)}>
              Close index details
            </button>
          </div>
          <IndexDetail key={`${sessionScope.current.generation}:${openIndex}`} id={openIndex} namespace={namespace}
            startAtProgress={openIndex === progressIndex} onUseScope={props.onUseScope} onActivity={props.onActivity} reload={reload} onRevision={onRevision} onChanged={refresh}
            onStatusTarget={(target, observedReload) => setDetailTarget({ session, reload: observedReload, target })}
            statuses={statuses} />
        </>
      ) : null}
      </div>
      <div hidden={view !== 'create'}>
      <Panel title="Add a folder">
        <SetupIndex
          revision={revision}
          root={props.params.get('root')}
          seq={props.seq}
          onRefresh={refresh}
          onActivity={props.onActivity}
          onIndex={id => { openItem('index', id); setProgressIndex(id); setView('indexes'); refresh(); }}
        />
      </Panel>
      </div>
      <div hidden={view !== 'sets'}>
      <Panel title="Index sets">
        <CatalogList
          kind="projects"
          reload={reload}
          onRevision={onRevision}
          empty="No index sets yet."
          actions={(item) => (
            <button type="button" class="small" onClick={() => openItem('set', text(item.value.id))}>
              Open
            </button>
          )}
        />
        <h3>Create an index set</h3>
        <CreateSet revision={revision} onApplied={refresh} />
      </Panel>
      {openSet !== null ? (
        <>
          <div class="row">
            <button type="button" class="small secondary" onClick={() => openItem('set', null)}>
              Close index set details
            </button>
          </div>
          <SetDetail
            key={`${sessionScope.current.generation}:${openSet}`}
            id={openSet}
            namespace={namespace}
            reload={reload}
            revision={revision}
            indexes={indexItems}
            concurrency={concurrency}
            onRevision={onRevision}
            onChanged={refresh}
            onOpenIndex={id => { setOpenIndex(id); setView('indexes'); }}
          />
        </>
      ) : null}
      </div>
    </>
  );
}
