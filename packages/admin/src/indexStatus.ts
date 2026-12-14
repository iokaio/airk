// SPDX-License-Identifier: Apache-2.0
// Readiness of one catalog index as the Indexes page shows it.
//
// The only source is the reply of `indexes.status`: the native `airk_status`
// tool result that `airk index status --index` prints. Fields are read with
// the same summary the editor uses (`statusSummary`). Nothing is counted,
// remembered or guessed here: a reply that reports no index yields no
// numbers, only its state and the reason given.
import type { CallResult } from './api';
import { vectorEngineRefusal } from '../../ui/src/workbench/search';
import { presentError } from '../../ui/src/errorCatalog';
import { semanticExplanation, statusSummary } from '../../vscode/src/explorerStatus';

export type IndexReadiness = 'ready' | 'indexing' | 'paused' | 'attention' | 'failed' | 'starting' | 'waiting_memory' | 'unavailable';

export const READINESS_LABEL: Readonly<Record<IndexReadiness, string>> = {
  ready: 'Ready',
  indexing: 'Indexing',
  paused: 'Paused',
  attention: 'Needs attention',
  failed: 'Failed',
  starting: 'Service starting',
  waiting_memory: presentError({ code: 'memory_budget' }, { dispatch: 'read' }).title,
  unavailable: 'Status unavailable',
};

export type IndexStatusView = {
  readiness: IndexReadiness;
  /** Why the index is in this state; null when ready needs no explanation. */
  reason: string | null;
  /** Files in the published index, exactly as the status reported them. */
  files: number | null;
  /** The native semantic readiness state, or null when the status observed no index. */
  semanticState: string | null;
  /** The shared title for that state plus the counts the status reported. */
  semantic: string | null;
  /** Whether reading again may give a different answer without any change. */
  retryable: boolean;
  reindexRequired?: true;
};

type Rec = Record<string, unknown>;
const rec = (value: unknown): Rec | null =>
  typeof value === 'object' && value !== null && !Array.isArray(value) ? (value as Rec) : null;
const str = (value: unknown): string | null => (typeof value === 'string' && value !== '' ? value : null);
const count = (value: number): string => value.toLocaleString('en-US');

const unavailable = (reason: string, retryable: boolean): IndexStatusView =>
  ({ readiness: 'unavailable', reason, files: null, semanticState: null, semantic: null, retryable });

/** The `airk_status` body of a successful `indexes.status` reply, or null. */
export function statusBody(reply: CallResult): Rec | null {
  if (reply.kind !== 'ok') return null;
  const native = rec(reply.envelope.result);
  const tool = native?.status === 'tool_result' ? rec(native.result) : null;
  return tool !== null && tool.isError === false ? rec(tool.structuredContent) : null;
}

/** AIRK could not connect the read to its index, so the read never ran. That passes when an applied change restarts the index's process. */
export function statusNotRead(reply: CallResult): boolean {
  if (reply.kind !== 'ok') return false;
  const error = rec(rec(rec(rec(reply.envelope.result)?.result)?.structuredContent)?.error);
  return error?.code === 'scoped_connection_unavailable' && error.query_submitted === false;
}

function statusFailure(code: string | null | undefined, retryable: boolean, errorClass?: string): string {
  const presentation = presentError({ code: code ?? undefined, retryable, class: errorClass }, {
    action: 'the index status read', target: 'the selected index', dispatch: 'read',
  });
  return `${presentation.message} ${presentation.nextStep}`;
}

function refusalReason(reply: CallResult): IndexStatusView {
  switch (reply.kind) {
    case 'no_session':
      return unavailable('Reconnect to AIRK Service to check this index.', false);
    case 'transport':
      return unavailable('AIRK Service did not return index status. Check the service, then try again.', true);
    case 'failed': {
      const error = reply.envelope.error;
      const native = rec(error.native);
      const migration = vectorEngineRefusal(native?.error ?? native);
      if (migration) return { ...unavailable(migration, false), reindexRequired: true };
      return unavailable(statusFailure(str(rec(native?.error ?? native)?.code) ?? error.code, error.retryable, error.class), error.retryable);
    }
    case 'ok': {
      const native = rec(reply.envelope.result);
      const tool = native?.status === 'tool_result' ? rec(native.result) : null;
      if (tool === null) return unavailable('AIRK Service did not report index status. Check the service, then try again.', false);
      const error = rec(rec(tool.structuredContent)?.error);
      const migration = vectorEngineRefusal(error);
      if (migration) return { ...unavailable(migration, false), reindexRequired: true };
      const code = str(error?.code) ?? str(rec(tool.structuredContent)?.code);
      return unavailable(statusFailure(code, error?.retryable === true, str(error?.class) ?? undefined), error?.retryable === true);
    }
  }
}

