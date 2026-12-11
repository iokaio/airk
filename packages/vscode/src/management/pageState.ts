// SPDX-License-Identifier: Apache-2.0
import type { ErrorLine } from '../generated/i2';
import type { WorkbenchExportRequest } from '../generated/i3';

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

export type CatalogExportRequest = { type: 'management.catalog-export'; requestId: string; capture: WorkbenchExportRequest };

export type IndexStatusRequest = { type: 'management.index-status'; requestId: string; indexId: string };

export interface ManagementReadiness {
    readonly trusted: boolean;
    readonly nativeEnabled: boolean;
    readonly service: string;
}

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
