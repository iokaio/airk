// SPDX-License-Identifier: Apache-2.0

export type ResultPage =
    | { surface: 'management'; page: 'impact' | 'service' | 'agents' }
    | { surface: 'workbench'; page: 'Evidence desk' | 'Run activity' | 'Local records'; heading?: 'Workflow guide' };

export const resultWorkbenchDestinations = ['Search', 'Evidence desk', 'Run activity', 'Local records'] as const;
export const resultManagementDestinations = {
    Indexes: 'indexes', Agents: 'agents', Service: 'service', 'Jobs and logs': 'jobs',
    Workspaces: 'workspace', 'Local model': 'scoring', 'Workbench Help': 'help',
} as const;

export type ResultTable = {
    label: string;
    columns: readonly string[];
    rows: readonly (readonly (string | number)[])[];
};

export type ResultSummary = {
    status: string;
    facts?: readonly { label: string; value: string | number }[];
    tables?: readonly ResultTable[];
    workflow?: { plan: Record<string, unknown>; results?: readonly string[] };
};

export type ResultState = {
    title: string;
    pending: string;
} & (
    { phase: 'loading' }
    | { phase: 'empty'; status: string; technical?: { value: unknown; filename: string } }
    | { phase: 'success'; summary: ResultSummary; technical?: { value: unknown; filename: string } }
    | { phase: 'error'; diagnostic: { code?: string; class?: string; retryable?: boolean; retry_after_ms?: number | null };
        dispatch: 'read' | 'not-sent' | 'unknown'; technical?: { value: unknown; filename: string } }
);
