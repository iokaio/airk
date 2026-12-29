// SPDX-License-Identifier: Apache-2.0
// What the Workbench knows, and the parts of it that survive a visit to Help.
import {
  PAGE_SIZES, SAVED_VIEW, type FolderScope, type GroupDraft, type PageSize, type Position, type Preferences, type RefreshProgress, type SavedExpression, type SavedView,
  type ScopeList, type Tab,
} from './host';
import type { Source } from './locator';
import type { EvidenceRow } from './rows';
import type { Unresolved, WhereDraft } from './selection';
import type {
  EvidenceBase, EvidenceOperation, HitKind, LocationRequest, LocationRow, LocationSelector, MatchMode, MissingEvidence, ProfileFocus,
  ProfileReply, ReadContext, ReadOutput, ReadStatus, RelationshipFocus, ResultCategory, ResultFilters, ResultOrder, ResultTotal, RuleRef, Subject,
} from './wire';
import type { FilterField, Problem } from './words';

import type { ExpressionError, ExpressionFields } from './expression';
import type { Completion } from './expressionSuggestions';
import type { Builder } from './queryBuilder';

/** A request as it was sent. Paging, previews and the copied command take it from here, not from the controls. */
export type Asked = { base: EvidenceBase; locations: LocationRequest; operation: EvidenceOperation };
export type Preview = {
  source: Source;
  /** The other ends of the same fact, to compare. */
  others: Source[];
  /** The position of the highlighted row, or null for a place opened from elsewhere. */
  row: number | null;
  phase: 'loading' | 'ready' | 'failed';
  /** Each page of the excerpt, in order. A code read has one. */
  pages: ReadOutput[]; status: ReadStatus | null; continuation: string | null; problem: Problem | null;
  /** Why the original did not open. */
  original: string | null;
  /** Whether the last "Copy location" reached the clipboard. Null before the first one, and after "Open original". */
  copied: boolean | null;
};
export type Pane = {
  phase: 'idle' | 'loading' | 'ready' | 'more';
  /** What was sent, and its text form, which tells whether the controls still ask the same. */
  sent: Asked | null; asked: string | null;
  problem: Problem | null; status: ReadStatus | null; context: ReadContext | null; continuation: string | null; pages: number;
  preview: Preview | null; scroll: number;
};
export type ListPane = Pane & {
  rows: EvidenceRow[]; total: ResultTotal | null;
  /** The positions of the rows whose citations are chosen. */
  checked: number[];
  hiddenCategories: ResultCategory[]; hiddenRoles: { hidden: number; text: string } | null; hidEveryMatch: boolean;
  targets: Subject[]; missing: MissingEvidence[]; rules: RuleRef[];
  /** The folder where the user took the target of a map from a reply, or null for the user's own words. */
  origin: string | null;
};
export type OverviewPane = Pane & { reply: ProfileReply | null };

const pane = (): Pane => ({
  phase: 'idle', sent: null, asked: null, problem: null, status: null, context: null, continuation: null, pages: 0, preview: null, scroll: 0,
});
export const listPane = (): ListPane => ({
  ...pane(), rows: [], total: null, checked: [], hiddenCategories: [], hiddenRoles: null, hidEveryMatch: false, targets: [], missing: [], rules: [], origin: null,
});
/** True when a map answers for another folder than the one where the user started. Its rows are not that folder's answer. */
export const strayed = (origin: string | null, targets: readonly Subject[]): boolean => origin !== null && targets.some(target => target.at.index_id !== origin);
export const overviewPane = (): OverviewPane => ({ ...pane(), reply: null });
export const emptyPanes = (): State['panes'] => ({ overview: overviewPane(), find: listPane(), map: listPane() });

export type Branch = {
  phase: 'loading' | 'ready' | 'failed'; rows: LocationRow[]; continuation: string | null; problem: Problem | null;
  /** The service's own count of the locations that this list could hold. */
  total: ResultTotal | null; status: ReadStatus | null;
};
export type WhereDialog = {
  kind: 'where'; draft: WhereDraft; view: 'all' | 'repositories'; filter: string;
  /** How many rows are on the page at most. */
  shown: number;
  /** Rows by the key of their parent. '' holds the first level, 'repositories' and 'names' the flat lists. */
  branches: Record<string, Branch>; expanded: string[];
  /** Each folder that a branch named, by its ID. A branch with another revision of one starts the list again. */
  members: Record<string, { name: string; revision: string }>; restarted: boolean;
  /** The location whose modes the user goes through since "Entire selection" was on. */
  passing: string | null;
  /** The file of the active editor, when the base covers it. */
  active: { folder: string; at: LocationRow['at']; unsaved: boolean } | null;
  save: boolean; name: string; saving: boolean; problem: string | null; reason: Problem | null;
};
export type FilterDraft = {
  categories: ResultCategory[]; languages: string; mode: 'only' | 'exclude'; only: string; exclude: string;
  match: MatchMode; kind: HitKind | null; focus: RelationshipFocus | null; problem: string | null;
};
export type Dialog =
  | WhereDialog
  | { kind: 'filter'; draft: FilterDraft }
  | Builder
  | { kind: 'citations'; text: string; facts: string[]; count: number; copied: boolean | null }
  | { kind: 'briefing'; phase: 'loading' | 'ready' | 'failed'; text: string; problem: Problem | null; copied: boolean | null }
  | { kind: 'command'; copied: boolean | null }
  | { kind: 'refresh'; folders: FolderScope[]; complete: boolean }
  | { kind: 'details' };

