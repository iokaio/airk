// SPDX-License-Identifier: Apache-2.0
import type { ErrorLine } from '../generated/i2';
import type { WorkbenchExportRequest } from '../generated/i3';
import type { ServiceLifecycleAction } from '../serviceLifecycle';

/** Public observations sent by the editor host to the Management renderer. */
export interface PublicManagementObservation {
    readonly operation: string;
    readonly input: unknown;
    readonly output: unknown;
    readonly ok: boolean;
    readonly error?: string;
    readonly retryable: boolean | null;
    readonly retryAfterMs?: number;
    readonly capturedAt: string;
    readonly nativeError?: ErrorLine;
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

export type AgentDefaultOffer = {
    readonly receipt: string;
    readonly state: 'available' | 'saving' | 'saved' | 'changed' | 'unconfirmed';
};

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

export type CatalogExportRequest = { type: 'management.catalog-export'; requestId: string; capture: WorkbenchExportRequest };

export type IndexStatusRequest = { type: 'management.index-status'; requestId: string; indexId: string };

export interface ManagementReadiness {
    readonly trusted: boolean;
    readonly nativeEnabled: boolean;
    readonly service: string;
}

export type ManagementSetupAction = 'install-service' | 'start-service' | 'trust-workspace' | 'enable-native-execution';

export type ManagementSetupRequest = { readonly type: 'setup-action'; readonly action: ManagementSetupAction };

export type LifecycleState = { readonly action: ServiceLifecycleAction } & (
    | { readonly phase: 'preparing' | 'pending' }
    | { readonly phase: 'review'; readonly preparation: string; readonly instance: string; readonly input: unknown }
    | { readonly phase: 'done'; readonly outcome: string; readonly failed: boolean; readonly recover?: string;
        readonly diagnostic?: Pick<ErrorLine, 'code' | 'message' | 'retryable'> }
);

export type ScoringSetting = 'search' | 'screen-context';
export type ScoringChange = {
    readonly type: 'scoring-setting';
    readonly setting: ScoringSetting;
    readonly expectedRevision: string;
    readonly enabled: boolean;
};

export interface ScoringPanelState {
    readonly ready: ManagementReadiness;
    readonly busy: boolean;
    readonly observations: readonly PublicManagementObservation[];
    readonly scoringApplying?: boolean;
    readonly scoringChange?: { readonly message: ScoringChange; readonly receipt: PublicManagementObservation };
}
