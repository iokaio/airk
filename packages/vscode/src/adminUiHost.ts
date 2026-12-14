// SPDX-License-Identifier: Apache-2.0
import { admitAdminUiRequest, parseAdminUiRequest, type AdminUiContext, type AdminUiObservation, type AdminUiReply, type Operation } from './adminUiContract';
import { AirkctlSession, SessionError, type AdminIdentity } from './airkctl/session';
import { READ_TRANSPORT_DEADLINE_MS } from './generated/readBudget';
import type { FailureEnvelope, MutationPreparation, SuccessEnvelope } from './generated/i3';

type Pending = { operation: Operation; body: unknown; acknowledgment: { kind: 'ok'; status: number; envelope: SuccessEnvelope }; preparation: MutationPreparation };
const PREPARED = new Set<Operation>(['jobs.retry', 'catalog.policy_resume', 'recovery.plan_create', 'service.stop', 'service.restart']);
/** The answer for a read, or a first request for a change, that never left VS Code. AIRK never saw it, so nothing changed. */
const notSent = (cause: string): AdminUiReply => ({ httpStatus: 503, body: JSON.stringify({ schema: 'airk-admin/1', ok: false,
    error: { code: 'admin_request_not_sent', class: 'unavailable', retryable: true, native: { code: cause } } } satisfies FailureEnvelope) });
/** Private host custody, deliberately absent from Memento and renderer state. */
export class AdminUiHost {
    private captured?: { identity: AdminIdentity; pending: Map<string, Pending>; preparingJobRetry: boolean };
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

    /** A reviewed operation can only be submitted by the current owner of its preparation. */
    preparationIdentity(operation: Operation, handle: string): AdminIdentity | undefined {
        const held = this.captured;
        if (held && this.session.adminCurrent(held.identity) && held.pending.get(handle)?.operation === operation) return held.identity;
        return undefined;
    }

    async request(input: unknown, context: () => AdminUiContext, onStatus?: (status: number) => void): Promise<unknown> {
        const request = parseAdminUiRequest(input);
        if (!request) throw Error('admin_ui_invalid_request');
        const refusal = admitAdminUiRequest(request, context());
        if (refusal) throw Error(refusal);
        if (request.type === 'admin.close') {
            await this.close();
            return { epoch: request.epoch, closed: true };
        }
        if (request.type === 'admin.session') {
            if (!this.session.hello) await this.session.control('health');
            const current = context();
            if (admitAdminUiRequest(request, current)
                || (current.serviceInstance !== undefined && this.session.hello?.serviceInstance !== current.serviceInstance))
                throw Error('admin_ui_context_changed');
            const identity = this.session.captureAdmin();
            if (this.captured && this.captured.identity !== identity) this.captured = undefined;
            this.captured ??= { identity, pending: new Map(), preparingJobRetry: false };
            return { epoch: request.epoch, serviceInstance: identity.serviceInstance, pending: [...this.captured.pending.values()] };
        }
        const held = this.captured;
        const instanceMatches = (current: AdminUiContext) => current.serviceInstance === undefined
            || held?.identity.serviceInstance === current.serviceInstance;
        if (!held || !this.session.adminCurrent(held.identity) || !instanceMatches(context())) throw Error('admin_ui_context_changed');
        const requestBody = request.payload.body as Record<string, unknown> | null;
        const handle = requestBody && typeof requestBody === 'object' ? requestBody.prepared ?? requestBody.recover ?? requestBody.acknowledged : undefined;
        const preparingJobRetry = context().management === true && request.operation === 'jobs.retry' && handle === undefined;
        if (PREPARED.has(request.operation)) {
            if (handle !== undefined) {
                if (typeof handle !== 'string' || held.pending.get(handle)?.operation !== request.operation)
                    throw Error('admin_ui_original_preparation_required');
            } else if (held.pending.size >= 32) throw Error('admin_ui_preparation_capacity');
        }
        if (preparingJobRetry) {
            if (held.preparingJobRetry || [...held.pending.values()].some(entry => entry.operation === request.operation)) {
                throw Error('admin_ui_original_preparation_required');
            }
            held.preparingJobRetry = true;
        }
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
                    && (result.receipt_operation === null || typeof result.receipt_operation === 'string')) {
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
            return { epoch: request.epoch, current: context().epoch === request.epoch && this.captured === held, reply } satisfies AdminUiObservation;
        } catch (cause) {
            const current = context().epoch === request.epoch && this.captured === held;
            // After a first status the call has run, whatever became of a later read of its reply.
            if (cause instanceof SessionError && !cause.sent && observedStatus === null) {
                // A call about an earlier action says nothing about that action, which stays unresolved.
                return { epoch: request.epoch, current, reply: handle === undefined ? notSent(cause.code)
                    : { transport: true, httpStatus: null, message: 'AIRK did not send this request. The outcome of the original action is still unknown. Check the original request again.' } } satisfies AdminUiObservation;
            }
            return { epoch: request.epoch, current,
                reply: { transport: true, httpStatus: observedStatus, message: 'The original native Admin outcome was not received. Recover the original prepared action; do not submit a replacement.' } } satisfies AdminUiObservation;
        } finally {
            if (preparingJobRetry) held.preparingJobRetry = false;
        }
    }
}
