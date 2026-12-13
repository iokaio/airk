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

export type IndexReadiness = 'ready' | 'indexing' | 'attention' | 'failed' | 'starting' | 'waiting_memory' | 'unavailable';

export const READINESS_LABEL: Readonly<Record<IndexReadiness, string>> = {
  ready: 'Ready',
  indexing: 'Indexing',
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

/** What the Indexes page shows for one `indexes.status` reply. */
export function indexStatusView(reply: CallResult): IndexStatusView {
  const body = statusBody(reply);
  if (body === null) return refusalReason(reply);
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
  const working = status.workJobState === 'running' || status.workJobState === 'pending'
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
    if (status.indexError !== undefined) return { ...shared, readiness: 'failed', retryable: false,
      reason: statusFailure(status.indexError, indexError?.retryable === true) };
    if (status.freshness === 'failed' || status.workJobState === 'failed') return { ...shared, readiness: 'failed', retryable: false,
      reason: 'The latest indexing attempt failed. Check Jobs and logs for this folder.' };
    return { ...shared, readiness: 'attention', retryable: false, reason: 'The index has no readable publication and no indexing work is reported.' };
  }
  if (status.workPaused === true) return { ...shared, readiness: 'attention', retryable: false, reason: 'Indexing is paused.' };
  if (status.freshness === 'failed') {
    return { ...shared, readiness: 'attention', retryable: false, reason: 'The latest source update failed. The published snapshot is still readable.' };
  }
  if (status.freshness === 'blocked') {
    return { ...shared, readiness: 'attention', retryable: false, reason: 'Source updates are blocked. The published snapshot is still readable.' };
  }
  if (working) return { ...shared, readiness: 'indexing', retryable: true, reason: 'Saved source changes are being indexed. Counts describe the published snapshot.' };
  if (status.semantic === 'failed') return { ...shared, readiness: 'attention', retryable: false, reason: 'Semantic indexing failed. Text search is still readable.' };
  if (status.semantic === 'unavailable') return { ...shared, readiness: 'attention', retryable: false, reason: 'The semantic pipeline is unavailable. Text search is still readable.' };
  return { ...shared, readiness: 'ready', retryable: false, reason: null };
}

/** What one `indexes.status` reply says about searching and current work. */
export type IndexActivity = {
  /** A published index answers searches, even while newer changes are indexed. */
  searchable: boolean;
  /** null when the service did not report it. */
  paused: boolean | null;
  watching: boolean | null;
  /** Files that have vectors, when the index builds any. */
  vectors: { done: number; total: number } | null;
  work: { phase: string | null; job: string | null; done: number | null; total: number | null } | null;
  /** The saved meaning-based search setting; null when it was not reported. */
  meaning: boolean | null;
  /** What happened to the latest saved source changes; `idle` when none wait. */
  changes: string;
};

export function indexActivity(reply: CallResult): IndexActivity {
  const payload = statusBody(reply);
  if (payload === null) return { searchable: false, paused: null, watching: null, vectors: null, work: null, meaning: null, changes: 'unknown' };
  const status = statusSummary(payload);
  const working = status.workJobState === 'running' || status.workJobState === 'pending';
  const work = rec(payload.work), watch = rec(work?.watch);
  const sample = rec(work?.progress), progress = rec(sample?.progress);
  const number = (value: unknown) => typeof value === 'number' && Number.isSafeInteger(value) && value >= 0 ? value : null;
  return {
    searchable: status.indexState === 'available',
    paused: status.workPaused ?? null,
    watching: typeof watch?.enabled === 'boolean' ? watch.enabled : null,
    vectors: status.semanticCompleted !== undefined && status.semanticSelected !== undefined && status.semanticSelected > 0
      ? { done: status.semanticCompleted, total: status.semanticSelected } : null,
    work: working ? { phase: status.workPhase ?? null, job: str(rec(sample?.job)?.id),
      done: number(progress?.captured_files), total: number(progress?.total_files) } : null,
    meaning: status.vectorsEnabled ?? null,
    changes: status.freshness,
  };
}
