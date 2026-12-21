// SPDX-License-Identifier: Apache-2.0
// CatalogList's request/state procedure and IndexDetail's retained-detail projection.
// Accepted pages belong to one rendered scope and one native observation.
import type { CallResult } from './api';
import { body, CALLS, type CatalogKind, type Operation } from './operations';
type Rec = Record<string, unknown>;
const rec = (value: unknown): Rec | null =>
  typeof value === 'object' && value !== null && !Array.isArray(value) ? (value as Rec) : null;
const str = (value: unknown): string | null => (typeof value === 'string' ? value : null);
const num = (value: unknown): number | null => (typeof value === 'number' && Number.isFinite(value) ? value : null);
const arr = (value: unknown): unknown[] => (Array.isArray(value) ? value : []);
export type Item = { kind: string; value: Rec };
export function itemOf(value: unknown): Item | null {
  const r = rec(value);
  const kind = str(r?.kind);
  const inner = rec(r?.value);
  return kind !== null && inner !== null ? { ...r, kind, value: inner } : null;
}
/** One rule of a saved project. `review` says why its owner must look at it again. */
export type GroupRule = { at: { index_id: string; source_root_id: string; path: string }; mode: 'subtree' | 'repository' | 'exclude'; review: string | null };
export type GroupRuleDraft = Pick<GroupRule, 'at' | 'mode'>;

/** The rules of one index in a project, or null when AIRK gave something else. */
export function groupRules(member: Rec): GroupRule[] | null {
  const rules = arr(member.rules).map((value): GroupRule | null => {
    const rule = rec(value), at = rec(rule?.at), mode = rule?.mode;
    const index_id = str(at?.index_id), source_root_id = str(at?.source_root_id), path = str(at?.path);
    return index_id === null || index_id !== member.index_id || source_root_id === null || path === null
      || (mode !== 'subtree' && mode !== 'repository' && mode !== 'exclude') ? null
      : { at: { index_id, source_root_id, path }, mode, review: str(rule?.review) };
  });
  return rules.length > 0 && rules.every(rule => rule !== null) ? rules : null;
}

/**
 * Every rule of a project, to send back with one change. The whole set is replaced at once, so null when
 * `members` is not the complete set at the revision that `project` names: a rule would be lost without a word.
 */
export function allRules(project: Rec, members: readonly Rec[]): GroupRuleDraft[] | null {
  const rules: GroupRuleDraft[] = [];
  for (const member of members) {
    const own = member.project_id === project.id && member.revision === project.scope_revision ? groupRules(member) : null;
    if (own === null) return null;
    rules.push(...own.map(({ at, mode }) => ({ at, mode })));
  }
  return rules.length === num(rec(project.group)?.rules) ? rules : null;
}

/** What a page says about a project that a read refuses as a whole, or null when every rule is a plain folder. */
export function unreadableRules(members: readonly Rec[]): string | null {
  const rules = members.flatMap(member => groupRules(member) ?? []);
  if (rules.some(rule => rule.review !== null)) return 'A folder of this project changed. Review the project in Management before you search it.';
  return rules.some(rule => rule.mode !== 'subtree')
    ? 'This project includes a repository or leaves a folder out. The Workbench cannot search it yet.' : null;
}
export interface CatalogListProps {
  kind: CatalogKind;
  onRevision: (revision: number, namespace?: string) => void;
  onItems?: (items: Item[], complete: boolean, header?: CatalogHeader) => void;
}
export type CatalogHeader = { namespace: string; revision: number };
export interface CatalogBinding {
  kind: CatalogKind;
  indexId: string | null;
  projectId: string | null;
  reload: number;
  session: unknown;
}
export type CatalogContext = Readonly<CatalogBinding> & { readonly generation: number };
export interface CatalogCallbacks {
  run: (operation: Operation, body: unknown) => Promise<CallResult>;
  setItems: (items: Item[]) => void;
  setCursor: (cursor: unknown) => void;
  setHeader: (header: { namespace: string; revision: number }) => void;
  currentContext?: () => unknown;
  changed?: () => void;
}
type CapturedPage = { input: unknown; output: Extract<CallResult, { kind: 'ok' | 'failed' }>; continuation: unknown };

