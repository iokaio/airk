// SPDX-License-Identifier: Apache-2.0
// The browser side of the shared Workbench: it carries requests to the local
// service and passes the replies on unchanged.
import type { ExpressionReply } from '../../ui/src/evidence/expression';
import type { ApiResult } from '../../ui/src/apiPort';
import {
  accessEnd, type EvidenceHost, type FolderScope, type GroupDraft, type GroupRule, type GroupScope, type HostFailure, type HostReply, type RefreshFolder, type RefreshOutcome, type RefreshPhase, type RefreshProgress, type RefreshState,
  type RefreshWatch, type ScopeList, type Shell,
} from '../../ui/src/evidence/host';
import type { EvidenceReadReply, LocationTreeReply, ReadContext } from '../../ui/src/evidence/wire';
import { allRules, groupRules, itemOf } from './catalogRequests';
import { body, CALLS, newProjectId, type CatalogKind } from './operations';
import type { createKeptViews } from './workbenchKept';

export type HostOperation = 'catalog.page' | 'catalog.preview' | 'jobs.enqueue' | 'jobs.get' | 'jobs.cancel' | 'indexes.progress' | 'evidence.read' | 'evidence.locations' | typeof CALLS.searchExpression;
/** `call` of api.ts. */
export type HostCall = (operation: HostOperation, body: unknown, signal?: AbortSignal, limit?: number) => Promise<ApiResult>;
export type BrowserHostPorts = {
  call: HostCall;
  /** `reviewedCall` of api.ts: the method with the review that the service holds. */
  applyReviewed(operation: 'catalog.apply', method: unknown, review: string | null): Promise<ApiResult>;
  reviewOf(result: ApiResult): string | null;
  /** What identifies the present session, or null without one. */
  session(): object | null;
  /** Moves inside the shell. */
  go(path: string): void;
  kept: ReturnType<typeof createKeptViews>; lasting: Pick<Storage, 'getItem' | 'setItem'>;
  copy(text: string, signal: AbortSignal): Promise<boolean>;
  wait(milliseconds: number, signal: AbortSignal): Promise<void>;
  shell: Shell;
};

type Rec = Record<string, unknown>;
const rec = (value: unknown): Rec | null => typeof value === 'object' && value !== null && !Array.isArray(value) ? value as Rec : null;
const str = (value: unknown): string | null => typeof value === 'string' ? value : null;
const num = (value: unknown): number | null => typeof value === 'number' && Number.isFinite(value) ? value : null;
const PREFERENCES = 'airk-workbench-preferences';
/** 32 pages of 32 rows of each kind. A larger catalog is marked as incomplete. */
const MOST_PAGES = 32;
const POLL_MS = 1000, MOST_LOST_POLLS = 5;
/** How long the service works on one read when the request names no limit of its own. */
const LIMIT_MS = { search: 120_000, read: 5_000, tree: 120_000 } as const;
/** Refusals that pass in a moment, and how often the same read is sent again. After that the page says it. */
const BUSY = new Set(['publication_busy', 'selection_busy']), MOST_REPEATS = 5;

/** A failure in the service's own words, or what stopped the reply. */
export function failureOf(result: Exclude<ApiResult, { kind: 'ok' }>, served = true): HostFailure {
  // The status counts before the body: a 401 ends the session, also when nobody can read what it says.
  if (result.kind === 'no_session' || result.status === 401) return { kind: 'signed_out' };
  if (result.kind === 'transport' && result.expired) return { kind: 'refused', code: 'read_attempt_expired', message: '', retryable: true };
  // A reply that started with success and cannot be read was ended by the service: access was lost.
  if (result.kind === 'transport') return result.status !== null && result.status < 300 ? { kind: 'cut_off' } : { kind: 'unreachable' };
  const { error } = result.envelope;
  if (error.class === 'unauthenticated') return { kind: 'signed_out' };
  if (error.code === 'not_yet_served' || !served && result.status === 400 && error.code === 'admin_malformed_request') return { kind: 'not_served' };
  const native = rec(rec((error as { native?: unknown }).native)?.error), retryAfter = num(native?.retry_after_ms ?? (error as { retry_after_ms?: unknown }).retry_after_ms), context = rec(native?.context);
  return { kind: 'refused', code: str(native?.code) ?? error.code, message: str(native?.message) ?? '', retryable: error.retryable,
    ...(retryAfter === null ? {} : { retryAfterMs: retryAfter }), ...(native?.details === undefined ? {} : { details: native.details }),
    ...(context === null ? {} : { context: context as unknown as ReadContext }) };
}
const JOB_STATES: Record<string, RefreshState> = { pending: 'queued', running: 'running', succeeded: 'done', failed: 'failed', canceled: 'cancelled' };