export type RefreshView = {
  phase: 'running' | 'cancelling' | 'done' | 'failed'; progress: RefreshProgress; message: string | null;
};
/** `derived`: the text came from a reply, and this is the folder it names. It is evidence: it is never kept, and it goes when access goes. */
type Question = { query: string; asked: string | null; derived: string | null; order: ResultOrder };

export type FindExpression = {
  draft: string;
  fields: ExpressionFields | null;
  pending: boolean;
  failure: Problem | null;
  error: ExpressionError | null;
};
export const initialExpression = (): FindExpression => ({ draft: '', fields: null, pending: false, failure: null, error: null });

export type State = {
  layout: 'wide' | 'narrow'; now: number;
  /** The service does not answer. What is on the page is from the last check. */
  away: boolean;
  tab: Tab;
  /** `checking`: the page is or was hidden, and a cover lies over what it holds. `ended`: the session is over. */
  access: 'open' | 'checking' | 'ended';
  /** Why access could not be checked. The cover stays. */
  check: Problem | null;
  scopes: { phase: 'loading' | 'ready' | 'failed'; list: ScopeList | null; problem: Problem | null };
  base: EvidenceBase | null; locations: LocationRequest;
  /** `component` and `at` came from a reply. `at` names one indexed location when several components share a name. */
  overview: { component: string | null; at: LocationSelector | null; focus: ProfileFocus | null };
  /** `asked` is the submitted question, `query` the text in the box. `limit` null is the user's page size. */
  find: Question & { match: MatchMode; kind: HitKind | null; limit: number | null; detail: boolean };
  findMode: 'plain' | 'expression';
  expression: FindExpression;
  completion: Completion | null;
  map: Question & { change: boolean; focus: RelationshipFocus | null };
  filters: ResultFilters; preferences: Preferences;
  panes: { overview: OverviewPane; find: ListPane; map: ListPane };
  /** On a narrow screen the preview replaces the list. */
  showing: 'list' | 'preview';
  dialog: Dialog | null; refresh: RefreshView | null; note: string | null;
  /** What each tab could not bring back after the page was away. */
  returned: Partial<Record<Tab, string>>;
  /** Read out by a screen reader. */
  announcement: string;
};
export type { GroupDraft, Unresolved };

/** The positions of one tab, with the text form of its question, because row numbers mean nothing for another one. */
export type Kept = Position & { asked: string };
/** Pages that a return reads again. */
export const MOST_PAGES = 20;
/** Said where the last question of a tab came from a reply, so that it was not kept. */
export const NOT_KEPT: Record<Tab, string> = {
  overview: 'The part of the overview that was open was not kept. This is the whole overview.',
  find: 'The last question came from a result, so it was not kept.', map: 'The last target came from a result, so it was not kept.',
};

export const isRecord = (value: unknown): value is Record<string, unknown> => typeof value === 'object' && value !== null && !Array.isArray(value);
const oneOf = <T>(value: unknown, values: readonly T[], fallback: T): T => values.includes(value as T) ? value as T : fallback;
const SAVED_TEXT_LIMIT = 4_096;
const text = (value: unknown): string => typeof value === 'string' ? value.slice(0, SAVED_TEXT_LIMIT) : '';
const textOrNull = (value: unknown): string | null => typeof value === 'string' ? value : null;
const strings = (value: unknown, most: number): string[] =>
  Array.isArray(value) ? value.filter((item): item is string => typeof item === 'string').slice(0, most) : [];

export const ORDER_VALUES: readonly ResultOrder[] = ['best', 'code_first', 'documents_first', 'category', 'path'];
export const CATEGORY_VALUES: readonly ResultCategory[] = ['code', 'tests', 'documents', 'configuration', 'misc'];
export const MATCH_VALUES: readonly MatchMode[] = ['terms', 'phrase', 'exact'];
export const HIT_VALUES: readonly HitKind[] = ['definition', 'reference', 'file', 'text'];
export const MAP_FOCUS_VALUES: readonly RelationshipFocus[] = ['callers', 'callees', 'tests', 'contracts', 'consumers', 'trace'];
export const PROFILE_VALUES: readonly ProfileFocus[] =
  ['locations', 'stack', 'components', 'interfaces', 'dependencies', 'deployment', 'tests', 'guidance', 'requirements'];
