// SPDX-License-Identifier: Apache-2.0
// One request to the local service, and what a person reads when it fails.
import { presentError } from '../../../ui/src/errorCatalog';
import { call, isUnconfirmedChange, type CallResult } from '../api';
import type { BrowserOperation } from '../operations';
import { pageHost } from '../pageHost';

/** Work that reads an index without changing what a search finds. The folder card offers Stop indexing only for other kinds. */
export const READ_ONLY_JOB_KINDS: ReadonlySet<string> = new Set(['inspect', 'plan_inspect', 'verify', 'maintain']);

export type Rec = Record<string, unknown>;
export const rec = (value: unknown): Rec | null => typeof value === 'object' && value !== null && !Array.isArray(value) ? value as Rec : null;
export const str = (value: unknown): string | null => typeof value === 'string' ? value : null;
export const num = (value: unknown): number | null => typeof value === 'number' && Number.isFinite(value) ? value : null;
export const count = (value: unknown): number | null => { const number = num(value); return number !== null && Number.isSafeInteger(number) && number >= 0 ? number : null; };
/** The `source_bytes` and `files` of a row. */
export type Size = { bytes: number; files: number };
export function sizeOf(value: unknown): Size | null {
  const row = rec(value), bytes = count(row?.source_bytes), files = count(row?.files);
  return bytes === null || files === null ? null : { bytes, files };
}
export const arr = (value: unknown): unknown[] => Array.isArray(value) ? value : [];
export const recs = (value: unknown): Rec[] => arr(value).flatMap(item => { const row = rec(item); return row ? [row] : []; });

export type Failure = {
  code: string; message: string;
  /** The change may have been made, so it must be looked up and not sent again. */
  unknown: boolean;
};
export type Reply<T> = { ok: true; value: T } | { ok: false; failure: Failure };

export const NOT_ANSWERING = 'AIRK did not answer.';
/** Reasons that a person can act on. The error catalog explains every other code. */
const REASONS: Record<string, string> = {
  catalog_revision_changed: 'The folder list changed. Reload it, then try again.',
  admin_review_unknown: 'This review is too old, so nothing was changed. Review the change again.',
  change_review_expired: 'This review is too old, so nothing was changed. Review the change again.',
  excluded_folder_changed: 'This folder changed after you opened the review. Nothing changed in AIRK. Choose the folder again.',
  admin_confirmation_mismatch: 'The name you typed is not the current name, so nothing was changed.',
  index_name_conflict: 'Another folder already uses this name. Choose a different name.',
  index_setup_already_registered: 'This storage folder already belongs to an indexed folder. Choose a different one.',
  index_setup_path_missing: 'This folder does not exist. Check the path, or choose the folder with Browse.',
  index_setup_paths_overlap: 'The folder and its private storage overlap. Choose separate locations.',
  index_setup_storage_occupied: 'The storage folder already holds other files. Choose an empty or new folder.',
  index_setup_storage_retained: 'The storage folder still holds the index of a removed folder. Purge that index first, or choose another folder.',
  index_setup_path_redirected: 'This path crosses a symbolic link, junction, or mounted folder. Choose a path without redirection.',
  index_setup_path_not_a_folder: 'This path names a file. Choose a folder.',
  index_setup_exclusion_invalid: 'AIRK cannot exclude one of these paths. Name a file or a folder inside the approved folder.',
  index_setup_exclusion_kind: 'One of the excluded paths is a file, not a folder. Add it again.',
  index_setup_too_many_exclusions: 'A new folder can start with at most 64 exclusions. Add the others after the folder is approved.',
  generated_files_too_many_places: 'AIRK can keep the generated files of at most 64 places, and these do not fit. Keep the folder above several of them, or index all generated files.',
  generated_files_place_invalid: 'AIRK cannot keep one of these places. Name a folder inside the approved folder.',
  model_unavailable: 'The local model of AIRK is missing, so AIRK cannot index this folder. Install AIRK again.',
  model_absent: 'The local model of AIRK is missing, so AIRK cannot index this folder. Install AIRK again.',
  group_rules_refused: 'AIRK could not confirm one of these locations. Check that each folder still exists, and that the group includes at least one.',
  agent_availability_refused: 'AIRK could not find one of these folders, so nothing was changed. Check the exceptions.',
  index_not_removed: 'This folder is still approved. Remove it before you purge its index.',
  index_purge_pending: 'AIRK is already deleting this index.',
  index_already_purged: 'AIRK has already deleted this index.',
  index_move_same_storage: 'The index is already in this folder.',
  usage_counts_unavailable: 'The counts file is busy or could not be opened. Check Diagnostics if the problem continues.',
  index_move_busy: 'Another change to this folder is not finished. After a move, wait until the new index is complete and AIRK has deleted the old one. Then try again.',
  exclusion_job_not_cancelable: 'AIRK is applying an exclusion. Stopping it would leave the folder unsearchable, so wait for it to finish.',
};

/** Words for every service JobKind, matching Rust `BlockingJob::kind_label`. */
export const BLOCKING_JOB_KINDS: Record<string, { label: string; phrase: string }> = {
  index: { label: 'indexing', phrase: 'indexing' },
  reconcile: { label: 'folder refresh', phrase: 'a folder refresh' },
  rebuild: { label: 'index rebuild', phrase: 'an index rebuild' },
  verify: { label: 'integrity check you started', phrase: 'an integrity check you started' },
  configure: { label: 'folder change', phrase: 'a folder change' },
  maintain: { label: 'index cleanup', phrase: 'index cleanup' },
  inspect: { label: 'index inspection', phrase: 'an index inspection' },
  plan_inspect: { label: 'index inspection', phrase: 'an index inspection' },
  repair: { label: 'index repair', phrase: 'an index repair' },
  recover: { label: 'index repair', phrase: 'an index repair' },
};
export const AUTOMATIC_VERIFY_KIND = { label: 'automatic integrity check', phrase: 'an automatic integrity check' } as const;

