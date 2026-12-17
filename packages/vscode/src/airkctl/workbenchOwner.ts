// SPDX-License-Identifier: Apache-2.0
import { appendEvent, emptyTranscript, withTurn, type OwnerTranscript } from '../workbench/searchProjection';
import { randomBytes } from 'node:crypto';
import { isDeepStrictEqual } from 'node:util';
import type {
    AgentCli, EditMode, PermissionChange, PermissionLevel, PermissionReview, WorkbenchTurnCursor,
    TurnRequest, WorkbenchAdmissionBinding, WorkbenchClientCapability, WorkbenchPublicationBinding,
    WorkbenchFeedbackDraft, WorkbenchFeedbackForm, WorkbenchFeedbackResult, WorkbenchFeedbackReview,
    WorkbenchOwnerOutcome, WorkbenchOwnerRequest, WorkbenchSnapshotWarning, WorkbenchTurnSnapshot,
} from '../generated/i2';
import { composerEditMode, type WorkbenchNativePort, type ComposerDraft } from '../workbench/model';
import { nativeContextSelection } from '../scoringPresentation';
import type { ComposerClient, PendingPermission, PreviewProjection } from '../workbench/contracts';
import { presentError } from '../errorCatalog';
import { AirkctlSession, MAX_REQUEST_FRAME_BYTES, RequestOversizeError, SessionError, type WorkbenchOwnerChannel } from './session';

// The native auth check and issue creation are bounded at 10 s and 30 s.
const FEEDBACK_TIMEOUT_MS = 50_000;
const id = (): string => randomBytes(16).toString('hex');
const invalid = (message: string): Error => Object.assign(new Error(message), { code: 'workbench_owner_invalid_response' });
interface PreviewOwner {
    readonly generation: number; readonly conversationId: string; readonly clickId: string;
    readonly packet: TurnRequest; readonly previewBinding: WorkbenchPublicationBinding; readonly binding: WorkbenchAdmissionBinding;
    readonly adapterId: string; readonly editMode: EditMode; claimed: boolean;
}
type PermissionPage = { turn: WorkbenchTurnSnapshot; permissions: PendingPermission[]; transcript:{text:string;gap:boolean} };
interface ActiveAttempt { transcript: OwnerTranscript; order: number; reading?: Promise<PermissionPage>; cursor?: WorkbenchTurnCursor; readonly answering: Set<string>; readonly generation: number; turn?: WorkbenchTurnSnapshot; readonly conversationId: string; readonly clickId: string; stopping?: Promise<WorkbenchTurnSnapshot> }
export class WorkbenchOwnerError extends Error {
    constructor(readonly code: string, message: string, readonly retryable = false) { super(message); this.name = 'WorkbenchOwnerError'; }
}

/** The turn needs more than one request can carry, so nothing was sent. */
export class WorkbenchRequestTooLargeError extends WorkbenchOwnerError {
    constructor(readonly required: number, readonly allowed: number) {
        super('session_request_oversize', 'This turn is too large to send to AIRK.');
    }
}

export class WorkbenchSnapshotWarningError extends Error {
    constructor(readonly sources: readonly WorkbenchSnapshotWarning[]) {
        super('The frozen preview has a source warning.');
    }
}

export class WorkbenchSendUnconfirmedError extends Error {
    readonly code = 'workbench_send_unconfirmed';
    constructor(
        readonly address: { readonly conversation_id: string; readonly click_id: string },
        message = 'Send is unconfirmed. Check the current turn status.',
        override readonly cause?: unknown,
    ) {
        super(message);
        this.name = 'WorkbenchSendUnconfirmedError';
    }
}

/** A code of the helper, or of the connection to it, in words. */
function sentenceOf(code: string): string {
    const { message, nextStep } = presentError({ code }, { action: 'this agent request' });
    return message + ' ' + nextStep;
}

