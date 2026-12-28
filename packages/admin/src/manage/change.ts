// SPDX-License-Identifier: Apache-2.0
// Every change to folders and groups runs in two steps: the service reviews it,
// then applies exactly what it reviewed. A lost answer is looked up under the
// same review. It is never sent a second time.
import { call, callReviewed, recoveryOf, reviewedCall, reviewOf } from '../api';
import { body, CALLS, type SourceMutationSelection } from '../operations';
import type { DraftId, Sendable } from '../kept';
import type { FolderTracking, Location } from '../../../contracts-gen/i3';
import { failureOf, pickReply, rec, recs, str, type Failure, type Rec, type Reply } from './native';

/** `confirm` is the name that a person must type before the change runs. */
/** `tracking` says whether the exclusion of one folder follows it to another name. With several folders, `untracked` has those that AIRK cannot follow. */
export type Reviewed = { method: unknown; review: string; preview: Rec; doing: string } & Folders;
type Folders = { tracking?: FolderTracking | null; untracked?: readonly Pick<Location, 'source_root_id' | 'path'>[] };
/** Said of each excluded folder that AIRK cannot follow, before the change is sent. */
export const CANNOT_TRACK = 'AIRK can’t track this folder if you rename or move it. If you do, exclude its new path.';
export type Applied = { state: 'done' | 'running'; result: Rec };
export type Outcome = { ok: true; value: Applied } | { ok: false; failure: Failure };

function reviewed(reply: Awaited<ReturnType<typeof call>>, doing: string, method: (result: Rec) => { request: unknown; digest: string | null; preview: unknown } & Folders): Reply<Reviewed> {
  const review = reviewOf(reply);
  return pickReply(reply, doing, result => {
    const { request, digest, preview, tracking = null, untracked = [] } = method(result);
    return review === null || digest === null || request === undefined ? null
      : { method: body.catalogApply(request, digest), review, preview: rec(preview) ?? {}, doing, tracking, untracked };
  });
}
export async function review(revision: number, operation: Rec & { operation: string }, doing: string): Promise<Reply<Reviewed>> {
  const request = { expected_catalog_revision: revision, operation };
  return reviewed(await call(CALLS.catalogPreview, body.catalogPreview(request)), doing, result => ({ request, digest: str(result.preview_digest), preview: result.preview }));
}
/** A change to what an index covers. The service writes the request, because it knows the policy. */
export async function reviewSource(revision: number, folder: string, change: SourceMutationSelection, doing: string): Promise<Reply<Reviewed>> {
  return reviewed(await call(CALLS.sourceDraft, body.sourceDraft(revision, folder, change)), doing, result => {
    const draft = rec(result.draft);
    return { request: draft?.request, digest: str(draft?.preview_digest), preview: draft?.preview, tracking: str(result.folder_tracking) as FolderTracking | null,
      untracked: recs(result.untracked_folders).flatMap(row => { const source_root_id = str(row.source_root_id), path = str(row.path); return source_root_id === null || path === null ? [] : [{ source_root_id, path }]; }) };
  });
}

/** What the service holds of a sent change: done, still running, or never received. */
export async function lookUp(change: Pick<Reviewed, 'review' | 'doing'>): Promise<Outcome> {
  const reply = await call(CALLS.catalogReceipt, reviewedCall(body.catalogReceipt(), change.review));
  if (reply.kind !== 'ok') return { ok: false, failure: { ...failureOf(reply, change.doing), unknown: true } };
  const result = rec(reply.envelope.result) ?? {}, fence = rec(result.fence);
  if (rec(result.receipt)) return { ok: true, value: { state: 'done', result } };
  if (fence?.state === 'pending') return { ok: true, value: { state: 'running', result } };
  return { ok: false, failure: { code: 'not_received', message: 'AIRK has no record of this change, so nothing was changed. Review it again.', unknown: false } };
}

export async function apply(change: Reviewed, typed: string | null = null): Promise<Outcome> {
  const reply = await callReviewed(CALLS.catalogApply, change.method, change.review, typed);
  if (reply.kind === 'ok') return { ok: true, value: { state: 'done', result: rec(reply.envelope.result) ?? {} } };
  const failure = failureOf(reply, change.doing);
  if (!failure.unknown) return { ok: false, failure };
  return lookUp({ review: recoveryOf(reply) ?? change.review, doing: change.doing });
}

/** A change with nothing to weigh, such as a new name, is reviewed and applied in one press. `draft` names what was typed for it. */
export function oneStep(revision: number, operation: Rec & { operation: string }, doing: string, draft: DraftId | null): Sendable<Applied> {
  let change: Reviewed | null = null;
  return { doing, draft,
    async send() {
      const reply = await review(revision, operation, doing);
      // A review changes nothing, so a lost one leaves nothing to look up.
      if (!reply.ok) return { ok: false, failure: { ...reply.failure, unknown: false } };
      return apply(change = reply.value);
    },
    check: () => lookUp(change!) };
}
