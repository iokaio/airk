// SPDX-License-Identifier: Apache-2.0
// Readiness of one catalog index as the Indexes page shows it.
//
// The only source is the reply of `indexes.status`: the native `airk_status`
// tool result that `airk index status --index` prints. Fields are read with
// the same summary the editor uses (`statusSummary`). Nothing is counted,
// remembered or guessed here: a reply that reports no index yields no
// numbers, only its state and the reason given.
import type { CallResult } from './api';
import { nativeReadRefusal, vectorEngineRefusal } from '../../ui/src/workbench/search';
import { semanticExplanation, statusSummary } from '../../vscode/src/explorerStatus';

export type IndexReadiness = 'ready' | 'indexing' | 'attention' | 'failed' | 'starting' | 'unavailable';

export const READINESS_LABEL: Readonly<Record<IndexReadiness, string>> = {
  ready: 'Ready',
  indexing: 'Indexing',
  attention: 'Needs attention',
  failed: 'Failed',
  starting: 'Service starting',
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

function refusalReason(reply: CallResult): IndexStatusView {
  switch (reply.kind) {
    case 'no_session':
      return unavailable('This view has no browser session for the status read. Run airk index status.', false);
    case 'transport':
      return unavailable(reply.status === null
        ? 'The service did not answer the status read.'
        : `The status reply could not be read (HTTP ${reply.status}).`, true);
    case 'failed': {
      const error = reply.envelope.error;
      const native = rec(error.native);
      const migration = vectorEngineRefusal(native?.error ?? native);
      if (migration) return { ...unavailable(migration, false), reindexRequired: true };
      const refusal = nativeReadRefusal(native?.error ?? native);
      if (refusal) return unavailable(refusal, error.retryable);
      return unavailable(`The status read was refused: ${error.code}${error.retryable ? ' (retryable)' : ''}.`, error.retryable);
    }
    case 'ok': {
      const native = rec(reply.envelope.result);
      const tool = native?.status === 'tool_result' ? rec(native.result) : null;
      if (tool === null) return unavailable(`The service answered ${str(native?.status) ?? 'an unrecognized result'} instead of a status.`, false);
      const error = rec(rec(tool.structuredContent)?.error);
      const migration = vectorEngineRefusal(error);
      if (migration) return { ...unavailable(migration, false), reindexRequired: true };
      const refusal = nativeReadRefusal(error);
      if (refusal) return unavailable(refusal, error?.retryable === true);
      const code = str(error?.code) ?? str(rec(tool.structuredContent)?.code);
      return unavailable(code !== null
        ? `The status read was refused: ${code}${error?.retryable === true ? ' (retryable)' : ''}.`
        : 'The status tool reported an error without a status.', error?.retryable === true);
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
  const errorText = str(indexError?.message);
  if (status.indexState === 'unknown') {
    // Decision 84: a starting service has observed no index. No counts exist.
    if (status.indexError === 'service_starting') {
      return { readiness: 'starting', files: null, semanticState: null, semantic: null, retryable: true,
        reason: errorText ?? 'The AIRK service is starting, so index readiness is not observed yet. Check status again shortly.' };
    }
    return unavailable(status.indexError !== undefined
      ? `The status did not observe this index: ${status.indexError}${errorText !== null ? ` — ${errorText}` : ''}`
      : 'The status did not report whether this index is available.', indexError?.retryable === true);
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
    const cause = status.indexError ?? (status.freshness === 'failed' || status.workJobState === 'failed' ? 'the latest indexing attempt failed' : null);
    return cause !== null
      ? { ...shared, readiness: 'failed', retryable: false, reason: `The index is not readable: ${cause}${errorText !== null ? ` — ${errorText}` : ''}` }
      : { ...shared, readiness: 'attention', retryable: false, reason: 'The index has no readable publication and no indexing work is reported.' };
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