function refusalMessage(code: string): string {
    switch (code) {
        case 'workbench_client_not_signed_in': return 'The selected client is not signed in. Use its login command in the client list.';
        case 'workbench_client_auth_unavailable': return 'Could not verify sign-in for the selected client.';
        case 'workbench_codex_import_timeout': return 'Codex is waiting for its local session import. Wait for it to finish before sending again.';
        case 'workbench_codex_startup_unavailable': return 'Codex did not finish starting. Check the CLI before sending again.';
        case 'workbench_help_read_only_unavailable': return 'The selected client could not verify the Help-only tool policy.';
        case 'workbench_help_api_key_required': return 'Claude Help chat requires an Anthropic API key. API usage may be billed.';
        case 'workbench_help_scope_refused': return 'Help chat requires a fresh read-only turn without project context.';
        case 'workbench_send_claim_expired': return 'This Send expired before it started. Preview again.';
        case 'workbench_publication_unverified': return 'Could not confirm the selected indexes are current. Try again.';
        case 'workbench_scope_changed': return "The window's folders changed after the preview. Preview again before you send.";
        default: return sentenceOf(code);
    }
}

function accepted(outcome: WorkbenchOwnerOutcome): Exclude<WorkbenchOwnerOutcome, { status: 'refused' }> {
    if (outcome.status === 'refused')
        throw new WorkbenchOwnerError(outcome.code, refusalMessage(outcome.code), outcome.retryable);
    return outcome;
}

/** One panel owner on the existing native session that owns the window and scope grant. */
export class WorkbenchOwnerClient implements WorkbenchNativePort {
    private channel?: WorkbenchOwnerChannel;
    private leaseTimer?: NodeJS.Timeout;
    private opening?: Promise<WorkbenchOwnerChannel>;
    private closed = false;
    private generation = 0;
    private conversationId = id();
    private readonly previews = new Map<string, PreviewOwner>();
    private activeAttempt?: ActiveAttempt;
    /** The click that AIRK is asked to admit. It has no turn yet, and Stop belongs to it. */
    private admitting?: { stopped: boolean; readonly conversationId: string; readonly settled: Promise<unknown> };
    private releasing?: Promise<void>;
    private feedbackSubmitting = false;
    private feedbackClosed?: () => void;
    private readonly listener: { dispose(): void };
    private readonly ownerRequests = new Set<Promise<WorkbenchOwnerOutcome>>();

    constructor(private readonly session: AirkctlSession, private readonly workingDirectory: () => string,
        private readonly requestTimeoutMs = 30_000) {
        this.listener = this.session.onEvent(event => {
            if (event.kind === 'session_lost' || event.kind === 'resync' && event.reason === 'service_restarted') this.reset();
        });
    }

    async clients(): Promise<readonly ComposerClient[]> {
        this.requireFeedbackIdle();
        const channel = await this.ensure();
        this.requireFeedbackIdle();
        const outcome = await this.request(channel, { capabilities: {} });
        if (outcome.status !== 'capabilities') throw invalid('Workbench owner capabilities are unavailable.');
        return outcome.clients.map(client => capability(client, this.workingDirectory()));
    }

    async permission(agent: AgentCli, draft?: PermissionLevel): Promise<PermissionReview> {
        const channel = await this.ensure();
        const reply = await this.request(channel, { review_permission: { agent, ...(draft ? { draft } : {}) } });
        if (reply.status !== 'permission_reviewed' || reply.review.policy.agent !== agent) throw invalid('Permission review changed agents.');
        return reply.review;
    }

    async updatePermission(review: PermissionReview, change: PermissionChange): Promise<PermissionReview> {
        const channel = await this.ensure();
        const result = await this.request(channel, { update_permission: {
            agent: review.policy.agent, expected_revision: review.policy.settings_revision, action_token: review.action_token, change,
        } });
        if (result.status !== 'permission_reviewed' || result.review.policy.agent !== review.policy.agent) throw invalid('Permission update was not confirmed.');
        this.previews.clear();
        return result.review;
    }

    async pendingPermissions(): Promise<PermissionPage> {
        const active = this.activeAttempt, channel = this.channel;
        if (!active || !channel?.current() || active.generation !== this.generation || channel.hello.status !== 'hello')
            throw new WorkbenchOwnerError('workbench_turn_lost', 'AIRK no longer holds this turn.');
        if (!active.reading) {
            active.reading = this.readPermissions(active, channel, channel.hello.owner_id)
                .finally(() => { active.reading = undefined; });
        }
        return active.reading;
    }