export function createBrowserEvidenceHost(ports: BrowserHostPorts): EvidenceHost {
  const { call } = ports;
  /** The registration that holds each folder's files, for jobs. */
  const bindings = new Map<string, string>();

  /** One evidence read. While the service is busy for a moment it is sent again, unchanged, after the wait that the service names. */
  async function askRead<T>(operation: HostOperation, request: unknown, signal: AbortSignal, pick: (result: Rec) => T | null, served: boolean, limit: number): Promise<HostReply<T>> {
    const session = ports.session();
    for (let repeats = 0; ; repeats++) {
      const reply = await ask(operation, request, signal, pick, served, limit);
      if (reply.kind !== 'refused' || !reply.retryable || !BUSY.has(reply.code) || reply.retryAfterMs === undefined || repeats === MOST_REPEATS) return reply;
      await ports.wait(reply.retryAfterMs, signal);
      if (signal.aborted) return { kind: 'cancelled' };
      if (ports.session() !== session) return { kind: 'signed_out' };
    }
  }
  async function ask<T>(operation: HostOperation, method: unknown, signal: AbortSignal, pick: (result: Rec) => T | null, served = true, limit?: number): Promise<HostReply<T>> {
    if (signal.aborted) return { kind: 'cancelled' };
    const session = ports.session();
    if (session === null) return { kind: 'signed_out' };
    const result = await call(operation, method, signal, limit);
    // A reply to an earlier session is nobody's, even when it arrived whole.
    if (ports.session() !== session) return { kind: 'signed_out' };
    if (signal.aborted) return { kind: 'cancelled' };
    if (result.kind !== 'ok') return failureOf(result, served);
    const value = pick(rec(result.envelope.result) ?? {});
    return value === null ? { kind: 'refused', code: 'unreadable_reply', message: '', retryable: false } : { kind: 'ok', value };
  }

  /**
   * Several reads at once. The first reply that ends access ends all of them, whatever the others answered, and also
   * when one of them never does.
   */
  function together<T>(signal: AbortSignal, reads: readonly ((signal: AbortSignal) => Promise<HostReply<T>>)[]): Promise<HostFailure | HostReply<T>[]> {
    const stop = new AbortController(), either = AbortSignal.any([signal, stop.signal]);
    return new Promise((done, fail) => {
      Promise.all(reads.map(async read => {
        const reply = await read(either), over = accessEnd(reply);
        if (over) { done(over); stop.abort(); }
        return reply;
      })).then(done, fail);
    });
  }

  /** Every row of one kind at one catalog revision. A change in between starts the list again once. */
  async function rows(kind: CatalogKind, indexId: string | null, revision: number | null, signal: AbortSignal): Promise<HostReply<{ items: Rec[]; revision: number; complete: boolean }>> {
    const items: Rec[] = [];
    let after: unknown = null, at = revision;
    for (let page = 0; page < MOST_PAGES; page++) {
      const reply: HostReply<Rec> = await ask('catalog.page', body.catalogPage(kind, { indexId }, after, at), signal, result => rec(result.page));
      if (reply.kind !== 'ok') return reply;
      const found = num(reply.value.revision);
      if (found === null || !Array.isArray(reply.value.items)) return { kind: 'refused', code: 'unreadable_reply', message: '', retryable: false };
      if (at !== null && found !== at) return { kind: 'refused', code: 'catalog_revision_changed', message: '', retryable: true };
      items.push(...reply.value.items.flatMap((item): Rec[] => { const value = itemOf(item)?.value; return value ? [value] : []; }));
      at = found;
      after = reply.value.continuation ?? null;
      if (after === null) return { kind: 'ok', value: { items, revision: found, complete: true } };
    }
    return { kind: 'ok', value: { items, revision: at!, complete: false } };
  }

  /** The registrations count only when the whole list does, so a list that fails or comes too late leaves the earlier ones. */
  async function readScopes(signal: AbortSignal): Promise<HostReply<ScopeList>> {
    const found = new Map<string, string>();
    const indexes = await rows('indexes', null, null, signal);
    if (indexes.kind !== 'ok') return indexes;
    const { revision } = indexes.value;
    const both = await together(signal, (['projects', 'memberships'] as const).map(kind => own => rows(kind, null, revision, own)));
    if (!Array.isArray(both)) return both;
    const [projects, members] = both as [typeof both[number], typeof both[number]];
    if (projects.kind !== 'ok') return projects;
    if (members.kind !== 'ok') return members;
    const live = indexes.value.items.filter(item => item.tombstone !== true), folders: FolderScope[] = [];
    // The service admits 16 requests at once. Eight leave room for the page's reads.
    for (let start = 0; start < live.length; start += 8) {
      const part = live.slice(start, start + 8), sources = await together(signal, part.map(item => own => rows('sources', str(item.id), revision, own)));
      if (!Array.isArray(sources)) return sources;
      for (const [at, reply] of sources.entries()) {
        if (reply.kind !== 'ok') return reply;
        const item = part[at]!, id = str(item.id), name = str(item.name), binding = str(rec(item.backing)?.binding);
        if (id === null || name === null) continue;
        if (binding !== null) found.set(id, binding);
        const enabled = reply.value.items.filter(source => source.enabled === true), roots = enabled.flatMap(source => {
          const root = str(source.id), path = str(source.canonical_path), primary = source.owner === true;
          return root === null || path === null ? [] : [{ id: root, primary, path, alias: primary ? null : str((source.aliases as unknown[] | undefined)?.[0]) }];
        });
        folders.push({ id, name, roots, complete: reply.value.complete && roots.length === enabled.length && item.source_import !== 'pending_metadata' });
      }
    }
    const groups = projects.value.items.flatMap((project): GroupScope[] => {
      const id = str(project.id), name = str(project.name);
      if (id === null || name === null) return [];
      const own = members.value.items.filter(member => member.project_id === id), rules = own.map(member => groupRules(member));
      const known = rules.every(rule => rule !== null), all = rules.flatMap(rule => rule ?? []);
      return [{ id, name, rules: all.map(({ at, mode }): GroupRule => ({ at, mode })), needs_review: !known || all.some(rule => rule.review !== null),
        complete: members.value.complete && allRules(project, own) !== null }];
    });
    if (signal.aborted) return { kind: 'cancelled' };
    bindings.clear();
    for (const [id, binding] of found) bindings.set(id, binding);
    return { kind: 'ok', value: { folders, groups, complete: indexes.value.complete && projects.value.complete && members.value.complete } };
  }

  /** What the catalog says about a change whose answer was lost: applied, not applied, or not to tell. The end of access is told as it is. */
  async function applied(id: string, name: string, rules: readonly GroupRule[], before: number | null, signal: AbortSignal): Promise<boolean | null | HostFailure> {
    const projects = await rows('projects', null, null, signal);
    if (projects.kind !== 'ok') return accessEnd(projects);
    const project = projects.value.items.find(item => item.id === id), at = num(project?.scope_revision);
    if (!project) return projects.value.complete && before === null ? false : null;
    // A group that existed before proves nothing by its name. Its revision and every rule have to be the new ones.
    if (before !== null && at === before) return false;
    const members = await rows('memberships', null, projects.value.revision, signal);
    if (members.kind !== 'ok') return accessEnd(members);
    const own = allRules(project, members.value.items.filter(member => member.project_id === id));
    if (own === null || at === null) return null;
    const same = (list: readonly GroupRule[]) => JSON.stringify(list.map(({ at: place, mode }) => JSON.stringify([place.index_id, place.source_root_id, place.path, mode])).sort());
    return project.name === name && same(own) === same(rules) ? true : null;
  }

  async function saveGroup(draft: GroupDraft, signal: AbortSignal): Promise<HostReply<{ name: string }>> {
    const session = ports.session(), ended = (): HostFailure | null => session === null || ports.session() !== session ? { kind: 'signed_out' } : signal.aborted ? { kind: 'cancelled' } : null;
    const rules = draft.rules.map(({ at, mode }) => ({ at, mode }));
    for (let attempt = 0; ; attempt++) {
      const projects = await rows('projects', null, null, signal);
      if (projects.kind !== 'ok') return projects;
      const known = projects.value.items.find(item => item.id === draft.id);
      if (draft.id !== null && !known) return { kind: 'refused', code: 'group_missing', message: 'This group no longer exists.', retryable: false };
      const operation = draft.id === null ? { operation: 'create_group', id: newProjectId(), name: draft.name, rules }
        : { operation: 'set_group_rules', id: draft.id, expected_scope_revision: num(known!.scope_revision), rules };
      // The reply holds the reviewed effects, not the request. Apply sends this same request again.
      const request = { expected_catalog_revision: projects.value.revision, operation };
      const preview = await call('catalog.preview', body.catalogPreview(request), signal), left = ended();
      if (left) return left;
      if (preview.kind !== 'ok') {
        // Another change to the catalog moved its revision. The same request is prepared once more.
        if (attempt === 0 && preview.kind === 'failed' && preview.envelope.error.code === 'catalog_revision_changed') continue;
        return groupFailure(preview, draft.name);
      }
      const digest = str(rec(preview.envelope.result)?.preview_digest);
      if (digest === null) return { kind: 'refused', code: 'unreadable_reply', message: '', retryable: false };
      const reply = await ports.applyReviewed('catalog.apply', body.catalogApply(request, digest), ports.reviewOf(preview)), gone = ended();
      if (gone) return gone;
      if (reply.kind === 'ok') return { kind: 'ok', value: { name: draft.name } };
      if (attempt === 0 && reply.kind === 'failed' && reply.envelope.error.code === 'catalog_revision_changed') continue;
      const failure = groupFailure(reply, draft.name);
      if (reply.kind !== 'transport' || accessEnd(failure)) return failure;
      // The answer was lost. The catalog says what happened, so the change is not sent twice.
      const saved = await applied(operation.id, draft.name, rules, draft.id === null ? null : num(known!.scope_revision), signal);
      if (saved === true) return { kind: 'ok', value: { name: draft.name } };
      if (saved !== null && typeof saved === 'object') return saved;
      return saved === false ? failure
        : { kind: 'refused', code: 'group_unknown', message: `AIRK did not answer, so it is not known whether the group ${draft.name} is saved. Look at the saved groups before you save it again.`, retryable: false };
    }
  }
  function groupFailure(result: Exclude<ApiResult, { kind: 'ok' }>, name: string): HostFailure {
    const failure = failureOf(result);
    if (failure.kind !== 'refused') return failure;
    if (failure.code === 'catalog_revision_changed') {
      return { ...failure, message: 'The folder list changed. Try again.', retryable: true };
    }
    return { ...failure, message: `AIRK did not save the group ${name}. Check that every location is still available, then try again.` };
  }

  /**
   * One job for each folder, followed to its end. Progress counts only when it is about this job and this
   * attempt, from the worker that holds the folder now. A number that the service does not know stays null.
   */
  async function refresh(folderIds: readonly string[], { onProgress, signal, cancel, from }: RefreshWatch): Promise<HostReply<RefreshOutcome>> {
    type Entry = { -readonly [Key in keyof RefreshFolder]: RefreshFolder[Key] } & { attempt: number; seen: { grant: string; sequence: number } | null; asked: boolean };
    const folders = folderIds.map((id): Entry => {
      const known = from?.folders.find(folder => folder.id === id);
      // The earlier watch ended before the answer to this request came, so a job may or may not run.
      const state = known?.job_id ? 'running' : known?.state === 'asked' ? 'unknown' : known?.state ?? 'waiting';
      return { id, job_id: known?.job_id ?? null, state, phase: known?.phase ?? null, processed: known?.processed ?? null, total: known?.total ?? null,
        paused: known?.paused ?? false, stalled: known?.stalled ?? false,
        work: known?.work ?? null, canStop: known?.canStop ?? null, unit: known?.unit ?? null, activity: known?.activity ?? null,
        elapsedMs: known?.elapsedMs ?? null, idleMs: known?.idleMs ?? null,
        attempt: 0, seen: null, asked: false };
    });
    const finished: RefreshOutcome['finished'][number][] = [], failed: RefreshOutcome['failed'][number][] = [];
    let cancelling: RefreshProgress['cancel'] = from?.cancel ?? 'none';
    const report = () => onProgress({ cancel: cancelling, folders: folders.map(({ attempt: _, seen: __, asked: ___, ...folder }) => folder) });
    const fail = (folder: Entry, reason: 'failed' | 'cancelled' | 'unknown', code: string | null) => { folder.state = reason; folder.canStop = false; failed.push({ id: folder.id, reason, code }); };
    const clear = (folder: Entry) => Object.assign(folder, { phase: null, processed: null, total: null, paused: false, stalled: false, seen: null });
    const settle = (folder: Entry, job: Rec) => {
      const attempt = num(job.attempts) ?? 0, outcome = rec(job.outcome);
      // Another attempt starts its work again, so what the earlier one had done says nothing.
      if (attempt !== folder.attempt && folder.attempt !== 0) clear(folder);
      folder.attempt = attempt;
      const jobWork = str(job.work);
      if (jobWork !== null) folder.work = jobWork;
      if (typeof job.can_stop === 'boolean') folder.canStop = job.can_stop;
      else if (jobWork === 'applying_exclusion') folder.canStop = false;
      const state = JOB_STATES[str(job.state) ?? ''] ?? 'running';
      if (state === 'done') {
        folder.state = state;
        folder.canStop = false;
        finished.push({ index_id: folder.id, job_id: folder.job_id!, attempt, publication: str(outcome?.revision), ...(folder.work ? { work: folder.work } : {}) });
      }
      else if (state === 'failed' || state === 'cancelled') fail(folder, state, str(outcome?.code));
      else folder.state = state;
    };
    const live = (folder: Entry) => folder.state === 'queued' || folder.state === 'running';
    const stoppable = (folder: Entry) => folder.canStop !== false && folder.work !== 'applying_exclusion';
    const ends = (reply: HostReply<unknown>): HostFailure | null => reply.kind === 'cancelled' ? reply : accessEnd(reply);
    const jobOf = (folder: Entry) => (result: Rec): Rec | null => { const job = rec(result.job); return job && str(job.id) === folder.job_id ? job : null; };
    /** Asks the service once to cancel each accepted stoppable job. A lost answer is asked for again on the next round. */
    async function stop(): Promise<HostFailure | null> {
      if (cancelling === 'none') cancelling = 'requested';
      for (const folder of folders.filter(item => item.state === 'waiting')) fail(folder, 'cancelled', null);
      for (const folder of folders.filter(item => live(item) && stoppable(item) && !item.asked)) {
        const reply = await ask('jobs.cancel', body.jobsCancel(folder.job_id!), signal, jobOf(folder));
        const over = ends(reply);
        if (over) return over;
        if (reply.kind === 'unreachable') continue;
        folder.asked = true;
        if (reply.kind === 'ok') settle(folder, reply.value); else cancelling = 'refused';
      }
      return null;
    }

    for (const folder of folders) if (folder.state === 'unknown' || folder.state === 'failed' || folder.state === 'cancelled') failed.push({ id: folder.id, reason: folder.state, code: null });
    let refusal: HostFailure | null = null;
    for (const folder of folders.filter(item => item.state === 'waiting')) {
      if (cancel.aborted) break;
      const project = bindings.get(folder.id);
      if (project === undefined) { refusal ??= { kind: 'refused', code: 'folder_missing', message: '', retryable: false }; fail(folder, 'failed', 'folder_missing'); report(); continue; }
      folder.state = 'asked';
      report();
      const reply = await ask('jobs.enqueue', { enqueue: { project, kind: 'index' } }, signal, result => { const job = rec(result.job); return job && str(job.id) !== null ? job : null; });
      const over = ends(reply);
      if (over) return over;
      if (reply.kind === 'ok') { folder.job_id = str(reply.value.id); settle(folder, reply.value); }
      else if (reply.kind === 'unreachable') fail(folder, 'unknown', null);
      else { refusal ??= reply; fail(folder, 'failed', reply.kind === 'refused' ? reply.code : null); }
      report();
    }
    if (refusal && folders.every(folder => folder.state === 'failed')) return refusal;
    for (let lost = 0, first = from !== undefined; ;) {
      if (cancel.aborted) { const ended = await stop(); if (ended) return ended; report(); }
      if (!folders.some(live)) break;
      if (first) first = false; else await ports.wait(POLL_MS, cancel.aborted ? signal : AbortSignal.any([signal, cancel]));
      if (signal.aborted) return { kind: 'cancelled' };
      if (cancel.aborted && cancelling === 'none') continue;
      let answered = false;
      for (const folder of folders.filter(live)) {
        const reply = await ask('jobs.get', body.jobsGet(folder.job_id!), signal, jobOf(folder));
        const over = ends(reply);
        if (over) return over;
        if (reply.kind !== 'ok') { if (reply.kind === 'refused' && !reply.retryable) { fail(folder, 'unknown', reply.code); answered = true; } continue; }
        answered = true;
        settle(folder, reply.value);
        const project = bindings.get(folder.id);
        if (folder.state !== 'running' || project === undefined) continue;
        const seen = await ask('indexes.progress', body.indexesProgress(project), signal, result => result);
        const gone = ends(seen);
        if (gone) return gone;
        if (seen.kind === 'ok') observe(folder, reply.value, rec(seen.value.observation));
      }
      lost = answered ? 0 : lost + 1;
      if (lost >= MOST_LOST_POLLS) return { kind: 'unreachable' };
      report();
    }
    report();
    return { kind: 'ok', value: { finished, failed } };

    function observe(folder: Entry, job: Rec, observation: Rec | null) {
      const work = rec(observation?.progress), other = rec(observation?.job), worker = rec(observation?.worker), sequence = num(work?.sequence), grant = str(work?.grant);
      if (!work || !other || sequence === null || grant === null || work.job !== folder.job_id || other.id !== folder.job_id || other.attempts !== job.attempts
        || other.fencing_generation !== job.fencing_generation || worker?.fencing_generation !== observation!.current_fencing_generation) return;
      const elapsedMs = num(work.elapsed_ms);
      const idleMs = num(work.unpaused_idle_ms) ?? num(work.last_advance_age_ms);
      const stalled = work.stalled === true;
      const paused = work.paused === true;
      if (folder.seen?.grant === grant) {
        if (sequence < folder.seen.sequence) return;
        if (sequence === folder.seen.sequence) {
          // S5 clock freeze: at equal sequence within the same grant, accept
          // monotone newer elapsed/idle/stall/pause updates without regressing
          // or crediting new work.
          if (elapsedMs !== null && (folder.elapsedMs === undefined || folder.elapsedMs === null || elapsedMs > folder.elapsedMs)) {
            folder.elapsedMs = elapsedMs;
          }
          if (idleMs !== null && (folder.idleMs === undefined || folder.idleMs === null || idleMs > folder.idleMs)) {
            folder.idleMs = idleMs;
          }
          folder.paused = paused;
          folder.stalled = folder.stalled || stalled;
          return;
        }
      }
      const phase = str(work.phase) as RefreshPhase | null;
      const unit = str(work.unit);
      const extracted = num(work.extracted_files), captured = num(work.captured_files), indexed = num(work.indexed_files);
      const reading = captured !== null || indexed !== null ? Math.max(captured ?? 0, indexed ?? 0) : extracted;
      const processed = unit === 'files_found' ? num(work.discovered_files)
        : unit === 'files_read' ? reading
        : unit === 'changes_prepared' ? num(work.prepared_changes)
        : unit === 'changes_committed' ? num(work.committed_changes)
        : unit === 'excluded_files_removed' ? (phase === 'publishing' ? num(work.committed_changes) : num(work.prepared_changes))
        : unit === 'objects_checked' || unit === 'objects_reclaimed' ? num(work.verified_objects)
        : phase === 'discovering' ? num(work.discovered_files)
        : phase === 'extracting' ? reading
        : phase === 'preparing' ? num(work.prepared_changes)
        : phase === 'publishing' ? num(work.committed_changes)
        : phase === 'verifying' || phase === 'retiring' ? num(work.verified_objects)
        : reading;
      const rawTotal = unit === 'files_read' || unit === 'excluded_files_removed'
        ? num(work.total_files)
        : unit === 'changes_committed'
          ? num(work.prepared_changes)
        : unit !== null
          ? null
        : (phase === 'extracting' || phase === null ? num(work.total_files) : null);
      const total = rawTotal !== null && rawTotal > 0 && (processed === null || processed <= rawTotal) ? rawTotal : null;
      const nextWork = str(work.work) ?? str(other.work) ?? folder.work ?? null;
      const nextCanStop = typeof work.can_stop === 'boolean' ? work.can_stop
        : typeof other.can_stop === 'boolean' ? other.can_stop
        : nextWork === 'applying_exclusion' ? false : folder.canStop ?? null;
      Object.assign(folder, {
        seen: { grant, sequence },
        phase,
        work: nextWork,
        canStop: nextCanStop,
        unit,
        activity: str(work.activity),
        processed,
        total,
        elapsedMs,
        idleMs,
        paused,
        stalled,
      });
    }
  }

  const stored = (storage: Pick<Storage, 'getItem'>, key: string): unknown => { try { return JSON.parse(storage.getItem(key) ?? 'null'); } catch { return null; } };
  const store = (storage: Pick<Storage, 'setItem'>, key: string, value: unknown): void => { try { storage.setItem(key, JSON.stringify(value)); } catch { /* A browser without storage starts fresh. */ } };
  /** The end of access also ends what this host knew of the catalog. */
  async function told<T>(request: Promise<HostReply<T>>): Promise<HostReply<T>> {
    const reply = await request;
    if (accessEnd(reply)) bindings.clear();
    return reply;
  }
  return {
    kind: 'browser', shell: ports.shell,
    read: (request, signal) => told(askRead('evidence.read', request, signal, result => result.status === 'evidence_read' ? rec(result.reply) as unknown as EvidenceReadReply | null : null,
      request.operation.op === 'search' || request.operation.op === 'read', request.operation.op === 'read' ? LIMIT_MS.read : LIMIT_MS.search)),
    expression: (request, signal) => told(ask(CALLS.searchExpression, request, signal, result => rec(result.reply) as unknown as ExpressionReply | null, false, LIMIT_MS.read)),
    tree: (request, signal) => told(askRead('evidence.locations', request, signal, result => rec(result.reply) as unknown as LocationTreeReply | null, false, LIMIT_MS.tree)),
    scopes: async signal => {
      const first = await told(readScopes(signal));
      return first.kind === 'refused' && first.code === 'catalog_revision_changed' ? told(readScopes(signal)) : first;
    },
    saveGroup: (draft, signal) => told(saveGroup(draft, signal)), refresh: (folderIds, watch) => told(refresh(folderIds, watch)),
    async openOriginal() { return { opened: false, reason: 'A browser cannot open files on this computer. Copy the location and open it in your editor.' }; },
    copy: ports.copy,
    openHelp(topic) { ports.go(topic === '' ? '/admin/help' : `/admin/help/${topic}`); },
    navigate(to) { ports.go(to === 'add-folder' ? '/admin/manage/folders#add' : `/admin/manage/${to}`); },
    loadState: ports.kept.load, saveState: ports.kept.save,
    clearState() { ports.kept.clear(); bindings.clear(); },
    loadPreferences: () => stored(ports.lasting, PREFERENCES),
    savePreferences(preferences) { store(ports.lasting, PREFERENCES, preferences); },
  };
}
