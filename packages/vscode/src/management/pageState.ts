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