const TABS: readonly Tab[] = ['overview', 'find', 'map'];
/** The service's own bound on one page. */
export const MAX_PAGE = 32;
export const FILTER_FIELDS: readonly FilterField[] = ['categories', 'exclude_categories', 'languages', 'extensions', 'exclude_extensions'];

export function preferencesOf(value: unknown, shell: Preferences['shell']): Preferences {
  const saved = isRecord(value) ? value : {};
  return {
    per_page_find: oneOf<PageSize>(saved.per_page_find, PAGE_SIZES, 8), per_page_map: oneOf<PageSize>(saved.per_page_map, PAGE_SIZES, 4),
    shell: oneOf(saved.shell, ['powershell', 'posix'] as const, shell),
  };
}
export function filtersOf(value: unknown): ResultFilters {
  if (!isRecord(value)) return {};
  const entries = FILTER_FIELDS.flatMap(field => {
    const values = strings(value[field], 32).filter(item => !field.includes('categories') || CATEGORY_VALUES.includes(item as ResultCategory));
    return values.length ? [[field, values] as const] : [];
  });
  return Object.fromEntries(entries) as ResultFilters;
}
export const filterCount = (filters: ResultFilters): number => FILTER_FIELDS.reduce((sum, field) => sum + (filters[field]?.length ?? 0), 0);

function baseOf(value: unknown): EvidenceBase | null {
  if (!isRecord(value)) return null;
  if (value.kind === 'named' && typeof value.name === 'string') return { kind: 'named', name: value.name };
  return value.kind === 'workspace' && typeof value.path === 'string' ? { kind: 'workspace', path: value.path } : null;
}
const place = (at: unknown): LocationSelector | null => isRecord(at) && typeof at.path === 'string'
  ? { ...(typeof at.folder === 'string' ? { folder: at.folder } : {}), path: at.path } : null;
function locationsOf(value: unknown): LocationRequest {
  if (!isRecord(value)) return {};
  const include = Array.isArray(value.include) ? value.include.flatMap(arm => {
    const at = isRecord(arm) ? place(arm.at) : null;
    return at ? [{ mode: (arm as Record<string, unknown>).mode === 'repository' ? 'repository' as const : 'subtree' as const, at }] : [];
  }) : undefined;
  const exclude = Array.isArray(value.exclude) ? value.exclude.flatMap(at => place(at) ?? []) : [];
  // An inclusion list that lost every entry must not widen to the whole base.
  return { ...(include ? { include } : {}), ...(exclude.length ? { exclude } : {}) };
}
function contextOf(value: unknown): ReadContext | undefined {
  if (!isRecord(value) || typeof value.scope !== 'string' || !Array.isArray(value.publications)) return undefined;
  const publications = value.publications.flatMap(item => isRecord(item) && typeof item.index_id === 'string'
    ? [{ index_id: item.index_id, revision: textOrNull(item.revision) }] : []);
  return publications.length === value.publications.length ? { scope: value.scope, publications } : undefined;
}

const position = (value: unknown): value is number => typeof value === 'number' && Number.isSafeInteger(value) && value >= 0 && value < 4_096;
function positionOf(value: unknown): Position | undefined {
  const context = isRecord(value) ? contextOf(value.context) : undefined;
  if (!isRecord(value) || !context) return undefined;
  return {
    context, opened: value.opened === 'other' || position(value.opened) ? value.opened : null, checked: Array.isArray(value.checked) ? value.checked.filter(position).slice(0, 4_096) : null,
    pages: position(value.pages) ? Math.max(1, value.pages) : 1, scroll: typeof value.scroll === 'number' && Number.isFinite(value.scroll) ? Math.max(0, value.scroll) : 0,
  };
}
const savedText = (value: unknown, bytes = 512): value is string =>
  typeof value === 'string' && value.length <= bytes && new TextEncoder().encode(value).length <= bytes;

