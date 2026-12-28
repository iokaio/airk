// SPDX-License-Identifier: Apache-2.0
// What Admin says about one index. The words come from two replies of the
// service: the index status and the work in progress. A fact that a reply does
// not give stays unsaid.
import { call } from '../api';
import { FOLDER_SAVE_TITLE, READ_INTERRUPTED_TITLE, START_FAILED_TEXT, START_FAILED_TITLE, gitFailureText } from '../../../ui/src/evidence/words';
import { leftOut, type LeftOut } from '../omissions';
import { body, CALLS } from '../operations';
import { ask, num, READ_ONLY_JOB_KINDS, rec, recs, str, failureOf, type Rec } from './native';
import type { Folder } from './catalog';
import { generatedOf, type GeneratedFiles } from './generatedFiles';
import type { Tone } from './parts';
import { allLeftOut, leftOutOf, type LeftOut as LeftOutForSize } from './sizeCheck';

export type Job = {
  id: string;
  kind: string;
  work: string | null;
  unit: string | null;
  canStop: boolean | null;
  retry: string | null;
  running: boolean;
  stoppable: boolean;
  phase: string | null;
  activity: string | null;
  discovered: number | null;
  captured: number | null;
  extracted: number | null;
  prepared: number | null;
  committed: number | null;
  verified: number | null;
  done: number | null;
  total: number | null;
  elapsedMs: number | null;
  idleMs: number | null;
  paused: boolean;
  stalled: boolean;
};
export type Watching = { on: boolean; note: string | null };

/** What the card offers for the state of an index. The card and the watch note both ask here, so the note names no other button. */
export type NextAction = 'stop' | 'refresh' | 'resume' | 'rebuild' | null;
export function nextAction(state: Pick<Health, 'job' | 'storageMissing' | 'policyFailed' | 'paused' | 'needsRebuild'>): NextAction {
  if (state.job?.stoppable) return 'stop';
  if (state.job || state.storageMissing) return null;
  if (state.policyFailed) return 'refresh';
  return state.paused ? 'resume' : state.needsRebuild ? 'rebuild' : 'refresh';
}

/** `updating` is false while the folder is paused or its index has a problem. The status and the watch state are two reads, so neither proves the system or the time of the other. */
function watchNote(watch: Rec, freshness: Rec | null, updating: boolean, action: NextAction): string | null {
  if (watch.enabled !== true) return null;
  const checks = updating ? ' AIRK checks it from time to time.' : '';
  // A limit can leave some roots watched. In that case events alone are not enough.
  if (str(watch.failure)?.endsWith('_limit')) return `AIRK cannot watch all of this folder because it is over a watch limit.${checks}`;
  if (watch.backend === 'periodic_fallback') return `AIRK cannot watch all of this folder right now.${checks}`;
  // The watcher reports no failure, but the last check could not account for every later change.
  if (updating && watch.backend === 'native' && watch.failure === null && freshness?.reason === 'polled' && freshness.state !== 'current') {
    return `AIRK updates this folder when files change, but it cannot confirm that it saw every change.${action === 'refresh' ? ' Use Refresh now to be sure.' : ''}`;
  }
  return null;
}
export type Health = {
  tone: Tone;
  label: 'Saving' | 'Ready' | 'Indexing' | 'Updating' | 'Checking' | 'Cleaning up' | 'Recovering' | 'Repairing' | 'Partial index' | 'Partial' | 'Paused' | 'Failed' | 'Unknown';
  text: string;
  /** A published index answers searches, also while newer changes are indexed. */
  searchable: boolean;
  revision: string | null; files: number | null; leftOut: number; inUseCount: number; skippedLinksCount: number; omissions: LeftOut | null; paused: boolean;
  /** Subfolders that AIRK left out by itself because of a size limit. */
  tooLarge: LeftOutForSize | null;
  /** Files that a program wrote by itself. Null if the status says nothing about them. */
  generated: GeneratedFiles | null;
  /** The last indexing stopped because the folder is over a size limit. */
  overSize: boolean;
  /** The source folder is another one, or an excluded folder is missing in it. */
  sourceChanged: boolean;
  job: Job | null; needsRebuild: boolean; storageMissing: boolean; policyFailed: boolean;
  cleanupPending: boolean; cleanupError: string | null; cleanupRetrying: boolean;
  watching: Watching | null;
};

const NO_PROGRESS_THRESHOLD_MS = 30_000;

