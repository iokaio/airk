// SPDX-License-Identifier: Apache-2.0
import { randomBytes } from 'node:crypto';
import type {
    SelectedScopeObservation, TurnRequest, WorkbenchAdmissionBinding, WorkbenchClientCapability,
    WorkbenchFeedbackDraft, WorkbenchFeedbackForm, WorkbenchFeedbackResult, WorkbenchFeedbackReview,
    WorkbenchOwnerOutcome, WorkbenchOwnerRequest, WorkbenchTurnSnapshot,
} from '../generated/i2';
import { composerEditMode, type WorkbenchNativePort, type ComposerDraft } from '../workbench/model';
import type { ComposerClient, PreviewProjection } from '../workbench/contracts';
import { AirkctlSession, SessionError, type WorkbenchOwnerChannel } from './session';

// The native auth check and issue creation are bounded at 10 s and 30 s.
const FEEDBACK_TIMEOUT_MS = 50_000;
const id = (): string => randomBytes(16).toString('hex');
const invalid = (message: string): Error => Object.assign(new Error(message), { code: 'workbench_owner_invalid_response' });
interface PreviewOwner {
    readonly generation: number; readonly conversationId: string; readonly clickId: string;
    readonly packet: TurnRequest; readonly scope: SelectedScopeObservation; readonly binding: WorkbenchAdmissionBinding;
    readonly adapterId: string; readonly editMode: 'automatic' | 'ask_before_editing' | 'read_only'; claimed: boolean;
}
interface ActiveAttempt { readonly generation: number; turn?: WorkbenchTurnSnapshot; readonly conversationId: string; readonly clickId: string; stopping?: Promise<WorkbenchTurnSnapshot> }
export class WorkbenchOwnerError extends Error {
    constructor(readonly code: string, message: string, readonly retryable = false) { super(message); this.name = 'WorkbenchOwnerError'; }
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
        default: return `Workbench owner refused the request: ${code}`;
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
    private feedbackSubmitting = false;
    private feedbackClosed?: () => void;
    private readonly listener: { dispose(): void };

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