/** Accept a complete private expression record. Do not repair a partial submitted search. */
function savedExpressionOf(value: unknown): SavedExpression | undefined {
  if (!isRecord(value) || Object.keys(value).some(key => !['mode', 'draft', 'fields'].includes(key))) return undefined;
  const { mode, draft, fields } = value;
  if ((mode !== 'plain' && mode !== 'expression') || typeof draft !== 'string' || draft.length > SAVED_TEXT_LIMIT) return undefined;
  if (fields === null) return { mode, draft, fields };
  if (mode !== 'expression' || !isRecord(fields) || Object.keys(fields).some(key => !['query', 'match', 'kind', 'filters'].includes(key))) return undefined;
  const { query, match, kind, filters } = fields;
  if (!savedText(query) || query.trim() === '' || /\p{Cc}/u.test(query) || !MATCH_VALUES.includes(match as MatchMode) || kind !== null && !HIT_VALUES.includes(kind as HitKind) || !isRecord(filters)) return undefined;
  for (const [key, items] of Object.entries(filters)) {
    if (!FILTER_FIELDS.includes(key as FilterField) || !Array.isArray(items) || items.length > 32 || new Set(items).size !== items.length) return undefined;
    const bytes = key === 'languages' ? 128 : 64;
    if (items.some(item => !savedText(item, bytes) || item === '' || /\p{Cc}/u.test(item)
      || key.includes('categories') && !CATEGORY_VALUES.includes(item as ResultCategory))) return undefined;
  }
  return { mode, draft, fields: { query, match: match as MatchMode, kind: kind as HitKind | null, filters: filtersOf(filters) } };
}

/** Reads what the host kept. Anything unknown is dropped, so an old record cannot break the page. */
export function savedView(value: unknown): SavedView | null {
  if (!isRecord(value) || value.schema !== SAVED_VIEW) return null;
  const find = isRecord(value.find) ? value.find : {}, map = isRecord(value.map) ? value.map : {};
  const overview = isRecord(value.overview) ? value.overview : {}, positions = isRecord(value.positions) ? value.positions : {};
  const expression = savedExpressionOf(find.expression);
  const focus = <T>(raw: unknown, values: readonly T[]): T | null => values.includes(raw as T) ? raw as T : null;
  return {
    schema: SAVED_VIEW, tab: oneOf<Tab>(value.tab, TABS, 'overview'), base: baseOf(value.base), locations: locationsOf(value.locations),
    overview: { focus: focus(overview.focus, PROFILE_VALUES) },
    find: { query: text(find.query), asked: textOrNull(find.asked), match: oneOf(find.match, MATCH_VALUES, 'terms'), kind: focus(find.kind, HIT_VALUES), order: oneOf(find.order, ORDER_VALUES, 'best'),
      limit: position(find.limit) && find.limit > 0 && find.limit <= MAX_PAGE ? find.limit : null, detail: find.detail === true, ...(expression && { expression }) },
    map: { query: text(map.query), asked: textOrNull(map.asked), change: map.change === true, focus: focus(map.focus, MAP_FOCUS_VALUES), order: oneOf(map.order, ORDER_VALUES, 'best') },
    filters: filtersOf(value.filters),
    positions: Object.fromEntries(TABS.flatMap(tab => {
      if (tab === 'find' && 'expression' in find && !expression) return [];
      const own = positionOf(positions[tab]);
      return own ? [[tab, own]] : [];
    })),
    unkept: TABS.filter(tab => Array.isArray(value.unkept) && value.unkept.includes(tab)),
  };
}
/**
 * The question, the choices, the revisions and row numbers. Never a result, a path of one, an excerpt or a page
 * token. `waiting` holds the positions of the tabs whose pages are not all back yet.
 */
export function viewToSave(state: State, waiting: Partial<Record<Tab, Kept>>): SavedView {
  const { find, map, overview, findMode, expression: { draft, fields } } = state, positions: SavedView['positions'] = {};
  const expression = findMode === 'expression' || draft !== '' ? savedExpressionOf({ mode: findMode, draft, fields }) : undefined;
  // A question that came from a reply is in memory only, and its revisions mean nothing without it.
  const unkept = TABS.filter(tab => tab === 'overview' ? overview.component !== null || overview.at !== null : state[tab].derived !== null && state[tab].asked !== null);
  for (const tab of TABS) {
    const pane = state.panes[tab], earlier = waiting[tab];
    if (tab === 'find' && findMode === 'expression') {
      if (!expression?.fields) continue;
    } else if (tab !== 'overview' && state[tab].derived !== null || unkept.includes(tab)) continue;
    if (earlier) { const { asked: _, ...own } = earlier; positions[tab] = own; }
    else if (pane.context !== null) positions[tab] = { context: pane.context, checked: 'checked' in pane ? pane.checked : null, opened: pane.preview && (pane.preview.row ?? 'other'), pages: pane.pages, scroll: pane.scroll };
  }
  const question = ({ query, asked, derived }: Question) => derived === null ? { query, asked } : { query: '', asked: null };
  return {
    schema: SAVED_VIEW, tab: state.tab, base: state.base, locations: state.locations, overview: { focus: overview.focus },
    find: { ...question(find), match: find.match, kind: find.kind, order: find.order, limit: find.limit, detail: find.detail, ...(expression && { expression }) },
    map: { ...question(map), change: map.change, focus: map.focus, order: map.order },
    filters: state.filters, positions, unkept,
  };
}