export function formatJobDuration(milliseconds: number): string {
  const secs = Math.max(0, Math.floor(milliseconds / 1_000));
  if (secs < 60) return `${secs}s`;
  if (secs < 3_600) {
    const mins = Math.floor(secs / 60), rem = secs % 60;
    return rem === 0 ? `${mins}m` : `${mins}m ${rem}s`;
  }
  const hours = Math.floor(secs / 3_600), mins = Math.floor((secs % 3_600) / 60);
  return mins === 0 ? `${hours}h` : `${hours}h ${mins}m`;
}

const pluralCount = (count: number, one: string, many: string): string =>
  `${count.toLocaleString('en-US')} ${count === 1 ? one : many}`;

const FAILURES: Record<string, string> = {
  source_unavailable: 'AIRK cannot open this folder. It may have been moved or renamed, or a drive may be missing. Refresh when it is back, or remove it in Folders.',
  source_changed: 'The folder at this path is not the one you approved. Remove it and add the right one.',
  source_limit_exceeded: 'The folder is over a size limit, and AIRK could not bring it within the limit by leaving out subfolders. Exclude some of it, then refresh.',
  source_file_in_use: 'Another program is using a file that AIRK needs. Close the program, then try again.',
  protected_source_boundary: 'Part of the folder belongs to AIRK itself. Exclude that part, then refresh.',
  source_policy_unavailable: 'AIRK could not finish applying the exclusions of this folder. Refresh the folder to try again.',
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
  polled: 'Later changes may be missing.',
  watch_gap: 'AIRK may have missed changes. Refresh to check every file.',
  reconciliation_interrupted: 'The last refresh did not finish. Refresh to try again.',
  reconciliation_pending: 'AIRK has yet to check every file.',
  files_in_use: 'Another program is using some files in this folder. AIRK kept earlier indexed content where available and will retry automatically.',
  never_indexed: 'AIRK has not indexed this folder yet.',
};
const isIndexingKind = (kind: string): boolean => kind === 'index' || kind === 'reconcile' || kind === 'rebuild';
const isIndexingJob = (job: Job): boolean => job.work != null ? job.work === 'indexing' : isIndexingKind(job.kind);
const isExclusionJob = (job: Job): boolean => job.work === 'applying_exclusion' || (job.work == null && job.kind === 'configure' && job.activity === 'applying_exclusion');

const isStaleObservation = (observed: Rec | null): boolean => {
  if (!observed) return false;
  const worker = rec(observed.worker), current = rec(observed.job);
  const workerGen = num(worker?.fencing_generation);
  const currentGen = num(observed.current_fencing_generation);
  const jobGen = num(current?.fencing_generation);
  if (workerGen !== null && currentGen !== null && workerGen !== currentGen) return true;
  if (workerGen !== null && jobGen !== null && jobGen !== workerGen) return true;
  return false;
};

const isCleanupRetryJob = (candidate: Rec | null): boolean => {
  if (!candidate) return false;
  const work = str(candidate.work), kind = str(candidate.kind), state = str(candidate.state);
  return work === 'cleaning_up' || kind === 'maintain' || (work === 'applying_exclusion' && state === 'succeeded');
};

