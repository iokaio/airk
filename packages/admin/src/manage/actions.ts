// SPDX-License-Identifier: Apache-2.0
// Work on one index: refresh, stop, pause, watch and rebuild.
import { call, isUnconfirmedChange, reviewedCall } from '../api';
import { body, CALLS } from '../operations';
import type { Folder } from './catalog';
import { ask, failureOf, rec, str, type Rec, type Reply } from './native';

const done = () => true as const;
export const refresh = (folder: Folder): Promise<Reply<string>> =>
  ask(CALLS.jobsEnqueue, body.jobsEnqueue(folder.binding), `refreshing ${folder.name}`, result => {
    const job = rec(result.job);
    return job?.project === folder.binding ? str(job.id) : null;
  });

export const refreshState = (folder: Folder, id: string, signal: AbortSignal): Promise<Reply<string>> =>
  ask(CALLS.jobsGet, body.jobsGet(id), `checking the refresh of ${folder.name}`, result => {
    const job = rec(result.job);
    return job?.id === id && job.project === folder.binding ? str(job.state) : null;
  }, signal);
export const stopJob = (job: string): Promise<Reply<true>> => ask(CALLS.jobsCancel, body.jobsCancel(job), 'stopping the index job', done);
export const pause = (folder: Folder, paused: boolean): Promise<Reply<true>> =>
  ask(CALLS.indexPause, body.indexesPause(folder.binding, paused), paused ? `pausing ${folder.name}` : `resuming ${folder.name}`, done);
export const watch = (folder: Folder, on: boolean): Promise<Reply<true>> =>
  ask(CALLS.indexWatch, body.indexesWatch(folder.binding, on), `changing how AIRK watches ${folder.name}`, done);

const PLAN_READS = 60, PLAN_WAIT_MS = 500;
const planOf = (result: Rec): Rec | null => rec(result.plan);
/** Rebuilds one index. The service plans the work first. The plan names this one folder, so it needs no second question. */
export async function rebuild(folder: Folder): Promise<Reply<true>> {
  const doing = `rebuilding ${folder.name}`;
  const created = await ask(CALLS.recoveryPlanCreate, body.rebuildPlan(folder.binding), doing, planOf);
  if (!created.ok) return created;
  let plan = created.value;
  const id = str(plan.id);
  if (id === null) return { ok: false, failure: { code: 'unreadable_reply', message: `AIRK gave an answer to ${doing} that this page cannot read. Reload the page.`, unknown: false } };
  for (let read = 0; plan.phase === 'planning' && read < PLAN_READS; read++) {
    await new Promise(next => setTimeout(next, PLAN_WAIT_MS));
    const again = await ask(CALLS.recoveryPlan, body.recoveryPlan(id), doing, planOf);
    if (!again.ok) return again;
    plan = again.value;
  }
  const digest = str(plan.preview_digest);
  if (plan.phase !== 'ready' || digest === null) return { ok: false, failure: { code: 'plan_not_ready', message: 'AIRK has not finished preparing the rebuild. Try again in a moment.', unknown: false } };
  const reply = await call(CALLS.recoveryPlanExecute, reviewedCall(body.rebuildRun(id, digest), null, id.slice(0, 12)));
  if (reply.kind === 'ok' || isUnconfirmedChange(reply)) return { ok: true, value: true };
  return { ok: false, failure: failureOf(reply, doing) };
}
