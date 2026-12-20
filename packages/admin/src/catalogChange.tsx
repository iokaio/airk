// SPDX-License-Identifier: Apache-2.0
// Catalog values in readable form, and the reviewed change every catalog edit uses:
// a preview or draft, then catalog.apply, then catalog.receipt.
import { groupRules, itemOf, type Item } from './catalogRequests';
import { h, type ComponentChildren, type JSX } from 'preact';
import { createNameResolver } from '../../ui/src/nameResolver';
import { TERMS } from '../../ui/src/terms';
import { presentationComponents } from '../../ui/src/presentation';
import { useEffect, useLayoutEffect, useRef, useState } from 'preact/hooks';
import { bindPreparationScope, call, isUnconfirmedChange, isUnknownOutcome, onPreparationChange, preparationOf, recoverPreparedResult, receiptAcknowledges, recoveryOf, reviewedCall, reviewOf, type CallResult } from './api';
import { currentSession } from './session';
import { body, OPS, type CatalogEntity, type CatalogRequestBody, type Operation } from './operations';
import { joinPath, readableFolderPath } from './folderPicker';
import { Confirm, Outcome, resultOf, Text, useCall, type CallState } from './render';

// ---------------------------------------------------------------------------
// Result helpers. Native results are read defensively and always also shown
// complete through Outcome; the readable summaries never replace them.

export const ui = presentationComponents<JSX.Element>(h);

export type Rec = Record<string, unknown>;

export const rec = (value: unknown): Rec | null =>
  typeof value === 'object' && value !== null && !Array.isArray(value) ? (value as Rec) : null;
export const str = (value: unknown): string | null => (typeof value === 'string' ? value : null);
export const num = (value: unknown): number | null => (typeof value === 'number' && Number.isFinite(value) ? value : null);
export const arr = (value: unknown): unknown[] => (Array.isArray(value) ? value : []);
export const okResult = (state: CallState): Rec | null => rec(resultOf(state));
export const reviewIn = (state: CallState): string | null => (state.phase === 'done' ? reviewOf(state.result) : null);
export const unknownIn = (state: CallState): boolean => state.phase === 'done' && isUnconfirmedChange(state.result);
const failedCode = (state: CallState): string | null =>
  state.phase === 'done' && state.result.kind === 'failed' ? state.result.envelope.error.code : null;
/** AIRK looked for the original request and has no record of it. */
export const noRecord = (receipt: CallState): boolean => {
  const found = okResult(receipt);
  return found !== null && rec(found.receipt) === null && rec(found.fence) === null;
};
/** This session no longer holds the original request, so no check can find out what became of it. */
export const uncheckable = (receipt: CallState): boolean => failedCode(receipt) === 'admin_review_unknown';
export const text = (value: unknown): string => typeof value === 'string' && value.trim() ? value : 'Name unavailable';