const jobOf = (progress: Rec | null, removalPending: boolean): Job | null => {
  const observed = rec(progress?.observation), workProgress = rec(observed?.progress), current = rec(observed?.job);
  const stale = isStaleObservation(observed);
  const waiting = rec(progress?.pending_job) ?? recs(progress?.queued_jobs)[0] ?? null;
  const liveObserved = !stale && (current?.state === 'running' || current?.state === 'pending') ? current : null;
  const job = liveObserved ?? waiting;
  const id = str(job?.id), kind = str(job?.kind);
  if (id === null || kind === null) return null;
  const own = job === liveObserved;
  const work = (own ? str(workProgress?.work) : null) ?? str(job?.work);
  const unit = own ? str(workProgress?.unit) : null;
  const canStop = typeof job?.can_stop === 'boolean' ? job.can_stop
    : (own && typeof workProgress?.can_stop === 'boolean' ? workProgress.can_stop : null);
  const retry = (own ? str(workProgress?.retry) : null) ?? str(job?.retry);
  const activity = (own ? str(workProgress?.activity) : null)
    ?? (work === 'applying_exclusion' ? 'applying_exclusion' : null)
    ?? (work === null && kind === 'configure' && removalPending ? 'applying_exclusion' : null);
  const captured = own ? num(workProgress?.captured_files) : null;
  const extracted = own ? num(workProgress?.extracted_files) : null;
  const indexed = own ? num(workProgress?.indexed_files) : null;
  const done = own ? (captured !== null || indexed !== null ? Math.max(captured ?? 0, indexed ?? 0) : extracted) : null;
  return {
    id, kind, work, unit, canStop, retry,
    running: job!.state === 'running',
    stoppable: canStop !== false && !READ_ONLY_JOB_KINDS.has(kind) && kind !== 'configure' && work !== 'applying_exclusion',
    phase: own ? str(workProgress?.phase) : null,
    activity,
    discovered: own ? num(workProgress?.discovered_files) : null,
    captured,
    extracted,
    prepared: own ? num(workProgress?.prepared_changes) : null,
    committed: own ? num(workProgress?.committed_changes) : null,
    verified: own ? num(workProgress?.verified_objects) : null,
    done,
    total: own ? num(workProgress?.total_files) : null,
    elapsedMs: own ? num(workProgress?.elapsed_ms) : null,
    idleMs: own ? (num(workProgress?.unpaused_idle_ms) ?? num(workProgress?.last_advance_age_ms)) : null,
    paused: own ? workProgress?.paused === true : false,
    stalled: own ? workProgress?.stalled === true : false,
  };
};

const policyJobOf = (policyJob: Rec, progress: Rec | null, removalPending: boolean): Job | null => {
  const id = str(policyJob.id), kind = str(policyJob.kind);
  if (id === null || kind === null) return null;
  const running = str(policyJob.state) === 'running';
  const observed = rec(progress?.observation), workProgress = rec(observed?.progress), current = rec(observed?.job);
  const progressJobId = str(workProgress?.job);
  const own = running
    && !isStaleObservation(observed)
    && str(current?.id) === id
    && (progressJobId === null || progressJobId === id);
  const work = (own ? str(workProgress?.work) : null) ?? str(policyJob.work) ?? 'applying_exclusion';
  const unit = own ? str(workProgress?.unit) : null;
  const canStop = typeof policyJob.can_stop === 'boolean' ? policyJob.can_stop
    : (own && typeof workProgress?.can_stop === 'boolean' ? workProgress.can_stop : false);
  const retry = (own ? str(workProgress?.retry) : null) ?? str(policyJob.retry);
  const activity = (own ? str(workProgress?.activity) : null)
    ?? (work === 'applying_exclusion' ? 'applying_exclusion' : null)
    ?? (work === null && kind === 'configure' && removalPending ? 'applying_exclusion' : null);
  const captured = own ? num(workProgress?.captured_files) : null;
  const extracted = own ? num(workProgress?.extracted_files) : null;
  const indexed = own ? num(workProgress?.indexed_files) : null;
  const done = own ? (captured !== null || indexed !== null ? Math.max(captured ?? 0, indexed ?? 0) : extracted) : null;
  return {
    id, kind, work, unit, canStop, retry,
    running,
    stoppable: canStop !== false && !READ_ONLY_JOB_KINDS.has(kind) && kind !== 'configure' && work !== 'applying_exclusion',
    phase: own ? str(workProgress?.phase) : null,
    activity,
    discovered: own ? num(workProgress?.discovered_files) : null,
    captured,
    extracted,
    prepared: own ? num(workProgress?.prepared_changes) : null,
    committed: own ? num(workProgress?.committed_changes) : null,
    verified: own ? num(workProgress?.verified_objects) : null,
    done,
    total: own ? num(workProgress?.total_files) : null,
    elapsedMs: own ? num(workProgress?.elapsed_ms) : null,
    idleMs: own ? (num(workProgress?.unpaused_idle_ms) ?? num(workProgress?.last_advance_age_ms)) : null,
    paused: own ? workProgress?.paused === true : false,
    stalled: own ? workProgress?.stalled === true : false,
  };
};

/** The state of an index, and what watching adds to it. */
export function healthOf(status: Rec | null, progress: Rec | null, watch: Rec | null, unread: string, policyStatus: Rec | null = null): Health {
  const health = stateOf(status, progress, watch, unread, policyStatus), observed = rec(watch?.observation);
  if (health.watching === null || observed === null) return health;
  const freshness = rec(status?.freshness), failed = str(freshness?.failure) ?? str(rec(status?.index_error)?.code);
  const updating = !health.paused && failed === null && freshness?.reason !== 'reconciliation_failed' && rec(status?.source_policy)?.removal_pending !== true;
  return { ...health, watching: { ...health.watching, note: watchNote(observed, freshness, updating, nextAction(health)) } };
}

