// SPDX-License-Identifier: Apache-2.0
import { READS } from './adminCalls';
import { admitAdminUiRequest, parseAdminUiRequest, type AdminUiContext, type AdminUiObservation, type AdminUiReply, type AdminUiRequest } from './adminUiContract';
import { AirkctlSession, SessionError, type AdminIdentity } from './airkctl/session';
import { READ_TRANSPORT_DEADLINE_MS } from './generated/readBudget';
import type { FailureEnvelope, MutationPreparation, SuccessEnvelope } from './generated/i3';

type Pending = { operation: string; body: unknown; acknowledgment: { kind: 'ok'; status: number; envelope: SuccessEnvelope }; preparation: MutationPreparation };
const READ_ONLY: ReadonlySet<string> = new Set(READS);
/** Actions that the service prepares first and then runs once. */
const PREPARED: ReadonlySet<string> = new Set(['recovery.plan_create', 'service.stop', 'service.restart']);
/** The answer for a read, or a first request for a change, that never left VS Code. AIRK never saw it, so nothing changed. */
const notSent = (cause: string): AdminUiReply => ({ httpStatus: 503, body: JSON.stringify({ schema: 'airk-admin/1', ok: false,
    error: { code: 'admin_request_not_sent', class: 'unavailable', retryable: true, native: { code: cause } } } satisfies FailureEnvelope) });
/** The one Admin session of this window, shared by its views. Prepared actions stay here, so a view that
 * was closed can still find what happened to one. They are never saved. */
export class AdminUiHost {
    private captured?: { identity: AdminIdentity; pending: Map<string, Pending> };
    constructor(private readonly session: AirkctlSession) {}
    close(): Promise<void> {
        const held = this.captured; this.captured = undefined;
        return held ? this.session.adminClose(held.identity) : Promise.resolve();
    }
    forgetSession(): void { this.captured = undefined; }

    alignService(instance: string | undefined, reconnect = false): void {
        this.session.alignAdminService(instance, reconnect);
        if (this.captured && !this.session.adminCurrent(this.captured.identity)) this.forgetSession();
    }

    async request(input: unknown, context: () => AdminUiContext, onStatus?: (status: number) => void): Promise<unknown> {
        const request = parseAdminUiRequest(input);
        if (!request) throw Error('admin_ui_invalid_request');
        const observation = await this.answer(request, context, onStatus);
        // What a read says belongs to the session that asked. The receipt of a change is kept, whoever is there now.
        if (request.type === 'admin.call' && READ_ONLY.has(request.operation) && !(observation as AdminUiObservation).current) throw Error('admin_ui_context_changed');
        return observation;
    }
    private async answer(request: AdminUiRequest, context: () => AdminUiContext, onStatus?: (status: number) => void): Promise<unknown> {
        const refusal = admitAdminUiRequest(request, context());
        if (refusal) throw Error(refusal);
        if (request.type === 'admin.session') {
            // A page asks when it has no session. If the service ended the last one, its session process answers
            // no further Admin call, so the next session takes another process. The page need not wait for the
            // window's next check of the service.
            this.alignService(undefined, true);
            if (!this.session.hello) await this.session.control('health');
            const current = context();
            if (admitAdminUiRequest(request, current)
                || (current.serviceInstance !== undefined && this.session.hello?.serviceInstance !== current.serviceInstance))
                throw Error('admin_ui_context_changed');
            const identity = this.session.captureAdmin();
            if (this.captured && this.captured.identity !== identity) this.captured = undefined;
            this.captured ??= { identity, pending: new Map() };
            return { epoch: request.epoch, serviceInstance: identity.serviceInstance, pending: [...this.captured.pending.values()] };
        }
        const held = this.captured;
        const instanceMatches = (current: AdminUiContext) => current.serviceInstance === undefined
            || held?.identity.serviceInstance === current.serviceInstance;
        if (!held || !this.session.adminCurrent(held.identity) || !instanceMatches(context())) throw Error('admin_ui_context_changed');
        const requestBody = request.payload.body as Record<string, unknown> | null;
        const handle = requestBody && typeof requestBody === 'object' ? requestBody.prepared ?? requestBody.recover ?? requestBody.acknowledged : undefined;
        if (PREPARED.has(request.operation)) {
            if (handle !== undefined) {
                if (typeof handle !== 'string' || held.pending.get(handle)?.operation !== request.operation)
                    throw Error('admin_ui_original_preparation_required');
            } else if (held.pending.size >= 32) throw Error('admin_ui_preparation_capacity');
        }
        /** Asked when the reply is handed over: the session and the gates can have ended since the call. */
        const isCurrent = () => { const now = context(); return this.captured === held && this.session.adminCurrent(held.identity) && instanceMatches(now) && admitAdminUiRequest(request, now) === null; };
        let observedStatus: number | null = null;
        try {
            const reply = await this.session.adminCall(held.identity, request.operation, request.payload.body,
                { deadlineMs: READ_TRANSPORT_DEADLINE_MS, admit: () => {
                    const current = context();
                    return this.captured === held && instanceMatches(current) && admitAdminUiRequest(request, current) === null;
                }, onStatus: status => {
                    observedStatus = status;
                    if (this.captured === held) onStatus?.(status);
                } });
            const envelope = JSON.parse(reply.body) as Record<string, unknown>;
            if (envelope.schema === 'airk-admin/1' && envelope.ok === true && envelope.operation === request.operation) {
                const result = envelope.result as Record<string, unknown> | null;
                if (result && typeof result.preparation === 'string' && /^[0-9a-f]{32}$/.test(result.preparation)
                    && Object.keys(result).length === 1) {
                    const preparation = result as MutationPreparation;
                    const previous = held.pending.get(preparation.preparation);
                    // READY recover retains the original immutable input, never {recover}.
                    if (!previous && held.pending.size < 32) held.pending.set(preparation.preparation, {
                        operation: request.operation, body: request.payload.body,
                        acknowledgment: { kind: 'ok', status: reply.httpStatus, envelope: envelope as unknown as SuccessEnvelope }, preparation,
                    });
                }
                if (result && typeof result.acknowledged === 'string' && requestBody?.acknowledged === result.acknowledged)
                    held.pending.delete(result.acknowledged);
            }
            return { epoch: request.epoch, current: isCurrent(), reply } satisfies AdminUiObservation;
        } catch (cause) {
            const current = isCurrent();
            // After a first status the call has run, whatever became of a later read of its reply.
            if (cause instanceof SessionError && !cause.sent && observedStatus === null) {
                // A call about an earlier action says nothing about that action, which stays unresolved.
                return { epoch: request.epoch, current, reply: handle === undefined ? notSent(cause.code)
                    : { transport: true, httpStatus: null, message: 'AIRK did not send this request. The outcome of the original action is still unknown. Check the original request again.' } } satisfies AdminUiObservation;
            }
            return { epoch: request.epoch, current,
                reply: { transport: true, httpStatus: observedStatus, message: 'The original native Admin outcome was not received. Recover the original prepared action; do not submit a replacement.' } } satisfies AdminUiObservation;
        }
    }
}
