// SPDX-License-Identifier: Apache-2.0
//! Evidence reads of the Workbench over the window session. The request and the
//! reply pass through unchanged. This file never ranks, filters or counts; it
//! only names what stopped a reply that did not arrive.
import type { AirkctlSession } from './airkctl/session';
import { SEARCH_EXPRESSION_OPERATION, SessionError } from './airkctl/session';
import { AirkctlUnavailable, errorOf, type Failure } from './airkctl/index';
import { READ_TRANSPORT_DEADLINE_MS } from './generated/readBudget';

/** `HostReply` of packages/ui/src/evidence/host.ts, as it crosses to the view. `restarted` is ours: the page's host ends the access for it. */
export type RelayReply =
    | { kind: 'ok'; value: unknown }
    | { kind: 'refused'; code: string; message: string; retryable: boolean; retryAfterMs?: number; details?: unknown; context?: unknown }
    | { kind: 'not_served' | 'cut_off' | 'signed_out' | 'unreachable' | 'restarted' | 'cancelled' };
type Rec = Record<string, unknown>;
const rec = (value: unknown): Rec | null => value !== null && typeof value === 'object' && !Array.isArray(value) ? value as Rec : null;

/** The connection closed after the service had taken the request. */
const CUT_OFF = new Set(['service_channel_disconnected', 'admin_reply_cut_off']);
/** Another service process answers now. Nothing that the earlier one said counts any more. */
const RESTARTED = new Set(['service_restarted', 'service_instance_changed']);
const UNREACHABLE = new Set(['service_unavailable', 'service_transport', 'service_stopping']);
/** The three replies that stand for the service itself and not for the request. */
const lost = (code: string): RelayReply | null => RESTARTED.has(code) ? { kind: 'restarted' } : UNREACHABLE.has(code) ? { kind: 'unreachable' } : CUT_OFF.has(code) ? { kind: 'cut_off' } : null;
/** An `airk` that does not know the request yet. */
const NOT_SERVED = new Set(['session_invalid_request', 'control_method_refused', 'unknown_method']);

function failure(code: string, message: string, retryable: boolean): RelayReply {
    const away = lost(code);
    if (away) { return away; }
    if (NOT_SERVED.has(code)) { return { kind: 'not_served' }; }
    return { kind: 'refused', code, message, retryable };
}
function thrown(known: Failure, error: unknown): RelayReply {
    if (error instanceof AirkctlUnavailable) { return { kind: 'unreachable' }; }
    if (error instanceof SessionError) {
        if (known.code === 'session_aborted' || known.code === 'session_cancelled') { return { kind: 'cancelled' }; }
        if (known.code === 'session_deadline_exceeded') { return { kind: 'refused', code: 'read_attempt_expired', message: 'The read did not finish in time.', retryable: true }; }
        if (known.code === 'session_busy' || known.code === 'session_queue_full') { return { kind: 'refused', code: known.code, message: 'AIRK is busy with other reads. Try again.', retryable: true }; }
        const away = lost(known.code);
        if (away) { return away; }
        // The child ended or its frames became unreadable. Whether the service answered is not known.
        if (!NOT_SERVED.has(known.code)) { return error.sent ? { kind: 'cut_off' } : { kind: 'unreachable' }; }
    }
    return failure(known.code, known.message, known.retryable);
}

/** One relayed read. `expected` is the status of the reply that carries the value. `note` gets the native code of a read that failed. */
export async function relayRead(session: Pick<AirkctlSession, 'control'>, kind: 'evidence' | 'tree' | 'expression', request: unknown, signal: AbortSignal, note: (code: string) => void = () => {}): Promise<RelayReply> {
    const method = kind === 'evidence' ? 'evidence_read' : kind === 'tree' ? 'location_tree' : SEARCH_EXPRESSION_OPERATION;
    const expected = kind === 'expression' ? 'search_expression' : method;
    if (signal.aborted) { return { kind: 'cancelled' }; }
    let response: Rec;
    try { response = await session.control({ [method]: { request } }, READ_TRANSPORT_DEADLINE_MS, signal); }
    catch (error) {
        if (signal.aborted) { return { kind: 'cancelled' }; }
        const known = errorOf(error);
        note(known.code);
        return thrown(known, error);
    }
    if (signal.aborted) { return { kind: 'cancelled' }; }
    if (response.status === expected && rec(response.reply)) { return { kind: 'ok', value: response.reply }; }
    if (response.status === 'evidence_read_failed') {
        const error = rec(response.error);
        if (typeof error?.code === 'string') {
            note(error.code);
            return lost(error.code) ?? {
                kind: 'refused', code: error.code, message: typeof error.message === 'string' ? error.message : '', retryable: error.retryable === true,
                ...(typeof error.retry_after_ms === 'number' ? { retryAfterMs: error.retry_after_ms } : {}),
                ...(error.details === undefined ? {} : { details: error.details }),
                ...(error.context === undefined ? {} : { context: error.context }),
            };
        }
    }
    if (response.status === 'retry' && typeof response.code === 'string' && typeof response.retry_after_ms === 'number') {
        note(response.code);
        return { kind: 'refused', code: response.code, message: '', retryable: true, retryAfterMs: response.retry_after_ms };
    }
    if (response.status === 'failure' && typeof response.code === 'string') { note(response.code); return failure(response.code, '', false); }
    return { kind: 'refused', code: typeof response.status === 'string' ? response.status : 'unreadable_reply', message: '', retryable: false };
}