export function historicalReply(state: CallState) {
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
export function folderName(path: string): string {
  const parts = path.split(/[\\/]+/).filter((part) => part.length > 0);
  const last = parts[parts.length - 1] ?? '';
  return /^[A-Za-z]:$/.test(last) ? '' : last;
}

/** `ALIAS=PATH` lines; null marks a line that is neither empty nor valid. */
export function parseAdditional(value: string): ({ alias: string; path: string } | null)[] {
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
export function aliasFor(path: string, existing: ({ alias: string; path: string } | null)[]): string {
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

export function indexName(value: Rec): string {
  const id = text(value.id);
  const root = str(rec(value.backing)?.root);
  return createNameResolver([{ kind: 'index', id, name: str(value.name) ?? undefined,
    folder: root ? folderName(root) || root : undefined }]).resolve('index', id).label;
}

export function describe(item: Item): Described {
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
      return { id: text(v.id), name: str(v.name) ?? TERMS.unnamedProject, retired: false, facts: [] };
    case 'membership': {
      const rules = groupRules(v);
      return {
        id: `${text(v.project_id)}/${text(v.index_id)}`, name: 'Member', retired: false,
        facts: rules?.map(({ at, mode, review }) => (mode === 'exclude' ? `Without ${at.path}` : at.path || 'Entire source folder')
          + (mode === 'repository' ? ' · Repository' : '') + (review === null ? '' : ' · Needs review')) ?? ['No readable paths'],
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

export function ItemView(props: { item: Item; name?: string; status?: ComponentChildren; children?: ComponentChildren }): JSX.Element {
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
// Reviewed catalog changes: preview or draft → catalog.apply → catalog.receipt.

type Staged = { request: unknown; previewDigest: string; preview: Rec | null };
type CatalogReview = { title: string; impact: string; before?: string; after?: string; folder?: string; pendingEffect?: 'source' | 'policy' };

export function sourceChangeReview(operation: Rec): CatalogReview | undefined {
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
    case 'create_group':
      return { title: 'Create ' + subject, before: 'No project', after: 'A project with the folders listed above',
        impact: 'Searches in this project can include the folders listed above.' };
    case 'delete_project':
      return { title: 'Delete ' + subject, before: 'Project available', after: 'Project deleted',
        impact: 'The Workbench and your agents can no longer search through this project. Its indexes and their data stay.' };
    case 'set_group_rules': {
      // The request replaces every rule, so what it does follows from the indexes before and after.
      const indexes = (items: unknown) => new Set(arr(items).map(itemOf).flatMap(item => item?.kind === 'membership' ? [item.value.index_id] : []));
      const held = indexes(staged.preview?.before), next = indexes(staged.preview?.after);
      if ([...held].some(id => !next.has(id))) return { title: 'Remove ' + subject, before: 'Included in this project', after: 'Outside this project',
        impact: 'Searches in this project stop reading this index. The index and its data stay.' };
      if ([...next].some(id => !held.has(id))) return { title: 'Add ' + subject, before: 'Outside this project', after: 'Included in this project',
        impact: 'Searches in this project can include the folders listed above.' };
      return { title: label + ' for ' + subject, impact: 'The folders that this project includes change.' };
    }
    case 'retire_index':
      return { title: 'Retire ' + subject, before: 'Index available', after: 'Index retired, and removed from every project',
        impact: 'AIRK keeps the history of this index. Your original files stay in place.' };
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
        impact: excluding ? 'AIRK will exclude ' + scope + ' from this index. Original files stay in place. '
          + 'An index with an excluded path keeps its source folders: you cannot add or remove one, even after you remove the exclusion.'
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

const CATALOG_MOVED = 'catalog_revision_changed';
export const catalogMovedIn = (result: CallResult): boolean => result.kind === 'failed' && result.envelope.error.code === CATALOG_MOVED;

/** A project or an index that a change is about, as the page read it. */
export type Reviewed = { kind: 'project' | 'index'; value: Rec };
const REVIEWED_PARTS = {
  project: [['definition_revision', 'its name or description'], ['scope_revision', 'its indexes'], ['defaults_revision', 'its default indexes']],
  index: [['definition_revision', 'its name or description'], ['source_revision', 'its source folders'], ['policy', 'its excluded paths']],
} as const;
type Recheck = { found: 'same'; revision: number } | { found: 'unchanged' | 'unconfirmed' } | { found: 'changed'; what: string };

/**
 * A request names the revision of the whole catalog, so a change to any other item also refuses it. This reads the
 * items of the change again, and tells whether one of them is different from what the page showed (decision 155).
 */
export async function recheckItems(items: readonly Reviewed[], refused: number | null): Promise<Recheck> {
  let revision: number | null = null;
  const changes: string[] = [];
  for (const { kind, value } of items) {
    const reply = await call(OPS.catalogDetail, body.catalogDetail({ kind, id: text(value.id) } as CatalogEntity, revision));
    const detail = reply.kind === 'ok' ? rec(rec(reply.envelope.result)?.detail) : null;
    revision = num(detail?.revision);
    if (detail === null || revision === null) return { found: 'unconfirmed' };
    const now = itemOf(detail.item)?.value, name = text(value.name);
    if (!now || now.tombstone === true && value.tombstone !== true) { changes.push(`${name} is no longer in AIRK.`); continue; }
    const parts = REVIEWED_PARTS[kind].filter(([field]) => JSON.stringify(now[field]) !== JSON.stringify(value[field])).map(([, what]) => what);
    if (parts.length) changes.push(`${name} was changed while this page was open: ${parts.join(', ')}.`);
  }
  if (!items.length) {
    const reply = await call(OPS.catalogPage, body.catalogPage('projects', {}, null, null));
    revision = reply.kind === 'ok' ? num(rec(rec(reply.envelope.result)?.page)?.revision) : null;
    if (revision === null) return { found: 'unconfirmed' };
  }
  if (changes.length) return { found: 'changed', what: changes.join(' ') };
  return revision === null || revision === refused ? { found: 'unchanged' } : { found: 'same', revision };
}

/** A failed reviewed call: what to do next (contracts §4.3b codes). */
export function ReviewHint(props: { state: CallState; confirm: string | null; onReviewAgain: () => void }): JSX.Element | null {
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
  // The refused change was never sent on, so the review can be prepared again and confirmed again.
  if (code === CATALOG_MOVED) return <div class="actions">
    <button type="button" onClick={props.onReviewAgain}>Run the review again</button>
  </div>;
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
export function ReceiptHint(props: { state: CallState }): JSX.Element | null {
  return failedCode(props.state) === 'admin_review_unknown'
    ? <p class="error">AIRK no longer holds the original request. Check Jobs and logs before you make this change again.</p>
    : null;
}

type RunCall = (operation: Operation, method: unknown) => Promise<CallResult>;
type HeldGenerated = { method: unknown; receiptMethod: unknown; review: string | null; unresolved: boolean; prepared?: CallResult };

type NavigationCell<T> = { value: T; listeners: Set<() => void>; subscribed: boolean; release: () => void };
let navigationSession = currentSession();
let navigationCells = new Map<string, NavigationCell<unknown>>();

/** Memory-only custody survives navigation, within this exact session object. */
export function useNavigationCustody<T>(key: string, create: () => T, outstanding: (value: T) => boolean): NavigationCell<T> {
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

export function publishCustody<T>(cell: NavigationCell<T>): void {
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
export function useGeneratedReceipt(operation: Operation, receiptOperation: Operation, scope: string, run: RunCall, read: RunCall) {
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
  onCancel?: () => void;
  /** The change is under way, or may have been made and can still be checked. */
  onHeld(held: boolean): void;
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
  const check = async (): Promise<void> => {
    const result = await runReceipt(OPS.catalogReceipt, reviewedCall(body.catalogReceipt(), props.token));
    const saved = result.kind === 'ok' ? rec(result.envelope.result) : null;
    // A receipt that confirms a change the page was unsure of leads on as the change itself does.
    if (unknownIn(apply) && rec(saved?.receipt) && rec(saved?.fence)?.state !== 'pending') props.onApplied?.(saved!);
  };
  const applied = apply.phase === 'done' && apply.result.kind === 'ok';
  // A change that was made, or may have been, is never sent again. Its original request is checked instead.
  const sent = applied || unknownIn(apply);
  const cancel = apply.phase === 'pending' ? undefined : props.onCancel;
  const saved = rec(okResult(receipt));
  // Once a check has not confirmed the change, the user can leave it without sending anything.
  const close = unknownIn(apply) && receipt.phase === 'done' && !(rec(saved?.receipt) && rec(saved?.fence)?.state !== 'pending');
  const held = apply.phase === 'pending' || unknownIn(apply) && !noRecord(receipt) && !uncheckable(receipt);
  useLayoutEffect(() => { props.onHeld(held); return () => props.onHeld(false); }, [held]);
  const previous = props.resolvedSource !== undefined && props.resolvedSource === rec(okResult(apply)?.receipt)?.operation_id;
  if (previous) return <>{ui.TechnicalDetails({ filename: 'airk-source-request-history.json',
    description: 'Earlier source change responses.', value: { apply: historicalReply(apply), receipt: historicalReply(receipt) } })}</>;
  return (
    <div class="apply">
      {sent ? null : props.confirm !== null ? (
        <Confirm phrase={props.confirm} action={props.label} danger={props.danger ?? true} disabled={apply.phase === 'pending'}
          onConfirm={() => void go()} onCancel={cancel} />
      ) : (
        <div class="actions">
          <button type="button" disabled={apply.phase === 'pending'} onClick={() => void go()}>
            {props.label}
          </button>
          {cancel && <button type="button" class="secondary" onClick={cancel}>Cancel</button>}
        </div>
      )}
      <Outcome state={apply} description={{
        title: review.title, pending: 'Submitting the reviewed change…',
        submitted: () => ({ title: review.title, status: 'Request sent. AIRK has yet to confirm the change.' }),
        accepted: () => ({ title: review.title, status: 'AIRK accepted the request. Completion is still pending.' }),
        success: result => catalogChangeResult(result, review, false),
      }} />
      <ReviewHint state={apply} confirm={props.confirm} onReviewAgain={props.onReviewAgain} />
      {sent ? (
        <div class="row">
          <button
            type="button"
            class="secondary"
            onClick={() => void check()}
          >
            Check original request
          </button>
          {close && <button type="button" class="secondary" onClick={props.onCancel}>Close</button>}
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
export function ReviewedChange(props: {
  reviewLabel: string;
  disabled?: boolean;
  /** Why the review is unavailable, shown beside its button. */
  why?: string;
  draftOperation: Operation;
  /** The review request, at a newer catalog revision than the page has when one is given. */
  makeDraft: (revision?: number | null) => unknown;
  /** The catalog revision that the page has. */
  revision: number | null;
  /** What the change is about. A change to anything else in AIRK does not stop the review. */
  about: readonly Reviewed[];
  /** One of those items is different now: the page reads it again and shows the new values. */
  onChanged(): void;
  extract: (result: Rec, sent: unknown) => Staged | null;
  confirm: string | null;
  applyLabel: string;
  target?: string;
  resolvedSource?: string;
  danger?: boolean;
  onApplied?: (result: Rec) => void;
  /** Prepare the review at once, for a page that already says what will change. */
  auto?: boolean;
  /** Read for this change before its review, and kept with it under Details. */
  evidence?: unknown;
  onCancel?: () => void;
}): JSX.Element {
  const [draft, runDraft] = useCall();
  const [sent, setSent] = useState<{ method: unknown; target?: string; resolvedSource?: string }>();
  const [dismissed, setDismissed] = useState(false);
  // A second review would replace the request that still has to be checked.
  const [held, setHeld] = useState(false);
  const [preparing, setPreparing] = useState(false);
  const [notice, setNotice] = useState<{ text: string; again: string }>();
  const open = useRef(true);
  useLayoutEffect(() => () => { open.current = false; }, []);
  const review = async (): Promise<void> => {
    const { makeDraft, about, revision, onChanged, draftOperation, target, resolvedSource } = props;
    const run = (method: unknown) => {
      setSent({ method, target, resolvedSource });
      return runDraft(draftOperation, method, { publicInput: method });
    };
    const method = makeDraft();
    if (method === null || preparing) return;
    setDismissed(false);
    setNotice(undefined);
    setPreparing(true);
    try {
      if (!catalogMovedIn(await run(method)) || !open.current) return;
      const check = await recheckItems(about, revision);
      if (!open.current) return;
      if (check.found === 'same') await run(makeDraft(check.revision));
      else if (check.found === 'changed') {
        setNotice({ text: `${check.what} Nothing was prepared. This page now reads the current values. Check them, then review again.`, again: 'Review again' });
        onChanged();
      } else if (check.found === 'unconfirmed') {
        setNotice({ text: 'AIRK changed while this page was open, and the current values could not be read. Nothing was prepared.', again: 'Check again' });
      }
    } finally { setPreparing(false); }
  };
  useEffect(() => { if (props.auto) void review(); }, []);
  const token = reviewIn(draft);
  const result = okResult(draft);
  const prepared = result !== null && token !== null && sent ? props.extract(result, sent.method) : null;
  const staged = dismissed || preparing ? null : prepared;
  const shown: CallState = preparing ? { phase: 'pending', operation: props.draftOperation } : draft;
  const summary = staged && catalogReview(staged, props.applyLabel, sent?.target);
  const cancelReview = props.onCancel && <button type="button" class="secondary" onClick={props.onCancel}>Cancel</button>;
  const historical = staged !== null && props.resolvedSource !== undefined && props.resolvedSource !== sent?.resolvedSource;
  return (
    <div class="reviewed">
      {props.auto ? staged === null && shown.phase === 'done' && <div class="actions">
        <button type="button" onClick={() => void review()}>{notice?.again ?? 'Try again'}</button>
        {cancelReview}
      </div> : <div class="actions">
        <button type="button" class={staged === null && props.onCancel ? '' : 'secondary'} disabled={(props.disabled ?? false) || held || preparing} onClick={() => void review()}>
          {props.reviewLabel}
        </button>
        {staged === null && cancelReview}
        {props.disabled && props.why && <span class="why">{props.why}</span>}
      </div>}
      {notice && !preparing && <p class="error" role="alert">{notice.text}</p>}
      {dismissed || notice && !preparing || staged !== null && !historical ? null : historical ? ui.TechnicalDetails({ filename: 'airk-source-review-history.json',
        description: 'Earlier source change review.', value: historicalReply(draft) }) :
        <Outcome state={shown} description={{
          title: 'Prepare a catalog change', pending: 'Preparing the review…', success: () => ({ title: props.reviewLabel, status: '' }),
        }} />}
      {!historical && !props.auto && summary && <><h3>{summary.title}</h3><p>{summary.impact}</p></>}
      {!historical && !props.auto && summary && (summary.folder || summary.before || summary.after) && <dl class="summary">
        {summary.folder && <><dt>Path</dt><dd>{summary.folder}</dd></>}
        {summary.before && <><dt>Current</dt><dd>{summary.before}</dd></>}
        {summary.after && <><dt>Proposed</dt><dd>{summary.after}</dd></>}
      </dl>}
      {!preparing && result !== null && token === null ? (
        <p class="error">AIRK could not prepare this change. Check the selected item and review again.</p>
      ) : null}
      {!preparing && result !== null && token !== null && prepared === null ? (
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
          onHeld={setHeld}
          onReviewAgain={() => void review()}
          onCancel={props.onCancel ?? (() => setDismissed(true))}
        />
      ) : null}
      {staged !== null && !historical && ui.TechnicalDetails({ filename: 'airk-catalog-review.json',
        value: props.evidence === undefined ? historicalReply(draft) : { evidence: props.evidence, review: historicalReply(draft) } })}
    </div>
  );
}

/** catalog.preview: the apply repeats the previewed request and its digest. */
export function fromPreview(result: Rec, sent: unknown): Staged | null {
  const request = rec(rec(sent)?.catalog_preview)?.request;
  const digest = str(result.preview_digest);
  return request !== undefined && digest !== null ? { request, previewDigest: digest, preview: rec(result.preview) } : null;
}

/** catalog.source_draft: the draft's request (identity removed) and digest. */
export function fromDraft(result: Rec): Staged | null {
  const draft = rec(result.draft);
  const digest = str(draft?.preview_digest);
  return draft !== null && draft.request !== undefined && digest !== null
    ? { request: draft.request, previewDigest: digest, preview: rec(draft.preview) }
    : null;
}

export function previewOf(revision: number | null, operation: CatalogRequestBody['operation']): unknown {
  if (revision === null) return null;
  return body.catalogPreview({ expected_catalog_revision: revision, operation });
}