/** A status read covers the published index. `indexes.progress` reports its jobs and whether it is paused. */
export function withWork(payload: Rec, progress: CallResult | undefined): Rec {
  const read = progress?.kind === 'ok' ? rec(progress.envelope.result) : null;
  if (rec(payload.work) !== null || read?.status !== 'progress') return payload;
  return { ...payload, work: { project_paused: read.project_paused, pending_job: read.pending_job,
    queued_jobs: read.queued_jobs, progress: read.observation } };
}

/** Jobs that read an index without changing what a search finds. */
export const READ_ONLY_JOBS: ReadonlySet<unknown> = new Set(['inspect', 'plan_inspect', 'verify']);

/** The running job, the next waiting job, or neither. The last finished job stays in the reply. */
export function jobsOf(payload: Rec): { job: Rec | null; waiting: boolean; last: Rec | null } {
  const work = rec(payload.work), last = rec(rec(work?.progress)?.job), next = rec(work?.pending_job);
  const active = (job: Rec | null) => job?.state === 'running' || job?.state === 'pending';
  if (active(last)) return { job: last, waiting: false, last };
  const queued = Array.isArray(work?.queued_jobs) ? rec(work.queued_jobs[0]) : null;
  const job = next ?? queued;
  return { job, waiting: job !== null && job.state !== 'running', last };
}

/** What the service answers when it cannot read an index while a change to its folders waits or is applied. */
const CHANGE_REFUSALS: ReadonlySet<string> = new Set(['scoped_read_unavailable', 'index_read_unavailable', 'catalog_clock_pending']);

/** The jobs of the index explain such a refusal. Any other refusal, such as an ended session, stands as it is. */
function refusedStatus(reply: CallResult, progress: CallResult | undefined): IndexStatusView {
  const refused = refusalReason(reply);
  if (reply.kind !== 'failed' || refused.reindexRequired || !CHANGE_REFUSALS.has(reply.envelope.error.code)) return refused;
  const body = withWork({}, progress);
  const { job, waiting } = jobsOf(body);
  const changing = job !== null && !READ_ONLY_JOBS.has(job.kind);
  if (changing && waiting && rec(body.work)?.project_paused === true) {
    return { ...refused, readiness: 'paused', retryable: false, reason: 'A change to this index is waiting until indexing resumes.' };
  }
  if (changing || reply.envelope.error.code === 'catalog_clock_pending') {
    return { ...refused, readiness: 'indexing', retryable: true, reason: 'AIRK is applying a change to this index. You can search it again when that finishes.' };
  }
  return refused;
}