export function blockingJobLabel(kind: string, automatic = false, work: string | null = null): { label: string; phrase: string } | null {
  if (work === 'applying_exclusion') return { label: 'exclusion change', phrase: 'an exclusion change' };
  if (kind === 'verify' && automatic) return AUTOMATIC_VERIFY_KIND;
  return BLOCKING_JOB_KINDS[kind] ?? null;
}

function isCardStoppable(job: Rec): boolean {
  const kind = str(job.kind);
  return job.can_stop !== false && job.work !== 'applying_exclusion' && kind !== null && kind in BLOCKING_JOB_KINDS && !READ_ONLY_JOB_KINDS.has(kind) && kind !== 'configure';
}

function joinClauses(clauses: readonly string[]): string {
  if (clauses.length <= 1) return clauses[0] ?? '';
  if (clauses.length === 2) return `${clauses[0]!} and ${clauses[1]!}`;
  return `${clauses.slice(0, -1).join(', ')}, and ${clauses.at(-1)!}`;
}

function formatSourceChangeBusy(busy: Rec): string | null {
  const jobs = recs(busy.jobs);
  const truncated = busy.jobs_truncated === true;
  const timedOut = busy.automatic_check_stop_timed_out === true;
  const pendingJobs = num(busy.pending_jobs) ?? 0;
  const runningJobs = num(busy.running_jobs) ?? 0;

  if (timedOut) {
    return 'AIRK asked its automatic integrity check to stop, and it did not finish in time, so nothing was changed. Wait a moment for it to finish, then try again.';
  }

  if (jobs.length > 0) {
    const clauses = jobs.map(job => {
      const kind = str(job.kind);
      const described = kind ? blockingJobLabel(kind, job.automatic === true, str(job.work)) : null;
      const state = str(job.state) === 'running' ? 'running' : 'waiting';
      return `${described ? described.phrase : 'other work'} is ${state}`;
    });
    const more = truncated || pendingJobs + runningJobs > jobs.length;
    const summary = `Cannot change this folder while ${joinClauses(more ? [...clauses, 'other work is active'] : clauses)}, so nothing was changed.`;
    // Offer "Stop indexing" on the folder card only when every blocking job is
    // actually shown and cancelable by that button (not verify/inspect/maintain).
    const cardCanStop = !more && jobs.every(isCardStoppable);
    const guidance = cardCanStop
      ? `Wait for ${jobs.length === 1 ? 'it' : 'them'} to finish, or open the folder card and select Stop indexing, then try again.`
      : `Wait for ${more ? 'the active work' : jobs.length === 1 ? 'it' : 'them'} to finish, then try again.`;
    return `${summary} ${guidance}`;
  }

  if (pendingJobs + runningJobs > 0) {
    const parts: string[] = [];
    if (runningJobs > 0) parts.push(`${runningJobs} running ${runningJobs === 1 ? 'job' : 'jobs'}`);
    if (pendingJobs > 0) parts.push(`${pendingJobs} waiting ${pendingJobs === 1 ? 'job' : 'jobs'}`);
    const total = runningJobs + pendingJobs;
    return `Cannot change this folder while ${parts.join(' and ')} ${total === 1 ? 'is' : 'are'} active, so nothing was changed. Wait for ${total === 1 ? 'it' : 'them'} to finish, then try again.`;
  }

  return null;
}

export function failureOf(result: Exclude<CallResult, { kind: 'ok' }>, doing: string): Failure {
  if (result.kind === 'no_session') return { code: 'signed_out', message: pageHost().kind === 'browser' ? 'This browser is signed out.' : 'The connection to AIRK ended.', unknown: false };
  const unknown = isUnconfirmedChange(result);
  if (result.kind === 'transport') return { code: 'no_answer', message: NOT_ANSWERING, unknown };
  const { error } = result.envelope, native = rec(error.native);
  const code = str(native?.code) ?? str(rec(native?.error)?.code) ?? error.code;
  if (code === 'source_change_jobs_pending') {
    const busy = rec(native?.busy);
    const detailed = busy ? formatSourceChangeBusy(busy) : null;
    if (detailed) return { code, message: detailed, unknown };
  }
  if (REASONS[code]) return { code, message: REASONS[code], unknown };
  const { message, nextStep } = presentError({ code, class: error.class, retryable: error.retryable }, { action: doing, ...(unknown ? { dispatch: 'unknown' } : {}) });
  return { code, message: `${message} ${nextStep}`.trim(), unknown };
}

const unreadable = (doing: string): Failure => ({ code: 'unreadable_reply', message: `AIRK gave an answer to ${doing} that this page cannot read. Reload the page.`, unknown: false });

/** `pick` reads the part of the native result that the page needs, or gives null when it is not there. */
export async function ask<T>(operation: BrowserOperation, body: unknown, doing: string, pick: (result: Rec) => T | null, signal?: AbortSignal): Promise<Reply<T>> {
  return pickReply(await call(operation, body, signal), doing, pick);
}
export function pickReply<T>(reply: CallResult, doing: string, pick: (result: Rec) => T | null): Reply<T> {
  if (reply.kind !== 'ok') return { ok: false, failure: failureOf(reply, doing) };
  const value = pick(rec(reply.envelope.result) ?? {});
  return value === null ? { ok: false, failure: unreadable(doing) } : { ok: true, value };
}
