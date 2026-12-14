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

export type CopilotRegistrationState =
    'not_enabled' | 'untrusted' | 'registration_disabled' | 'service_not_ready'
    | 'installation_changed' | 'endpoint_unavailable' | 'ready';
export type CopilotRegistration = { readonly state: CopilotRegistrationState };

export type AgentConnectionClient = 'claude' | 'codex' | 'vscode';

export type AgentConnectionReviewScope = {
    readonly folders: readonly string[];
    readonly installation?: string;
};

export type AgentConnectionWrite =
    | { readonly type: 'agent-connect'; readonly client: AgentConnectionClient; readonly project: string; readonly reviewed: AgentConnectionReviewScope }
    | { readonly type: 'agent-repair' | 'agent-disconnect'; readonly reviewed: AgentConnectionReviewScope };

export type AgentConnectionNotice = {
    readonly client?: AgentConnectionClient;
    readonly kind: 'unchanged' | 'unknown';
    readonly message: string;
};

export type AgentDefaultOffer = {
    readonly receipt: string;
    readonly state: 'available' | 'saving' | 'saved' | 'changed' | 'unconfirmed';
};

export type CatalogExportRequest = { type: 'management.catalog-export'; requestId: string; capture: WorkbenchExportRequest };

export type IndexStatusRequest = { type: 'management.index-status'; requestId: string; indexId: string };

export interface ManagementReadiness {
    readonly trusted: boolean;
    readonly nativeEnabled: boolean;
    readonly service: string;
}

export interface ManagementSetupView<Facts> {
    readonly facts: Omit<Facts, "host" | "installed" | "serviceRunning" | "workspaceTrusted" | "nativeExecution">;
    readonly folderOpen: boolean;
    readonly checking: boolean;
    readonly outdated: boolean;
    readonly starting: boolean;
    readonly projectName?: string;
    readonly meaningSearch?: 'not_ready' | 'not_set_up';
    readonly connectedAgent?: string;
}

export type ManagementOverviewChecks = {
    readonly scoring?: 'checking' | 'verified' | 'not_set_up' | 'not_verified';
    readonly agents?: readonly { readonly id: string;
        readonly state: 'ready' | 'not_signed_in' | 'not_installed' | 'unconfirmed' }[];
};

export type ManagementSetupAction = 'install-service' | 'start-service' | 'trust-workspace' | 'enable-native-execution'
    | 'add-folder' | 'view-progress';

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