/** `status` is the structured result of the status read, `progress` the reply about work, `policyStatus` the optional `catalog.policy_status` reply when reads are policy-blocked. Null means that it could not be read. */
function stateOf(status: Rec | null, progress: Rec | null, watch: Rec | null, unread: string, policyStatus: Rec | null): Health {
  const freshness = rec(status?.freshness), problem = rec(status?.index_error), problemCode = str(problem?.code);
  const code = str(freshness?.failure) ?? problemCode;
  const sourcePolicy = rec(status?.source_policy), application = rec(sourcePolicy?.application);
  const removalPending = sourcePolicy?.removal_pending === true;
  const cleanupPending = application?.physical_cleanup_pending === true;
  const cleanupError = cleanupPending ? str(application?.cleanup_error) : null;
  const observed = rec(progress?.observation);
  const observedJob = rec(observed?.job);
  const pendingJob = rec(progress?.pending_job);
  const queuedCleanup = recs(progress?.queued_jobs).find(isCleanupRetryJob) ?? null;
  const cleanupSource = isCleanupRetryJob(observedJob) ? observedJob
    : isCleanupRetryJob(pendingJob) ? pendingJob
    : queuedCleanup;
  const cleanupRetrying = cleanupPending && str(cleanupSource?.retry) === 'automatic';
  const searchable = status?.index_state === 'available', paused = progress?.project_paused === true, job = jobOf(progress, removalPending);
  const policyBlocked = !searchable && (code === 'source_policy_unavailable' || removalPending);
  const policySnapshot = rec(policyStatus?.snapshot), policyDoc = rec(policySnapshot?.policy);
  const policyApplication = rec(policySnapshot?.application), policyJob = rec(policyStatus?.job);
  const policyJobState = str(policyJob?.state);
  const policyRunning = policyJobState === 'running';
  const policyWaiting = policyJobState === 'pending';
  const policyFailed = policySnapshot !== null && policyApplication === null && (policyJobState === 'failed' || policyJobState === 'canceled');
  const hasDenyRule = recs(policyDoc?.denies).length > 0;
  const neverFinished = freshness?.reason === 'never_indexed';
  const partialIndex = searchable && neverFinished;
  const completeBefore = searchable && !neverFinished && freshness?.last_reconciled_unix_ms !== null;
  const watchObserved = rec(watch?.observation);
  const watching = watchObserved ? { on: watchObserved.enabled === true, note: null } : null;
  const retryCanceled = watchObserved?.automatic_retry_canceled === true;
  const autoRetry = watching?.on === true && !paused && !retryCanceled;
  const inUseReason = autoRetry
    ? 'Another program is using some files in this folder. AIRK kept earlier indexed content where available and will retry automatically.'
    : 'Another program is using some files in this folder. AIRK kept earlier indexed content where available. Refresh the folder after you close the program.';
  const base = {
    searchable, paused, job, files: num(status?.files), leftOut: num(rec(status?.omissions)?.files) ?? 0,
    inUseCount: num(rec(rec(status?.omissions)?.in_use_files)?.total) ?? 0,
    skippedLinksCount: num(rec(rec(status?.omissions)?.skipped_links)?.total) ?? 0,
    omissions: leftOut(status?.omissions, { autoRetry }),
    generated: generatedOf(status?.generated_files),
    tooLarge: leftOutOf(status?.left_out_for_size), overSize: code === 'source_limit_exceeded', sourceChanged: code === 'source_changed',
    revision: str(rec(status?.publication)?.token)?.split(':').at(-1)?.slice(0, 7) ?? null,
    needsRebuild: code === 'index_old_format' || code === 'index_damaged' || /^rebuild_[a-z_]+_unverified$/.test(problemCode ?? ''),
    storageMissing: problemCode === 'rebuild_index_storage_missing',
    policyFailed: false,
    cleanupPending, cleanupError, cleanupRetrying,
    watching,
  };
  const cleanupNote = !cleanupPending ? ''
    : cleanupError !== null
      ? (cleanupRetrying ? ' Cleanup of excluded data did not finish yet; AIRK will retry automatically.' : ' Cleanup of excluded data did not finish yet.')
    : ' Cleanup of excluded data is still pending.';
  const say = (tone: Tone, label: Health['label'], text: string): Health => ({ ...base, tone, label, text });
  // C3: for a folder that refuses reads because of its policy, the policy reply decides first,
  // keeping its active job as the folder's job and merging progress only when it is for that same job.
  if (policyBlocked) {
    if (policyStatus === null) {
      return { ...base, job: null, tone: 'quiet', label: 'Unknown', text: 'AIRK could not check whether an exclusion is still being applied to this folder.' };
    }
    if (policyRunning && policyJob) {
      return { ...base, job: policyJobOf(policyJob, progress, removalPending), tone: 'wait', label: 'Updating', text: 'AIRK is applying an exclusion.' };
    }
    if (policyWaiting && policyJob) {
      return { ...base, job: policyJobOf(policyJob, progress, removalPending), tone: 'wait', label: 'Updating', text: 'AIRK is waiting to apply an exclusion.' };
    }
    if (policyFailed) {
      const text = hasDenyRule
        ? `${FAILURES.source_policy_unavailable!} You can also remove the exclusion in Exclusions.`
        : FAILURES.source_policy_unavailable!;
      return { ...base, job: null, policyFailed: true, tone: 'bad', label: 'Failed', text };
    }
    return { ...base, job: null, tone: 'quiet', label: 'Unknown', text: 'AIRK could not check whether an exclusion is still being applied to this folder.' };
  }
  const rebuildMessage = str(problem?.message);
  if (rebuildMessage && problemCode === 'source_unavailable' && problem?.retryable === true) {
    return say('wait', 'Updating', rebuildMessage);
  }
  if (rebuildMessage && problemCode && /^rebuild_(index_storage_missing|[a-z_]+_unverified)$/.test(problemCode)) {
    return say('bad', 'Failed', rebuildMessage);
  }
  // S3: an exclusion (or other non-indexing work running while paused) stays visible even when indexing is paused.
  const activeWhilePaused = job !== null && (isExclusionJob(job) || (job.running && !isIndexingJob(job)));
  if (paused && !activeWhilePaused && (job || freshness?.reason === 'paused' || searchable)) {
    return say('quiet', 'Paused', partialIndex ? 'Indexing is paused. Only part of this folder is indexed so far.'
      : searchable ? 'Indexing is paused. Searches use the last index.'
      : 'Indexing is paused, and this folder has no index yet.');
  }
  if (job) {
    if (job.work === 'applying_exclusion' || (job.work == null && job.kind === 'configure' && (job.activity === 'applying_exclusion' || removalPending))) {
      return say('wait', 'Updating', job.running ? 'AIRK is applying an exclusion.' : 'AIRK is waiting to apply an exclusion.');
    }
    if (job.work === 'folder_settings' || (job.work == null && job.kind === 'configure')) {
      return say('wait', 'Updating', 'AIRK is updating this folder.');
    }
    if (job.work === 'checking' || (job.work == null && (job.kind === 'verify' || job.kind === 'inspect' || job.kind === 'plan_inspect'))) {
      return say('wait', 'Checking', 'AIRK is checking this index.');
    }
    if (job.work === 'cleaning_up' || (job.work == null && job.kind === 'maintain')) {
      return say('wait', 'Cleaning up', 'AIRK is cleaning up removed index data.');
    }
    if (job.work === 'recovering' || (job.work == null && job.kind === 'recover')) {
      return say('wait', 'Recovering', 'AIRK is recovering this index.');
    }
    if (job.work == null && job.kind === 'repair') {
      return say('wait', 'Repairing', 'AIRK is repairing this index.');
    }
    if (isIndexingJob(job)) {
      return partialIndex ? say('wait', 'Indexing', 'AIRK is continuing the index. Only part of this folder is searchable so far.')
        : searchable ? say('wait', 'Indexing', 'AIRK is indexing saved changes. Searches use the last index until it finishes.')
        : say('wait', 'Indexing', 'AIRK is building the first index.');
    }
  }
  if (freshness?.state === 'refreshing') {
    return partialIndex ? say('wait', 'Indexing', 'AIRK is continuing the index. Only part of this folder is searchable so far.')
      : searchable ? say('wait', 'Indexing', 'AIRK is indexing saved changes. Searches use the last index until it finishes.')
      : say('wait', 'Indexing', 'AIRK is building the first index.');
  }
  const failureText = gitFailureText(code) ?? (code === null ? null : FAILURES[code]);
  if (failureText) {
    if (partialIndex) return say('bad', 'Partial index', `${failureText} Only part of this folder is indexed so far.${cleanupNote}`);
    const keptNote = completeBefore ? ' The previous index is kept.' : '';
    return say('bad', 'Failed', failureText + keptNote + cleanupNote);
  }
  if (status === null || status.index_state === 'unknown') {
    const waitingForRoom = code === 'scoped_connection_unavailable' && problem?.retryable === true && (num(problem.resident_limit) ?? 0) > 0;
    return say('quiet', 'Unknown', code === 'service_starting' ? 'AIRK is starting. The state of this index follows shortly.'
      : waitingForRoom ? 'AIRK is busy with other folders and will check this index again shortly.'
      : code === 'project_restart_backoff' ? `${START_FAILED_TITLE}. ${START_FAILED_TEXT}` : unread);
  }
  // The service gives this code also between the approval of a folder and its first index.
  if (!searchable && code === 'index_status_unavailable') return say('quiet', 'Unknown', 'AIRK finds no index for this folder yet. If this stays, refresh it.');
  if (!searchable) return freshness?.reason === 'never_indexed' || problem === null ? say('wait', 'Partial', `This folder has no index yet. Refresh to build it.${cleanupNote}`)
    : say('bad', 'Failed', `AIRK cannot read this index. Rebuild it.${cleanupNote}`);
  if (partialIndex) return say('wait', 'Partial index', `The first full index did not finish. Only part of this folder is indexed so far. Refresh to finish indexing.${cleanupNote}`);
  if (freshness?.state === 'current') return say('good', 'Ready', `The index matches the saved files.${cleanupNote}`);
  if (freshness?.state === 'changes_detected') {
    const inUseNote = freshness?.reason === 'files_in_use' ? ` ${inUseReason}` : '';
    return say('wait', 'Partial', `Saved changes are not indexed yet.${inUseNote}${cleanupNote}`);
  }
  if (freshness?.reason === 'reconciliation_failed') return say('bad', 'Failed', FAILURES.refresh_failed! + (completeBefore ? ' The previous index is kept.' : '') + cleanupNote);
  // Watching was turned on after this status was read, so its reason no longer holds.
  const nowWatched = freshness?.reason === 'unwatched' && watching?.on === true;
  const reason = freshness?.reason === 'files_in_use' ? inUseReason : REASONS[nowWatched ? 'polled' : str(freshness?.reason) ?? ''];
  return say(freshness?.reason === 'unwatched' || freshness?.reason === 'polled' ? 'good' : 'wait', freshness?.reason === 'unwatched' || freshness?.reason === 'polled' ? 'Ready' : 'Partial',
    (reason ?? 'AIRK could not confirm that the index matches the saved files.') + cleanupNote);
}