export function createCatalogRequests(callbacks: CatalogCallbacks) {
  const { run, setItems, setCursor, setHeader } = callbacks;
  let bound: CatalogContext | null = null, generation = 0, sequence = 0, disposed = false;
  let items: Item[] = [], cursor: unknown = null, header: CatalogHeader | null = null, problem: string | null = null;
  let pages: CapturedPage[] = [];
  // Filters and reload generations share the same native catalog namespace.
  let pinnedNamespace: string | null = null;
  let lastCall: CatalogContext | null = null;
  const current = (context: CatalogContext) => !disposed && context === bound && context.session === callbacks.currentContext?.();
  const bind = (value: CatalogBinding): CatalogContext => {
    if (bound && value.kind === bound.kind && value.indexId === bound.indexId && value.projectId === bound.projectId
      && value.reload === bound.reload && value.session === bound.session) return bound;
    const context = Object.freeze({ ...value, generation: ++generation });
    if (!disposed) {
      if (bound !== null && value.session !== bound.session) pinnedNamespace = null;
      bound = context; sequence++; items = []; pages = []; cursor = null; header = null; problem = null; lastCall = null;
    }
    return context;
  };
  const load = async (after: unknown, props: CatalogListProps, context: CatalogContext): Promise<void> => {
    if (!current(context) || props.kind !== context.kind) return;
    const fail = (message: string) => { if (current(context)) { problem = message; callbacks.changed?.(); } };
    if (after !== null && (header === null || cursor === null || JSON.stringify(after) !== JSON.stringify(cursor))) {
      fail('This continuation is out of date. Reload this list.'); return;
    }
    const expected = after === null ? null : header!.revision;
    const ticket = ++sequence;
    const live = () => current(context) && ticket === sequence;
    if (after === null) cursor = null;
    problem = null; lastCall = context;
    const filter = { indexId: context.indexId, projectId: context.projectId };
    const input = body.catalogPage(context.kind, filter, after, expected);
    const result = await run(CALLS.catalogPage, input);
    if (!live()) return;
    if (result.kind !== 'ok') {
      if (after !== null && result.kind === 'failed') {
        pages = [...pages, { input, output: result, continuation: cursor }];
        callbacks.changed?.();
      }
      return;
    }
    const page = rec(rec(result.envelope.result)?.page);
    if (page === null) { fail('AIRK returned a list that this page cannot read. Try again.'); return; }
    const namespace = str(page.namespace), revision = num(page.revision);
    if (namespace === null || revision === null || (pinnedNamespace !== null && namespace !== pinnedNamespace) || (header !== null && namespace !== header.namespace) || (after !== null &&
      revision !== header?.revision)) {
      fail('The catalog observation changed while loading this list. Reload it.'); return;
    }
    const continuation = page.continuation ?? null;
    if (continuation !== null && (str(rec(continuation)?.namespace) !== namespace || num(rec(continuation)?.revision) !== revision)) {
      fail('The catalog continuation belongs to another observation. Reload this list.'); return;
    }
    const got = arr(page.items)
      .map(itemOf)
      .filter((item): item is Item => item !== null);
    const merged = after === null ? got : [...items, ...got];
    pinnedNamespace = namespace;
    const accepted = { input, output: result, continuation };
    pages = after === null ? [accepted] : [...pages, accepted];
    items = merged; cursor = continuation; header = { namespace, revision };
    setItems(merged);
    if (!live()) return;
    props.onItems?.(merged, continuation === null, header);
    if (!live()) return;
    setCursor(continuation);
    if (!live()) return;
    setHeader(header);
    if (!live()) return;
    props.onRevision(revision, namespace);
    callbacks.changed?.();
  };
  return { load, bind,
    dispose: () => { disposed = true; sequence++; },
    view: (context: CatalogContext) => current(context)
      ? { items, cursor, header, pages: pages.filter(page => page.output.kind === 'ok'), capturedPages: pages,
          problem, callCurrent: lastCall === context }
      : { items: [] as Item[], cursor: null, header: null, pages: [], capturedPages: [], problem: null, callCurrent: false },
  };
}
export type IndexDetailCache = { current: { id: string; detail: Rec } | null };
function retainedDetail(kind: 'index' | 'project', props: { id: string; namespace?: string | null },
  detail: { phase: string }, loaded: Rec | null, lastGood: IndexDetailCache): Rec | null {
  const matchesNamespace = (value: Rec) => typeof value.namespace === 'string' && num(value.revision) !== null
    && (props.namespace === undefined || props.namespace === null || value.namespace === props.namespace);
  if (loaded !== null) {
    if (!matchesNamespace(loaded)) return null;
    if (lastGood.current !== null && lastGood.current.detail.namespace !== loaded.namespace) return null;
    if (loaded.item === null) { lastGood.current = null; return loaded; }
    const item = itemOf(loaded.item), id = str(item?.value.id);
    if (item?.kind !== kind || id !== props.id) return null;
    const previous = lastGood.current;
    if (previous?.id === id && previous.detail.namespace === loaded.namespace
      && (num(previous.detail.revision) ?? 0) > (num(loaded.revision) ?? 0)) return null;
    lastGood.current = { id, detail: loaded };
    return loaded;
  }
  return detail.phase === 'pending' && lastGood.current?.id === props.id && matchesNamespace(lastGood.current.detail)
    ? lastGood.current.detail : null;
}
export const indexDetailValue = (props: { id: string; namespace?: string | null }, detail: { phase: string }, loaded: Rec | null, cache: IndexDetailCache): Rec | null =>
  retainedDetail('index', props, detail, loaded, cache);
export const setDetailValue = (props: { id: string; namespace?: string | null }, detail: { phase: string }, loaded: Rec | null, cache: IndexDetailCache): Rec | null =>
  retainedDetail('project', props, detail, loaded, cache);
