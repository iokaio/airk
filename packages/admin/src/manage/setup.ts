// SPDX-License-Identifier: Apache-2.0
// One reviewed setup: a new folder, or other storage for the index of a folder.
// The service builds the draft, and approving sends exactly that draft. A lost
// answer is looked up under the same review. It is never sent a second time.
import { call, callReviewed, recoveryOf, reviewedCall } from '../api';
import { readableFolderPath } from '../folderPicker';
import type { DraftId, Sendable } from '../kept';
import { likelyLeftOut } from '../omissions';
import { body, CALLS, type SetupExclusion } from '../operations';
import type { SetupChoice } from './Generated';
import { placeOf } from './generatedFiles';
import { failureOf, rec, recs, str, type Rec, type Reply } from './native';

export type Setup = { draft: Rec; review: string; doing: string; name: string; root: string; storage: string; watch: boolean; exclusions: readonly ReviewedExclusion[]; generated: SetupChoice; leftOut: string | null };
/** `root` is the alias of a source folder beside the primary one. `untracked`: AIRK cannot follow the folder to another name. */
type ReviewedExclusion = SetupExclusion & { untracked: boolean };
export type Added = { id: string; name: string } | 'unfinished';

export function setupOf(result: Rec, review: string | null, doing: (name: string) => string): Setup | null {
  const draft = rec(result.draft), request = rec(draft?.request), registration = rec(request?.registration), name = str(request?.name), root = str(registration?.root), storage = str(registration?.data_root);
  if (draft === null || review === null || name === null || root === null || storage === null) return null;
  const chosen = rec(request?.generated_files), sources = recs(request?.sources), untracked = recs(result.untracked_folders);
  return { draft, review, doing: doing(name), name, root: readableFolderPath(root), storage: readableFolderPath(storage), watch: request?.setup_watch === true, leftOut: likelyLeftOut(result.likely_omitted),
    generated: { on: chosen?.on !== false, kept: recs(chosen?.kept).flatMap(row => { const place = placeOf(row.place); return place === null ? [] : [place]; }) },
    exclusions: recs(request?.exclusions).flatMap((row): ReviewedExclusion[] => {
      const path = str(row.path), kind = row.kind === 'exact' ? 'exact' as const : 'subtree' as const, aliases = sources.find(source => source.owner !== true && source.canonical_path === row.source)?.aliases;
      return path === null ? [] : [{ root: Array.isArray(aliases) ? str(aliases[0]) : null, kind, path, untracked: kind === 'subtree' && untracked.some(own => own.source === row.source && own.path === path) }];
    }) };
}
const addedOf = (result: Rec, name: string): Added => {
  const receipt = rec(result.receipt), id = str(receipt?.index_id) ?? str(result.index_id);
  return receipt?.stage === 'ready' && id !== null ? { id, name } : 'unfinished';
};
/** What the service holds of a setup that was sent. */
async function checkSetup(setup: Setup, review: string): Promise<Reply<Added>> {
  const reply = await call(CALLS.setupReceipt, reviewedCall(body.indexSetupReceipt(), review));
  if (reply.kind !== 'ok') return { ok: false, failure: { ...failureOf(reply, setup.doing), unknown: true } };
  const result = rec(reply.envelope.result) ?? {};
  return rec(result.receipt) ? { ok: true, value: addedOf(result, setup.name) }
    : { ok: false, failure: { code: 'not_received', message: 'AIRK has no record of this change, so nothing was changed. Review it again.', unknown: false } };
}
/** The one request that approves a setup. `draft` names what was typed for it. */
export const approval = (setup: Setup, draft: DraftId): Sendable<Added> => ({ doing: setup.doing, draft, send: () => approve(setup), check: () => checkSetup(setup, setup.review) });
async function approve(setup: Setup): Promise<Reply<Added>> {
  const reply = await callReviewed(CALLS.setupApply, body.indexSetupApply(setup.draft), setup.review);
  if (reply.kind === 'ok') return { ok: true, value: addedOf(rec(reply.envelope.result) ?? {}, setup.name) };
  const failure = failureOf(reply, setup.doing);
  return failure.unknown ? checkSetup(setup, recoveryOf(reply) ?? setup.review) : { ok: false, failure };
}
