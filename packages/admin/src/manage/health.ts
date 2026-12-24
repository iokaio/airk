// SPDX-License-Identifier: Apache-2.0
// What Admin says about one index. The words come from two replies of the
// service: the index status and the work in progress. A fact that a reply does
// not give stays unsaid.
import { call } from '../api';
import { body, CALLS } from '../operations';
import { ask, num, rec, recs, str, failureOf, type Rec } from './native';
import type { Folder } from './catalog';
import type { Tone } from './parts';

export type Job = { id: string; running: boolean; done: number | null; total: number | null };
export type Watching = { on: boolean; polled: boolean; problem: string | null };
export type Health = {
  tone: Tone; label: 'Ready' | 'Indexing' | 'Partial' | 'Paused' | 'Failed' | 'Unknown'; text: string;
  /** A published index answers searches, also while newer changes are indexed. */
  searchable: boolean;
  revision: string | null; files: number | null; leftOut: number; paused: boolean;
  job: Job | null; needsRebuild: boolean;
  watching: Watching | null;
};

const FAILURES: Record<string, string> = {
  source_unavailable: 'AIRK cannot open this folder. It may have been moved or renamed, or a drive may be missing. Refresh when it is back, or remove it in Folders.',
  source_changed: 'The folder at this path is not the one you approved. Remove it and add the right one.',
  source_limit_exceeded: 'The folder is larger than AIRK can index. Exclude some of it, then refresh.',
  protected_source_boundary: 'Part of the folder belongs to AIRK itself. Exclude that part, then refresh.',
  storage_full: 'The disk that holds the index is full. Free some space, then refresh.',
  storage_quota_reached: 'The index reached its storage limit. Exclude some of the folder, then refresh.',
  index_old_format: 'An earlier version of AIRK made this index. Rebuild it.',
  index_damaged: 'The index is damaged. Rebuild it.',
  index_busy: 'Another program is using the index. Try again in a moment.',
  work_stalled: 'Indexing stopped making progress. Refresh to try again.',
  work_interrupted: 'Indexing was interrupted. Refresh to try again.',
  refresh_failed: 'The last refresh failed. Refresh to try again.',
};
const REASONS: Record<string, string> = {
  unwatched: 'Changes since the last refresh are not checked, because watching is off.',
  polled: 'AIRK checks this folder from time to time.',
  watch_gap: 'AIRK may have missed changes. Refresh to check every file.',
  reconciliation_interrupted: 'The last refresh did not finish. Refresh to try again.',
  reconciliation_pending: 'AIRK has yet to check every file.',
  never_indexed: 'AIRK has not indexed this folder yet.',
};
/** Work that reads an index without changing what a search finds. */
const READS = new Set(['inspect', 'plan_inspect', 'verify', 'maintain']);
const jobOf = (progress: Rec | null): Job | null => {
  const observed = rec(progress?.observation), work = rec(observed?.progress), current = rec(observed?.job);
  const waiting = rec(progress?.pending_job) ?? recs(progress?.queued_jobs)[0] ?? null;
  const job = current?.state === 'running' || current?.state === 'pending' ? current : waiting;
  const id = str(job?.id);
  if (id === null || READS.has(String(job!.kind))) return null;
  const own = job === current;
  return { id, running: job!.state === 'running', done: own ? num(work?.extracted_files) : null, total: own ? num(work?.total_files) : null };
};

