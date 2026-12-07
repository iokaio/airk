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
import type { ComponentChildren, JSX } from 'preact';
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
import { browse, FolderPicker, joinPath } from './folderPicker';
import { dataLocationOf, dataRootChoice, dataRootShown } from './dataRootDefault';
import { ProgressPanel } from './progress';
import { CatalogProjectSettings, SetupModelCatalog } from './CatalogProjectSettings';
import { CatalogObservation, useCatalogCall, useObservedInput } from './CatalogObservation';
import { PageVisible } from './pageVisibility';
import { ConcurrencyNote, useQueryConcurrency } from './concurrencyNote';
import { concurrencyNote, setSizeAfterAdd } from './scopeConcurrency';
import { Confirm, Field, Outcome, Panel, resultOf, Text, useCall, type CallState } from './render';

// ---------------------------------------------------------------------------
// Result helpers. Native results are read defensively and always also shown
// complete through Outcome; the readable summaries never replace them.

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
const short = (id: string): string => id.slice(0, 12);
const text = (value: unknown): string => (typeof value === 'string' ? value : JSON.stringify(value) ?? 'undefined');

/** Finds the first string field named `key` anywhere in a value. */
function findString(value: unknown, key: string, test: (v: string) => boolean): string | null {
  if (Array.isArray(value)) {
    for (const item of value) {
      const found = findString(item, key, test);
      if (found !== null) return found;
    }
  } else if (typeof value === 'object' && value !== null) {
    for (const [name, item] of Object.entries(value)) {
      if (name === key && typeof item === 'string' && test(item)) return item;
      const found = findString(item, key, test);
      if (found !== null) return found;
    }
  }
  return null;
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

/** A non-negative safe integer from decimal text. */
function parseCount(value: string): number | null {
  if (!/^\d+$/.test(value)) return null;
  const n = Number(value);
  return Number.isSafeInteger(n) ? n : null;
}

function parseJsonArray(value: string): unknown[] | null {
  try {
    const parsed: unknown = JSON.parse(value);
    return Array.isArray(parsed) ? parsed : null;
  } catch {
    return null;
  }
}

// ---------------------------------------------------------------------------
// Catalog items (CatalogItem: adjacently tagged `{kind, value}`).





type Described = { id: string; name: string; facts: string[]; retired: boolean };

function atomText(atom: unknown): string {
  const a = rec(atom);
  if (a === null) return text(atom);
  const path = str(a.path) ?? '';
  return `${text(a.source_root_id)} ${text(a.kind)} ${path === '' ? '(whole root)' : path}`;
}

function describe(item: Item): Described {
  const v = item.value;
  switch (item.kind) {
    case 'index': {
      const backing = rec(v.backing);
      return {
        id: text(v.id),
        name: text(v.name),
        retired: v.tombstone === true,
        facts: [
          v.tombstone === true ? 'retired (tombstone)' : 'active',
          `definition revision ${text(v.definition_revision)}`,
          `source revision ${text(v.source_revision)}`,
          `source import ${text(v.source_import)}`,
          v.policy === null || v.policy === undefined ? 'no policy' : `policy ${text(v.policy)}`,
          `root ${text(backing?.root)}`,
          `data root ${text(backing?.data_root)}`,
          `collection ${text(backing?.collection)}`,
          `binding ${text(backing?.binding)}`,
        ],
      };
    }
    case 'project':
      return {
        id: text(v.id),
        name: text(v.name),
        retired: false,
        facts: [
          `definition revision ${text(v.definition_revision)}`,
          `scope revision ${text(v.scope_revision)}`,
          `defaults revision ${text(v.defaults_revision)}`,
          `default indexes: ${arr(v.default_indexes).map(text).join(', ') || 'none'}`,
        ],
      };
    case 'membership':
      return {
        id: `${text(v.project_id)}/${text(v.index_id)}`,
        name: '',
        retired: false,
        facts: [
          `index set ${text(v.project_id)}`,
          `index ${text(v.index_id)}`,
          `revision ${text(v.revision)}`,
          `scope: ${arr(v.scope).map(atomText).join('; ') || 'none (no authority)'}`,
        ],
      };
    case 'source':
      return {
        id: text(v.id),
        name: text(v.canonical_path),
        retired: v.enabled !== true,
        facts: [
          v.owner === true ? 'primary root' : 'additional root',
          v.enabled === true ? 'enabled' : 'disabled',
          `aliases: ${arr(v.aliases).map(text).join(', ') || 'none'}`,
          `index ${text(v.index_id)}`,
        ],
      };
    default:
      return { id: text(v.id), name: text(v.name ?? ''), retired: false, facts: [text(v)] };
  }
}

function ItemView(props: { item: Item; status?: ComponentChildren; children?: ComponentChildren }): JSX.Element {
  const d = describe(props.item);
  return (
    <li class={d.retired ? 'item retired' : 'item'}>
      <div>
        {d.name !== '' ? (
          <strong>
            <Text value={d.name} />
          </strong>
        ) : null}{' '}
        <code>
          <Text value={d.id} />
        </code>
      </div>
      <div class="facts">
        {d.facts.map((fact, index) => (
          <span class={props.item.kind === 'index' && index === 0 ? 'fact wk-badge' : 'fact'}>
            <Text value={fact} />
          </span>
        ))}
      </div>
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

function useIndexStatuses(ids: readonly string[], session: unknown, reload: number): IndexStatuses {
  const [entries, setEntries] = useState<ReadonlyMap<string, StatusEntry>>(() => new Map());
  const owner = useRef({ epoch: 0, queued: [] as string[], busy: false, requested: new Set<string>() });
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
        const result = await observeBrowserIndexStatus(id);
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
    if (!state.queued.includes(id)) state.queued.push(id);
    void pump();
  };
  // Another session, or a reload of the library, discards every earlier reply.
  useEffect(() => {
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
  useEffect(() => {
    const state = owner.current;
    for (const id of ids) {
      if (state.requested.has(id)) continue;
      state.requested.add(id);
      enqueue(id);
    }
  }, [key, session, reload]);
  // A starting service reports no index yet (decision 84): ask again shortly,
  // keeping the "service starting" row until the next reply arrives.
  useEffect(() => {
    if (!pageVisible) return;
    const starting = [...entries]
      .filter(([id, entry]) => ids.includes(id) && entry.phase === 'done' && indexStatusView(entry.result).readiness === 'starting')
      .map(([id]) => id);
    if (starting.length === 0) return;
    const timer = window.setTimeout(() => starting.forEach(enqueue), STARTING_RECHECK_MS);
    return () => window.clearTimeout(timer);
  }, [entries, pageVisible, key]);
  const check = (id: string): void => {
    setEntries((previous) => new Map(previous).set(id, { phase: 'pending' }));
    enqueue(id);
  };
  return { entries, check };
}

function IndexStatusFacts(props: { id: string; statuses: IndexStatuses }): JSX.Element {
  const [open, setOpen] = useState(false);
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
          <span class="fact" data-field="reason">
            <Text value={view.reason} />
          </span>
        ) : null}
      </div>
      <div class="row">
        <button type="button" class="small secondary" onClick={() => props.statuses.check(props.id)}>
          Check status
        </button>
      </div>
      <details open={open} onToggle={(event) => setOpen(event.currentTarget.open)}>
        <summary>Status (complete result)</summary>
        {open ? <Outcome state={{ phase: 'done', operation: INDEX_STATUS_OPERATION, result: entry.result, at: entry.at }} /> : null}
      </details>
    </div>
  );
}

// ---------------------------------------------------------------------------
// Catalog pages with continuation.

function CatalogList(props: {
  kind: CatalogKind;
  indexId?: string | null;
  projectId?: string | null;
  reload: number;
  onRevision: (revision: number, namespace?: string) => void;
  /** Every row read so far; `complete` once no continuation remains. */
  onItems?: (items: Item[], complete: boolean, header?: CatalogHeader) => void;
  actions?: (item: Item) => ComponentChildren;
  /** Shown under a row's catalog facts. */
  status?: (item: Item) => ComponentChildren;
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
  const { items, cursor, header, capturedPages, problem, callCurrent } = catalogRequests.view(context);
  const exportPages = useMemo(() => capturedPages.map(page => ({ request: page.input, response: page.output })), [capturedPages]);
  const [query, setQuery] = useState('');
  const searchable = props.kind === 'indexes' || props.kind === 'projects';
  const needle = query.trim().toLowerCase();
  const shown = !searchable || !needle ? items : items.filter(item => {
    const { name, id } = describe(item);
    return [name, id].some(value => value.toLowerCase().includes(needle));
  });
  const visibleState: CallState = callCurrent ? state : { phase: 'idle' };
  const load = (after: unknown): Promise<void> => catalogRequests.load(after, props, context);
  useLayoutEffect(() => () => catalogRequests.dispose(), [catalogRequests]);
  useEffect(() => {
    void load(null);
  }, [context]);
  const failed = visibleState.phase === 'done' && visibleState.result.kind !== 'ok';
  return (
    <div class="catalog-list">
      {searchable && <label class="row">Filter loaded {props.kind === 'indexes' ? 'indexes' : 'index sets'}
        <input type="search" value={query} onInput={event => setQuery(event.currentTarget.value)} />
      </label>}
      <div class="row">
        <button type="button" class="secondary" onClick={() => void load(null)}>
          Reload
        </button>
        <button type="button" class="secondary" disabled={cursor === null} onClick={() => void load(cursor)}>
          Load more
        </button>
        <span class="muted">
          {shown.length} shown{needle && searchable ? ` of ${items.length} loaded` : ''}{cursor !== null ? ', more available' : ''}
          {header !== null ? ` · catalog revision ${header.revision} · namespace ${header.namespace}` : ''}
        </span>
      </div>
      {problem !== null ? <p class="error" role="alert"><Text value={problem} /></p> : null}
      {items.length === 0 && visibleState.phase === 'done' && !failed && problem === null ? <p class="muted">{props.empty}</p> : null}
      <ul class="items">
        {shown.map((item) => (
          <ItemView key={`${item.kind}:${describe(item).id}`} item={item} status={props.status?.(item)}>
            {props.actions?.(item)}
          </ItemView>
        ))}
      </ul>
      {needle && searchable && items.length > 0 && shown.length === 0
        ? <p class="muted">No loaded entries match.{cursor !== null ? ' Load more to filter older entries.' : ''}</p> : null}
      <details open={failed}>
        <summary>Last page (complete result)</summary>
        <Outcome state={visibleState} />
      </details>
      {exportPages.length > 0 && <WorkbenchExportControls kind="catalog" pages={exportPages} filter={query} />}
    </div>
  );
}

// ---------------------------------------------------------------------------
// Reviewed catalog changes: preview or draft → catalog.apply → catalog.receipt.

type Staged = { request: unknown; previewDigest: string };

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
  return { held, visibleReceipt, result: custody.result, receiptState: custody.receipt, receiptInput: custody.receiptInput,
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
}): JSX.Element {
  const [apply, runApply] = useCall();
  const [receipt, runReceipt] = useCall();
  const go = async (): Promise<void> => {
    const method = body.catalogApply(props.staged.request, props.staged.previewDigest);
    const result = await runApply(OPS.catalogApply, reviewedCall(method, props.token, props.confirm));
    if (result.kind === 'ok') props.onApplied?.(rec(result.envelope.result) ?? {});
  };
  const applied = apply.phase === 'done' && apply.result.kind === 'ok';
  return (
    <div class="apply">
      <p class="muted">Applying sends exactly the reviewed request and preview digest shown above.</p>
      {props.confirm !== null ? (
        <Confirm phrase={props.confirm} action={props.label} danger={props.danger ?? true} onConfirm={() => void go()} />
      ) : (
        <button type="button" disabled={apply.phase === 'pending'} onClick={() => void go()}>
          {props.label}
        </button>
      )}
      <Outcome state={apply} />
      <ReviewHint state={apply} confirm={props.confirm} onReviewAgain={props.onReviewAgain} />
      {applied || unknownIn(apply) ? (
        <div class="row">
          <button
            type="button"
            class="secondary"
            onClick={() => void runReceipt(OPS.catalogReceipt, reviewedCall(body.catalogReceipt(), props.token))}
          >
            Read receipt
          </button>
        </div>
      ) : null}
      <Outcome state={receipt} receiptOnly />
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
  danger?: boolean;
  onApplied?: (result: Rec) => void;
}): JSX.Element {
  const [draft, runDraft] = useCall();
  const [sent, setSent] = useState<unknown>(null);
  const review = async (): Promise<void> => {
    const method = props.makeDraft();
    if (method === null) return;
    setSent(method);
    await runDraft(props.draftOperation, method);
  };
  const token = reviewIn(draft);
  const result = okResult(draft);
  const staged = result !== null && token !== null ? props.extract(result, sent) : null;
  return (
    <div class="reviewed">
      <button type="button" class="secondary" disabled={props.disabled ?? false} onClick={() => void review()}>
        {props.reviewLabel}
      </button>
      <Outcome state={draft} />
      {result !== null && token === null ? (
        <p class="error">The service answered without a review token, so this change cannot be applied here.</p>
      ) : null}
      {result !== null && token !== null && staged === null ? (
        <p class="error">The review has no request and preview digest to apply.</p>
      ) : null}
      {staged !== null && token !== null ? (
        <ApplyCatalog
          key={token}
          token={token}
          staged={staged}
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
  return request !== undefined && digest !== null ? { request, previewDigest: digest } : null;
}

/** catalog.source_draft: the draft's request (identity removed) and digest. */
function fromDraft(result: Rec): Staged | null {
  const draft = rec(result.draft);
  const digest = str(draft?.preview_digest);
  return draft !== null && draft.request !== undefined && digest !== null
    ? { request: draft.request, previewDigest: digest }
    : null;
}

function previewOf(revision: number | null, operation: CatalogRequestBody['operation']): unknown {
  if (revision === null) return null;
  return body.catalogPreview({ expected_catalog_revision: revision, operation });
}

// ---------------------------------------------------------------------------
// Set up an index: index_setup_draft → full draft → index_setup_apply → receipt.

const DATA_ROOT_HINT =
  "Each index keeps its storage in its own folder. By default that is a folder named after the collection inside the installation's data location; the setup creates it, so it does not need to exist yet.";

/** Readable reasons for the setup review's refusal codes (service `IndexSetupRefused`). */
const SETUP_FAILURES: Record<string, string> = {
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

function DraftSummary(props: { draft: Rec }): JSX.Element {
  const d = props.draft;
  const request = rec(d.request);
  const registration = rec(request?.registration);
  return (
    <dl class="summary">
      <dt>Name</dt>
      <dd>
        <Text value={text(request?.name)} />
      </dd>
      <dt>Primary root</dt>
      <dd>
        <Text value={text(registration?.root)} />
      </dd>
      <dt>Data root</dt>
      <dd>
        <Text value={text(registration?.data_root)} />
      </dd>
      <dt>Collection</dt>
      <dd>
        <Text value={text(registration?.collection)} />
      </dd>
      <dt>Binding</dt>
      <dd>
        <code>
          <Text value={text(registration?.binding)} />
        </code>
      </dd>
      <dt>Sources</dt>
      <dd>
        <ul>
          {arr(request?.sources).map((source) => {
            const s = rec(source);
            return (
              <li>
                <Text
                  value={`${text(s?.canonical_path)} (${s?.owner === true ? 'primary' : 'additional'}; aliases: ${
                    arr(s?.aliases).map(text).join(', ') || 'none'
                  })`}
                />
              </li>
            );
          })}
        </ul>
      </dd>
      <dt>Watch for edits</dt>
      <dd>{request?.setup_watch === true ? 'on' : 'off'}</dd>
      <dt>Storage action</dt>
      <dd>
        <Text value={text(d.storage_action)} />
      </dd>
      <dt>Catalog revision</dt>
      <dd>{text(request?.expected_catalog_revision)}</dd>
      <dt>Review digest</dt>
      <dd>
        <code>{text(d.review_digest)}</code>
      </dd>
    </dl>
  );
}

function ApplySetup(props: {
  token: string;
  draft: Rec;
  onRefresh: () => void;
  onActivity: () => void;
  onIndex: (id: string) => void;
  onReviewAgain: () => void;
}): JSX.Element {
  const [apply, runApply] = useCall();
  const [receipt, runReceipt] = useCall();
  const applied = okResult(apply);
  const refusal = SETUP_FAILURES[failedCode(apply) ?? ''];
  const indexId = applied !== null ? findString(applied, 'index_id', (v) => isCatalogId('idx_', v)) : null;
  return (
    <div class="apply">
      <button
        type="button"
        disabled={apply.phase === 'pending'}
        onClick={() =>
          void runApply(OPS.catalogIndexSetupApply, reviewedCall(body.indexSetupApply(props.draft), props.token))
        }
      >
        Create index
      </button>
      {refusal !== undefined ? <p class="error">{refusal}</p> : null}
      <Outcome state={apply} />
      <ReviewHint state={apply} confirm={null} onReviewAgain={props.onReviewAgain} />
      {applied !== null || unknownIn(apply) ? (
        <div class="row">
          <button
            type="button"
            class="secondary"
            onClick={() =>
              void runReceipt(OPS.catalogIndexSetupReceipt, reviewedCall(body.indexSetupReceipt(), props.token))
            }
          >
            Read receipt
          </button>
          <button type="button" class="secondary" onClick={props.onRefresh}>
            Refresh
          </button>
          {indexId !== null && <button type="button" onClick={() => props.onIndex(indexId)}>View index details</button>}
          <button type="button" class="secondary" onClick={props.onActivity}>
            Open Activity
          </button>
        </div>
      ) : null}
      {applied !== null ? (
        <p>
          Index {indexId !== null ? <code>{indexId}</code> : null} was accepted. Indexing runs as a service job;
          follow it on the Activity page (Events), then refresh this library.
        </p>
      ) : null}
      <Outcome state={receipt} receiptOnly />
      <ReceiptHint state={receipt} />
    </div>
  );
}

function SetupIndex(props: {
  revision: number | null;
  root: string | null;
  seq: number;
  onRefresh: () => void;
  onActivity: () => void;
  onIndex: (id: string) => void;
}): JSX.Element {
  const [name, setName] = useState('');
  const [primary, setPrimary] = useState('');
  const [dataRoot, setDataRoot] = useState('');
  const [collection, setCollection] = useState('');
  const [additional, setAdditional] = useState('');
  const [watch, setWatch] = useState(true);
  const [nameTouched, setNameTouched] = useState(false);
  const [collectionTouched, setCollectionTouched] = useState(false);
  const [dataTouched, setDataTouched] = useState(false);
  // The installation's data location (M24 starting list), the default parent.
  const [dataBase, setDataBase] = useState<string | null>(null);
  const [picking, setPicking] = useState<'primary' | 'data' | 'additional' | null>(null);
  const [draft, runDraft] = useCall();

  const applyRoot = (root: string, force: boolean): void => {
    setPrimary(root);
    const folder = folderName(root);
    if (force || !nameTouched) setName(folder);
    if (force || !collectionTouched) setCollection(collectionFrom(folder));
    if (force) {
      setNameTouched(false);
      setCollectionTouched(false);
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
  return (
    <>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          void review();
        }}
      >
        <div class="row">
          <Field
            label="Primary root (the folder to index)"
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
          <Field
            label="Collection"
            value={collection}
            invalid={collection !== '' && !collectionValid}
            onInput={(value) => {
              setCollection(value);
              setCollectionTouched(true);
            }}
          />
        </div>
        <div class="row">
          <Field
            label="Data root"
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
            The default is a folder named "{collection}" in the installation's data location; it is looked up when you
            review.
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
        <label class="field wide">
          Additional roots (one ALIAS=PATH per line, optional)
          <textarea
            rows={3}
            spellcheck={false}
            class={extraValid ? '' : 'invalid'}
            value={additional}
            onInput={(event) => setAdditional(event.currentTarget.value)}
          />
        </label>
        <div class="row">
          <button type="button" class="secondary" onClick={() => setPicking('additional')}>
            Add a folder…
          </button>
        </div>
        <div class="row">
          <label class="check">
            <input type="checkbox" checked={watch} onChange={(event) => setWatch(event.currentTarget.checked)} />
            Keep the index current after edits (watch sources)
          </label>
        </div>
        <p class="muted">
          {props.revision === null
            ? 'Load the index list first; the review is made against the current catalog revision.'
            : `Reviewed against catalog revision ${props.revision}.`}
        </p>
        <button type="submit" disabled={!ready}>
          Review setup
        </button>
      </form>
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
      {draftValue !== null ? <DraftSummary draft={draftValue} /> : null}
      {SETUP_FAILURES[failedCode(draft) ?? ''] !== undefined ? (
        <p class="error">{SETUP_FAILURES[failedCode(draft) ?? '']}</p>
      ) : null}
      <Outcome state={draft} />
      {result !== null && token === null ? (
        <p class="error">The service answered without a review token, so this setup cannot be applied here.</p>
      ) : null}
      {draftValue !== null && token !== null ? (
        <ApplySetup
          key={token}
          token={token}
          draft={draftValue}
          onRefresh={props.onRefresh}
          onActivity={props.onActivity}
          onIndex={props.onIndex}
          onReviewAgain={review}
        />
      ) : null}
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
  const [sources, runSources] = useCall();
  const valid = isCatalogId('idx_', indexId);
  const page = rec(okResult(sources)?.page);
  const sourceItems = arr(page?.items)
    .map(itemOf)
    .filter((item): item is Item => item !== null && item.kind === 'source');
  const scope: ScopeAtom[] = sourceItems
    .filter((item) => item.value.enabled === true && str(item.value.index_id) === indexId)
    .map((item) => ({ source_root_id: text(item.value.id), kind: 'subtree', path: '' }));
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
            }}
          >
            <option value="">Choose an index…</option>
            {props.indexes
              .filter((item) => item.kind === 'index' && item.value.tombstone !== true)
              .map((item) => (
                <option value={text(item.value.id)}>{`${text(item.value.name)} (${text(item.value.id)})`}</option>
              ))}
          </select>
        </label>
        <Field label="or index id" value={indexId} invalid={indexId !== '' && !valid} onInput={setIndexId} />
        <button
          type="button"
          class="secondary"
          disabled={!valid}
          onClick={() =>
            void runSources(OPS.catalogPage, body.catalogPage('sources', { indexId }, null, props.revision))
          }
        >
          Read its sources
        </button>
      </div>
      <p class="muted">
        The member's scope is every enabled source root of that index, whole (the same scope airk's setup
        uses). An empty scope would grant nothing.
      </p>
      <Outcome state={sources} />
      {truncated ? <p class="error">The index has more sources than one page; add it with airk.</p> : null}
      <ConcurrencyNote text={note} />
      <ReviewedChange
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
    <Panel title={`Index set ${name ?? props.id}`}>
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
      <Outcome state={detail} />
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
            actions={(member) => (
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
                    onApplied={props.onChanged}
                  />
                </details>
              </>
            )}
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

const READ_THROUGH_SET = 'Agents and the Explorer read an index through an index set.';
/** Index-set pages read while looking for a set with the index's name. */
const MAX_SET_PAGES = 16;

/** The refusal code of a failed call, for the step's message. */
function codeOf(state: CallState): string {
  if (state.phase !== 'done') return 'not_finished';
  switch (state.result.kind) {
    case 'failed':
      return state.result.envelope.error.code;
    case 'transport':
      return 'transport';
    case 'no_session':
      return 'no_session';
    case 'ok':
      return 'ok';
  }
}

function MakeReadable(props: { index: Rec; memberCount: number | null; onChanged: () => void }): JSX.Element {
  const session = currentSession();
  const indexId = text(props.index.id);
  const name = text(props.index.name);
  const [sources, runSources] = useCall();
  const [sets, runSets] = useCall();
  const [createPreview, runCreatePreview] = useCall();
  const [createApply, runCreateApply] = useCall();
  const [setRead, runSetRead] = useCall();
  const [memberPreview, runMemberPreview] = useCall();
  const [memberApply, runMemberApply] = useCall();
  const [receipt, runReceipt] = useCall();
  const [steps, setSteps] = useState<string[]>([]);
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
    const note = (line: string): void => setSteps((current) => [...current, line]);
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
      const scope: ScopeAtom[] = arr(sourcePage.items)
        .map(itemOf)
        .filter((item): item is Item => item !== null && item.kind === 'source')
        .filter((item) => item.value.enabled === true && str(item.value.index_id) === indexId)
        .map((item) => ({ source_root_id: text(item.value.id), kind: 'subtree', path: '' }));
      if (scope.length === 0) return stop('The index has no enabled source root, so a membership would grant nothing.');
      note(`Read ${scope.length} enabled source root${scope.length === 1 ? '' : 's'} at catalog revision ${revision}.`);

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
        note(`Using the empty index set "${name}" (${projectId}) left by an earlier attempt.`);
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
        note(`Created the index set "${name}" (${projectId}).`);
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
      note(`Added the index to "${name}" with every enabled source root, whole.`);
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
      setSteps((current) => [...current, step === 'create'
        ? 'The original index set creation is acknowledged. Choose Make readable to review the remaining membership.'
        : 'The original membership change is acknowledged by its receipt.']);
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
      <p>{READ_THROUGH_SET}</p>
      {props.memberCount === null ? (
        <p class="muted">Reading the index sets that contain it…</p>
      ) : props.memberCount > 0 ? (
        <p class="muted">
          It belongs to {props.memberCount} index set{props.memberCount === 1 ? '' : 's'}, so it is readable.
        </p>
      ) : (
        <>
          <p>
            This index belongs to no index set. Make readable creates an index set named{' '}
            <strong>
              <Text value={name} />
            </strong>{' '}
            (an empty one left by an earlier attempt is reused) and adds this index with every enabled source root, whole. Each change is
            previewed by the service and applied exactly as previewed; the complete results are below.
          </p>
          <button type="button" disabled={running || custody.active || unresolved !== null || finished || custody.completed} onClick={() => void go()}>
            Make readable
          </button>
        </>
      )}
      {steps.length > 0 || running ? (
        <ul class="summary-lines" role="status" aria-live="polite">
          {steps.map((line, i) => (
            <li key={i}>
              <Text value={line} />
            </li>
          ))}
          {running ? <li class="muted">Working…</li> : null}
        </ul>
      ) : null}
      {problem !== null ? (
        <p class="error" role="alert">
          <Text value={problem} />
          {failedStep !== undefined ? (
            <>
              {' '}
              ({failedStep[0]}: <code><Text value={codeOf(failedStep[1])} /></code>)
            </>
          ) : null}{' '}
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
        <details class="complete" open={failedStep !== undefined}>
          <summary>Make readable: complete results</summary>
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
// Index detail: rename, sources, retire, policy, split.

function SourceChange(props: { index: Rec; revision: number; onApplied: () => void }): JSX.Element {
  const [mode, setMode] = useState<'add_root' | 'remove_root' | 'trim_path' | 'unblock_path'>('add_root');
  const [alias, setAlias] = useState('');
  const [path, setPath] = useState('');
  const [rootId, setRootId] = useState('');
  const [kind, setKind] = useState<'exact' | 'subtree'>('subtree');
  const [ruleId, setRuleId] = useState('');
  const indexId = text(props.index.id);
  let change: SourceMutationSelection | null = null;
  if (mode === 'add_root' && alias !== '' && path !== '') change = { operation: 'add_root', alias, path };
  if (mode === 'remove_root' && alias !== '') change = { operation: 'remove_root', alias };
  if (mode === 'trim_path' && isCatalogId('src_', rootId) && path !== '')
    change = { operation: 'trim_path', source_root_id: rootId, kind, path };
  if (mode === 'unblock_path' && isCatalogId('deny_', ruleId)) change = { operation: 'unblock_path', rule_id: ruleId };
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
            <option value="add_root">Add a root</option>
            <option value="remove_root">Remove a root</option>
            <option value="trim_path">Exclude a path</option>
            <option value="unblock_path">Remove an exclusion</option>
          </select>
        </label>
        {mode === 'add_root' || mode === 'remove_root' ? <Field label="Alias" value={alias} onInput={setAlias} /> : null}
        {mode === 'trim_path' ? (
          <>
            <Field
              label="Source root id"
              value={rootId}
              placeholder="src_…"
              invalid={rootId !== '' && !isCatalogId('src_', rootId)}
              onInput={setRootId}
            />
            <label class="field narrow">
              Scope
              <select
                value={kind}
                onChange={(event) => setKind(event.currentTarget.value === 'exact' ? 'exact' : 'subtree')}
              >
                <option value="subtree">subtree</option>
                <option value="exact">exact</option>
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
          <Field
            label="Exclusion rule id"
            value={ruleId}
            placeholder="deny_…"
            invalid={ruleId !== '' && !isCatalogId('deny_', ruleId)}
            onInput={setRuleId}
          />
        ) : null}
      </div>
      <ReviewedChange
        reviewLabel="Review source change"
        disabled={change === null}
        draftOperation={OPS.catalogSourceDraft}
        makeDraft={() => (change === null ? null : body.sourceDraft(props.revision, indexId, change))}
        extract={(result) => fromDraft(result)}
        confirm={text(props.index.name)}
        applyLabel="Apply source change"
        onApplied={props.onApplied}
      />
    </>
  );
}

function PendingSource(props: { indexId: string }): JSX.Element {
  const [pending, runPending] = useCall();
  const [observation, runObservation] = useCall();
  const [resolve, runResolve] = useCall();
  const [begin, setBegin] = useState('');
  const found = findString(okResult(pending), 'begin_operation', isIncarnation);
  useEffect(() => {
    if (found !== null) setBegin(found);
  }, [found]);
  const valid = isIncarnation(begin);
  return (
    <>
      <div class="row">
        <button
          type="button"
          class="secondary"
          onClick={() => void runPending(OPS.catalogPendingSource, body.pendingSource(props.indexId))}
        >
          Check for a pending source change
        </button>
      </div>
      <p class="muted">An empty answer is not evidence that a change completed.</p>
      <Outcome state={pending} />
      <div class="row">
        <Field label="Begin operation" value={begin} invalid={begin !== '' && !valid} onInput={setBegin} />
        <button
          type="button"
          class="secondary"
          disabled={!valid}
          onClick={() => void runObservation(OPS.catalogSourceObservation, body.sourceObservation(begin))}
        >
          Observe
        </button>
        <button
          type="button"
          disabled={!valid || resolve.phase === 'pending'}
          onClick={() => void runResolve(OPS.catalogSourceResolve, body.sourceResolve(begin))}
        >
          Resolve
        </button>
      </div>
      <Outcome state={observation} />
      <Outcome state={resolve} />
    </>
  );
}

function RetireIndex(props: { index: Rec; revision: number; onApplied: () => void }): JSX.Element {
  const [evidence, runEvidence] = useCall();
  const indexId = text(props.index.id);
  const read = evidence.phase === 'done' && evidence.result.kind === 'ok';
  return (
    <>
      <p>
        Retiring keeps the index's history as a tombstone and removes it from every index set. Read the
        retirement evidence first.
      </p>
      <div class="row">
        <button
          type="button"
          class="secondary"
          onClick={() => void runEvidence(OPS.catalogRetirementEvidence, body.retirementEvidence(indexId))}
        >
          Read retirement evidence
        </button>
      </div>
      <Outcome state={evidence} />
      <ReviewedChange
        reviewLabel="Review retirement"
        disabled={!read}
        draftOperation={OPS.catalogSourceDraft}
        makeDraft={() => body.sourceDraft(props.revision, indexId, { operation: 'retire_index' })}
        extract={(result) => fromDraft(result)}
        confirm={text(props.index.name)}
        applyLabel="Retire index"
        onApplied={props.onApplied}
      />
    </>
  );
}

function PolicyPanel(props: { indexId: string }): JSX.Element {
  const [status, runStatus] = useCall();
  const [resume, runResume] = useCall();
  const [receipt, runReceipt] = useCall();
  const [operationId, setOperationId] = useState('');
  const found = findString(okResult(status), 'operation_id', isIncarnation);
  useEffect(() => {
    if (found !== null) setOperationId(found);
  }, [found]);
  const valid = isIncarnation(operationId);
  const generated = useGeneratedReceipt(OPS.catalogPolicyResume, OPS.catalogPolicyResumeReceipt, props.indexId, runResume, runReceipt);
  const resumeNow = (): void => {
    if (!valid) return;
    void generated.generate(body.policyResume(props.indexId, operationId), body.policyResumeReceipt(props.indexId, operationId));
  };
  const original = rec(rec(generated.held?.method)?.catalog_policy_resume);
  const retainedReceipt = generated.receiptState.phase === 'idle' ? receipt : generated.receiptState;
  const shownReceipt: CallState = generated.visibleReceipt || retainedReceipt.phase === 'pending' ? retainedReceipt : { phase: 'idle' };
  const shownResume = generated.result.phase === 'idle' ? resume : generated.result;
  return (
    <>
      <div class="row">
        <button
          type="button"
          class="secondary"
          onClick={() => void runStatus(OPS.catalogPolicyStatus, body.policyStatus(props.indexId))}
        >
          Policy status
        </button>
      </div>
      <Outcome state={status} />
      <div class="row">
        <Field
          label="Policy operation id"
          value={operationId}
          invalid={operationId !== '' && !valid}
          onInput={setOperationId}
        />
        <button
          type="button"
          disabled={!valid || shownResume.phase === 'pending' || generated.locked}
          onClick={resumeNow}
        >
          Resume policy change
        </button>
        <button
          type="button"
          class="secondary"
          disabled={generated.held?.review == null && !generated.held?.prepared}
          onClick={() => void generated.receipt()}
        >
          Read resume receipt
        </button>
      </div>
      {original ? <p class="muted">Receipt for policy operation <Text value={text(original.operation_id)} /> on <Text value={text(original.index_id)} />. {generated.held?.unresolved ? 'Reconcile this request before submitting another action.' : ''}</p> : null}
      <Outcome state={shownResume} />
      <Outcome state={shownReceipt} receiptOnly />
      <ReceiptHint state={shownReceipt} />
    </>
  );
}

function SplitPanel(props: { index: Rec; revision: number; onApplied: () => void }): JSX.Element {
  const indexId = text(props.index.id);
  const [state, runState] = useCall();
  const [draft, runDraft] = useCall();
  const [selectors, setSelectors] = useState('[]');
  const [projects, setProjects] = useState('[]');
  const [name, setName] = useState('');
  const [dataRoot, setDataRoot] = useState('');
  const [collection, setCollection] = useState('');
  const [growth, setGrowth] = useState('0');
  const [temporary, setTemporary] = useState('0');
  const [rewrite, setRewrite] = useState('0');
  const [cleanup, setCleanup] = useState('0');
  const [semantic, setSemantic] = useState(false);
  const [watch, setWatch] = useState(true);
  const selectorList = parseJsonArray(selectors);
  const projectList = parseJsonArray(projects);
  const capacity = [growth, temporary, rewrite, cleanup].map(parseCount);
  const ready =
    selectorList !== null &&
    selectorList.length > 0 &&
    projectList !== null &&
    name.trim() !== '' &&
    dataRoot.trim() !== '' &&
    /^[A-Za-z0-9._-]{1,128}$/.test(collection) &&
    capacity.every((n) => n !== null);
  const review = (): void => {
    if (!ready || selectorList === null || projectList === null) return;
    void runDraft(
      OPS.catalogSplitDraft,
      body.splitDraft({
        expected_catalog_revision: props.revision,
        index_id: indexId,
        selectors: selectorList as ScopeAtom[],
        destination_name: name.trim(),
        destination_data_root: dataRoot.trim(),
        destination_collection: collection,
        projects: projectList,
        capacity: {
          destination_growth: capacity[0] ?? 0,
          destination_temporary: capacity[1] ?? 0,
          original_rewrite: capacity[2] ?? 0,
          cleanup_allowance: capacity[3] ?? 0,
        },
        require_semantic_ready: semantic,
        destination_watch_enabled: watch,
      }),
    );
  };
  const token = reviewIn(draft);
  const draftValue = okResult(draft)?.draft;
  return (
    <>
      <p>
        A split moves selected source paths of <strong>{text(props.index.name)}</strong> into a new, independent
        index. Read the source state first; it lists the source root ids the selectors use.
      </p>
      <div class="row">
        <button
          type="button"
          class="secondary"
          onClick={() => void runState(OPS.catalogSplitSourceState, body.splitSourceState(indexId, props.revision))}
        >
          Read split source state
        </button>
      </div>
      <Outcome state={state} />
      <label class="field wide">
        Selectors: JSON array of {'{"source_root_id","kind":"exact"|"subtree","path"}'}
        <textarea
          rows={3}
          spellcheck={false}
          class={selectorList === null ? 'invalid' : ''}
          value={selectors}
          onInput={(event) => setSelectors(event.currentTarget.value)}
        />
      </label>
      <label class="field wide">
        Index set choices: JSON array of{' '}
        {'{"project_id","retain_original","membership":{"destination":"omit"|"preserve_reviewed_scope"|"selected","scope"?}}'}
        <textarea
          rows={3}
          spellcheck={false}
          class={projectList === null ? 'invalid' : ''}
          value={projects}
          onInput={(event) => setProjects(event.currentTarget.value)}
        />
      </label>
      <div class="row">
        <Field label="New index name" value={name} onInput={setName} />
        <Field label="New collection" value={collection} onInput={setCollection} />
        <Field label="New data root" wide value={dataRoot} onInput={setDataRoot} />
      </div>
      <p class="muted">Capacity ceilings in bytes (peak growth the split may use):</p>
      <div class="row">
        <Field label="Destination growth" value={growth} invalid={parseCount(growth) === null} onInput={setGrowth} />
        <Field
          label="Destination temporary"
          value={temporary}
          invalid={parseCount(temporary) === null}
          onInput={setTemporary}
        />
        <Field label="Original rewrite" value={rewrite} invalid={parseCount(rewrite) === null} onInput={setRewrite} />
        <Field label="Cleanup allowance" value={cleanup} invalid={parseCount(cleanup) === null} onInput={setCleanup} />
      </div>
      <div class="row">
        <label class="check">
          <input type="checkbox" checked={semantic} onChange={(event) => setSemantic(event.currentTarget.checked)} />
          Require semantic readiness
        </label>
        <label class="check">
          <input type="checkbox" checked={watch} onChange={(event) => setWatch(event.currentTarget.checked)} />
          Watch the new index's sources
        </label>
      </div>
      <button type="button" class="secondary" disabled={!ready} onClick={review}>
        Review split
      </button>
      <Outcome state={draft} />
      {draftValue !== undefined && token !== null ? (
        <SplitApply
          key={token}
          token={token}
          draft={draftValue}
          originalName={text(props.index.name)}
          onReviewAgain={review}
          onApplied={props.onApplied}
        />
      ) : null}
      <SplitStatus />
    </>
  );
}

function SplitApply(props: {
  token: string;
  draft: unknown;
  originalName: string;
  onReviewAgain: () => void;
  onApplied: () => void;
}): JSX.Element {
  const [apply, runApply] = useCall();
  const [receipt, runReceipt, receiptInput] = useCatalogCall();
  const go = async (): Promise<void> => {
    const result = await runApply(
      OPS.catalogSplitApply,
      reviewedCall(body.splitApply(props.draft), props.token, props.originalName),
    );
    if (result.kind === 'ok') props.onApplied();
  };
  return (
    <div class="apply">
      <Confirm phrase={props.originalName} action="Split index" danger onConfirm={() => void go()} />
      <Outcome state={apply} />
      <ReviewHint state={apply} confirm={props.originalName} onReviewAgain={props.onReviewAgain} />
      <div class="row">
        <button
          type="button"
          class="secondary"
          disabled={apply.phase !== 'done'}
          onClick={() => void runReceipt(OPS.catalogSplitReceipt, reviewedCall(body.splitReceipt(), props.token))}
        >
          Read split receipt
        </button>
      </div>
      <Outcome state={receipt} receiptOnly />
      <ReceiptHint state={receipt} />
      <CatalogObservation state={receipt} input={receiptInput} label="Original split receipt" />
    </div>
  );
}

function SplitStatus(): JSX.Element {
  const [status, callStatus] = useCall();
  const [recover, runRecover] = useCall();
  const [recoveryReceipt, runRecoveryReceipt] = useCall();
  const [runStatus, statusInput] = useObservedInput(callStatus);
  const [operationId, setOperationId] = useState('');
  const [requestDigest, setRequestDigest] = useState('');
  const [receiptDigest, setReceiptDigest] = useState('');
  const [finalization, setFinalization] = useState('');
  const [action, setAction] = useState<'resume' | 'cancel'>('resume');
  const valid = isIncarnation(operationId);
  const finalizationValue = finalization === '' ? null : parseCount(finalization);
  const recoverReady =
    valid &&
    isDigest(requestDigest) &&
    isDigest(receiptDigest) &&
    (finalization === '' || (finalizationValue !== null && finalizationValue > 0));
  const generated = useGeneratedReceipt(OPS.catalogSplitRecover, OPS.catalogSplitRecoveryReceipt, '', runRecover, runRecoveryReceipt);
  const original = rec(rec(rec(generated.held?.method)?.catalog_split_recover)?.request);
  const retainedReceipt = generated.receiptState.phase === 'idle' ? recoveryReceipt : generated.receiptState;
  const shownReceipt: CallState = generated.visibleReceipt || retainedReceipt.phase === 'pending' ? retainedReceipt : { phase: 'idle' };
  const shownRecover = generated.result.phase === 'idle' ? recover : generated.result;
  const recoverNow = (): void => {
    if (!recoverReady) return;
    void generated.generate(
      body.splitRecover({
        operation_id: operationId,
        request_digest: requestDigest,
        expected_receipt_digest: receiptDigest,
        ...(finalizationValue !== null ? { expected_finalization_revision: finalizationValue } : {}),
        action,
      }),
      body.splitRecoveryReceipt(operationId),
    );
  };
  return (
    <>
      <h4>Split status and recovery</h4>
      <div class="row">
        <Field
          label="Split operation id"
          value={operationId}
          invalid={operationId !== '' && !valid}
          onInput={setOperationId}
        />
        <button
          type="button"
          class="secondary"
          disabled={!valid}
          onClick={() => void runStatus(OPS.catalogSplitStatus, body.splitStatus(operationId))}
        >
          Split status
        </button>
      </div>
      <Outcome state={status} />
      <CatalogObservation state={status} input={statusInput} label="Current split status" />
      <div class="row">
        <Field
          label="Request digest"
          wide
          value={requestDigest}
          invalid={requestDigest !== '' && !isDigest(requestDigest)}
          onInput={setRequestDigest}
        />
        <Field
          label="Expected receipt digest"
          wide
          value={receiptDigest}
          invalid={receiptDigest !== '' && !isDigest(receiptDigest)}
          onInput={setReceiptDigest}
        />
      </div>
      <div class="row">
        <Field
          label="Expected finalization revision (optional)"
          value={finalization}
          invalid={finalization !== '' && (finalizationValue === null || finalizationValue === 0)}
          onInput={setFinalization}
        />
        <label class="field narrow">
          Action
          <select value={action} onChange={(event) => setAction(event.currentTarget.value === 'cancel' ? 'cancel' : 'resume')}>
            <option value="resume">resume</option>
            <option value="cancel">cancel</option>
          </select>
        </label>
        <Confirm
          phrase={`${action} ${short(operationId)}`}
          action="Recover split"
          danger={action === 'cancel'}
          disabled={!recoverReady || shownRecover.phase === 'pending' || generated.locked}
          onConfirm={recoverNow}
        />
        <button
          type="button"
          class="secondary"
          disabled={generated.held?.review == null && !generated.held?.prepared}
          onClick={() => void generated.receipt()}
        >
          Read recovery receipt
        </button>
      </div>
      {original ? <p class="muted">Receipt for split operation <Text value={text(original.operation_id)} /> ({text(original.action)}). {generated.held?.unresolved ? 'Reconcile this request before submitting another action.' : ''}</p> : null}
      <Outcome state={shownRecover} />
      <Outcome state={shownReceipt} receiptOnly />
      <ReceiptHint state={shownReceipt} />
      {generated.held && <CatalogObservation state={shownReceipt} label="Original split recovery receipt"
        input={generated.receiptInput} />}
    </>
  );
}

function IndexDetail(props: {
  id: string;
  namespace?: string | null;
  reload: number;
  onRevision: (revision: number, namespace?: string) => void;
  onChanged: () => void;
  startAtProgress?: boolean;
  onUseScope?(id: string): void;
  statuses: IndexStatuses;
}): JSX.Element {
  const [detail, runDetail] = useCall();
  const [newName, setNewName] = useState('');
  const pageVisible = useContext(PageVisible);
  const [section, setSection] = useState<'overview' | 'sources' | 'access' | 'settings' | 'progress' | 'maintenance'>(props.startAtProgress ? 'progress' : 'overview');
  const [memberCount, setMemberCount] = useState<number | null>(null);
  const load = (): void => void runDetail(OPS.catalogDetail, body.catalogDetail({ kind: 'index', id: props.id }, null));
  useEffect(load, [props.id, props.reload]);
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
  const name = index !== null ? text(index.name) : null;
  return (
    <Panel title={`Index ${name ?? props.id}`}>
      {props.onUseScope && index !== null && index.tombstone !== true && <button type="button" class="secondary"
        onClick={() => props.onUseScope?.(props.id)}>Use in this window…</button>}
      {index !== null && <div class="actions" aria-label="Index details views">
        {([['overview', 'Overview'], ['sources', 'Sources'], ['access', 'Access'], ['settings', 'Settings'],
          ['progress', 'Progress'], ['maintenance', 'Maintenance']] as const).map(([id, label]) =>
          <button type="button" class={section === id ? '' : 'secondary'} aria-pressed={section === id}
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
          <ItemView item={item} status={index !== null && index.tombstone !== true ? <IndexStatusFacts id={props.id} statuses={props.statuses} /> : null} />
        </ul>
      ) : null}
      <Outcome state={detail} />
      {index !== null && revision !== null ? (
        <>
          <section hidden={section !== 'sources'}>
            <h3>Sources</h3>
            <CatalogList
              kind="sources"
              indexId={props.id}
              reload={props.reload}
              onRevision={props.onRevision}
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
                <MakeReadable index={index} memberCount={memberCount} onChanged={props.onChanged} />
              </section>
              <section hidden={section !== 'progress'}>
                <h3>Indexing progress</h3>
                <PageVisible.Provider value={pageVisible && section === 'progress'}>
                  <ProgressPanel binding={text(rec(index.backing)?.binding)} />
                </PageVisible.Provider>
              </section>
              <section hidden={section !== 'settings'}>
                <CatalogProjectSettings key={props.id + ':' + text(rec(index.backing)?.binding)} project={text(rec(index.backing)?.binding)} />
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
                <SourceChange index={index} revision={revision} onApplied={props.onChanged} />
                <h4>Pending source change</h4>
                <PendingSource indexId={props.id} />
                <h3>Source policy</h3>
                <PolicyPanel indexId={props.id} />
              </section>
              <section hidden={section !== 'maintenance'}>
                <h3>Split</h3>
                <SplitPanel index={index} revision={revision} onApplied={props.onChanged} />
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

export function IndexLibrary(props: { params: URLSearchParams; seq: number; onActivity: () => void; onOpenItem?(selection?: { index?: string; set?: string }): void; onUseScope?(id: string): void }): JSX.Element {
  const session = currentSession();
  const sessionScope = useRef({ session, generation: 0 });
  if (sessionScope.current.session !== session) sessionScope.current = { session, generation: sessionScope.current.generation + 1 };
  const [observation, setObservation] = useState<{ session: unknown; revision: number; namespace: string | null } | null>(null);
  const accepted = observation?.session === session ? observation : null;
  const revision = accepted?.revision ?? null, namespace = accepted?.namespace ?? null;
  const [reload, setReload] = useState(0);
  const [indexRows, setIndexRows] = useState<{ session: unknown; namespace: string | null; items: Item[] } | null>(null);
  const indexItems = indexRows?.session === session && indexRows.namespace === namespace ? indexRows.items : [];
  const [openIndex, setOpenIndex] = useState<string | null>(null);
  const [progressIndex, setProgressIndex] = useState<string | null>(null);
  const [openSet, setOpenSet] = useState<string | null>(null);
  const [view, setView] = useState<'indexes' | 'create' | 'sets'>(() => props.params.has('root') ? 'create' : props.params.has('set') ? 'sets' : 'indexes');
  const concurrency = useQueryConcurrency();
  const pageVisible = useContext(PageVisible);
  // Status is read for the active indexes the list shows, and for an index
  // opened from a link before its list row has loaded.
  const statusIds = useMemo(() => {
    if (!pageVisible || view !== 'indexes') return [];
    const listed = indexItems
      .filter((item) => item.kind === 'index' && item.value.tombstone !== true)
      .map((item) => text(item.value.id));
    return openIndex !== null && !listed.includes(openIndex) ? [...listed, openIndex] : listed;
  }, [indexItems, openIndex, pageVisible, view]);
  const statuses = useIndexStatuses(statusIds, session, reload);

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
        {([['indexes', 'Indexes'], ['create', 'Create an index'], ['sets', 'Index sets']] as const).map(([id, label]) =>
          <button type="button" class={view === id ? '' : 'secondary'} aria-pressed={view === id} onClick={() => setView(id)}>{label}</button>)}
      </div>
      <div hidden={view !== 'indexes'}>
      <Panel title="Indexes">
        <CatalogList
          kind="indexes"
          reload={reload}
          onRevision={onRevision}
          onItems={(items, _complete, header) => setIndexRows({ session, namespace: header?.namespace ?? null, items })}
          empty="No indexes yet. Set one up below."
          status={(item) => item.kind === 'index' && item.value.tombstone !== true
            ? <IndexStatusFacts id={text(item.value.id)} statuses={statuses} /> : null}
          actions={(item) => (
            <button type="button" class="small" onClick={() => openItem('index', text(item.value.id))}>
              Open
            </button>
          )}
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
            startAtProgress={openIndex === progressIndex} onUseScope={props.onUseScope} reload={reload} onRevision={onRevision} onChanged={refresh}
            statuses={statuses} />
        </>
      ) : null}
      </div>
      <div hidden={view !== 'create'}>
      <Panel title="Set up an index">
        <SetupModelCatalog />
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
