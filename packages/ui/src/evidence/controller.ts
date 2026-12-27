// SPDX-License-Identifier: Apache-2.0
// Every action of the Workbench. The service ranks, filters, counts and checks.
// This decides which question is current, drops late replies and removes evidence
// when access ends.
import { answersFor, sameContext, soundReply, soundTree } from './boundary';
import { expressionSpan, type ExpressionFields, type ExpressionRequest } from './expression';
import { completionAt, type Completion } from './expressionSuggestions';
import { blockedBuilder, editedFields, newBuilder, representable, type BuilderFields } from './queryBuilder';
import type { EvidenceHost, HostFailure, HostReply, Opening, PageSize, Preferences, RefreshOutcome, RefreshProgress, Shell, Tab } from './host';
import { absolutePath, citationKey, displayAbsolutePath, positionText, previewInput, selectorPath, type Source } from './locator';
import { briefingMarkdown, citationsMarkdown } from './markdown';
import { mapRow, searchRow, type EvidenceRow } from './rows';
import {
  atKey, baseFolders, baseScope, canApply, choiceIn, choiceOf, choose, draftOf, folderBase, folderOfFile, groupBase, groupRules, isPartial, repositoryOfFile,
  toRequest, whereWords, type ChoiceMode, type WhereDraft,
} from './selection';
import {
  emptyPanes, filterCount, initialExpression, listPane, MOST_PAGES, NOT_KEPT, overviewPane, preferencesOf, savedView, viewToSave, type Asked, type Branch, type Dialog, type FilterDraft,
  strayed, type Kept, type ListPane, type Preview, type State, type WhereDialog,
} from './state';
import type {
  Claim, EvidenceBase, EvidenceOperation, EvidenceReadReply, EvidenceReadRequest, FolderRefresh, LocationRequest, Location, LocationRow, LocationSelector, LocationTreeReply, LocationTreeRequest, ProfileFocus, ProfileReply,
  ResultCategory, ResultFilters, ResultOrder, Subject,
} from './wire';
import {
  emptyText, filterChips, folderName, hiddenRolesText, isCut, gitFailureText, jobFailureText, lineOutOfRangeEmpty, listingText, listOf, missingText, plural, previewProblem, problemOf,
  wholeWordTipApplies, type Chip, type Problem,
} from './words';

const NAMES: Record<Tab, string> = { overview: 'Overview', find: 'Search', map: 'Map change' };
const ALL: readonly Tab[] = ['overview', 'find', 'map'];
const CHOOSE: Problem = { kind: 'where', title: 'Choose where to search', text: 'Your question is kept.', action: 'where' };
const UNEXPECTED: Problem = { kind: 'failed', title: 'AIRK sent an answer that this page cannot read', text: 'Reload the page. If it happens again, see Diagnostics.', action: 'diagnostics' };
const CHANGED: Problem = { kind: 'changed', title: 'The index changed', text: 'Load the current results.', action: 'reload' };
const UNNAMED: Problem = { kind: 'failed', title: 'AIRK cannot tell which source holds this file', text: 'The folder list does not name its source. Folders in Admin shows every source.', action: null };
const TREE_PAGE = 200, NAMES_PAGE = 500, NAMES_DEPTH = 16;
/** Rows of the location list on the page at first, and how many more each time. */
const PLACES_SHOWN = 500;
/** Pages of the repository list that one shortcut may read. */
const REPOSITORY_PAGES = 4;
/** The page of the overview. The CLI has no option for another one. */
const OVERVIEW_PAGE = 8;
type ListTab = 'find' | 'map';

export type Controller = ReturnType<typeof createController>;