export async function readHealth(folder: Folder, signal: AbortSignal): Promise<Health> {
  const [status, progress, watch] = await Promise.all([
    call(CALLS.indexStatus, { index_id: folder.id }, signal),
    ask(CALLS.indexProgress, body.indexesProgress(folder.binding), 'reading the progress', result => result, signal),
    ask(CALLS.indexWatchState, body.indexesWatchState(folder.binding), 'reading the watch state', result => result, signal),
  ]);
  const tool = status.kind === 'ok' ? rec(rec(status.envelope.result)?.result) : null, found = rec(tool?.structuredContent);
  const refused = tool?.isError === true ? rec(found?.error) ?? found : null;
  const statusFailure = status.kind === 'failed' ? status.envelope.error : null;
  const saving = statusFailure?.code === 'catalog_admission_pending';
  const applying = statusFailure?.code === 'policy_applying';
  const unread = status.kind === 'ok' ? 'AIRK could not read the state of this index.'
    : statusFailure?.code === 'catalog_revision_changed' ? 'The folder list changed. Try again.'
    : status.kind === 'transport' && status.status !== null && status.status < 300 && !status.expired ? `${READ_INTERRUPTED_TITLE}.`
    : failureOf(status, 'reading the state of this index').message;
  const statusObj = refused ? { index_state: 'unknown', index_error: refused } : found;
  const searchable = statusObj?.index_state === 'available';
  const problemCode = str(rec(statusObj?.freshness)?.failure) ?? str(rec(statusObj?.index_error)?.code);
  const removalPending = rec(statusObj?.source_policy)?.removal_pending === true;
  const policyBlocked = !searchable && (problemCode === 'source_policy_unavailable' || removalPending);
  // The status names only the largest folders. The policy has all of them, so the note can say how many share a name.
  const cut = rec(statusObj?.left_out_for_size)?.truncated === true;
  const policyStatus = policyBlocked || cut
    ? await ask(CALLS.policyStatus, body.policyStatus(folder.id), `reading the exclusions of ${folder.name}`, result => result, signal)
    : null;
  const policy = policyStatus?.ok ? policyStatus.value : null, health = healthOf(statusObj, progress.ok ? progress.value : null, watch.ok ? watch.value : null, unread, policyBlocked ? policy : null);
  if (saving) return { ...health, tone: 'wait', label: 'Saving', text: `${FOLDER_SAVE_TITLE}.` };
  if (applying) return { ...health, tone: 'wait', label: 'Updating', text: 'AIRK is applying a change to this folder.' };
  return cut ? { ...health, tooLarge: allLeftOut(policy) ?? health.tooLarge } : health;
}