    async prepare(draft: ComposerDraft, viewedRevision: unknown): Promise<unknown> {
        this.requireFeedbackIdle();
        const scope = draft.scope;
        if (!scope) throw invalid('The native selected-scope observation is unavailable.');
        if (!draft.client) throw invalid('Choose a verified Workbench client before Preview.');
        const channel = await this.ensure(), generation = this.generation, conversationId = this.conversationId;
        this.requireFeedbackIdle();
        this.previews.clear();
        const revision = String(viewedRevision && /^[0-9a-f]{32}$/.test(String(viewedRevision)) ? viewedRevision : id());
        const clickId = id(), editMode = composerEditMode(draft.skill, draft.askBeforeEditing);
        const result = await this.request(channel, { prepare_turn: {
            conversation_id: conversationId, viewed_revision: revision,
            captured_scope: scope, adapter_id: draft.client.id, working_directory: this.workingDirectory(),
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
        const packet = result.result.outcome.status === 'ready' ? result.result.outcome.request : undefined;
        if (packet) {
            this.previews.set(packet.packet_id, { generation, conversationId, clickId,
                packet: structuredClone(packet), scope: structuredClone(scope), binding: structuredClone(result.binding),
                adapterId: draft.client.id, editMode, claimed: false });
        }
        return { result: result.result, binding: result.binding, billing: result.billing };
    }

    async send(preview: PreviewProjection, client: ComposerClient, askBeforeEditing: boolean, scope?: SelectedScopeObservation): Promise<WorkbenchTurnSnapshot> {
        this.requireFeedbackIdle();
        if (!preview.request) throw invalid('No frozen native packet is available for Send.');
        const pending = this.previews.get(preview.request.packet_id), channel = this.channel;
        if (!pending || pending.claimed || !channel?.current() || pending.generation !== this.generation || pending.conversationId !== this.conversationId)
            throw invalid('The preview claim was already consumed or belongs to a lost owner.');
        if (!scope || JSON.stringify(scope) !== JSON.stringify(pending.scope)) throw invalid('The Workbench scope changed after preview.');
        const editMode = composerEditMode(preview.request.skill, askBeforeEditing);
        if (client.id !== pending.adapterId || editMode !== pending.editMode || client.id !== pending.binding.adapter_id
            || editMode !== pending.binding.effective_edit_mode || JSON.stringify(preview.request) !== JSON.stringify(pending.packet)
            || !preview.binding || JSON.stringify(preview.binding) !== JSON.stringify(pending.binding)) throw invalid('The prepared Workbench binding changed before Send.');
        pending.claimed = true;
        const held = await this.request(channel, { workbench_admission_claim: { prepared: {
            conversation_id: pending.conversationId, click_id: pending.clickId, packet_id: pending.packet.packet_id, current_scope: pending.scope,
        } } });
        this.requireFeedbackIdle();
        if (held.status !== 'workbench_admission_held') throw invalid('Workbench admission was not held.');
        if (channel !== this.channel || !channel.current() || pending.generation !== this.generation)
            throw invalid('The Workbench owner changed while the admission claim was held.');
        this.activeAttempt = { generation: pending.generation, conversationId: pending.conversationId, clickId: pending.clickId };
        const sent = await this.request(channel, { send: {
            conversation_id: pending.conversationId, click_id: pending.clickId, packet: pending.packet,
            adapter_id: pending.binding.adapter_id, history: pending.binding.history, turn_kind: pending.binding.turn_kind,
            edit_mode: pending.binding.effective_edit_mode, allow_subagents: false,
        } });
        if (sent.status !== 'turn' || channel !== this.channel || !channel.current()) throw invalid('Workbench owner did not admit the turn on the current session.');
        this.activeAttempt = { generation: pending.generation, turn: sent.turn, conversationId: pending.conversationId, clickId: pending.clickId };
        return sent.turn;
    }

    async stop(turn?: WorkbenchTurnSnapshot): Promise<WorkbenchTurnSnapshot> {
        const attempt = this.activeAttempt, channel = this.channel;
        if (!attempt || !channel?.current() || attempt.generation !== this.generation || attempt.conversationId !== this.conversationId)
            throw invalid('There is no active Workbench turn on the current owner.');
        if (turn && (turn.receipt.click_id !== attempt.clickId || turn.receipt.conversation_id !== attempt.conversationId))
            throw invalid('The Stop request crossed a Workbench turn.');
        if (attempt.stopping) return attempt.stopping;
        attempt.stopping = this.request(channel, { stop: { conversation_id: attempt.conversationId, click_id: attempt.clickId } })
            .then(outcome => {
                if (outcome.status !== 'turn' || channel !== this.channel || !channel.current())
                    throw invalid('Workbench owner Stop was not acknowledged.');
                attempt.turn = outcome.turn;
                return outcome.turn;
            }).finally(() => { attempt.stopping = undefined; });
        return attempt.stopping;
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
            const outcome = await channel.request(request, timeoutMs);
            if (this.closed) throw invalid('The Workbench owner closed.');
            return accepted(outcome);
        }
        catch (error) { throw this.mapError(error); }
    }
    private mapError(error: unknown): unknown {
        return error instanceof SessionError
            ? new WorkbenchOwnerError(error.code, `Workbench owner channel failed: ${error.code}`, error.retryable)
            : error;
    }
    private reset(): void {
        if (this.leaseTimer) clearTimeout(this.leaseTimer);
        this.leaseTimer = undefined; this.channel = undefined; this.opening = undefined;
        this.previews.clear(); this.activeAttempt = undefined; this.conversationId = id(); this.generation++;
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
    private closeChannel(channel: WorkbenchOwnerChannel): void {
        if (channel.current()) void channel.request({ close_owner: {} }, this.requestTimeoutMs).catch(() => {});
    }
    close(): void {
        if (this.closed) return;
        this.closed = true;
        this.feedbackClosed?.();
        this.listener.dispose();
        const channel = this.channel;
        this.reset();
        if (channel) this.closeChannel(channel);
    }
}

function capability(value: WorkbenchClientCapability, workingDirectory: string): ComposerClient {
    const label = value.status_label ? value.adapter_id + ' · ' + value.status_label : value.adapter_id;
    return { id: value.adapter_id, label, version: value.adapter_version,
        executable: value.executable ?? 'Unknown', workingDirectory, destination: value.destination, billingMode: value.billing,
        editModes: value.edit_modes, supportsResume: value.adapter_id === 'claude', capabilitiesVerified: value.available,
        permissionRelay: value.edit_modes.includes('ask_before_editing'), ...(value.available ? {} : { unavailableReason: value.status_label ?? 'Client unavailable' }) };
}