    private async readPermissions(active: ActiveAttempt, channel: WorkbenchOwnerChannel, ownerId: string): Promise<PermissionPage> {
        const { conversationId, clickId } = active, at = ++active.order;
        const reply = await this.request(channel, { read: { conversation_id: conversationId, click_id: clickId, ...(active.cursor ? { cursor: active.cursor } : {}) } });
        if (reply.status !== 'turn_read' || this.activeAttempt !== active || this.channel !== channel || !channel.current()
            || reply.turn.receipt.owner_id !== ownerId || reply.turn.receipt.conversation_id !== conversationId
            || reply.turn.receipt.click_id !== clickId) throw invalid('Permission read crossed a turn.');
        const shown = active.transcript;
        let transcript: OwnerTranscript = reply.gap ? { ...shown, gap: true, permissions: [] } : shown;
        let sequence = active.cursor?.sequence ?? 0;
        for (const event of reply.events) {
            if (event.cursor.sequence <= sequence || event.cursor.owner_id !== ownerId || event.cursor.conversation_id !== conversationId || event.cursor.click_id !== clickId) {
                active.transcript = { ...active.transcript, permissions: [] };
                throw invalid('Permission event crossed a turn.');
            }
            sequence = event.cursor.sequence;
            if (event.kind === 'turn') {
                if (event.cursor.sequence > transcript.through) {
                    transcript = withTurn({
                        ...transcript,
                        through: event.cursor.sequence,
                        gap: transcript.gap || event.cursor.sequence > transcript.through + 1,
                    }, event.turn, at);
                }
            } else {
                transcript = appendEvent(transcript, event);
            }
        }
        transcript = withTurn(transcript, reply.turn, at);
        if (transcript.turn?.phase === 'terminal' || transcript.turn?.phase === 'uncertain') {
            transcript = { ...transcript, permissions: [] };
        }
        active.cursor = reply.next_cursor ?? active.cursor;
        active.turn = transcript.turn;
        active.transcript = transcript;
        return { turn: transcript.turn!, permissions: [...transcript.permissions], transcript: { text: transcript.text, gap: transcript.gap } };
    }

    async answerPermission(permissionId: string, choiceId: string): Promise<void> {
        const active = this.activeAttempt, channel = this.channel;
        if (!active || !channel?.current() || active.generation !== this.generation) throw invalid('This permission option is no longer offered.');
        if (active.answering.has(permissionId)) throw invalid('An answer for this permission request is already under way.');
        active.answering.add(permissionId);
        try {
            if (active.reading) await active.reading;
            const event = active.transcript.permissions.find(row => row.permission_id === permissionId);
            if (this.activeAttempt !== active || !event || !channel.current() || active.generation !== this.generation
                || !event.options.some(option => option.choice_id === choiceId)) throw invalid('This permission option is no longer offered.');
            const reply = await this.request(channel, { decide_permission: { conversation_id: active.conversationId, click_id: active.clickId,
                permission_id: permissionId, choice_id: choiceId } });
            if (reply.status !== 'permission_relayed' || reply.permission_id !== permissionId || this.activeAttempt !== active) throw invalid('Permission reply was not confirmed.');
            active.transcript = {
                ...active.transcript,
                permissions: active.transcript.permissions.filter(row => row.permission_id !== permissionId),
            };
        } finally {
            active.answering.delete(permissionId);
        }
    }