function stepText(job: Job): string {
  if (!job.running) {
    if (job.work === 'applying_exclusion' || (job.work == null && job.kind === 'configure' && job.activity === 'applying_exclusion')) return 'Waiting to apply an exclusion';
    if (job.work === 'folder_settings' || (job.work == null && job.kind === 'configure')) return 'Waiting to update folder settings';
    if (job.work === 'checking' || (job.work == null && (job.kind === 'verify' || job.kind === 'inspect' || job.kind === 'plan_inspect'))) return 'Waiting to check the index';
    if (job.work === 'cleaning_up' || (job.work == null && job.kind === 'maintain')) return 'Waiting to clean up';
    if (job.work === 'recovering' || (job.work == null && job.kind === 'recover')) return 'Waiting to recover the index';
    if (job.work == null && job.kind === 'repair') return 'Waiting to repair the index';
    return 'Waiting to start';
  }
  const total = job.total !== null && job.total > 0 ? job.total : null;
  if (isExclusionJob(job)) {
    if (job.phase === 'preparing') {
      if (total !== null) return `Applying an exclusion: ${(job.prepared ?? 0).toLocaleString('en-US')} of ${total.toLocaleString('en-US')} excluded files processed`;
      if (job.prepared !== null && job.prepared > 0) return `Applying an exclusion: ${pluralCount(job.prepared, 'excluded file', 'excluded files')} processed`;
      return 'Applying an exclusion: checking indexed files';
    }
    if (job.phase === 'publishing') {
      if (total !== null && job.committed !== null && job.committed > 0) return `Applying an exclusion: ${job.committed.toLocaleString('en-US')} of ${total.toLocaleString('en-US')} excluded files removed`;
      if (job.committed !== null && job.committed > 0) return `Applying an exclusion: ${pluralCount(job.committed, 'excluded file', 'excluded files')} removed`;
      return 'Applying an exclusion: saving the index';
    }
    if (job.phase === 'retiring') {
      if (job.verified !== null && job.verified > 0) {
        return job.unit === 'objects_checked'
          ? `Cleaning up: ${pluralCount(job.verified, 'object', 'objects')} checked`
          : `Cleaning up: ${pluralCount(job.verified, 'file', 'files')} cleaned up`;
      }
      return 'Cleaning up';
    }
    if (job.phase === 'finished') return 'Finishing exclusion';
    return 'Applying an exclusion';
  }
  if (job.work === 'folder_settings' || (job.work == null && job.kind === 'configure')) return job.phase === 'retiring' ? 'Cleaning up' : 'Updating folder settings';
  if (job.work === 'checking' || (job.work == null && (job.kind === 'verify' || job.kind === 'inspect' || job.kind === 'plan_inspect'))) {
    if (job.unit === 'objects_checked') {
      if (job.kind === 'inspect' || job.kind === 'plan_inspect') {
        return job.verified !== null && job.verified > 0 ? `Checking the index: ${pluralCount(job.verified, 'object', 'objects')} checked` : 'Checking the index';
      }
      if (total !== null && job.verified !== null && job.verified > 0) return `Checking the index: ${job.verified.toLocaleString('en-US')} of ${total.toLocaleString('en-US')} objects checked`;
      return job.verified !== null && job.verified > 0 ? `Checking the index: ${pluralCount(job.verified, 'object', 'objects')} checked` : 'Checking the index';
    }
    if (total !== null && job.verified !== null && job.verified > 0) return `Checking the index: ${job.verified.toLocaleString('en-US')} of ${total.toLocaleString('en-US')} files checked`;
    return job.verified !== null && job.verified > 0 ? `Checking the index: ${pluralCount(job.verified, 'file', 'files')} checked` : 'Checking the index';
  }
  if (job.work === 'cleaning_up' || (job.work == null && job.kind === 'maintain')) {
    if (job.verified !== null && job.verified > 0) {
      return job.unit === 'objects_reclaimed'
        ? `Cleaning up: ${pluralCount(job.verified, 'object', 'objects')} reclaimed`
        : `Cleaning up: ${pluralCount(job.verified, 'file', 'files')} cleaned up`;
    }
    return 'Cleaning up';
  }
  if (job.work === 'recovering' || (job.work == null && job.kind === 'recover')) return 'Recovering the index';
  if (job.work == null && job.kind === 'repair') return job.phase === 'verifying' ? 'Checking the index' : job.phase === 'retiring' ? 'Cleaning up' : 'Repairing the index';
  switch (job.phase) {
    case 'starting': return 'Starting';
    case 'discovering':
      return job.discovered !== null && job.discovered > 0 ? `Looking for files: ${pluralCount(job.discovered, 'file', 'files')} found` : 'Looking for files';
    case 'extracting': {
      const read = job.done ?? 0;
      const readTotal = total !== null && read <= total ? total : null;
      if (readTotal !== null) return `Reading files: ${read.toLocaleString('en-US')} of ${readTotal.toLocaleString('en-US')} files read`;
      return read > 0 ? `Reading files: ${pluralCount(read, 'file', 'files')} read` : 'Reading files';
    }
    case 'preparing':
      return job.prepared !== null && job.prepared > 0 ? `Preparing the index: ${pluralCount(job.prepared, 'change', 'changes')} prepared` : 'Preparing the index';
    case 'publishing': {
      if (job.committed !== null && job.committed > 0 && job.prepared !== null && job.prepared > 0) {
        return `Saving the index: ${job.committed.toLocaleString('en-US')} of ${job.prepared.toLocaleString('en-US')} changes saved`;
      }
      return job.committed !== null && job.committed > 0 ? `Saving the index: ${pluralCount(job.committed, 'change', 'changes')} saved` : 'Saving the index';
    }
    case 'embedding': return 'Preparing for search';
    case 'verifying': return job.verified !== null && job.verified > 0
      ? (job.unit === 'objects_checked' ? `Checking the index: ${pluralCount(job.verified, 'object', 'objects')} checked` : `Checking the index: ${pluralCount(job.verified, 'file', 'files')} checked`)
      : 'Checking the index';
    case 'recovering': return 'Recovering the index';
    case 'retiring': return job.verified !== null && job.verified > 0
      ? (job.unit === 'objects_reclaimed' ? `Cleaning up: ${pluralCount(job.verified, 'object', 'objects')} reclaimed` : `Cleaning up: ${pluralCount(job.verified, 'file', 'files')} cleaned up`)
      : 'Cleaning up';
    case 'finished': return 'Finishing';
    default: {
      if (job.done !== null && job.done > 0) {
        return total !== null ? `Reading files: ${job.done.toLocaleString('en-US')} of ${total.toLocaleString('en-US')} files read` : `Reading files: ${pluralCount(job.done, 'file', 'files')} read`;
      }
      return 'Looking for files';
    }
  }
}

/** Step, real count, elapsed time, and any no-progress notice for one job (Decision 196). */
export const progressText = (job: Job): string => {
  const parts = [stepText(job)];
  if (job.running && job.elapsedMs !== null) {
    parts.push(`Running for ${formatJobDuration(job.elapsedMs)}`);
  }
  if (job.running && !job.paused && (job.stalled || (job.idleMs !== null && job.idleMs >= NO_PROGRESS_THRESHOLD_MS))) {
    parts.push(`No progress for ${formatJobDuration(job.idleMs ?? job.elapsedMs ?? 0)}`);
  }
  return parts.join(' · ');
};

/** Single-line summary of folder health and any active job, saying the step once (F2). */
export const healthLine = (state: Health): string => {
  if (state.label === 'Saving' || !state.job) return state.text;
  if (!isIndexingJob(state.job) && (!state.paused || isExclusionJob(state.job) || state.job.running)) return `${progressText(state.job)}.`;
  return `${state.text} ${progressText(state.job)}.`;
};
