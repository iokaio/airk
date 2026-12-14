// SPDX-License-Identifier: Apache-2.0
// Emitted from packages/ui/src/setupReadiness.ts by scripts/build-explorer.cjs.
export type SetupRowId = 'R1' | 'R2' | 'R3' | 'R4' | 'R5' | 'R6' | 'R7' | 'R8' | 'R9' | 'R10' | 'R11' | 'R12';
export type SetupState = 'done' | 'next' | 'waiting' | 'not_known';
export type SetupAction = {
    label: string;
    command?: string;
};
export type SetupRow = {
    id: SetupRowId;
    label: string;
    optional: boolean;
    state: SetupState;
    sentence: string;
    action: SetupAction | undefined;
};
/** Leave out a fact that was not read. A fact that is left out is never shown as done. */
export type SetupFacts = {
    host: 'browser' | 'vscode';
    projectId?: string;
    installed?: boolean;
    serviceRunning?: boolean;
    workspaceTrusted?: boolean;
    nativeExecution?: boolean;
    indexCount?: number;
    textReady?: 'ready' | 'building' | 'failed';
    textFilesDone?: number;
    textFilesTotal?: number;
    vectorsReady?: 'ready' | 'building';
    projectHasIndex?: boolean;
    /** VS Code only: the folders that this window may read are chosen. */
    windowScopeReady?: boolean;
    agentReady?: 'ready' | 'not_signed_in' | 'not_installed';
    /** The service's own words about sign-in. The sign-in command comes only from here. */
    agentStatusLabel?: string;
    agentConnected?: boolean;
    helperRunning?: boolean;
    scoringVerified?: boolean;
};
export declare function setupReadiness(facts: SetupFacts): SetupRow[];
/** The first step that still needs something. Optional steps count only when a caller names them, in the caller's order. */
export declare function firstUnmet(rows: readonly SetupRow[], ids?: readonly SetupRowId[]): SetupRow | undefined;