    async prepare(draft: ComposerDraft, viewedRevision: unknown): Promise<unknown> {
        this.requireFeedbackIdle();
        const scope = draft.scope;
        if (!scope) throw invalid('The native selected-scope observation is unavailable.');
        if (!draft.client) throw invalid('Choose a verified Workbench client before Preview.');
        const channel = await this.ensure();
        // Giving back a stopped click ends every preview of the conversation, so the next one is made after that.
        await this.releasing;
        const generation = this.generation, conversationId = this.conversationId;
        this.requireFeedbackIdle();
        this.previews.clear();
        const revision = String(viewedRevision && /^[0-9a-f]{32}$/.test(String(viewedRevision)) ? viewedRevision : id());
        const clickId = id(), editMode = composerEditMode(draft.skill, draft.askBeforeEditing, draft.permission, draft.readOnly);
        const result = await this.request(channel, { prepare_turn: {
            conversation_id: conversationId, viewed_revision: revision,
            captured_scope: scope, adapter_id: draft.client.id, working_directory: this.workingDirectory(),
            ...(editMode !== 'read_only' && draft.permission ? {permission_revision: draft.permission.policy.settings_revision} : {}),
            history: { kind: 'fresh' }, turn_kind: editMode === 'read_only' ? 'read_only' : 'work', edit_mode: editMode,
            draft: {
                revision, read_scope_id: scope.selection.scope_identity, destination: draft.client.destination, prompt: draft.prompt,
                history: draft.history.map(item => ({ entry: { role: item.role, text: item.text }, choice: item.kept ? 'keep' : 'exclude' })),
                skill: draft.skill, context_enabled: draft.contextEnabled, attachment_budget_bytes: draft.attachmentBudgetBytes,
                evidence: draft.items.map(item => ({ id: item.nativeId, origin: item.origin, lines: item.lines,
                    original_text: item.originalText,
                    edit: item.edit === 'original' ? 'original' : item.edit === 'edited' ? { replace: item.text } : { trim: {
                        start: item.trimStart ?? 0, end: item.trimEnd ?? new TextEncoder().encode(item.originalText).length,
                    } }, removed: item.removed, pinned: item.pinned })),
            },
        } });
        if (result.status !== 'turn_prepared' || channel !== this.channel || !channel.current())
            throw invalid('Workbench owner did not prepare a turn on the current session.');
        const selection = nativeContextSelection(result.screen_context_scoring, new Set(draft.items.map(item => item.nativeId)));
        const packet = result.result.outcome.status === 'ready' ? result.result.outcome.request : undefined;
        if (packet) {
            const previewBinding = result.preview_binding;
            if (!previewBinding || !isDeepStrictEqual(previewBinding.scope, scope))
                throw invalid('The native owner did not bind the preview to the selected scope.');
            this.previews.set(packet.packet_id, { generation, conversationId, clickId,
                packet: structuredClone(packet), previewBinding: structuredClone(previewBinding), binding: structuredClone(result.binding),
                adapterId: draft.client.id, editMode, claimed: false });
        }
        const receiptAddress = channel.hello.status === 'hello' ? {owner_generation:channel.hello.owner_id, conversation_id:conversationId, click_id:clickId} : undefined;
        return { result: result.result, screen_context_scoring: selection, binding: result.binding, preview_binding: result.preview_binding, evidence_warnings: result.evidence_warnings, billing: result.billing, receiptAddress };
    }

