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

export interface ExplorerError {
    readonly code: ExplorerErrorCode | string;
    readonly message: string;
    readonly retryable?: boolean;
    /** What a person reads, when the code alone says too little. */
    readonly plain?: string;
}

/** The index has a newer version than the one that a person acts on. */
export const CHANGED_VERSION = 'The indexed version changed after AIRK showed this. Search again, then use the new result.';
/** The sentence of each code for a person. The registry sentence above and its detail are for Details. */
export const PLAIN_ERRORS: Record<ExplorerErrorCode, string> = {
    WORKSPACE_UNTRUSTED: EXPLORER_ERRORS.WORKSPACE_UNTRUSTED.message,
    STALE_BINDING: 'The folders of this window or project changed. Try again.',
    INVALID_SCHEMA: 'AIRK cannot use this request. Check what you chose, then try again.',
    CAPABILITY_DISABLED: 'AIRK could not confirm where this came from. Search again, then use the new result.',
    EVIDENCE_MISMATCH: 'AIRK could not confirm that this matches the indexed version. Search again, then use the new result.',
    RATE_LIMITED: 'AIRK is still working on earlier requests. Wait a moment, then try again.',
    SERVICE_UNAVAILABLE: 'AIRK could not reach its local service.',
    SCOPE_NOT_GRANTED: EXPLORER_ERRORS.SCOPE_NOT_GRANTED.message,
    NO_PROJECT: 'No AIRK project is selected. Open Projects to choose one.',
    INDEX_UNAVAILABLE: 'The index of this project has nothing to read yet. Try again when indexing is done.',
    NO_SOURCE_FILE: 'No file is selected.',
    REQUEST_SUPERSEDED: 'A newer request replaced this one.',
    REQUEST_TIMEOUT: 'AIRK did not answer in time. Try again.',
    REQUEST_OUTCOME_UNKNOWN: 'AIRK did not answer in time, so it is not known whether this was done.',
    TOOL_ERROR: 'AIRK gave an answer that cannot be used here. Try again.',
    UNKNOWN_REFERENCE: 'This result is no longer available. Search again.',
    INVALID_MESSAGE: 'AIRK cannot use this request. Check what you chose, then try again.',
};

/** Refusals of one file or passage. The general catalog words these codes for other work, such as local scoring. */
const GONE = 'AIRK no longer has this version of the file. Search again, then use the new result.', BUSY = 'AIRK is busy. Wait a moment, then try again.';
export const PLAIN_READS: Readonly<Record<string, string>> = {
    not_found: 'AIRK did not find this in the index. Search again, then use the new result.',
    revision_unavailable: GONE, publication_changed: CHANGED_VERSION,
    busy: BUSY, budget: BUSY, timed_out: PLAIN_ERRORS.REQUEST_TIMEOUT,
};

/** Something that did not work: what a person reads, and the full text of the failure for Details. */
export interface ReadFailure { readonly message: string; readonly technical?: string }
/** The plain sentence of a failure that carries the registry text of its code. Any other failure has its own words. */
export function plainFailure(error: unknown): ReadFailure | undefined {
    const known = error instanceof Error && 'error' in error ? error.error as Partial<ExplorerError> | undefined : undefined;
    if (!isExplorerErrorCode(known?.code) || !known.message?.startsWith(EXPLORER_ERRORS[known.code].message)) { return undefined; }
    return { message: known.plain ?? PLAIN_ERRORS[known.code], technical: `${known.code}: ${known.message}` };
}
/** What Details says about a failure whose own words are already plain. */
export function failureCause(error: unknown): string | undefined {
    const cause = error instanceof Error ? error.cause : undefined;
    if (cause instanceof Error) { return cause.message; }
    const { code, message } = (cause && typeof cause === 'object' ? cause : {}) as { code?: unknown; message?: unknown };
    return [code, message].filter(part => typeof part === 'string' && part).join(': ') || undefined;
}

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
export function explorerError(code: ExplorerErrorCode | string, detail?: string, plain?: string): ExplorerError {
    const base = isExplorerErrorCode(code) ? EXPLORER_ERRORS[code].message : 'AIRK reported an error.';
    const safeCode = isExplorerErrorCode(code) || /^[a-z0-9_]{1,128}$/.test(code) ? code : 'TOOL_ERROR';
    return { code: safeCode, message: detail ? `${base} ${detail.slice(0, 600)}` : base, ...(plain && { plain }) };
}
