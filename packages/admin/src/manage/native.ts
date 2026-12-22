// SPDX-License-Identifier: Apache-2.0
// One request to the local service, and what a person reads when it fails.
import { presentError } from '../../../ui/src/errorCatalog';
import { call, isUnconfirmedChange, type CallResult } from '../api';
import type { BrowserOperation } from '../operations';
import { pageHost } from '../pageHost';

export type Rec = Record<string, unknown>;
export const rec = (value: unknown): Rec | null => typeof value === 'object' && value !== null && !Array.isArray(value) ? value as Rec : null;
export const str = (value: unknown): string | null => typeof value === 'string' ? value : null;
export const num = (value: unknown): number | null => typeof value === 'number' && Number.isFinite(value) ? value : null;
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
  catalog_revision_changed: 'Folders or groups changed in another window, so nothing was saved. Review the change again.',
  admin_review_unknown: 'This review is too old, so nothing was changed. Review the change again.',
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
};

export function failureOf(result: Exclude<CallResult, { kind: 'ok' }>, doing: string): Failure {
  if (result.kind === 'no_session') return { code: 'signed_out', message: pageHost().kind === 'browser' ? 'This browser is signed out.' : 'The connection to AIRK ended.', unknown: false };
  const unknown = isUnconfirmedChange(result);
  if (result.kind === 'transport') return { code: 'no_answer', message: NOT_ANSWERING, unknown };
  const { error } = result.envelope, native = rec(error.native);
  const code = str(native?.code) ?? str(rec(native?.error)?.code) ?? error.code;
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