    async send(preview: PreviewProjection, client: ComposerClient, askBeforeEditing: boolean): Promise<WorkbenchTurnSnapshot> {
        this.requireFeedbackIdle();
        if (!preview.request) throw invalid('No frozen native packet is available for Send.');
        const pending = this.previews.get(preview.request.packet_id), channel = this.channel;
        if (!pending || pending.claimed || !channel?.current() || pending.generation !== this.generation || pending.conversationId !== this.conversationId)
            throw invalid('The preview claim was already consumed or belongs to a lost owner.');
        if (!isDeepStrictEqual(preview.previewBinding, pending.previewBinding))
            throw new WorkbenchOwnerError('workbench_packet_binding_mismatch', 'The prepared message differs from the one that you approved. Preview it again.');
        const editMode = composerEditMode(preview.request.skill, askBeforeEditing, preview.permission, preview.readOnly);
        if (client.id !== pending.adapterId || editMode !== pending.editMode || client.id !== pending.binding.adapter_id
            || editMode !== pending.binding.effective_edit_mode || JSON.stringify(preview.request) !== JSON.stringify(pending.packet)
            || !preview.binding || JSON.stringify(preview.binding) !== JSON.stringify(pending.binding)) throw invalid('The prepared Workbench binding changed before Send.');
        pending.claimed = true;
        const claim = this.request(channel, { workbench_admission_claim: { prepared: {
            conversation_id: pending.conversationId, click_id: pending.clickId, packet_id: pending.packet.packet_id,
            // The broker uses the approved selection to take a fresh native observation.
            current_scope: pending.previewBinding.scope, preview_binding: pending.previewBinding,
            ...(preview.snapshotWarnings?.length ? {send_anyway: true} : {}),
        } } });
        const admitting = this.admitting = { stopped: false, conversationId: pending.conversationId, settled: claim.catch(() => {}) };
        const held = await claim.catch(error => { if (!admitting.stopped) throw error; }).finally(() => { if (this.admitting === admitting) this.admitting = undefined; });
        if (admitting.stopped || !held) throw new WorkbenchOwnerError('workbench_send_stopped', 'This Send was stopped before it started.');
        if (held.status === 'snapshot_warning') {
            pending.claimed = false;
            throw new WorkbenchSnapshotWarningError(held.sources);
        }
        this.requireFeedbackIdle();
        if (held.status !== 'workbench_admission_held') throw invalid('Workbench admission was not held.');
        if (channel !== this.channel || !channel.current() || pending.generation !== this.generation)
            throw invalid('The Workbench owner changed while the admission claim was held.');
        const previous = this.activeAttempt;
        const attempt: ActiveAttempt = {
            generation: pending.generation, conversationId: pending.conversationId, clickId: pending.clickId,
            transcript: emptyTranscript, order: 0, answering: new Set(),
        };
        this.activeAttempt = attempt;
        let outcome: WorkbenchOwnerOutcome;
        try {
            if (channel !== this.channel || !channel.current()) throw invalid('The Workbench owner is unavailable.');
            outcome = await this.exchange(channel, { send: {
                conversation_id: pending.conversationId, click_id: pending.clickId, packet: pending.packet,
                adapter_id: pending.binding.adapter_id, history: pending.binding.history, turn_kind: pending.binding.turn_kind,
                edit_mode: pending.binding.effective_edit_mode, allow_subagents: false,
            } }, this.requestTimeoutMs);
        } catch (error) {
            if (error instanceof SessionError && !error.sent || (error as { code?: unknown })?.code === 'workbench_owner_invalid_response') {
                if (this.activeAttempt === attempt) this.activeAttempt = previous;
                throw this.mapError(error);
            }
            throw new WorkbenchSendUnconfirmedError(
                { conversation_id: attempt.conversationId, click_id: attempt.clickId },
                'Send is unconfirmed. Check the current turn status.',
                this.mapError(error),
            );
        }
        if (this.closed) {
            throw new WorkbenchSendUnconfirmedError(
                { conversation_id: attempt.conversationId, click_id: attempt.clickId },
                'Send is unconfirmed. Check the current turn status.',
            );
        }
        if (outcome.status === 'refused') {
            if (this.activeAttempt === attempt) this.activeAttempt = previous;
            throw accepted(outcome);
        }
        if (outcome.status !== 'turn' || channel !== this.channel || !channel.current()) {
            throw new WorkbenchSendUnconfirmedError(
                { conversation_id: attempt.conversationId, click_id: attempt.clickId },
                'Send is unconfirmed. Check the current turn status.',
            );
        }
        attempt.transcript = withTurn(attempt.transcript, outcome.turn, ++attempt.order);
        attempt.turn = attempt.transcript.turn;
        return attempt.turn!;
    }

    /** Answers with the stopped turn, or with nothing when the click was not admitted yet and never goes to the agent. */
    async stop(turn?: WorkbenchTurnSnapshot): Promise<WorkbenchTurnSnapshot | undefined> {
        const attempt = this.activeAttempt, channel = this.channel, admitting = this.admitting;
        if (admitting) {
            if (turn) throw invalid('The Stop request crossed a Workbench turn.');
            if (!admitting.stopped) {
                admitting.stopped = true;
                this.activeAttempt = undefined;
                this.releasing = admitting.settled.then(() => this.release(channel, admitting.conversationId));
            }
            return undefined;
        }
        if (!attempt || !channel?.current() || attempt.generation !== this.generation || attempt.conversationId !== this.conversationId)
            throw new WorkbenchOwnerError('workbench_turn_lost', 'AIRK no longer holds this turn.');
        if (turn && (turn.receipt.click_id !== attempt.clickId || turn.receipt.conversation_id !== attempt.conversationId))
            throw invalid('The Stop request crossed a Workbench turn.');
        if (attempt.stopping) return attempt.stopping;
        attempt.stopping = this.request(channel, { stop: { conversation_id: attempt.conversationId, click_id: attempt.clickId } })
            .then(outcome => {
                if (outcome.status !== 'turn' || channel !== this.channel || !channel.current())
                    throw invalid('Workbench owner Stop was not acknowledged.');
                attempt.transcript = withTurn(attempt.transcript, outcome.turn, ++attempt.order);
                attempt.turn = attempt.transcript.turn;
                return attempt.turn!;
            }).finally(() => { attempt.stopping = undefined; });
        return attempt.stopping;
    }

