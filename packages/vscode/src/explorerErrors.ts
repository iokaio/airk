// SPDX-License-Identifier: Apache-2.0
// Shared evidence and editor errors. Each code names the plane that emits it.
// Native ServiceError codes from the control plane pass through unchanged and are
// not listed here.

export type ErrorPlane = 'host' | 'service' | 'webview';

export const EXPLORER_ERRORS = {
    WORKSPACE_UNTRUSTED: { plane: 'host', message: 'VS Code Restricted Mode is active. Use Manage Workspace Trust to review this workspace.' },
    STALE_BINDING: { plane: 'host', message: 'The window, workspace or project binding changed since the request was prepared.' },
    INVALID_SCHEMA: { plane: 'host', message: 'The request has unknown fields, invalid values or exceeds a limit.' },
    CAPABILITY_DISABLED: { plane: 'host', message: 'The requested view, template or mode is disabled or unavailable.' },
    EVIDENCE_MISMATCH: { plane: 'host', message: 'A cited publication or source hash does not match the current index.' },
    RATE_LIMITED: { plane: 'host', message: 'Too many requests are pending.' },
    // Extension host.
    SERVICE_UNAVAILABLE: { plane: 'host', message: 'The AIRK service is not connected.' },
    SCOPE_NOT_GRANTED: { plane: 'host', message: 'This connection cannot search yet. Open Projects to choose what this window can search.' },
    NO_PROJECT: { plane: 'host', message: 'No registered AIRK project is selected.' },
    INDEX_UNAVAILABLE: { plane: 'host', message: 'The selected project has no readable publication yet.' },
    NO_SOURCE_FILE: { plane: 'host', message: 'No source file is selected for Outline.' },
    REQUEST_SUPERSEDED: { plane: 'host', message: 'A newer request replaced this one.' },
    REQUEST_TIMEOUT: { plane: 'host', message: 'AIRK did not answer before the request deadline.' },
    REQUEST_OUTCOME_UNKNOWN: { plane: 'webview', message: 'The client stopped waiting before the action was acknowledged. Its outcome is unknown.' },
    TOOL_ERROR: { plane: 'service', message: 'The AIRK tool reported an error.' },
    UNKNOWN_REFERENCE: { plane: 'host', message: 'The referenced result is no longer available; run the query again.' },
    // Webview message validation.
    INVALID_MESSAGE: { plane: 'webview', message: 'The client message was not recognized.' },
} as const satisfies Record<string, { plane: ErrorPlane; message: string }>;

export type ExplorerErrorCode = keyof typeof EXPLORER_ERRORS;

export interface ExplorerError { readonly code: ExplorerErrorCode | string; readonly message: string; readonly retryable?: boolean }

/** User guidance preserves the original code for diagnostics and never replays work. */
export function friendlyError(error: ExplorerError): string {
    const recovery: Partial<Record<ExplorerErrorCode, string>> = {
        SERVICE_UNAVAILABLE: 'Open Management > Service. If the service is not running, choose Start service; Connect / reconnect only reattaches to a running service.',
        SCOPE_NOT_GRANTED: 'In AIRK Management, open Projects and review which projects and indexes this window can search.',
        WORKSPACE_UNTRUSTED: 'Review VS Code workspace trust, then reopen the intended project when you are ready.',
        NO_PROJECT: 'Open Management > Projects to review a registration for this workspace.',
        NO_SOURCE_FILE: 'Choose an indexed path in Workbench Evidence.',
        INDEX_UNAVAILABLE: 'Check Management > Jobs and logs for pending work and indexing failures before trying the query again.',
        STALE_BINDING: 'Refresh status, confirm the selected project and review the current draft before retrying.',
        EVIDENCE_MISMATCH: 'Run the search or evidence strategy again against the current publication before reusing its results.',
        UNKNOWN_REFERENCE: 'Run the originating query again to obtain a current citation.',
        REQUEST_TIMEOUT: 'You can retry the read or narrow its scope. Check Activity if native work is still running.',
        REQUEST_OUTCOME_UNKNOWN: 'Check Jobs and logs or the saved file before retrying.',
        RATE_LIMITED: 'Wait for pending reads to finish.',
        INVALID_SCHEMA: 'Correct the indicated field or choose a valid AIRK file, then try again.',
    };
    if (error.retryable) { return error.message; }
    const nativeUnknown = /outcome_unknown|acknowledg/.test(error.code);
    const nativeUnavailable = /service_unavailable|transport_closed|connect_failed/.test(error.code);
    const hint = recovery[error.code as ExplorerErrorCode] ?? (nativeUnknown ? recovery.REQUEST_OUTCOME_UNKNOWN : nativeUnavailable ? recovery.SERVICE_UNAVAILABLE : undefined);
    return hint ? `${error.message} ${hint}` : error.message;
}

export function isExplorerErrorCode(value: unknown): value is ExplorerErrorCode {
    return typeof value === 'string' && Object.hasOwn(EXPLORER_ERRORS, value);
}

/** A registry error, or a pass-through native service code with a bounded message. */
export function explorerError(code: ExplorerErrorCode | string, detail?: string): ExplorerError {
    const base = isExplorerErrorCode(code) ? EXPLORER_ERRORS[code].message : 'AIRK reported an error.';
    const safeCode = isExplorerErrorCode(code) || /^[a-z0-9_]{1,128}$/.test(code) ? code : 'TOOL_ERROR';
    return { code: safeCode, message: detail ? `${base} ${detail.slice(0, 600)}` : base };
}
