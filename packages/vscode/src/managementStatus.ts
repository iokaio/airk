// SPDX-License-Identifier: Apache-2.0
// Shared Management status and next steps. Keep runtime exports in a top-level
// module so windows running the 1.9.0 extension can load the staged update.
import type { PublicManagementObservation } from './management/pageState';

export function agentConnectReview(name: string) {
  return {
    title: 'Connect ' + name,
    entry: 'Add the AIRK entry to the ' + name + ' configuration.',
    hooks: 'AIRK also tries to install user-level activity recording hooks.',
  };
}

export function agentConnectHookOutcome(hook: { skipped?: unknown; changed?: unknown; reason?: unknown; detail?: unknown }): string {
  const detail = typeof hook.detail === 'string' && hook.detail ? ' ' + hook.detail : '';
  if (hook.reason === 'conflict_retained') {
    return 'The recording hooks file changed while another edit was in progress. Compare the file with the kept copy before changing it again.' + detail;
  }
  if (hook.reason === 'outcome_unknown') {
    return 'AIRK could not confirm the recording hooks change. The file may have changed. Check Activity recording before trying again.' + detail;
  }
  if (typeof hook.skipped === 'string') {
    const unchanged = hook.reason === 'automatic_policy' || hook.reason === 'recovery_copy_unavailable';
    return 'AIRK could not install the recording hooks. ' + (unchanged ? 'The file was not changed. ' : '')
      + 'Check Activity recording for this client.';
  }
  return hook.changed === true ? 'Recording hooks installed.' : 'Recording hooks were already configured.';
}

export function agentConnectRefusalGuidance(reason: unknown): { title: string; nextStep: string } | undefined {
  switch (reason) {
    case 'automatic_policy': return { title: 'AIRK could not add the connection',
      nextStep: 'Add the AIRK entry to this file and keep the other entries.' };
    case 'recovery_copy_unavailable': return { title: 'Could not save a recovery copy',
      nextStep: 'Save a copy of the configuration before editing it manually.' };
    case 'conflict_retained': return { title: 'Changed, but another edit happened at the same time',
      nextStep: 'Compare the file with the kept copy before changing it again.' };
    case 'outcome_unknown': return { title: 'AIRK could not confirm the change',
      nextStep: 'The file may have changed. Check connections again before trying again.' };
    default: return undefined;
  }
}

export function agentConnectionsNeedCheck(observations: readonly PublicManagementObservation[]): boolean {
    const write = [...observations].reverse().find(row =>
        row.operation === 'agents.connect' || row.operation === 'agents.repair' || row.operation === 'agents.remove');
    if (!write) return false;
    const output = write.output as { result?: { actions?: unknown } } | null;
    const actions = output?.result?.actions;
    const refusal = write.nativeError?.native as { reason?: unknown } | undefined;
    const unknown = write.error === 'session_outcome_unknown' || refusal?.reason === 'outcome_unknown'
        || Array.isArray(actions) && actions.some(row => row?.changed === null && row?.reason === 'outcome_unknown');
    return unknown && !observations.some(row => row.operation === 'agents.list' && row.ok && row.capturedAt > write.capturedAt);
}

export function focusedIndexIsPaused(observations: readonly PublicManagementObservation[]): boolean {
    const latest = [...observations].reverse().find(row => row.operation === 'indexes.progress' || row.operation === 'indexes.pause');
    if (!latest?.ok || latest.operation !== 'indexes.progress') return false;
    const envelope = latest.output as { schema?: string; operation?: string;
        result?: { status?: string; project_paused?: unknown } } | null;
    return envelope?.schema === 'airk-admin/1' && envelope.operation === 'indexes.progress'
        && envelope.result?.status === 'progress' && envelope.result.project_paused === true;
}
