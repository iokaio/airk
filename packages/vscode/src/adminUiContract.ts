// SPDX-License-Identifier: Apache-2.0
//! One Admin request of a view, checked before it reaches the window session.
//! packages/admin names the operations. Native bodies pass through unread.
import { CALLS } from './adminCalls';

/**
 * Evidence uses its own relay. Management sends Agent setup requests to the
 * owner CLI through its dedicated host.
 */
export const WITHHELD: ReadonlySet<string> = new Set(Object.values(CALLS).filter(operation =>
    operation === CALLS.evidenceRead || operation === CALLS.evidenceLocations || operation === CALLS.searchExpression
    || operation.startsWith('skills.') || operation.startsWith('agents.') || operation.startsWith('service.startup')));
/** What a view may send as an Admin call. */
export const OPERATIONS: ReadonlySet<string> = new Set(Object.values(CALLS).filter(operation => !WITHHELD.has(operation)));

export const ADMIN_UI_VERSION = 1;
/** The body budget of the native Admin plane. The payload member adds nine bytes. */
export const ADMIN_UI_BODY_BYTES = 64 * 1024;
export const ADMIN_UI_PAYLOAD_BYTES = ADMIN_UI_BODY_BYTES + 9;
export type AdminUiCall = { readonly v: 1; readonly type: 'admin.call'; readonly requestId: string;
    readonly epoch: number; readonly operation: string; readonly payload: Readonly<{ body: unknown }> };
export type AdminUiSession = { readonly v: 1; readonly type: 'admin.session'; readonly requestId: string; readonly epoch: number };
export type AdminUiRequest = AdminUiCall | AdminUiSession;
/** One complete Admin reply. The session joined its chunks. */
export type AdminUiReply = Readonly<{ httpStatus: number; body: string }>;
export type AdminUiObservation = Readonly<{ epoch: number; current: boolean;
    reply: AdminUiReply | Readonly<{ transport: true; httpStatus: number | null; message: string }> }>;
/** This context comes from the private host, never from a renderer request. */
export type AdminUiContext = {
    epoch: number; ready: boolean; trusted: boolean; nativeEnabled: boolean;
    serviceInstance?: string;
};
export type AdminUiRefusal = 'admin_ui_untrusted' | 'admin_ui_native_disabled' | 'admin_ui_not_ready' | 'admin_ui_context_changed';
const object = (value: unknown): Record<string, unknown> | null => value !== null && typeof value === 'object'
    && !Array.isArray(value) && (Object.getPrototypeOf(value) === Object.prototype || Object.getPrototypeOf(value) === null) ? value as Record<string, unknown> : null;
const fields = (value: Record<string, unknown>, expected: readonly string[]): boolean => Object.keys(value).length === expected.length && expected.every(key => Object.hasOwn(value, key));

/** Copy JSON semantics without interpreting native fields or stripping unknown values. */
export function captureAdminBody(value: unknown, oversized?: () => void): { value: unknown; bytes: number } | null {
    const pending = [value], seen = new WeakSet<object>();
    while (pending.length) {
        const next = pending.pop();
        if (next === null || typeof next === 'string' || typeof next === 'boolean') continue;
        if (typeof next === 'number') { if (!Number.isFinite(next)) return null; continue; }
        if (typeof next !== 'object') return null;
        if (seen.has(next)) continue;
        seen.add(next);
        if (!Array.isArray(next) && object(next) === null) return null;
        if (Array.isArray(next) && (Object.keys(next).length !== next.length
            || Object.keys(next).some(key => !/^(0|[1-9][0-9]*)$/.test(key) || Number(key) >= next.length))) return null;
        const descriptors = Object.getOwnPropertyDescriptors(next);
        for (const [key, descriptor] of Object.entries(descriptors)) {
            if (Array.isArray(next) && key === 'length') continue;
            if (descriptor.get || descriptor.set || !descriptor.enumerable) return null;
            pending.push(descriptor.value);
        }
        if (Object.getOwnPropertySymbols(next).length) return null;
    }
    try {
        const text = JSON.stringify(value), bytes = new TextEncoder().encode(text).length;
        if (bytes > ADMIN_UI_BODY_BYTES) { oversized?.(); return null; }
        const copy: unknown = JSON.parse(text);
        const freeze = [copy];
        while (freeze.length) {
            const next = freeze.pop();
            if (next === null || typeof next !== 'object') continue;
            freeze.push(...Object.values(next)); Object.freeze(next);
        }
        return { value: copy, bytes };
    } catch { return null; }
}

export function parseAdminUiRequest(value: unknown, oversized?: () => void): AdminUiRequest | null {
    const input = object(value);
    if (!input || input.v !== ADMIN_UI_VERSION || typeof input.requestId !== 'string' || !/^[a-zA-Z0-9_-]{1,64}$/.test(input.requestId)
        || typeof input.epoch !== 'number' || !Number.isSafeInteger(input.epoch) || input.epoch < 0) return null;
    if (input.type === 'admin.session') {
        return fields(input, ['v', 'type', 'requestId', 'epoch'])
            ? Object.freeze({ v: 1, type: 'admin.session', requestId: input.requestId, epoch: input.epoch }) : null;
    }
    if (input.type !== 'admin.call' || !fields(input, ['v', 'type', 'requestId', 'epoch', 'operation', 'payload'])
        || typeof input.operation !== 'string' || !OPERATIONS.has(input.operation)) return null;
    const payload = object(input.payload);
    if (!payload || !fields(payload, ['body'])) return null;
    const body = captureAdminBody(payload.body, oversized);
    if (body === null) return null;
    return Object.freeze({ v: 1, type: 'admin.call', requestId: input.requestId, epoch: input.epoch,
        operation: input.operation, payload: Object.freeze({ body: body.value }) });
}

export function admitAdminUiRequest(request: AdminUiRequest, context: AdminUiContext): AdminUiRefusal | null {
    if (request.epoch !== context.epoch) return 'admin_ui_context_changed';
    if (!context.trusted) return 'admin_ui_untrusted';
    if (!context.nativeEnabled) return 'admin_ui_native_disabled';
    if (!context.ready) return 'admin_ui_not_ready';
    return null;
}