    /** Gives back a claim that is not used. One that cannot be given back lapses in AIRK by itself. */
    private async release(channel: WorkbenchOwnerChannel | undefined, conversation_id: string): Promise<void> {
        if (!channel || channel.hello.status !== 'hello') return;
        await this.request(channel, { workbench_admission_claim: { scope_changed: { owner_generation: channel.hello.owner_id, conversation_id } } }).catch(() => {});
    }

    async feedbackForm(): Promise<WorkbenchFeedbackForm> {
        this.requireFeedbackIdle();
        const channel = await this.ensure();
        this.requireFeedbackIdle();
        const outcome = await this.request(channel, { feedback_form: {} });
        if (outcome.status !== 'feedback_form') throw invalid('Workbench owner feedback form is unavailable.');
        return outcome.form;
    }

    async feedbackPrepare(draft: WorkbenchFeedbackDraft): Promise<WorkbenchFeedbackReview> {
        this.requireFeedbackIdle();
        const channel = await this.ensure();
        this.requireFeedbackIdle();
        const outcome = await this.request(channel, { feedback_prepare: draft });
        if (outcome.status !== 'feedback_prepared') throw invalid('Workbench owner did not prepare feedback.');
        return outcome.review;
    }

    async feedbackSubmit(reviewId: string, duplicateRiskDigest?: string): Promise<WorkbenchFeedbackResult> {
        this.requireFeedbackIdle();
        this.feedbackSubmitting = true;
        let channel: WorkbenchOwnerChannel | undefined;
        try {
            channel = this.channel?.current() ? this.channel : await this.ensure();
            const closed = new Promise<never>((_, reject) => {
                this.feedbackClosed = () => reject(invalid('The Workbench owner closed.'));
            });
            const delivery = this.request(channel, { feedback_submit: {
                review_id: reviewId, duplicate_risk_digest: duplicateRiskDigest ?? null,
            } }, FEEDBACK_TIMEOUT_MS);
            const outcome = await Promise.race([delivery, closed]);
            if (outcome.status !== 'feedback_submitted') throw invalid('Workbench owner did not submit feedback.');
            return outcome.result;
        } finally {
            this.feedbackSubmitting = false;
            this.feedbackClosed = undefined;
            if (!this.closed && channel && channel === this.channel && channel.hello.status === 'hello') {
                this.scheduleRenewal(channel, channel.hello.lease_ms);
            }
        }
    }

    async feedbackDiscard(): Promise<void> {
        // A bounded delivery already took the native review. Never queue
        // Discard behind it with the shorter ordinary request deadline.
        if (this.feedbackSubmitting) return;
        const channel = await this.ensure();
        if (this.feedbackSubmitting) return;
        const outcome = await this.request(channel, { feedback_discard: {} });
        if (outcome.status !== 'feedback_discarded') throw invalid('Workbench owner did not discard feedback.');
    }
    isClosed(): boolean { return this.closed; }

    private requireFeedbackIdle(): void {
        if (this.feedbackSubmitting)
            throw new WorkbenchOwnerError('workbench_feedback_posting', 'Feedback is still posting. Try again when it finishes.', true);
    }