/** `status` is the structured result of the status read, `progress` the reply about work. Null means that it could not be read. */
export function healthOf(status: Rec | null, progress: Rec | null, watch: Rec | null, unread: string): Health {
  const freshness = rec(status?.freshness), problem = rec(status?.index_error), code = str(freshness?.failure) ?? str(problem?.code);
  const searchable = status?.index_state === 'available', paused = progress?.project_paused === true, job = jobOf(progress);
  const observed = rec(watch?.observation), backend = observed?.backend;
  const base = {
    searchable, paused, job, files: num(status?.files), leftOut: num(rec(status?.omissions)?.files) ?? 0,
    revision: str(rec(status?.publication)?.token)?.split(':').at(-1)?.slice(0, 7) ?? null,
    needsRebuild: code === 'index_old_format' || code === 'index_damaged',
    watching: observed ? { on: observed.enabled === true, polled: backend === 'periodic_fallback', problem: str(observed.failure) } : null,
  };
  const say = (tone: Tone, label: Health['label'], text: string): Health => ({ ...base, tone, label, text });
  if (paused && (job || freshness?.reason === 'paused' || searchable)) {
    return say('quiet', 'Paused', searchable ? 'Indexing is paused. Searches use the last index.' : 'Indexing is paused, and this folder has no index yet.');
  }
  if (job || freshness?.state === 'refreshing') {
    return searchable ? say('wait', 'Indexing', 'AIRK is indexing saved changes. Searches use the last index until it finishes.')
      : say('wait', 'Indexing', 'AIRK is building the first index.');
  }
  if (code !== null && FAILURES[code]) return say('bad', 'Failed', FAILURES[code] + (searchable ? ' The previous index is kept.' : ''));
  if (status === null || status.index_state === 'unknown') return say('quiet', 'Unknown', code === 'service_starting' ? 'AIRK is starting. The state of this index follows shortly.' : unread);
  // The service gives this code also between the approval of a folder and its first index.
  if (!searchable && code === 'index_status_unavailable') return say('quiet', 'Unknown', 'AIRK finds no index for this folder yet. If this stays, refresh it.');
  if (!searchable) return freshness?.reason === 'never_indexed' || problem === null ? say('wait', 'Partial', 'This folder has no index yet. Refresh to build it.')
    : say('bad', 'Failed', 'AIRK cannot read this index. Rebuild it.');
  if (freshness?.state === 'current') return say('good', 'Ready', 'The index matches the saved files.');
  if (freshness?.state === 'changes_detected') return say('wait', 'Partial', 'Saved changes are not indexed yet.');
  if (freshness?.reason === 'reconciliation_failed') return say('bad', 'Failed', FAILURES.refresh_failed! + ' The previous index is kept.');
  const reason = REASONS[str(freshness?.reason) ?? ''];
  return say(freshness?.reason === 'unwatched' || freshness?.reason === 'polled' ? 'good' : 'wait', freshness?.reason === 'unwatched' || freshness?.reason === 'polled' ? 'Ready' : 'Partial',
    reason ?? 'AIRK could not confirm that the index matches the saved files.');
}

export async function readHealth(folder: Folder, signal: AbortSignal): Promise<Health> {
  const [status, progress, watch] = await Promise.all([
    call(CALLS.indexStatus, { index_id: folder.id }, signal),
    ask(CALLS.indexProgress, body.indexesProgress(folder.binding), 'reading the progress', result => result, signal),
    ask(CALLS.indexWatchState, body.indexesWatchState(folder.binding), 'reading the watch state', result => result, signal),
  ]);
  const tool = status.kind === 'ok' ? rec(rec(status.envelope.result)?.result) : null, found = rec(tool?.structuredContent);
  const refused = tool?.isError === true ? rec(found?.error) ?? found : null;
  const unread = status.kind === 'ok' ? 'AIRK could not read the state of this index.' : failureOf(status, 'reading the state of this index').message;
  return healthOf(refused ? { index_state: 'unknown', index_error: refused } : found, progress.ok ? progress.value : null, watch.ok ? watch.value : null, unread);
}
/** "1,204 of 3,870 files", as far as the service counted. */
export const progressText = (job: Job): string => !job.running ? 'Waiting to start'
  : job.done === null ? 'Looking for files' : job.total === null ? `${job.done.toLocaleString('en-US')} files read` : `${job.done.toLocaleString('en-US')} of ${job.total.toLocaleString('en-US')} files read`;