export function createController(host: EvidenceHost, clock: () => number = Date.now) {
  const listeners = new Set<() => void>();
  /** One live request for each slot, together with everything that follows from it. */
  const reads = new Map<string, AbortController>();
  let disposed = false, saveQueued = false;
  let checkedCompletion: { check: string; valid: boolean } | null = null;
  let pendingCompletion: { text: string; offer: Completion } | null = null;
  let checkSavedExpression = false;
  /** Row numbers and revisions of the tabs that are asked again after Help, Back or a new page load. No evidence. */
  let kept: Partial<Record<Tab, Kept>> = {};
  /** The first screen is not there yet. A stopped service keeps it so until the user tries again. */
  let first = false;
  /** An opening that came before the first screen, or while access is checked. */
  let waiting: Opening | null = null;
  /** The page left, so its return starts from what the host kept. */
  let left = false;
  let refreshCancel = new AbortController();
  /** Numbers each request and each word of the host about the service, in their order. `said` is the host's last word. */
  let turn = 0, said = { away: false, at: 0 };
  let state: State = {
    layout: 'wide', now: clock(), away: false, tab: 'overview', access: 'open', check: null, scopes: { phase: 'loading', list: null, problem: null },
    base: null, locations: {}, overview: { component: null, at: null, focus: null },
    find: { query: '', asked: null, derived: null, match: 'terms', kind: null, order: 'best', limit: null, detail: false },
    findMode: 'plain', expression: initialExpression(), completion: null,
    map: { query: '', asked: null, derived: null, change: false, focus: null, order: 'best' },
    filters: {}, preferences: preferencesOf(host.loadPreferences(), host.shell), panes: emptyPanes(),
    showing: 'list', dialog: null, refresh: null, note: null, returned: {}, announcement: '',
  };

  function set(patch: Partial<State>) {
    if (disposed) return;
    state = { ...state, now: clock(), ...patch };
    for (const listener of listeners) listener();
    if (!saveQueued) {
      saveQueued = true;
      queueMicrotask(() => { saveQueued = false; save(); });
    }
  }
  /** Only an open page is written down, so a page that is away or signed out cannot write over what it kept. */
  function save() { if (!disposed && state.access === 'open' && state.scopes.phase !== 'loading') host.saveState(viewToSave(state, kept)); }
  const setPane = <T extends Tab>(tab: T, patch: Partial<State['panes'][T]>, more: Partial<State> = {}) =>
    set({ ...more, panes: { ...state.panes, [tab]: { ...state.panes[tab], ...patch } } });
  const setPreview = (tab: Tab, preview: Preview | null, more: Partial<State> = {}) =>
    set({ ...more, panes: { ...state.panes, [tab]: { ...state.panes[tab], preview } } });
  const emptyPane = (tab: Tab) => tab === 'overview' ? overviewPane() : listPane();
  /** A newer request of the same slot ends the older, and a late reply finds its signal ended. */
  function begin(slot: string): AbortController {
    reads.get(slot)?.abort();
    const read = new AbortController();
    reads.set(slot, read);
    return read;
  }
  const end = (slot: string) => { reads.get(slot)?.abort(); reads.delete(slot); };
  const endAll = (prefix = '') => { for (const slot of [...reads.keys()]) if (slot.startsWith(prefix)) end(slot); };
  /** What a reply said about a question goes with the evidence. The user's own words stay. */
  const undrive = <T extends State['find'] | State['map']>(question: T): T => question.derived ? { ...question, query: '', asked: null, derived: null } : question;
  const undriven = (): Partial<State> => ({ overview: { component: null, at: null, focus: state.overview.focus }, find: undrive(state.find), map: undrive(state.map) });

  // Access
  /**
   * The one transition for lost access, whichever call noticed it. It ends every request and removes the rows,
   * panes, dialogs, names, tokens, folder list and previews. The user's question and choices stay.
   */
  function loseAccess(problem: Problem, ended: boolean) {
    endAll();
    kept = {};
    checkedCompletion = pendingCompletion = null;
    checkSavedExpression = false;
    if (ended) { host.clearState(); waiting = null; }
    set({ ...undriven(), completion: null, ...(ended && { findMode: 'plain' }), expression: { ...initialExpression(), draft: ended ? '' : state.expression.draft }, access: ended ? 'ended' : 'open', check: null, panes: emptyPanes(), scopes: { phase: 'failed', list: null, problem }, dialog: null, refresh: null, note: null,
      returned: {}, showing: 'list', announcement: `${problem.title}. ${problem.text}` });
    if (!ended && !first) openWaiting();
  }
  /** The host's word. It changes only what the state line says. The results stay, and nothing is asked again. */
  function serviceAway(away: boolean) {
    said = { away, at: ++turn };
    if (away !== state.away) set({ away });
  }
  /** What a reply says about the service. The host's word holds against a request that began before it, and "away" until a later one succeeds. */
  function heard(kind: HostReply<unknown>['kind'], began: number) {
    if (kind === 'cancelled' || began < said.at || said.away && kind !== 'ok') return;
    said = { away: false, at: said.at };
    const away = kind === 'unreachable';
    if (away !== state.away) set({ away });
  }
  /** Every reply of the host comes through here. Null: it is late, or access was lost and nothing is left to do. */
  async function answer<T>(read: AbortController, request: Promise<HostReply<T>>, what: string): Promise<HostReply<T> | null> {
    const began = ++turn, reply = await request.catch((): HostReply<T> => ({ kind: 'unreachable' }));
    if (disposed || read.signal.aborted) return null;
    const problem = reply.kind === 'ok' ? null : problemOf(reply, what);
    // The evidence goes first, so that nothing draws it again.
    if (problem?.kind === 'revoked') loseAccess(problem, reply.kind === 'signed_out');
    heard(reply.kind, began);
    return problem?.kind === 'revoked' ? null : reply.kind === 'cancelled' ? { kind: 'unreachable' } : reply;
  }
  type Read = { value: EvidenceReadReply } | { problem: Problem; failure: HostFailure | null };
  /** One evidence read whose reply also has the shape that the views rely on. */
  async function ask(read: AbortController, request: EvidenceReadRequest, what: string): Promise<Read | null> {
    const reply = await answer(read, host.read(request, read.signal), what);
    if (reply === null) return null;
    if (reply.kind !== 'ok') return { problem: problemOf(reply, what) ?? UNEXPECTED, failure: reply };
    return soundReply(reply.value, request.operation) ? { value: reply.value } : { problem: UNEXPECTED, failure: null };
  }
  /**
   * Hidden: every read ends, and what is on the page stays in memory under a cover. Leaving: the evidence goes, and
   * only what the host keeps can bring it back.
   */
  function suspend(how: 'hidden' | 'leaving' = 'hidden') {
    if (disposed || state.access === 'ended') return;
    save();
    endAll();
    checkedCompletion = pendingCompletion = null;
    if (state.completion) set({ completion: null });
    if (state.dialog?.kind === 'builder' && (state.dialog.pending || state.dialog.phase === 'opening')) set({ dialog: null });
    if (state.expression.pending) set({ expression: { ...state.expression, pending: false } });
    if (how === 'leaving') {
      left = true;
      kept = {};
      set({ ...undriven(), access: 'checking', check: null, panes: emptyPanes(), dialog: null, scopes: { phase: 'loading', list: null, problem: null }, returned: {}, announcement: '' });
      return;
    }
    if (whereDialog()?.saving) patchDialog('where', { saving: false, problem: 'Saving stopped when the page was hidden. Look at the saved groups before you save again.' });
    set({ access: 'checking', check: null, announcement: '' });
  }
  function endSession() {
    if (!disposed) loseAccess(problemOf({ kind: 'signed_out' }, '')!, true);
  }
  function resume() {
    if (disposed) return;
    const opening = waiting;
    if (state.access === 'ended') {
      // Another session starts as a first visit. Only the words in the boxes stay.
      set({ access: 'open', base: null, locations: {}, overview: { component: null, at: null, focus: null }, find: { ...state.find, asked: null }, map: { ...state.map, asked: null } });
      void start(null);
    } else if (left) void start(opening);
    else if (state.scopes.list === null) again();
    else void check();
  }
  /** A failure that can pass, or that says nothing about access. */
  const undecided = (problem: Problem | null): problem is Problem => problem?.kind === 'failed' || problem?.kind === 'not_served';
  /**
   * One fresh read decides whether the results that are still in memory may be seen again. It says nothing about "Where
   * to search", which can start from another folder, so its lists are read again before the cover goes.
   */
  async function check() {
    const probed = [state.tab, ...ALL].find(tab => state.panes[tab].status !== null), read = begin('check');
    set({ access: 'checking', check: null });
    let problem: Problem | null;
    if (probed === undefined) {
      const reply = await answer(read, host.scopes(read.signal), 'The folder list');
      if (reply === null) return;
      problem = reply.kind === 'ok' ? null : problemOf(reply, 'The folder list') ?? UNEXPECTED;
      if (reply.kind === 'ok') set({ scopes: { phase: 'ready', list: reply.value, problem: null } });
    } else {
      const { sent, context } = state.panes[probed], reply = await ask(read, { ...sent!, context: context! }, NAMES[probed]);
      if (reply === null) return;
      problem = 'problem' in reply ? reply.problem : sameContext(reply.value.context, context!) ? null : CHANGED;
    }
    // No answer about access: the evidence stays covered until the user tries again.
    let tree: Problem | null = null;
    if (problem === null) {
      const again = await rereadTree(read);
      if (again === undefined) return;
      tree = again;
    }
    const open = problem && (undecided(problem) || probed === undefined) ? problem : undecided(tree) ? tree : null;
    if (open) { set({ check: open, announcement: `${open.title}. ${open.text}` }); return; }
    if (problem) startOver(problem); else {
      set({ access: 'open', ...(tree ? { dialog: withoutTree(state.dialog, tree) } : {}) });
      if (tree?.kind === 'changed') restartTree();
      goOn();
    }
    followOn();
    if (probed !== undefined) void loadScopes();
    openWaiting();
  }
  /** The evidence in memory is of other revisions or locations. The question and the user's own drafts stay. */
  function startOver(problem: Problem) {
    const { dialog, tab } = state;
    changeQuestion(ALL, { access: 'open', showing: 'list', dialog: dialog?.kind === 'where' || dialog?.kind === 'filter' ? withoutTree(dialog) : null });
    if (problem.kind === 'changed') {
      void run(tab);
      set({ returned: { [tab]: 'The index changed while this page was away, so AIRK read it again.' } });
    } else refuse(tab, problem, 'first');
    if (dialog?.kind === 'where') restartTree();
  }
  /** What the page was loading when it was hidden is asked for again. Everything else is still there. */
  function goOn() {
    if (checkSavedExpression && state.tab === 'find') void ensure('find');
    for (const tab of ALL) {
      const { phase, status, preview } = state.panes[tab], was = kept[tab];
      if (phase === 'loading' || phase === 'more' && was) { void run(tab, was ? { was } : { keep: status !== null }); continue; }
      if (phase === 'more') void nextPage(tab, begin(tab));
      if (preview?.phase === 'loading') void loadPreview(tab, preview, begin(`preview:${tab}`));
    }
    const { dialog } = state;
    if (dialog?.kind === 'briefing' && dialog.phase === 'loading') void openBriefing();
  }
  function openWaiting() {
    const opening = waiting;
    waiting = null;
    if (opening) open(opening);
  }
  /** On the first screen and when the user tries again: the folder list, then the question. */
  async function reopen() {
    if (!await loadScopes()) return;
    if (first) {
      first = false;
      if (waiting) { openWaiting(); return; }
      if (state.base === null) { const base = onlyScope(); if (base) set({ base }); }
    }
    followOn();
    await ensure(state.tab);
  }

  // Questions
  const findInput = (query: string): EvidenceOperation => ({ op: 'search', input: { query, match: state.find.match, kind: state.find.kind, filters: state.filters, order: state.find.order,
    limit: state.find.limit ?? state.preferences.per_page_find, detail: state.find.detail } });
  function expressionInput(): EvidenceOperation | null {
    const { fields } = state.expression, { order, limit, detail } = state.find;
    return fields && { op: 'search', input: { ...fields, order, limit: limit ?? state.preferences.per_page_find, detail } };
  }
  const mapInput = (query: string): EvidenceOperation => ({ op: 'map', input: { subject: state.map.change ? { kind: 'change', change: query } : { kind: 'target', target: query },
    focus: state.map.focus, filters: state.filters, order: state.map.order, limit: state.preferences.per_page_map } });
  function profile(brief: boolean): EvidenceOperation {
    const { component, at, focus } = state.overview;
    return { op: 'overview', input: { ...(at !== null ? { active_path: at } : component === null ? {} : { component }), ...(focus === null || brief ? {} : { focus }), brief, limit: OVERVIEW_PAGE } };
  }
  /** What the controls of a tab ask now, or null when there is no question or no place to ask it. */
  function request(tab: Tab): Asked | null {
    const asked = tab === 'overview' ? profile(false)
      : tab === 'find' && state.findMode === 'expression' ? expressionInput()
        : state[tab].asked === null ? null : tab === 'find' ? findInput(state.find.asked!) : mapInput(state.map.asked!);
    return asked === null || state.base === null ? null : { base: state.base, locations: state.locations, operation: asked };
  }
  const signature = (asked: Asked | null): string | null => asked && JSON.stringify([asked.base, asked.locations, asked.operation]);

  function accept(tab: Tab, reply: EvidenceReadReply, page: 'first' | 'next', carried: readonly string[] | null) {
    const { status, result, context, continuation = null } = reply, cut = isCut(status);
    const common = { phase: 'ready' as const, problem: null, status, context, continuation, pages: page === 'next' ? state.panes[tab].pages + 1 : 1 };
    if (result.op === 'overview') {
      const pane = state.panes.overview, earlier = page === 'next' ? pane.reply : null;
      const merged: ProfileReply = earlier === null ? result.output : {
        ...result.output, claims: [...earlier.claims, ...result.output.claims],
        verification: [...earlier.verification ?? [], ...result.output.verification ?? []],
        sections: result.output.sections.map(entry => ({ ...entry, shown: entry.shown + (earlier.sections.find(old => old.section === entry.section)?.shown ?? 0) })),
      };
      setPane('overview', { ...common, reply: merged }, { announcement: `${cut ? 'Part of the overview is ready' : 'Overview ready'}. ${plural(merged.claims.length, 'fact')} listed.` });
      return;
    }
    if (tab === 'overview' || result.op === 'read') return;
    const pane = state.panes[tab], earlier = page === 'next' ? pane.rows : [];
    // Another folder's answer is not shown as the one of the folder where the user started. The page asks instead.
    const stray = result.op === 'map' && strayed(state.panes.map.origin, result.output.targets);
    const reported = result.output.verification, marked = kept[tab]?.checked;
    // The service decides the order and which rows are distinct. None is dropped or joined here.
    const added = result.op === 'search' ? result.output.results.map((row, index) => searchRow(row, reported, status, earlier.length + index))
      : stray ? [] : result.output.relationships.map((row, index) => mapRow(row, reported, status, earlier.length + index));
    const rows = [...earlier, ...added], selectable = rows.filter(row => row.source !== null);
    // The first page starts checked. Later pages leave the user's choice alone. A return marks what was marked before.
    const checked = marked ? selectable.filter(row => marked.includes(row.key)).map(row => row.key) : page === 'next' ? pane.checked : (carried === null ? selectable : selectable.filter(row => carried.includes(row.identity))).map(row => row.key);
    const patch: Partial<ListPane> = { ...common, rows, checked, total: result.output.total };
    if (result.op === 'search') {
      Object.assign(patch, { hiddenCategories: result.output.filtered?.hidden ?? [], hidEveryMatch: result.output.filtered?.hid_every_match ?? false });
    } else {
      const { filtered, targets, missing, rules } = result.output, words = hiddenRolesText(filtered.hidden, filtered.roles, filterCount(state.filters));
      Object.assign(patch, { hiddenRoles: words === null ? null : { hidden: filtered.hidden, text: words }, hidEveryMatch: rows.length === 0 && filtered.hidden > 0, targets,
        missing: page === 'next' ? [...pane.missing, ...missing] : missing, rules });
    }
    if (stray) Object.assign(patch, { total: null, continuation: null, hiddenRoles: null, hidEveryMatch: false, missing: [] });
    const wholeWords = wholeWordTipApplies(tab, state.findMode, pane.sent?.operation);
    const lineLimit = tab === 'map' ? lineOutOfRangeEmpty(patch.missing ?? []) : null;
    const empty = stray ? { title: 'The answer is for another folder', text: 'Choose which location you mean.' }
      : lineLimit ?? emptyText(tab === 'find' ? 'match' : 'evidence', result.output.total, { cut, searched: status.members.length > 0, wholeWords });
    const said = page === 'next' ? `${plural(added.length, 'more result')} added.` : patch.hidEveryMatch ? 'No matches with these filters. Matches exist outside them.'
      : rows.length === 0 ? `${empty.title}. ${empty.text}`.trim()
        : `${plural(rows.length, 'result')} listed. ${listingText({ rows: rows.length, total: result.output.total, more: continuation !== null, cut, stale: false })}.`;
    setPane(tab, patch, { announcement: said });
  }
  function refuse(tab: Tab, problem: Problem, page: 'first' | 'next') {
    // An expired page token ends paging. The rows stay, marked, until the user loads the current ones.
    const token = page === 'next' && problem.kind === 'failed' ? {} : { continuation: null };
    setPane(tab, { phase: 'ready', problem, ...token }, { announcement: `${problem.title}. ${problem.text}` });
  }

  type Run = {
    /** Repeats a reading at its revisions. */
    was?: Kept;
    /** Keeps the present rows on screen until the new ones arrive, and carries over the citations that are still listed. */
    keep?: boolean;
    /** The refresh that ended just before. */
    refreshed?: RefreshOutcome['finished'];
  };
  /**
   * What the service needs to know of a refresh to say that its answer is current. It takes that only with a search
   * of a whole base in which every folder was refreshed. For any other question this is empty.
   */
  function refreshOf(sent: Asked, finished: RefreshOutcome['finished']): FolderRefresh[] {
    const list = state.scopes.list, folders = baseFolders(sent.base, list), jobs: FolderRefresh[] = [];
    if (sent.operation.op !== 'search' || isPartial(sent.base, sent.locations, list)) return [];
    for (const { index_id, job_id, attempt, publication } of finished) {
      if (publication !== null && folders.some(folder => folder.id === index_id)) jobs.push({ index_id, job_id, attempt, publication });
    }
    return jobs.length === folders.length ? jobs.sort((one, other) => one.index_id < other.index_id ? -1 : 1) : [];
  }
  /** Asks the question of one tab from its first page. One signal covers its pages and what follows from them. */
  async function run(tab: Tab, { was, keep = false, refreshed = [] }: Run = {}): Promise<void> {
    if (tab === 'find' && checkSavedExpression) {
      if (!await validateSavedExpression()) return;
      if (state.findMode === 'plain') was = undefined;
    }
    const sent = request(tab), old = state.panes[tab], oldRows = 'rows' in old && keep ? old.rows : [];
    if (!was) delete kept[tab];
    if (sent === null) { if (state.base === null) setPane(tab, { ...emptyPane(tab), problem: CHOOSE }); return; }
    const read = begin(tab), asked = signature(sent)!;
    const carried = keep && 'checked' in old ? oldRows.filter(row => old.checked.includes(row.key)).map(row => row.identity) : null;
    const preview = keep ? old.preview : null, opened = preview && oldRows.find(row => row.key === preview.row)?.identity;
    end(`preview:${tab}`);
    const { [tab]: said, ...others } = state.returned, returned = was && said ? { ...others, [tab]: said } : others;
    if (keep) setPane(tab, { phase: 'loading', sent, asked, problem: null, continuation: null }, { returned });
    else setPane(tab, { ...emptyPane(tab), phase: 'loading', sent, asked, ...(tab === 'map' ? { origin: state.map.derived } : {}) }, { returned, ...(was || tab !== state.tab ? {} : { showing: 'list' }) });
    const refresh = refreshOf(sent, refreshed), first = { ...sent, ...(was ? { context: was.context } : {}) };
    let reply = await ask(read, refresh.length ? { ...first, refresh } : first, NAMES[tab]);
    // The folders of the base changed since the refresh. The question itself is still good.
    if (refresh.length && reply && 'problem' in reply && reply.failure?.kind === 'refused' && reply.failure.code === 'invalid_arguments') reply = await ask(read, first, NAMES[tab]);
    if (reply === null) return;
    const problem = 'problem' in reply ? reply.problem : was && !sameContext(reply.value.context, was.context) ? CHANGED : null;
    if (problem || 'problem' in reply) {
      // The positions still mean something after a failure that can pass. A changed revision ends them.
      if (problem!.kind !== 'failed') delete kept[tab];
      refuse(tab, problem!, 'first');
      return;
    }
    accept(tab, reply.value, 'first', carried);
    if (was) { await replay(tab, was, read); return; }
    const now = state.panes[tab], rows = 'rows' in now ? now.rows : [];
    if (keep) {
      const row = opened ? rows.find(item => item.identity === opened) : undefined;
      if (row?.source) void openRow(row, tab, state.showing === 'preview');
      else if (preview) setPreview(tab, null, tab === state.tab ? { showing: 'list' } : {});
      return;
    }
    // Beside the list there is room for a preview, so the first result opens. In one column the list stays.
    if (rows[0]?.source && state.layout === 'wide') void openRow(rows[0], tab, false);
  }
  /** Goes on to the page of the earlier visit. */
  async function replay(tab: Tab, was: Kept, read: AbortController) {
    const wanted = Math.min(was.pages, MOST_PAGES);
    for (let page = 1; page < wanted && state.panes[tab].continuation !== null; page++) if (!await nextPage(tab, read)) break;
    if (!disposed && !read.signal.aborted) endReplay(tab, was);
  }
  /** Opens the row of the earlier visit again, and says what did not come back. */
  function endReplay(tab: Tab, was: Kept) {
    const wanted = Math.min(was.pages, MOST_PAGES), now = state.panes[tab], rows = 'rows' in now ? now.rows : [], row = typeof was.opened === 'number' ? rows[was.opened] : undefined, marked = kept[tab]?.checked ?? [];
    delete kept[tab];
    const lost = [
      now.pages < wanted ? `Only ${now.pages} of ${plural(wanted, 'page')} could be read again.` : was.pages > wanted ? `Only the first ${wanted} pages were read again.` : '',
      marked.some(key => !rows[key]?.source) ? 'Citations that you chose on the other pages are no longer checked.' : '',
      was.opened !== null && !row?.source ? 'The source that was open is closed.' : '',
    ].filter(Boolean).join(' ');
    setPane(tab, { scroll: was.scroll }, lost ? { returned: { ...state.returned, [tab]: lost } } : {});
    if (row?.source && now.preview === null) void openRow(row, tab, false);
  }
  async function nextPage(tab: Tab, read: AbortController): Promise<boolean> {
    const { sent, context, continuation } = state.panes[tab];
    if (sent === null || context === null || continuation === null) return false;
    setPane(tab, { phase: 'more', problem: null });
    const reply = await ask(read, { ...sent, continuation, context }, NAMES[tab]);
    if (reply === null) return false;
    // Never mix two revisions in one list, even if a token were accepted.
    const problem = 'problem' in reply ? reply.problem : sameContext(reply.value.context, context) ? null : CHANGED;
    if (problem || 'problem' in reply) { refuse(tab, problem!, 'next'); return false; }
    accept(tab, reply.value, 'next', null);
    return true;
  }
  function more() {
    const { tab } = state, pane = state.panes[tab];
    if (pane.phase === 'ready' && pane.continuation !== null && pane.asked === signature(request(tab))) void nextPage(tab, begin(tab));
  }
  /** Asks the tab's question unless its answer, or the read that is running, is for the same one. */
  async function ensure(tab: Tab): Promise<void> {
    // Without the folder list no file can be named. The read of the list asks the question when it is done.
    if (state.scopes.list === null) { if (state.scopes.phase === 'failed') again(); return; }
    if (tab === 'find' && checkSavedExpression && !await validateSavedExpression()) return;
    const asked = signature(request(tab)), pane = state.panes[tab], was = kept[tab];
    if (asked === null || pane.asked === asked && (pane.phase === 'loading' || pane.phase === 'more')) return;
    if (was?.asked === asked) await run(tab, { was }); else if (pane.asked !== asked) await run(tab);
  }
  /** The question or its scope changed: positions and answers of the earlier one mean nothing now. */
  function changeQuestion(tabs: readonly Tab[], patch: Partial<State>) {
    const panes = { ...state.panes };
    for (const tab of tabs) { delete kept[tab]; end(tab); end(`preview:${tab}`); Object.assign(panes, { [tab]: emptyPane(tab) }); }
    set({ ...patch, panes });
  }

  // Previews
  const openRow = (row: EvidenceRow, tab: Tab = state.tab, show = true) => openSource(row.source!, { row: row.key, others: row.others, tab, show });
  async function openSource(source: Source, { row = null, others = [], tab = state.tab, show = true }: { row?: number | null; others?: readonly Source[]; tab?: Tab; show?: boolean } = {}) {
    const pane = state.panes[tab];
    if (pane.sent === null || pane.status === null || pane.context === null) return;
    const read = begin(`preview:${tab}`);
    const blank: Preview = { source, others: [...others], row, phase: 'loading', pages: [], status: null, continuation: null, problem: null, original: null, copied: null };
    setPreview(tab, blank, show ? { showing: 'preview' } : {});
    await loadPreview(tab, blank, read);
  }
  /**
   * A file read sends the context of the list back unchanged. The answer must name the folder that holds the file,
   * and this file at the revision of the citation, also on a later page, or it is not shown.
   */
  async function loadPreview(tab: Tab, preview: Preview, read: AbortController) {
    const { sent, status, context } = state.panes[tab], { source, continuation } = preview;
    if (sent === null || context === null) return;
    const update = (patch: Partial<Preview>, more?: Partial<State>) => {
      const current = state.panes[tab].preview;
      if (current) setPreview(tab, { ...current, ...patch }, more);
    };
    const fail = (problem: Problem) => update({ phase: preview.pages.length ? 'ready' : 'failed', problem, continuation: null },
      tab === state.tab ? { announcement: `${problem.title}. ${problem.text}` } : {});
    const input = previewInput(source, status && folderName(status, source.at.index_id), state.scopes.list);
    if (input === null) { fail(UNNAMED); return; }
    const reply = await ask(read, { base: sent.base, locations: sent.locations, operation: { op: 'read', input }, context, ...(continuation === null ? {} : { continuation }) }, 'The preview');
    if (reply === null) return;
    if ('problem' in reply) { fail(reply.failure && previewProblem(reply.failure) || reply.problem); return; }
    const { result, status: own, continuation: next = null } = reply.value;
    if (result.op !== 'read' || !answersFor(result.output, reply.value, context, input, source)) { fail(CHANGED); return; }
    update({ phase: 'ready', pages: [...preview.pages, result.output], status: own, continuation: next, problem: null });
  }
  function morePreview() {
    const { tab } = state, { preview } = state.panes[tab];
    if (!preview?.continuation || preview.phase !== 'ready') return;
    const next: Preview = { ...preview, phase: 'loading', problem: null };
    setPreview(tab, next);
    void loadPreview(tab, next, begin(`preview:${tab}`));
  }

  // Scopes and the first screen
  async function loadScopes(read: AbortController = begin('scopes')): Promise<boolean> {
    const reply = await answer(read, host.scopes(read.signal), 'The folder list');
    if (reply === null) return false;
    if (reply.kind !== 'ok') { set({ scopes: { phase: 'failed', list: state.scopes.list, problem: problemOf(reply, 'The folder list') } }); return false; }
    set({ scopes: { phase: 'ready', list: reply.value, problem: null } });
    return true;
  }
  /** Reads the folder list again and goes on with whatever the user asked. */
  function again() {
    if (state.access === 'ended') return;
    set({ access: 'open', check: null, scopes: { phase: 'loading', list: null, problem: null } });
    void reopen();
  }
  /** One folder and no group: nothing to ask. Otherwise the user chooses. */
  function onlyScope(): EvidenceBase | null {
    const list = state.scopes.list;
    return list && list.complete && list.folders.length === 1 && list.groups.length === 0 ? folderBase(list.folders[0]!.name) : null;
  }
  function setWhere(base: EvidenceBase | null, locations: LocationRequest) {
    changeQuestion(ALL, { base, locations, note: null, showing: 'list', dialog: null, overview: { component: null, at: null, focus: state.overview.focus } });
    void ensure(state.tab);
  }
  async function start(opening: Opening | null) {
    const saved = savedView(host.loadState());
    checkSavedExpression = false;
    first = true;
    left = false;
    waiting = opening;
    set({ access: 'open', check: null, scopes: { phase: 'loading', list: null, problem: null }, showing: 'list', announcement: '' });
    if (saved) {
      const { tab, base, locations, overview, find, map, filters, positions, unkept } = saved, { expression, ...plain } = find;
      checkSavedExpression = expression?.mode === 'expression' && expression.fields !== null;
      set({ tab, base, locations, overview: { component: null, at: null, focus: overview.focus }, find: { ...plain, derived: null }, map: { ...map, derived: null }, filters,
        findMode: expression?.mode ?? 'plain', expression: { ...initialExpression(), draft: expression?.draft ?? '', fields: expression?.fields ?? null },
        returned: Object.fromEntries(unkept.map(name => [name, NOT_KEPT[name]])) });
      for (const name of ALL) { const own = positions[name], asked = signature(request(name)); if (own && asked) kept[name] = { ...own, asked }; }
    }
    await reopen();
  }

  function open(opening: Opening) {
    if (disposed || state.access === 'ended') return;
    if (first || state.access === 'checking') { waiting = opening; return; }
    const { search, target } = opening, patch: Partial<State> = { note: opening.note ?? null, dialog: null, showing: 'list' };
    if (opening.base !== undefined) Object.assign(patch, { base: opening.base, locations: opening.locations ?? {}, overview: { component: null, at: null, focus: null } });
    if (search) {
      end('expression');
      endSavedExpressionCheck();
      end('expression-suggestion');
      patch.completion = null;
      patch.tab = 'find';
      patch.findMode = 'plain';
      patch.expression = { ...state.expression, pending: false, error: null, failure: null };
      patch.filters = search.filters;
      patch.find = { query: search.query, asked: search.query, derived: null, match: search.match, kind: search.kind, order: search.order, limit: search.limit ?? null, detail: search.detail ?? false };
    } else if (target) {
      const asked = target.kind === 'change' ? target.change : target.target;
      patch.tab = 'map';
      patch.map = { ...state.map, query: asked, asked, derived: null, change: target.kind === 'change' };
    } else if (opening.tab) patch.tab = opening.tab;
    changeQuestion(opening.base !== undefined ? ALL : [patch.tab ?? state.tab], patch);
    if (state.base === null) {
      const base = opening.base === null ? null : onlyScope();
      if (base) set({ base }); else { setPane(state.tab, { problem: CHOOSE }); return; }
    }
    void ensure(state.tab);
  }

  function endSavedExpressionCheck() {
    checkSavedExpression = false;
    end('saved-expression');
  }
  /** The host record is structurally checked. Core checks restored fields before any evidence read. */
  async function validateSavedExpression(): Promise<boolean> {
    const fields = state.expression.fields;
    if (fields === null) { endSavedExpressionCheck(); return true; }
    const what = 'The saved expression', read = begin('saved-expression');
    const reply = await answer(read, host.expression({ op: 'format', fields }, read.signal), what);
    if (reply === null) return false;
    if (reply.kind !== 'ok' && reply.kind !== 'not_served') {
      refuse('find', problemOf(reply, what) ?? UNEXPECTED, 'first');
      return false;
    }
    endSavedExpressionCheck();
    if (reply.kind === 'not_served' || 'error' in reply.value) changeQuestion(['find'], { findMode: 'plain', expression: initialExpression() });
    return true;
  }

  // Controls
  function selectTab(tab: Tab) {
    if (tab === state.tab || state.access === 'ended') return;
    // An empty box takes the question of the tab the user comes from. It is not sent.
    const from = state.tab === 'overview' || state.tab === 'find' && state.findMode === 'expression' ? null : state[state.tab];
    const patch: Partial<State> = tab !== 'overview' && !(tab === 'find' && state.findMode === 'expression') && state[tab].query === '' && from?.query
      ? { [tab]: { ...state[tab], query: from.query, derived: from.derived } } : {};
    if (state.expression.pending) {
      end('expression');
      patch.expression = { ...state.expression, pending: false };
    }
    dismissCompletion();
    endDialog();
    set({ tab, showing: 'list', dialog: null, ...patch });
    void ensure(tab);
  }
  function setFindMode(mode: State['findMode']) {
    if (mode === state.findMode || state.access !== 'open') return;
    end('expression');
    endSavedExpressionCheck();
    dismissCompletion();
    endDialog();
    changeQuestion(['find'], { findMode: mode, find: { ...state.find, asked: null },
      expression: { ...initialExpression(), draft: state.expression.draft }, dialog: null, showing: 'list', note: null, announcement: '' });
  }
  function setQuery(tab: ListTab, query: string) {
    if (tab === 'find' && state.findMode === 'expression') {
      end('expression');
      set({ expression: { ...state.expression, draft: query, pending: false, error: null, failure: null }, announcement: '' });
      return;
    }
    set({ [tab]: { ...state[tab], query, derived: null } } as Partial<State>);
  }
  function dismissCompletion() {
    end('expression-suggestion');
    pendingCompletion = null;
    if (state.completion) set({ completion: null });
  }
  async function suggestExpression(text: string, caret: number | null) {
    if (caret === null || state.tab !== 'find' || state.findMode !== 'expression' || state.access !== 'open' || state.dialog || state.expression.error) return;
    const offer = completionAt(text, caret);
    if (offer && pendingCompletion?.offer.check === offer.check) {
      Object.assign(pendingCompletion, { text, offer });
      return;
    }
    dismissCompletion();
    if (!offer) return;
    if (checkedCompletion?.check === offer.check) {
      if (checkedCompletion.valid) set({ completion: offer });
      return;
    }
    const probe = { text, offer };
    pendingCompletion = probe;
    const read = begin('expression-suggestion');
    const reply = await answer(read, host.expression({ op: 'parse', expr: offer.check }, read.signal), 'Expression suggestions');
    if (probe !== pendingCompletion) return;
    pendingCompletion = null;
    end('expression-suggestion');
    if (reply?.kind !== 'ok') return;
    const valid = !('error' in reply.value);
    checkedCompletion = { check: offer.check, valid };
    if (valid && probe.text === state.expression.draft) set({ completion: probe.offer });
  }
  function moveCompletion(direction: -1 | 1): boolean {
    const offer = state.completion;
    if (!offer) return false;
    const first = direction > 0 ? 0 : offer.choices.length - 1;
    const next = offer.active === null ? first : (offer.active + direction + offer.choices.length) % offer.choices.length;
    set({ completion: { ...offer, active: next } });
    return true;
  }
  function takeCompletion(index: number | null): number | null {
    const offer = state.completion, chosen = index === null ? undefined : offer?.choices[index];
    if (!offer || !chosen) return null;
    const text = state.expression.draft, insert = chosen.word;
    dismissCompletion();
    setQuery('find', text.slice(0, offer.start) + insert + text.slice(offer.end));
    return offer.start + insert.length;
  }
  function correctExpression() {
    const { draft, error } = state.expression;
    if (error?.replacement == null) return;
    const span = expressionSpan(draft, error);
    if (span) setQuery('find', draft.slice(0, span[0]) + error.replacement + draft.slice(span[1]));
  }
  async function submitExpression() {
    if (state.access !== 'open') return;
    dismissCompletion();
    endSavedExpressionCheck();
    const draft = state.expression.draft, read = begin('expression');
    changeQuestion(['find'], { expression: { ...initialExpression(), draft, pending: true }, showing: 'list', note: null, announcement: '' });
    const reply = await answer(read, host.expression({ op: 'parse', expr: draft }, read.signal), 'The search expression');
    if (reply === null) return;
    end('expression');
    const next = { ...state.expression, pending: false };
    if (reply.kind !== 'ok') {
      set({ expression: { ...next, failure: problemOf(reply, 'The search expression') ?? UNEXPECTED } });
    } else if ('error' in reply.value) {
      set({ expression: { ...next, error: reply.value.error } });
    } else {
      searchExpression(draft, reply.value.fields);
    }
  }
  function searchExpression(draft: string, fields: ExpressionFields) {
    endSavedExpressionCheck();
    changeQuestion(['find'], { expression: { ...initialExpression(), draft, fields }, showing: 'list', note: null });
    if (state.base === null) setPane('find', { problem: CHOOSE });
    void ensure('find');
  }
  function submit(tab: ListTab) {
    if (tab === 'find' && state.findMode === 'expression') { void submitExpression(); return; }
    const query = state[tab].query.trim();
    if (query === '') { set({ announcement: tab === 'find' ? 'Type what to find.' : 'Type a symbol, a path or a requirement ID.' }); return; }
    if (new TextEncoder().encode(query).length > 512) {
      setPane(tab, { problem: { kind: 'input', title: 'This question is too long', text: 'Use at most 512 characters.', action: null } }); return;
    }
    // The page size and detail of an opening belong to its question. Another question takes the user's own.
    const own = tab === 'find' && query !== state.find.asked ? { limit: null, detail: false } : {};
    changeQuestion([tab], { [tab]: { ...state[tab], ...own, query, asked: query }, note: null } as Partial<State>);
    void ensure(tab);
  }
  function cancel() {
    const { tab } = state, { phase, sent, asked } = state.panes[tab];
    const problem: Problem = { kind: 'failed', title: `${NAMES[tab]} cancelled`, text: 'Your question is kept.', action: 'retry' };
    if (state.access === 'checking') { end('check'); set({ check: { ...problem, title: 'Access was not checked', text: 'Your results are kept and stay hidden until AIRK has checked them.' } }); return; }
    end(tab);
    if (tab === 'find') end('saved-expression');
    if (state.scopes.list === null) { end('scopes'); set({ scopes: { phase: 'failed', list: null, problem } }); return; }
    const was = kept[tab];
    setPane(tab, phase === 'more' ? { phase: 'ready' } : { ...emptyPane(tab), sent, asked, problem });
    if (phase === 'more' && was) endReplay(tab, was);
  }
  function retry() {
    if (state.access === 'checking') void check();
    else if (state.tab === 'find' && state.findMode === 'expression' && state.expression.failure) void submitExpression();
    else if (state.scopes.list === null) again();
    else if (kept[state.tab]) void ensure(state.tab);
    else void run(state.tab);
  }
  function setOrder(order: ResultOrder) {
    const tab = state.tab as ListTab;
    set({ [tab]: { ...state[tab], order } } as Partial<State>);
    void ensure(tab);
  }
  function savePreferences(patch: Partial<Preferences>) {
    const preferences = { ...state.preferences, ...patch };
    host.savePreferences(preferences);
    set({ preferences });
  }
  function setPageSize(size: PageSize) {
    if (state.tab === 'find') set({ find: { ...state.find, limit: null } });
    savePreferences(state.tab === 'map' ? { per_page_map: size } : { per_page_find: size });
    void ensure(state.tab);
  }
  function setFilters(filters: ResultFilters, more: Partial<State> = {}) { set({ filters, ...more }); void ensure(state.tab); }
  function removeChip({ field, value }: Chip) {
    const rest = (state.filters[field] as string[] | undefined ?? []).filter(item => item !== value);
    const { [field]: _, ...others } = state.filters;
    setFilters(rest.length ? { ...others, [field]: rest } : others);
  }
  /** Clears the filters and the match options. Where stays. */
  function clearFilters() {
    setFilters({}, { find: { ...state.find, match: 'terms', kind: null }, map: { ...state.map, focus: null } });
  }
  function toggle(row: EvidenceRow) {
    const tab = state.tab as ListTab, was = kept[tab], flip = (keys: readonly number[]) => keys.includes(row.key) ? keys.filter(key => key !== row.key) : [...keys, row.key];
    // While the pages of an earlier visit come back, its marks are still to be set. This one is the user's newer word.
    if (was?.checked) kept[tab] = { ...was, checked: flip(was.checked) };
    setPane(tab, { checked: flip(state.panes[tab].checked) });
  }
  function showOverview(overview: State['overview']) { set({ overview, showing: 'list' }); void ensure('overview'); }

  // Dialogs
  function endDialog() { endAll('tree:'); end('briefing'); end('group'); end('action'); end('builder'); }
  function setDialog(dialog: Dialog | null) { endDialog(); set({ dialog }); }
  const patchDialog = <K extends Dialog['kind']>(kind: K, patch: Partial<Extract<Dialog, { kind: K }>>) => {
    if (state.dialog?.kind === kind) set({ dialog: { ...state.dialog, ...patch } as Dialog });
  };

  async function builderAnswer(request: ExpressionRequest) {
    const read = begin('builder');
    const reply = await answer(read, host.expression(request, read.signal), 'The query builder');
    if (!reply || state.dialog?.kind !== 'builder') return null;
    end('builder');
    return reply.kind === 'ok' ? reply.value : {
      error: { code: 'unrepresentable' as const, message: problemOf(reply, 'The query builder')?.text || 'AIRK could not check the expression. Try again.' },
    };
  }
  async function openBuilder() {
    if (state.access !== 'open' || state.findMode !== 'expression') return;
    dismissCompletion();
    const { draft } = state.expression;
    setDialog(newBuilder(undefined, draft.trim() ? 'opening' : 'editing'));
    if (!draft.trim()) return;
    const parsed = await builderAnswer({ op: 'parse', expr: draft });
    if (!parsed) return;
    if ('error' in parsed) {
      set({ dialog: { ...blockedBuilder(parsed.error.message), problem: parsed.error } });
    } else if (!representable(parsed.fields)) {
      set({ dialog: blockedBuilder('The controls cannot represent a language or file type in this expression. Edit the expression or start over.') });
    } else {
      set({ dialog: newBuilder(parsed.fields) });
      await formatBuilder();
    }
  }
  async function formatBuilder() {
    if (state.dialog?.kind !== 'builder' || state.dialog.phase !== 'editing') return;
    const { draft, original } = state.dialog;
    end('builder');
    end('action');
    const fields = editedFields(draft, original);
    if ('code' in fields) {
      patchDialog('builder', { problem: fields, preview: null, pending: false, copied: null });
      return;
    }
    patchDialog('builder', { problem: null, preview: null, pending: true, copied: null });
    const result = await builderAnswer({ op: 'format', fields });
    if (result) patchDialog('builder', { pending: false, ...('error' in result ? { problem: result.error } : { preview: result }) });
  }
  function changeBuilder(patch: Partial<BuilderFields>) {
    if (state.dialog?.kind !== 'builder' || state.dialog.phase !== 'editing') return;
    patchDialog('builder', { draft: { ...state.dialog.draft, ...patch } });
    void formatBuilder();
  }
  function editBuilderExpression() {
    const dialog = state.dialog;
    if (dialog?.kind !== 'builder' || dialog.phase !== 'blocked') return;
    // The main input owns the original draft and the only editable expression.
    endDialog();
    const error = dialog.problem?.code === 'unrepresentable' ? null : dialog.problem;
    if (error) changeQuestion(['find'], { dialog: null, showing: 'list', expression: { ...initialExpression(), draft: state.expression.draft, error } });
    else set({ dialog: null });
  }
  function applyBuilder() {
    const dialog = state.dialog;
    if (dialog?.kind !== 'builder' || dialog.pending || !dialog.preview) return;
    setDialog(null);
    searchExpression(dialog.preview.expr, dialog.preview.fields);
  }
  async function copyBuilder() {
    const dialog = state.dialog;
    if (dialog?.kind !== 'builder' || dialog.pending || !dialog.preview) return;
    const result = await copied(dialog.preview.expr);
    if (result !== null) patchDialog('builder', { copied: result });
  }

  // Where to search
  const whereDialog = (): WhereDialog | null => state.dialog?.kind === 'where' ? state.dialog : null;
  function openWhere(reason: Problem | null = null) {
    const list = state.scopes.list;
    // Lost access took the folder list along. It is read again before anything can be chosen from it.
    if (list === null) {
      if (state.access === 'ended') return;
      set({ scopes: { phase: 'loading', list: null, problem: null } });
      void loadScopes().then(ready => { if (ready) openWhere(reason); });
      return;
    }
    const source = host.activeSource?.() ?? null, folder = source && baseFolders(state.base, list).find(item => item.id === source.at.index_id);
    setDialog({ kind: 'where', draft: draftOf(state.base, state.locations, list), view: 'all', filter: '', shown: PLACES_SHOWN, branches: {}, expanded: [], members: {}, restarted: false, passing: null,
      active: source && folder ? { folder: folder.name, at: source.at, unsaved: source.unsaved } : null, save: false, name: '', saving: false, problem: null, reason });
    loadShown();
  }
  /** The first level, and the flat list that the present view shows. */
  function loadShown() {
    const where = whereDialog();
    if (!where) return;
    void loadBranch('');
    if (where.view === 'repositories') void loadBranch('repositories');
    if (where.filter !== '') void loadBranch('names');
  }
  const parentOf = (key: string, where: WhereDialog): LocationRow | null =>
    Object.values(where.branches).flatMap(branch => branch.rows).find(row => atKey(row.at) === key) ?? null;
  const isFlat = (key: string) => key === 'repositories' || key === 'names';
  function treeRequest(where: WhereDialog, key: string, continuation: string | null): LocationTreeRequest {
    const flat = isFlat(key), parent = key === '' || flat ? null : parentOf(key, where);
    return {
      base: where.draft.base!, locations: {},
      input: {
        ...(parent ? { parent: { folder: where.members[parent.at.index_id]?.name ?? '', path: parent.path || '.' } } : {}),
        depth: flat ? NAMES_DEPTH : 1, repositories_only: key === 'repositories', limit: flat ? NAMES_PAGE : TREE_PAGE,
      },
      ...(continuation === null ? {} : { continuation }),
    };
  }
  /** Two revisions of one folder would draw a tree that never existed. A branch names only the folder it was read from. */
  const otherRevision = (members: WhereDialog['members'], { status }: LocationTreeReply) =>
    status.members.some(({ index_id, revision }) => (members[index_id]?.revision ?? revision) !== revision);
  const namedIn = ({ status }: LocationTreeReply): WhereDialog['members'] =>
    Object.fromEntries(status.members.map(({ index_id, name, revision }) => [index_id, { name, revision }]));
  const joined = (rows: readonly LocationRow[], { rows: more, status, total, continuation = null }: LocationTreeReply): Branch =>
    ({ phase: 'ready', rows: [...rows, ...more], total, continuation, status, problem: null });
  /** The dialog without a row of its tree. A `problem` says why there is none. */
  const withoutTree = (dialog: Dialog | null, problem: Problem | null = null): Dialog | null => dialog?.kind !== 'where' ? dialog
    : { ...dialog, expanded: [], members: {}, branches: problem ? { '': { phase: 'failed', rows: [], total: null, continuation: null, status: null, problem } } : {} };
  /**
   * Reads every list of "Where to search" that is in memory again, as far as it was read before. Null: the lists are of now, and the
   * draft, the open branches and the position are as before. Undefined: access is lost, or the page went away again.
   */
  async function rereadTree(read: AbortController): Promise<Problem | null | undefined> {
    const where = whereDialog(), branches: WhereDialog['branches'] = {};
    if (!where || where.draft.base === null) return null;
    let { members } = where;
    for (const [key, old] of Object.entries(where.branches)) {
      // A list that failed holds no row.
      if (old.phase === 'failed' && old.rows.length === 0) { branches[key] = old; continue; }
      let branch: Branch | null = null;
      do {
        const reply: HostReply<LocationTreeReply> | null = await answer(read, host.tree(treeRequest(where, key, branch?.continuation ?? null), read.signal), 'The list of locations');
        if (reply === null) return undefined;
        if (reply.kind !== 'ok') return problemOf(reply, 'The list of locations') ?? UNEXPECTED;
        if (!soundTree(reply.value)) return UNEXPECTED;
        if (otherRevision(members, reply.value)) return CHANGED;
        members = { ...members, ...namedIn(reply.value) };
        branch = joined(branch?.rows ?? [], reply.value);
      } while (branch.continuation !== null && branch.rows.length < old.rows.length);
      branches[key] = branch;
    }
    patchDialog('where', { branches, members });
    return null;
  }
  async function loadBranch(key: string, next = false): Promise<boolean> {
    const where = whereDialog();
    if (!where || where.draft.base === null) return false;
    const old = next ? where.branches[key] : undefined, read = begin(`tree:${key}`);
    const loaded = { rows: old?.rows ?? [], total: old?.total ?? null, status: old?.status ?? null, continuation: old?.continuation ?? null };
    const put = (branch: Branch, more: Partial<WhereDialog> = {}) => {
      const now = whereDialog();
      if (now) set({ dialog: { ...now, ...more, branches: { ...now.branches, [key]: branch } } });
    };
    put({ ...loaded, phase: 'loading', problem: null });
    const reply = await answer(read, host.tree(treeRequest(where, key, loaded.continuation), read.signal), 'The list of locations');
    const now = whereDialog();
    if (reply === null || !now) return false;
    if (reply.kind !== 'ok' || !soundTree(reply.value)) {
      const problem = reply.kind === 'ok' ? UNEXPECTED : problemOf(reply, 'The list of locations');
      if (problem?.kind === 'changed') restartTree(); else put({ ...loaded, phase: 'failed', problem });
      return false;
    }
    if (otherRevision(now.members, reply.value)) { restartTree(); return false; }
    put(joined(loaded.rows, reply.value), { members: { ...now.members, ...namedIn(reply.value) } });
    return true;
  }
  function restartTree() {
    endAll('tree:');
    patchDialog('where', { branches: {}, expanded: [], members: {}, restarted: true });
    loadShown();
  }
  function whereBase(base: EvidenceBase) {
    if (!whereDialog()) return;
    endAll('tree:');
    end('group');
    patchDialog('where', { draft: { base, entire: true, choices: [], unresolved: [] }, branches: {}, expanded: [], members: {}, restarted: false, passing: null, active: null, problem: null, filter: '', shown: PLACES_SHOWN, saving: false });
    loadShown();
  }
  function whereView(view: WhereDialog['view']) {
    patchDialog('where', { view, shown: PLACES_SHOWN });
    if (view === 'repositories' && !whereDialog()?.branches.repositories) void loadBranch('repositories');
  }
  function whereFilter(filter: string) {
    patchDialog('where', { filter, shown: PLACES_SHOWN });
    if (filter !== '' && !whereDialog()?.branches.names) void loadBranch('names');
  }
  function morePlaces() {
    const where = whereDialog();
    if (where) patchDialog('where', { shown: where.shown + PLACES_SHOWN });
  }
  function expand(row: LocationRow) {
    const where = whereDialog(), key = atKey(row.at);
    if (!where) return;
    const opened = where.expanded.includes(key);
    patchDialog('where', { expanded: opened ? where.expanded.filter(item => item !== key) : [...where.expanded, key] });
    if (!opened && !where.branches[key]) void loadBranch(key);
  }
  /** Any change to the draft ends a save that is on its way: its answer belongs to the earlier draft. */
  function setDraft(change: (draft: WhereDraft) => WhereDraft, passing: string | null = null) {
    const where = whereDialog();
    if (!where) return;
    end('group');
    patchDialog('where', { draft: change(where.draft), passing, problem: null, saving: false });
  }
  /**
   * `through`: from the list of modes, whose arrow keys choose every mode that they pass. "Include subtree" ends "Entire
   * selection", and going on to a mode that does not end it gives it back, until the user leaves the list.
   */
  function choosePlace(row: LocationRow, mode: ChoiceMode | null, through = false) {
    const where = whereDialog(), folder = where?.members[row.at.index_id], key = atKey(row.at);
    if (!where || !folder) return;
    const entire = where.draft.entire || through && where.passing === key;
    setDraft(draft => choose({ ...draft, entire }, choiceOf(row, folder.name), mode), through && entire ? key : null);
  }
  const leavePlace = () => { if (whereDialog()?.passing != null) patchDialog('where', { passing: null }); };
  const removeUnresolved = (index: number) => setDraft(draft => ({ ...draft, unresolved: draft.unresolved.filter((_, at) => at !== index) }));
  /** The user says which folder an unqualified location means. */
  function placeUnresolved(index: number, name: string) {
    const wanted = whereDialog()?.draft.unresolved[index], folder = state.scopes.list?.folders.find(item => item.name === name);
    const choice = wanted && folder && choiceIn(folder, wanted.mode, wanted.at.path);
    if (choice) setDraft(draft => ({ ...draft, choices: [...draft.choices, choice], unresolved: draft.unresolved.filter((_, at) => at !== index) }));
    else patchDialog('where', { problem: `${name} has no source with this name. Choose another folder, or remove the location.` });
  }
  /** "This folder" and "This repository" of the active file. They add a choice that the user still reviews. */
  async function chooseActive(what: 'folder' | 'repository') {
    const active = whereDialog()?.active;
    if (!active) return;
    const say = (problem: string) => patchDialog('where', { problem });
    if (what === 'folder') {
      const place = folderOfFile(active.at, state.scopes.list);
      if (place) setDraft(draft => choose(draft, place, 'subtree')); else say('AIRK cannot name the folder of this file. Pick it in the list.');
      return;
    }
    const branch = () => whereDialog()?.branches.repositories;
    if (branch()?.phase !== 'ready') await loadBranch('repositories');
    // A nested checkout can be on a later page, so the nearest one is known only when the list is complete.
    for (let page = 1; page < REPOSITORY_PAGES && branch()?.phase === 'ready' && branch()!.continuation !== null; page++) if (!await loadBranch('repositories', true)) break;
    const known = branch();
    if (whereDialog()?.active !== active) return;
    const row = known?.phase === 'ready' && known.continuation === null && known.status && !isCut(known.status) ? repositoryOfFile(active.at, known.rows) : null;
    if (row) setDraft(draft => choose(draft, choiceOf(row, active.folder), 'repository'));
    else say('AIRK could not tell which repository holds this file. Choose This folder, or pick the repository in the list.');
  }
  async function applyWhere() {
    const where = whereDialog();
    if (!where || !canApply(where.draft) || where.saving) return;
    if (!where.save) { endDialog(); setWhere(where.draft.base, toRequest(where.draft)); return; }
    const name = where.name.trim(), list = state.scopes.list;
    if (name === '') { patchDialog('where', { problem: 'Give the group a name.' }); return; }
    if (list?.groups.some(group => group.name.toLowerCase() === name.toLowerCase())) { patchDialog('where', { problem: `A group named ${name} exists. Choose another name, or edit that group in Admin.` }); return; }
    const made = list ? groupRules(where.draft, list) : { problem: 'The folder list is not available.' };
    if ('problem' in made) { patchDialog('where', { problem: made.problem }); return; }
    const read = begin('group');
    patchDialog('where', { saving: true, problem: null });
    const reply = await answer(read, host.saveGroup({ id: null, name, rules: made.rules }, read.signal), 'Saving the group');
    if (reply === null) return;
    if (reply.kind !== 'ok') {
      const problem = problemOf(reply, 'Saving the group');
      patchDialog('where', { saving: false, problem: reply.kind === 'refused' && reply.message ? reply.message : problem ? `${problem.title}. ${problem.text}` : null });
      return;
    }
    // The same signal covers the new folder list, so this answer never replaces a newer choice.
    if (!await loadScopes(read)) { if (!read.signal.aborted) patchDialog('where', { saving: false, problem: `The group ${reply.value.name} is saved, but the folder list could not be read again.` }); return; }
    endDialog();
    setWhere(groupBase(reply.value.name), {});
  }
  /** One of several folders with the same name or path. Only the native candidates are offered. */
  function chooseCandidate(name: string, qualify = false) {
    if (!qualify) { setWhere(/^(folder|group):/.test(name) ? { kind: 'named', name } : folderBase(name), {}); return; }
    const named = (at: LocationSelector): LocationSelector => at.folder == null ? { ...at, folder: name.replace(/^folder:/, '') } : at;
    const { include, exclude } = state.locations;
    setWhere(state.base, { ...(include ? { include: include.map(arm => ({ ...arm, at: named(arm.at) })) } : {}), ...(exclude ? { exclude: exclude.map(named) } : {}) });
  }

  // Filters
  function filterDraft(): FilterDraft {
    const { filters, find, map } = state;
    return {
      categories: keptCategories(filters), languages: (filters.languages ?? []).join(', '), mode: filters.extensions?.length ? 'only' : 'exclude',
      only: (filters.extensions ?? []).join(', '), exclude: (filters.exclude_extensions ?? []).join(', '), match: find.match, kind: find.kind, focus: map.focus, problem: null,
    };
  }
  const setFilterDraft = (patch: Partial<FilterDraft>) => { if (state.dialog?.kind === 'filter') patchDialog('filter', { draft: { ...state.dialog.draft, problem: null, ...patch } }); };
  function applyFilter() {
    if (state.dialog?.kind !== 'filter') return;
    const { draft } = state.dialog, before = filterDraft(), made = filtersFrom(draft), now = state.filters;
    if (typeof made === 'string') { setFilterDraft({ problem: made }); return; }
    // What the user left alone keeps the form in which it came, for example a category that is both kept and excluded.
    const own = <F extends keyof ResultFilters>(...fields: F[]) => { for (const field of fields) { delete made[field]; if (now[field]?.length) made[field] = now[field]; } };
    if (CATEGORIES_SHOWN.every(item => draft.categories.includes(item) === before.categories.includes(item))) own('categories', 'exclude_categories');
    if (draft.languages === before.languages) own('languages');
    if (draft.only === before.only) own('extensions');
    if (draft.exclude === before.exclude) own('exclude_extensions');
    endDialog();
    set({ dialog: null });
    setFilters(made, { find: { ...state.find, match: draft.match, kind: draft.kind }, map: { ...state.map, focus: draft.focus } });
  }

  // Copies
  function openCitations() {
    const pane = state.panes[state.tab as ListTab], { sent, status } = pane;
    if (status === null || sent === null || sent.operation.op !== 'search' && sent.operation.op !== 'map' || pane.phase !== 'ready' && pane.phase !== 'more') return;
    const rows = pane.rows.filter(row => pane.checked.includes(row.key)), where = whereWords(sent.base, sent.locations, state.scopes.list), { input } = sent.operation;
    if (rows.length === 0) return;
    const filters = filterChips(input.filters).map(chip => chip.label), stale = pane.problem?.kind === 'changed';
    const listing = listingText({ rows: pane.rows.length, total: pane.total, more: pane.continuation !== null, cut: isCut(status), stale });
    const open = [
      ...pane.missing.map(item => missingText(item, status)), ...rows.flatMap(row => row.role === 'compatibility' ? [row.text] : []),
      ...(stale ? ['The index changed after these results were read.'] : []), ...(rows.some(row => row.role === 'test') ? ['No tests ran.'] : []),
    ];
    const title = 'query' in input ? input.query : input.subject.kind === 'target' ? input.subject.target : input.subject.change;
    const text = citationsMarkdown({ title, where: [where.name, where.detail].filter(Boolean).join(' · '), status, scopes: state.scopes.list,
      rows, filters, listing, listed: pane.rows.length, open: [...new Set(open)] });
    setDialog({ kind: 'citations', text, count: rows.length, copied: null, facts: [`${rows.length} selected`, where.name, filters.length ? plural(filters.length, 'filter') : 'No filters', listing] });
  }
  /** The first page of the service's own briefing. Later pages are not joined to it. */
  async function openBriefing() {
    const { base, locations } = state;
    if (base === null) { setPane('overview', { problem: CHOOSE }); return; }
    setDialog({ kind: 'briefing', phase: 'loading', text: '', problem: null, copied: null });
    const reply = await ask(begin('briefing'), { base, locations, operation: profile(true) }, 'The briefing');
    if (reply === null) return;
    if ('problem' in reply) { patchDialog('briefing', { phase: 'failed', problem: reply.problem }); return; }
    const { status, result, continuation = null } = reply.value;
    if (result.op !== 'overview') return;
    const where = whereWords(base, locations, state.scopes.list), name = [where.name, where.detail].filter(Boolean).join(' · ');
    patchDialog('briefing', { phase: 'ready', text: briefingMarkdown({ status, reply: result.output, more: continuation !== null, where: name, scopes: state.scopes.list }) });
  }
  /** Null when access was lost, or another action began, before the copy was done. */
  async function copied(text: string): Promise<boolean | null> {
    if (state.access !== 'open') return null;
    const read = begin('action'), done = await host.copy(text, read.signal).catch(() => false);
    return disposed || read.signal.aborted ? null : done;
  }
  /** The text is on the screen, so copying it needs no new read. */
  async function copyDialog(text: string) {
    const kind = state.dialog?.kind;
    if (kind !== 'citations' && kind !== 'briefing' && kind !== 'command') return;
    const done = await copied(text);
    if (done === null) return;
    patchDialog(kind, { copied: done });
    set({ announcement: done ? 'Copied.' : 'The text could not be copied. Select it and copy it yourself.' });
  }
  function locationText(source: Source): string {
    const path = displayAbsolutePath(source.at, state.scopes.list), pane = state.panes[state.tab];
    const file = path ?? `${pane.status ? folderName(pane.status, source.at.index_id) : ''}:${source.spelled ?? selectorPath(source.at, state.scopes.list) ?? source.at.path}`;
    if (source.location && 'Lines' in source.location) return `${file}:${source.location.Lines.start}`;
    const position = positionText(source.location, source.cells);
    return position ? `${file} (${position})` : file;
  }
  /** The preview says what happened, for a person who sees the page. The announcement says it to a screen reader. */
  async function copyLocation(source: Source): Promise<void> {
    const { tab } = state, opened = reads.get(`preview:${tab}`);
    const done = await copied(locationText(source));
    if (done === null || reads.get(`preview:${tab}`) !== opened) return;
    const announcement = done ? 'Location copied.' : 'The location could not be copied.', { preview } = state.panes[tab];
    if (preview && citationKey(preview.source) === citationKey(source)) setPreview(tab, { ...preview, copied: done, original: null }, { announcement });
    else set({ announcement });
  }
  async function openOriginal(source: Source): Promise<void> {
    if (state.access !== 'open') return;
    const { tab } = state, path = absolutePath(source.at, state.scopes.list), read = begin('action');
    const outcome = path === null ? { opened: false as const, reason: 'AIRK does not know where this folder is on this computer.' }
      : await host.openOriginal({ at: source.at, path, location: source.location }, read.signal).catch(() => ({ opened: false as const, reason: 'The original could not be opened.' }));
    const { preview } = state.panes[tab];
    if (disposed || read.signal.aborted || !preview || citationKey(preview.source) !== citationKey(source)) return;
    setPreview(tab, { ...preview, original: outcome.opened ? null : outcome.reason, copied: null }, { announcement: outcome.opened ? 'Original opened.' : outcome.reason });
  }

  // Refresh
  const refreshing = (): boolean => state.refresh?.phase === 'running' || state.refresh?.phase === 'cancelling';
  function requestRefresh() {
    const list = state.scopes.list, folders = baseFolders(state.base, list), { group } = baseScope(state.base, list);
    if (folders.length === 0 || refreshing()) return;
    if (isPartial(state.base, state.locations, list)) setDialog({ kind: 'refresh', folders, complete: !group || group.complete });
    else refresh(folders.map(folder => folder.id));
  }
  /** After an absence the jobs of a running refresh are followed further. */
  function followOn() {
    if (refreshing()) void follow(state.refresh!.progress.folders.map(folder => folder.id), state.refresh!.progress);
  }
  function refresh(folders: readonly string[]) {
    if (refreshing()) return;
    refreshCancel = new AbortController();
    set({ dialog: state.dialog?.kind === 'refresh' ? null : state.dialog, note: null, announcement: 'Refresh started. The earlier results stay on screen.',
      refresh: { phase: 'running', message: null, progress: { cancel: 'none', folders: folders.map(id => ({ id, job_id: null, state: 'waiting', phase: null, processed: null, total: null, paused: false, stalled: false })) } } });
    void follow(folders);
  }
  /** Follows a refresh to its end. After an absence the same jobs are followed further, and none is asked for twice. */
  async function follow(folders: readonly string[], from?: RefreshProgress) {
    const read = begin('refresh');
    const onProgress = (progress: RefreshProgress) => {
      if (disposed || read.signal.aborted || !state.refresh) return;
      set({ refresh: { ...state.refresh, progress, message: progress.cancel === 'refused' ? 'AIRK could not cancel every job. Those jobs go on, and this page follows them to their end.' : state.refresh.message } });
    };
    const reply = await answer(read, host.refresh(folders, { onProgress, signal: read.signal, cancel: refreshCancel.signal, ...(from ? { from } : {}) }), 'Refresh');
    if (reply === null || !state.refresh) return;
    if (reply.kind !== 'ok') {
      const problem = problemOf(reply, 'Refresh') ?? UNEXPECTED;
      set({ refresh: { ...state.refresh, phase: 'failed', message: `${problem.title}. ${problem.text} These are the earlier results.` }, announcement: `${problem.title}. ${problem.text}` });
      return;
    }
    const message = refreshMessage(reply.value), done = message === null && reply.value.finished.length > 0 ? refreshedText(reply.value) : null;
    // A finished refresh says so on the page, and not only to a screen reader. The note stays until the next question
    // or the next refresh. It says nothing about the results on screen: their reload starts below and may still fail.
    set({ refresh: message === null ? null : { ...state.refresh, phase: 'failed', message }, ...(done === null ? {} : { note: done }), announcement: message ?? done ?? '' });
    // Without a published index the same question would get the same answer, except an applied exclusion
    // can remove files or lift a policy block without naming a new publication revision on the job outcome.
    await reloadFrom(reply.value.finished.filter(item => item.publication !== null || item.work === 'applying_exclusion'));
  }
  /** Which folders were read again. The page has no count of changed files, and no time: it may hear of the end long after it. */
  function refreshedText({ finished }: RefreshOutcome): string {
    return `Refresh finished for ${listOf([...new Set(finished.map(item => state.scopes.list?.folders.find(folder => folder.id === item.index_id)?.name ?? 'a folder'))])}.`;
  }
  /** Names every folder that has no new index, and why. Null when each one published (or applied an exclusion). */
  function refreshMessage({ finished, failed }: RefreshOutcome): string | null {
    const name = (id: string) => state.scopes.list?.folders.find(folder => folder.id === id)?.name ?? 'A folder';
    const names = (reason: 'cancelled' | 'unknown') => listOf(failed.filter(item => item.reason === reason).map(item => name(item.id)));
    const unpublishedItems = finished.filter(item => item.publication === null && item.work !== 'applying_exclusion');
    const cancelled = names('cancelled'), unknown = names('unknown'), unpublished = listOf(unpublishedItems.map(item => name(item.index_id)));
    const earlier = [...failed.filter(item => item.reason !== 'unknown').map(item => name(item.id)), ...unpublishedItems.map(item => name(item.index_id))];
    const said = [
      ...failed.filter(item => item.reason === 'failed').map(item => {
        const git = gitFailureText(item.code);
        if (git) return `${name(item.id)}: ${git}`;
        const why = jobFailureText(item.code);
        return `${name(item.id)}: refresh failed${why ? `, because ${why}` : ''}.`;
      }),
      cancelled ? `${cancelled}: refresh cancelled.` : '', unknown ? `${unknown}: the answer was lost, so it is not known whether the refresh ran.` : '',
      unpublished ? `${unpublished}: the refresh ended without a new index.` : '',
      earlier.length ? `${listOf(earlier)} still ${earlier.length === 1 ? 'answers' : 'answer'} from the earlier index.` : '',
    ].filter(Boolean);
    return said.length ? said.join(' ') : null;
  }
  /**
   * Asks again where the answer used one of these folders. The open tab goes from page one, and its checked citations
   * stay only where the same content is still listed. Another tab is read when it is opened.
   */
  async function reloadFrom(refreshed: RefreshOutcome['finished']) {
    const ids = new Set(refreshed.map(item => item.index_id));
    const exclusionIds = new Set(refreshed.filter(item => item.work === 'applying_exclusion').map(item => item.index_id));
    const used = ALL.filter(tab => {
      const pane = state.panes[tab];
      if (pane.context?.publications.some(item => ids.has(item.index_id))) return true;
      if (pane.context === null && pane.sent && exclusionIds.size > 0) {
        return baseFolders(pane.sent.base, state.scopes.list).some(folder => exclusionIds.has(folder.id));
      }
      return false;
    });
    const others = used.filter(tab => tab !== state.tab);
    if (others.length) changeQuestion(others, {});
    if (used.includes(state.tab)) await run(state.tab, { keep: true, refreshed });
  }
  function cancelRefresh() {
    if (state.refresh?.phase !== 'running') return;
    const hasStoppable = state.refresh.progress.folders.some(folder =>
      folder.job_id !== null
      && (folder.state === 'queued' || folder.state === 'running')
      && folder.canStop !== false
      && folder.work !== 'applying_exclusion',
    );
    if (!hasStoppable) return;
    set({ refresh: { ...state.refresh, phase: 'cancelling' } });
    refreshCancel.abort();
  }

  /** The indexed target that a claim cites, `path:line` or the file of its subject, and its folder. Null when the claim names neither. */
  function mapTarget(claim: Claim): { target: string; folder: string } | null {
    const { subject } = claim, own = subject.kind === 'symbol' || subject.kind === 'file' || subject.kind === 'document_part';
    const at = own ? subject.at : claim.citations?.[0]?.at, location = own ? subject.location : claim.citations?.[0]?.location, path = at && selectorPath(at, state.scopes.list);
    if (!at || !path || path === '.') return null;
    return { target: location && 'Lines' in location ? `${path}:${location.Lines.start}` : path, folder: at.index_id };
  }

  function dispose() {
    save();
    disposed = true;
    for (const read of reads.values()) read.abort();
    reads.clear();
    listeners.clear();
  }
  return {
    get state(): State { return state; },
    subscribe(listener: () => void) { listeners.add(listener); return () => { listeners.delete(listener); }; },
    start, open, suspend, resume, endSession, serviceAway, save, dispose,
    scopesChanged() { if (state.access === 'open' && state.scopes.list !== null) void loadScopes(); },
    partial: () => isPartial(state.base, state.locations, state.scopes.list),
    selectTab, setFindMode, setQuery, dismissCompletion, suggestExpression, moveCompletion, takeCompletion, correctExpression, submit, cancel, retry, reload: () => { if (state.scopes.list === null) again(); else void run(state.tab); }, more, setOrder, setPageSize, removeChip, clearFilters, toggle,
    focusSection(focus: ProfileFocus) { showOverview({ ...state.overview, focus }); },
    wholeOverview() { showOverview({ component: null, at: null, focus: null }); },
    openComponent(subject: Subject) { showOverview({ component: subject.name, at: null, focus: null }); },
    /** Opens a component by its indexed location. Null when that location has no name in a request. */
    openAt(at: Location): (() => void) | null {
      const { status } = state.panes.overview, path = selectorPath(at, state.scopes.list);
      return status && path !== null ? () => showOverview({ component: null, at: { folder: folderName(status, at.index_id), path }, focus: null }) : null;
    },
    setBase(name: string) { setWhere({ kind: 'named', name }, {}); },
    mapTarget,
    /** Map change of a place that a claim cites. A map request names no folder, so the page keeps it for `mapIn`. */
    mapPlace(target: string, folder: string) {
      changeQuestion(['map'], { tab: 'map', showing: 'list', map: { ...state.map, query: target, asked: target, derived: folder, change: false } });
      void ensure('map');
    },
    /**
     * The answer to "Which location do you mean?": the same question in what the answer searched of one folder. A group
     * can hold only a part of it, and the service keeps the group's own exclusions.
     */
    mapIn(folder: string) {
      const { status } = state.panes.map, { exclude } = state.locations, name = status ? folderName(status, folder) : '';
      const own = (at: LocationSelector) => at.folder == null || [name, folder].includes(at.folder.replace(/^folder:/, ''));
      const arms = (status?.selection.include ?? []).filter(arm => arm.at.index_id === folder).map(({ mode, at }) => ({ mode, path: selectorPath(at, state.scopes.list) }));
      const include = arms.flatMap(({ mode, path }) => path === null ? [] : [{ mode, at: { folder: name, path } }]);
      if (include.length === 0 || include.length < arms.length) { openWhere(); return; }
      if (state.map.derived !== null) set({ map: { ...state.map, derived: folder } });
      setWhere(state.base, { include, ...(exclude ? { exclude: exclude.filter(own) } : {}) });
    },
    setChange(change: boolean) { set({ map: { ...state.map, change } }); if (state.map.asked !== null) void ensure('map'); },
    openRow(row: EvidenceRow) { if (row.source) void openRow(row); },
    /** Another place: a row of the list when it is one, otherwise the place alone with `others` to compare. */
    openSource(source: Source, others: readonly Source[] = []) {
      const { tab } = state, row = tab === 'overview' ? undefined : state.panes[tab].rows.find(item => item.source && citationKey(item.source) === citationKey(source));
      if (row) void openRow(row, tab); else void openSource(source, { others });
    },
    morePreview, closePreview() { end(`preview:${state.tab}`); setPreview(state.tab, null, { showing: 'list' }); }, backToList() { set({ showing: 'list' }); },
    retryPreview() { const { preview } = state.panes[state.tab]; if (preview) void openSource(preview.source, { row: preview.row, others: preview.others }); },
    setScroll(scroll: number) { state.panes[state.tab].scroll = scroll; },
    openWhere, whereBase, whereView, whereFilter, morePlaces, loadBranch: (key: string) => { void loadBranch(key, true); }, expand, choosePlace, leavePlace, removeUnresolved, placeUnresolved,
    chooseActive: (what: 'folder' | 'repository') => { void chooseActive(what); },
    entire(on: boolean) { setDraft(draft => ({ ...draft, entire: on, choices: on ? draft.choices.filter(choice => choice.mode === 'exclude') : draft.choices })); },
    removeChoice(key: string) { setDraft(draft => ({ ...draft, choices: draft.choices.filter(choice => atKey(choice.at) !== key) })); },
    saveAs(save: boolean) { patchDialog('where', { save, problem: null }); }, setGroupName(name: string) { patchDialog('where', { name, problem: null }); }, applyWhere: () => { void applyWhere(); }, chooseCandidate,
    openBuilder, changeBuilder, editBuilderExpression, applyBuilder, copyBuilder,
    startBuilderOver() { if (state.dialog?.kind === 'builder') setDialog(newBuilder()); },
    openFilter() { setDialog({ kind: 'filter', draft: filterDraft() }); }, setFilterDraft, applyFilter, openCitations, openBriefing: () => { void openBriefing(); },
    openCommand() { setDialog({ kind: 'command', copied: null }); }, setShell(shell: Shell) { savePreferences({ shell }); patchDialog('command', { copied: null }); },
    openDetails() { setDialog({ kind: 'details' }); }, closeDialog() { setDialog(null); }, copyDialog, copyLocation, locationText, openOriginal,
    requestRefresh, refresh, cancelRefresh, dismissRefresh() { set({ refresh: null }); },
    setLayout(layout: State['layout']) { if (layout !== state.layout) set({ layout }); },
    openHelp(topic: string) { host.openHelp(topic); }, navigate: host.navigate.bind(host),
  };
}