    private async ensure(): Promise<WorkbenchOwnerChannel> {
        if (this.closed) throw invalid('The Workbench owner is closed.');
        if (this.channel?.current()) return this.channel;
        if (this.channel) this.reset();
        if (this.opening) return this.opening;
        const generation = this.generation;
        this.opening = this.session.connectWorkbench(this.requestTimeoutMs).then(channel => {
            const hello = accepted(channel.hello);
            if (hello.status !== 'hello' || !channel.current()) throw invalid('Workbench owner hello failed.');
            if (generation !== this.generation || this.closed) {
                this.closeChannel(channel);
                throw invalid('The Workbench owner changed during hello.');
            }
            this.channel = channel;
            this.scheduleRenewal(channel, hello.lease_ms);
            return channel;
        }).catch(error => { throw this.mapError(error); }).finally(() => {
            if (generation === this.generation) this.opening = undefined;
        });
        return this.opening;
    }
    private async request(channel: WorkbenchOwnerChannel, request: WorkbenchOwnerRequest, timeoutMs = this.requestTimeoutMs) {
        if (channel !== this.channel || !channel.current()) throw invalid('The Workbench owner is unavailable.');
        try {
            const outcome = await this.exchange(channel, request, timeoutMs);
            if (this.closed) throw invalid('The Workbench owner closed.');
            return accepted(outcome);
        }
        catch (error) { throw this.mapError(error); }
    }
    private async exchange(channel: WorkbenchOwnerChannel, request: WorkbenchOwnerRequest, timeoutMs: number): Promise<WorkbenchOwnerOutcome> {
        const pending = channel.request(request, timeoutMs);
        // Feedback has its own broker lane and independent settlement.
        if ('feedback_submit' in request) return pending;
        this.ownerRequests.add(pending);
        try { return await pending; } finally { this.ownerRequests.delete(pending); }
    }
    private mapError(error: unknown): unknown {
        if (error instanceof RequestOversizeError) return new WorkbenchRequestTooLargeError(error.bytes, MAX_REQUEST_FRAME_BYTES);
        return error instanceof SessionError
            ? new WorkbenchOwnerError(error.code, sentenceOf(error.code), error.retryable)
            : error;
    }
    private reset(): void {
        if (this.leaseTimer) clearTimeout(this.leaseTimer);
        this.leaseTimer = undefined; this.channel = undefined; this.opening = undefined;
        this.previews.clear(); this.activeAttempt = undefined; this.admitting = undefined; this.conversationId = id(); this.generation++;
    }
    private scheduleRenewal(channel: WorkbenchOwnerChannel, leaseMs: number): void {
        if (!leaseMs || this.closed || channel !== this.channel || !channel.current()) return;
        if (this.leaseTimer) clearTimeout(this.leaseTimer);
        this.leaseTimer = setTimeout(() => {
            this.leaseTimer = undefined;
            if (this.feedbackSubmitting) return;
            void this.request(channel, { renew_owner: {} }).then(outcome => {
                if (outcome.status !== 'owner_renewed') throw invalid('Workbench owner renewal failed.');
                this.scheduleRenewal(channel, outcome.lease_ms);
            }).catch(() => { if (channel === this.channel) { this.closeChannel(channel); this.reset(); } });
        }, Math.max(100, Math.floor(leaseMs * 2 / 3)));
        this.leaseTimer.unref();
    }
    private async closeChannel(channel: WorkbenchOwnerChannel): Promise<void> {
        if (channel.current()) await channel.request({ close_owner: {} }, this.requestTimeoutMs).catch(() => {});
    }
    private closing?: Promise<void>;
    close(): Promise<void> {
        if (this.closing) return this.closing;
        this.closed = true;
        this.feedbackClosed?.();
        this.listener.dispose();
        const channel = this.channel;
        this.reset();
        // I2 admits one ordinary owner request at a time. Keep its window
        // grant alive long enough to finish the outstanding read and close.
        return this.closing = channel
            ? Promise.allSettled(this.ownerRequests).then(() => this.closeChannel(channel))
            : Promise.resolve();
    }
}

function capability(value: WorkbenchClientCapability, workingDirectory: string): ComposerClient {
    const label = value.status_label ? value.adapter_id + ' · ' + value.status_label : value.adapter_id;
    return { id: value.adapter_id, label, version: value.adapter_version,
        permission: value.permission ?? undefined, vendorVersion: value.vendor_version ?? undefined, statusLabel: value.status_label ?? undefined,
        executable: value.executable ?? 'Unknown', workingDirectory, destination: value.destination, billingMode: value.billing,
        editModes: value.edit_modes, supportsResume: value.adapter_id === 'claude', capabilitiesVerified: value.available,
        permissionRelay: value.edit_modes.includes('ask_before_editing'), writeRootEnforced: value.write_root_enforced, ...(value.available ? {} : { unavailableReason: value.status_label ?? 'Client unavailable' }) };
}