/** What the Indexes page shows for one `indexes.status` reply and the `indexes.progress` reply read with it. */
export function indexStatusView(reply: CallResult, progress?: CallResult): IndexStatusView {
  const payload = statusBody(reply);
  if (payload === null) return refusedStatus(reply, progress);
  const body = withWork(payload, progress);
  const status = statusSummary(body);
  const indexError = rec(body.index_error);
  const migration = vectorEngineRefusal(indexError);
  if (migration) return { reindexRequired: true, readiness: 'attention', reason: migration, files: null, semanticState: null, semantic: null, retryable: false };
  if (status.indexState === 'unknown') {
    // Decision 84: a starting service has observed no index. No counts exist.
    if (status.indexError === 'service_starting') {
      return { readiness: 'starting', files: null, semanticState: null, semantic: null, retryable: true,
        reason: 'AIRK Service is starting. Check index status again shortly.' };
    }
    if (status.indexError === 'memory_budget') {
      return { readiness: 'waiting_memory', files: null, semanticState: null, semantic: null,
        retryable: indexError?.retryable === true, reason: null };
    }
    return unavailable(status.indexError !== undefined
      ? statusFailure(status.indexError, indexError?.retryable === true)
      : 'The service did not report whether this index is ready.', indexError?.retryable === true);
  }
  const { job, waiting, last } = jobsOf(body);
  const working = job !== null && !READ_ONLY_JOBS.has(job.kind) && !(waiting && status.workPaused)
    || status.freshness === 'running' || status.freshness === 'pending';
  const semanticTitle = semanticExplanation(status).title;
  const semanticCounts = [
    status.semanticCompleted !== undefined && status.semanticSelected !== undefined
      ? `${count(status.semanticCompleted)} of ${count(status.semanticSelected)} selected files` : null,
    status.vectors !== undefined ? `${count(status.vectors)} vectors` : null,
  ].filter((part): part is string => part !== null);
  const shared = {
    files: status.files ?? null,
    semanticState: status.semantic,
    semantic: [semanticTitle, ...semanticCounts].join(' · '),
  };
  if (status.indexState === 'unavailable') {
    if (working && status.freshness !== 'failed' && status.workJobState !== 'failed') {
      return { ...shared, readiness: 'indexing', retryable: true, reason: 'The first publication is not ready yet.' };
    }
    if (rec(body.work) !== null && (status.indexError === undefined || status.indexError === 'index_status_unavailable')) {
      if (status.workPaused === true) return { ...shared, readiness: 'paused', retryable: false, reason: 'This folder has not been indexed yet.' };
      // Setup prepares the model first. No job has tried to index this folder yet.
      if (last === null || last.kind === 'model_setup' && last.state === 'succeeded') {
        return { ...shared, readiness: 'indexing', retryable: true, reason: 'AIRK has not started indexing this folder yet.' };
      }
    }
    if (status.indexError !== undefined) return { ...shared, readiness: 'failed', retryable: false,
      reason: statusFailure(status.indexError, indexError?.retryable === true) };
    if (status.freshness === 'failed' || status.workJobState === 'failed') return { ...shared, readiness: 'failed', retryable: false,
      reason: 'The latest indexing attempt failed. Check Jobs and logs for this folder.' };
    return { ...shared, readiness: 'attention', retryable: false, reason: 'The index has no readable publication and no indexing work is reported.' };
  }
  if (status.freshness === 'failed') {
    return { ...shared, readiness: 'attention', retryable: false, reason: 'The latest source update failed. The published snapshot is still readable.' };
  }
  if (status.freshness === 'blocked') {
    return { ...shared, readiness: 'attention', retryable: false, reason: 'Source updates are blocked. The published snapshot is still readable.' };
  }
  if (status.workPaused === true) return { ...shared, readiness: 'paused', retryable: false, reason: null };
  if (working) return { ...shared, readiness: 'indexing', retryable: true, reason: 'Saved source changes are being indexed. Counts describe the published snapshot.' };
  if (status.semantic === 'failed') return { ...shared, readiness: 'attention', retryable: false, reason: 'Semantic indexing failed. Text search is still readable.' };
  if (status.semantic === 'unavailable') return { ...shared, readiness: 'attention', retryable: false, reason: 'The semantic pipeline is unavailable. Text search is still readable.' };
  return { ...shared, readiness: 'ready', retryable: false, reason: null };
}

/** What the service says about searching one index and its current work. */
export type IndexActivity = {
  /** A published index answers searches, even while newer changes are indexed. */
  searchable: boolean;
  /** null when the service did not report it. */
  paused: boolean | null;
  /** Files that have vectors, when the index builds any. */
  vectors: { done: number; total: number } | null;
  work: { phase: string | null; job: string | null; done: number | null; total: number | null } | null;
  /** What happened to the latest saved source changes; `idle` when none wait. */
  changes: string;
};

export function indexActivity(reply: CallResult, progressReply?: CallResult): IndexActivity {
  const payload = withWork(statusBody(reply) ?? {}, progressReply);
  const status = statusSummary(payload);
  const { job, waiting, last } = jobsOf(payload);
  const work = rec(payload.work);
  const progress = waiting ? null : rec(rec(work?.progress)?.progress);
  const current = job !== null && !(waiting && status.workPaused);
  const observed = status.freshness !== 'unknown' && status.freshness !== 'unavailable';
  const number = (value: unknown) => typeof value === 'number' && Number.isSafeInteger(value) && value >= 0 ? value : null;
  return {
    searchable: status.indexState === 'available',
    paused: status.workPaused ?? null,
    vectors: status.semanticCompleted !== undefined && status.semanticSelected !== undefined && status.semanticSelected > 0
      ? { done: status.semanticCompleted, total: status.semanticSelected } : null,
    work: current ? { phase: waiting ? 'waiting' : status.workPhase ?? null, job: str(job.id),
      done: number(progress?.captured_files), total: number(progress?.total_files) } : null,
    changes: observed || work === null ? status.freshness
      : job !== null && !READ_ONLY_JOBS.has(job.kind) ? waiting ? 'pending' : 'running'
      : last?.state === 'failed' ? 'failed' : 'idle',
  };
}
