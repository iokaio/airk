// SPDX-License-Identifier: Apache-2.0

export type ResultPage =
    | { surface: 'management'; page: 'impact' | 'service' | 'agents' }
    | { surface: 'workbench'; page: 'Evidence' | 'Activity' | 'Records'; heading?: 'Workflow guide' };

/** The pages of the Workbench that another part of AIRK can open. Impact is a part of Evidence. */
export const resultWorkbenchDestinations = ['Search', 'Evidence', 'Context', 'Activity', 'Records', 'Impact'] as const;
export const resultManagementDestinations = { Management: 'open', Help: 'help' } as const;

export type ResultTable = {
    label: string;
    columns: readonly string[];
    rows: readonly (readonly (string | number)[])[];
};

export type ResultSummary = {
    status: string;
    facts?: readonly { label: string; value: string | number }[];
    tables?: readonly ResultTable[];
    workflow?: { plan: Record<string, unknown>; reports?: readonly { id: string; status: string }[] };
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