const CATEGORIES_SHOWN: readonly ResultCategory[] = ['code', 'tests', 'documents', 'configuration', 'misc'];
const keptCategories = ({ categories, exclude_categories }: ResultFilters): ResultCategory[] =>
  CATEGORIES_SHOWN.filter(item => (!categories?.length || categories.includes(item)) && !exclude_categories?.includes(item));
const splitList = (text: string): string[] => [...new Set(text.split(/[\s,;]+/).map(item => item.trim().toLowerCase()).filter(Boolean))];
/** The filters that a draft means, or a sentence that says what to correct. */
export function filtersFrom(draft: FilterDraft): ResultFilters | string {
  if (draft.categories.length === 0) return 'Choose at least one category.';
  const types = (text: string) => splitList(text).map(item => item.startsWith('.') ? item : `.${item}`), only = types(draft.only), exclude = types(draft.exclude);
  const wrong = [...only, ...exclude].find(item => !/^\.[a-z0-9][a-z0-9._+-]*$/.test(item));
  if (wrong !== undefined) return `${wrong} is not a file type. Write file types such as .md or .xlsx.`;
  const languages = splitList(draft.languages);
  if (only.length > 32 || exclude.length > 32 || languages.length > 32) return 'Use at most 32 file types and 32 languages.';
  const missing = CATEGORIES_SHOWN.filter(item => !draft.categories.includes(item));
  // The shorter list says what the user did: leaving one out, or choosing a few.
  const categories: ResultFilters = missing.length === 0 ? {} : missing.length <= draft.categories.length ? { exclude_categories: missing } : { categories: draft.categories };
  return { ...categories, ...(languages.length ? { languages } : {}), ...(only.length ? { extensions: only } : {}), ...(exclude.length ? { exclude_extensions: exclude } : {}) };
}
