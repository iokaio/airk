// SPDX-License-Identifier: Apache-2.0
import { spawn, type ChildProcess } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import * as path from 'node:path';
import type {
    SelectedScopeObservation, TurnRequest, WorkbenchAdmissionBinding, WorkbenchClientCapability,
    WorkbenchFeedbackDraft, WorkbenchFeedbackForm, WorkbenchFeedbackResult, WorkbenchFeedbackReview,
    WorkbenchOwnerOutcome, WorkbenchOwnerOutputFrame, WorkbenchOwnerRequest, WorkbenchTurnSnapshot,
} from '../generated/i2';
import type { WorkbenchNativePort, ComposerDraft } from '../workbench/model';
import type { ComposerClient, PreviewProjection } from '../workbench/contracts';
import { airkctlEnvironment } from './runner';
import { FrameReader, MAX_RESPONSE_FRAME_BYTES, type SessionImage } from './session';

// The native auth check and issue creation are bounded at 10 s and 30 s.
const FEEDBACK_TIMEOUT_MS = 50_000;
const id = (): string => randomBytes(16).toString('hex');
const invalid = (message: string): Error => Object.assign(new Error(message), { code: 'workbench_owner_invalid_response' });
interface Pending { resolve(value: WorkbenchOwnerOutcome): void; reject(error: Error): void; timer: NodeJS.Timeout }
interface PreviewOwner {
    readonly generation: number; readonly conversationId: string; readonly clickId: string;
    readonly packet: TurnRequest; readonly scope: SelectedScopeObservation; readonly binding: WorkbenchAdmissionBinding;
    readonly adapterId: string; readonly editMode: 'automatic' | 'ask_before_editing'; claimed: boolean;
}
interface ActiveAttempt { readonly generation: number; turn?: WorkbenchTurnSnapshot; readonly conversationId: string; readonly clickId: string }
export interface WorkbenchOwnerOptions {
    readonly launch?: (image: SessionImage) => ChildProcess;
    readonly requestTimeoutMs?: number;
}
export class WorkbenchOwnerError extends Error {
    constructor(readonly code: string, message: string, readonly retryable = false) { super(message); this.name = 'WorkbenchOwnerError'; }
}

function refusalMessage(code: string): string {
    switch (code) {
        case 'workbench_client_not_signed_in': return 'The selected client is not signed in. Use its login command in the client list.';
        case 'workbench_client_auth_unavailable': return 'Could not verify sign-in for the selected client.';
        case 'workbench_codex_import_timeout': return 'Codex is waiting for its local session import. Wait for it to finish before sending again.';
        case 'workbench_codex_startup_unavailable': return 'Codex did not finish starting. Check the CLI before sending again.';
        default: return `Workbench owner refused the request: ${code}`;
    }
}

/** One private, framed `airkctl workbench open` owner for one VS Code panel. */
export class WorkbenchOwnerClient implements WorkbenchNativePort {
    private child?: ChildProcess;
    private reader = new FrameReader(MAX_RESPONSE_FRAME_BYTES);
    private readonly pending = new Map<string, Pending>();
    private hello?: Extract<WorkbenchOwnerOutcome, { status: 'hello' }>;
    private leaseTimer?: NodeJS.Timeout;
    private owner?: Promise<void>;
    private closed = false;
    private generation = 0;
    private conversationId = id();
    private readonly previews = new Map<string, PreviewOwner>();
    private activeAttempt?: ActiveAttempt;
    private readonly launch: (image: SessionImage) => ChildProcess;
    private readonly requestTimeoutMs: number;
    private feedbackSubmitting = false;

    constructor(private readonly image: () => SessionImage | undefined, private readonly workingDirectory: () => string, options: WorkbenchOwnerOptions = {}) {
        this.launch = options.launch ?? (verified => spawn(verified.path, ['workbench', 'open'], {
            cwd: path.dirname(verified.path), env: airkctlEnvironment(), shell: false, windowsHide: true, stdio: ['pipe', 'pipe', 'pipe'],
        }));
        this.requestTimeoutMs = options.requestTimeoutMs ?? 30_000;
    }

    async clients(): Promise<readonly ComposerClient[]> {
        const outcome = await this.request({ capabilities: {} });
        if (outcome.status !== 'capabilities') throw invalid('Workbench owner capabilities are unavailable.');
        return outcome.clients.map(client => capability(client, this.workingDirectory()));
    }

    async prepare(draft: ComposerDraft, viewedRevision: unknown): Promise<unknown> {
        if (!this.image()) throw invalid('The verified airkctl image is unavailable.');
        const scope = draft.scope;
        if (!scope) throw invalid('The native selected-scope observation is unavailable.');
        if (!draft.client) throw invalid('Choose a verified Workbench client before Preview.');
        for (const [packetId, preview] of this.previews) if (preview.conversationId === this.conversationId) this.previews.delete(packetId);
        const revision = String(viewedRevision && /^[0-9a-f]{32}$/.test(String(viewedRevision)) ? viewedRevision : id());
        const clickId = id(), editMode = draft.askBeforeEditing ? 'ask_before_editing' : 'automatic';
        const result = await this.request({ prepare_turn: {
            conversation_id: this.conversationId, viewed_revision: revision,
            captured_scope: scope, adapter_id: draft.client.id, working_directory: this.workingDirectory(),
            history: { kind: 'fresh' }, turn_kind: 'work', edit_mode: editMode,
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
        if (result.status !== 'turn_prepared') throw invalid('Workbench owner did not prepare a turn.');
        const packet = result.result.outcome.status === 'ready' ? result.result.outcome.request : undefined;
        if (packet) {
            this.previews.set(packet.packet_id, { generation: this.generation, conversationId: this.conversationId, clickId,
                packet: structuredClone(packet), scope: structuredClone(scope), binding: structuredClone(result.binding),
                adapterId: draft.client.id, editMode, claimed: false });
        }
        return { result: result.result, binding: result.binding, billing: result.billing };
    }

    async send(preview: PreviewProjection, client: ComposerClient, askBeforeEditing: boolean, scope?: SelectedScopeObservation): Promise<WorkbenchTurnSnapshot> {
        if (!preview.request) throw invalid('No frozen native packet is available for Send.');
        const pending = this.previews.get(preview.request.packet_id);
        if (!pending || pending.claimed || pending.generation !== this.generation || pending.conversationId !== this.conversationId) throw invalid('The preview claim was already consumed or belongs to a lost owner.');
        if (!scope || JSON.stringify(scope) !== JSON.stringify(pending.scope)) throw invalid('The Workbench scope changed after preview.');
        const editMode = askBeforeEditing ? 'ask_before_editing' : 'automatic';
        if (client.id !== pending.adapterId || editMode !== pending.editMode || client.id !== pending.binding.adapter_id
            || editMode !== pending.binding.effective_edit_mode || JSON.stringify(preview.request) !== JSON.stringify(pending.packet)
            || !preview.binding || JSON.stringify(preview.binding) !== JSON.stringify(pending.binding)) throw invalid('The prepared Workbench binding changed before Send.');
        pending.claimed = true;
        const held = await this.request({ workbench_admission_claim: { prepared: {
            conversation_id: pending.conversationId, click_id: pending.clickId, packet_id: pending.packet.packet_id, current_scope: scope,
        } } });
        if (held.status !== 'workbench_admission_held') throw invalid('Workbench admission was not held.');
        if (pending.generation !== this.generation || pending.conversationId !== this.conversationId)
            throw invalid('The Workbench owner changed while the admission claim was held.');
        this.activeAttempt = { generation: this.generation, conversationId: pending.conversationId, clickId: pending.clickId };
        const sent = await this.request({ send: {
            conversation_id: pending.conversationId, click_id: pending.clickId, packet: preview.request,
            adapter_id: client.id, history: { kind: 'fresh' }, turn_kind: 'work', edit_mode: editMode, allow_subagents: false,
        } });
        if (sent.status !== 'turn') throw invalid('Workbench owner did not admit the turn.');
        this.activeAttempt = { generation: this.generation, turn: sent.turn, conversationId: pending.conversationId, clickId: pending.clickId };
        return sent.turn;
    }

    async stop(turn?: WorkbenchTurnSnapshot): Promise<WorkbenchTurnSnapshot> {
        const attempt = this.activeAttempt;
        if (!attempt || attempt.generation !== this.generation || attempt.conversationId !== this.conversationId) throw invalid('There is no active Workbench turn on the current owner.');
        if (turn && (turn.receipt.click_id !== attempt.clickId || turn.receipt.conversation_id !== attempt.conversationId)) throw invalid('The Stop request crossed a Workbench turn.');
        const outcome = await this.request({ stop: { conversation_id: attempt.conversationId, click_id: attempt.clickId } });
        if (outcome.status !== 'turn') throw invalid('Workbench owner Stop was not acknowledged.');
        this.activeAttempt = { ...attempt, turn: outcome.turn };
        return outcome.turn;
    }

    async feedbackForm(): Promise<WorkbenchFeedbackForm> {
        if (this.feedbackSubmitting) throw invalid('Wait for the current feedback Submit to settle.');
        const outcome = await this.request({ feedback_form: {} });
        if (outcome.status !== 'feedback_form') throw invalid('Workbench owner feedback form is unavailable.');
        return outcome.form;
    }

    async feedbackPrepare(draft: WorkbenchFeedbackDraft): Promise<WorkbenchFeedbackReview> {
        if (this.feedbackSubmitting) throw invalid('Wait for the current feedback Submit to settle.');
        const outcome = await this.request({ feedback_prepare: draft });
        if (outcome.status !== 'feedback_prepared') throw invalid('Workbench owner did not prepare feedback.');
        return outcome.review;
    }

    async feedbackSubmit(reviewId: string, duplicateRiskDigest?: string): Promise<WorkbenchFeedbackResult> {
        if (this.feedbackSubmitting) throw invalid('Wait for the current feedback Submit to settle.');
        this.feedbackSubmitting = true;
        try {
            const outcome = await this.request({ feedback_submit: {
                review_id: reviewId, duplicate_risk_digest: duplicateRiskDigest ?? null,
            } }, FEEDBACK_TIMEOUT_MS);
            if (outcome.status !== 'feedback_submitted') throw invalid('Workbench owner did not submit feedback.');
            return outcome.result;
        } finally {
            this.feedbackSubmitting = false;
            if (!this.closed && this.hello) this.scheduleRenewal(this.hello.lease_ms);
        }
    }

    async feedbackDiscard(): Promise<void> {
        // A bounded delivery already took the native review. Never queue
        // Discard behind it with the shorter ordinary request deadline.
        if (this.feedbackSubmitting) return;
        const outcome = await this.request({ feedback_discard: {} });
        if (outcome.status !== 'feedback_discarded') throw invalid('Workbench owner did not discard feedback.');
    }
    isClosed(): boolean { return this.closed; }

    private async ensure(): Promise<void> {
        if (this.closed) throw invalid('The Workbench owner is closed.');
        if (this.owner) return this.owner;
        const image = this.image();
        if (!image) throw invalid('The verified airkctl image is unavailable.');
        const child = this.launch(image), generation = ++this.generation;
        this.child = child; this.reader = new FrameReader(MAX_RESPONSE_FRAME_BYTES);
        const fail = (error: Error) => { if (this.child === child) this.lost(error, child, generation); };
        child.stdout?.on('data', (bytes: Buffer) => { if (this.child === child && this.generation === generation) this.receive(bytes, child, generation); });
        child.stderr?.resume();
        child.on('error', fail);
        child.on('exit', () => fail(invalid('Workbench owner exited')));
        this.owner = this.requestRaw({ hello: { protocol: 1, owner_kind: 'vscode_panel' } }, child, generation).then(outcome => {
            if (outcome.status === 'refused') throw new WorkbenchOwnerError(outcome.code, `Workbench owner refused hello: ${outcome.code}`, outcome.retryable);
            if (outcome.status !== 'hello') throw invalid('Workbench owner hello failed.');
            this.hello = outcome; this.scheduleRenewal(outcome.lease_ms);
        }).catch(error => { fail(error instanceof Error ? error : new Error(String(error))); throw error; });
        return this.owner;
    }
    private async request(request: WorkbenchOwnerRequest, timeoutMs = this.requestTimeoutMs): Promise<Exclude<WorkbenchOwnerOutcome, { status: 'refused' }>> {
        await this.ensure();
        const outcome = await this.requestRaw(request, undefined, undefined, timeoutMs);
        if (outcome.status === 'refused') throw new WorkbenchOwnerError(outcome.code, refusalMessage(outcome.code), outcome.retryable);
        return outcome;
    }
    private requestRaw(request: WorkbenchOwnerRequest, child = this.child, generation = this.generation, timeoutMs = this.requestTimeoutMs): Promise<WorkbenchOwnerOutcome> {
        if (!child?.stdin || child.exitCode !== null || child !== this.child || generation !== this.generation) return Promise.reject(invalid('Workbench owner is unavailable.'));
        const requestId = id();
        const body = Buffer.from(JSON.stringify({ id: requestId, request }), 'utf8');
        if (!body.length || body.length > 192 * 1024) return Promise.reject(invalid('Workbench owner request exceeds its frame bound.'));
        const frame = Buffer.alloc(4 + body.length); frame.writeUInt32BE(body.length); body.copy(frame, 4);
        return new Promise((resolve, reject) => {
            const timer = setTimeout(() => {
                const pending = this.pending.get(requestId);
                if (!pending) return;
                this.pending.delete(requestId); clearTimeout(timer);
                const error = new WorkbenchOwnerError('workbench_owner_timeout', 'Workbench owner request timed out.', true);
                this.lost(error, child, generation); reject(error);
            }, timeoutMs);
            timer.unref();
            this.pending.set(requestId, { resolve: value => { clearTimeout(timer); resolve(value); }, reject: error => { clearTimeout(timer); reject(error); }, timer });
            child.stdin!.write(frame, error => {
                if (!error) return;
                const pending = this.pending.get(requestId); if (!pending) return;
                this.pending.delete(requestId); pending.reject(error);
            });
        });
    }
    private receive(bytes: Buffer, child: ChildProcess, generation: number): void {
        let frames: Buffer[];
        try { frames = this.reader.push(bytes); } catch (error) { this.lost(error as Error, child, generation); return; }
        for (const frame of frames) {
            try {
                const value = JSON.parse(frame.toString('utf8')) as WorkbenchOwnerOutputFrame;
                if ('event' in value) continue;
                if (!('id' in value) || !value.id || !('outcome' in value)) throw invalid('Malformed Workbench owner reply.');
                const pending = this.pending.get(value.id);
                if (!pending) throw invalid('Workbench owner reply crossed request identity.');
                this.pending.delete(value.id); pending.resolve(value.outcome);
            } catch (error) { this.lost(error as Error, child, generation); return; }
        }
    }
    private lost(error: Error, child = this.child, generation = this.generation): void {
        if (child !== this.child || generation !== this.generation) return;
        if (this.leaseTimer) clearTimeout(this.leaseTimer);
        this.leaseTimer = undefined;
        for (const pending of this.pending.values()) { clearTimeout(pending.timer); pending.reject(error); }
        this.pending.clear(); this.owner = undefined; this.hello = undefined; this.previews.clear(); this.activeAttempt = undefined;
        this.reader = new FrameReader(MAX_RESPONSE_FRAME_BYTES); this.conversationId = id(); this.generation++;
        this.child = undefined; child?.kill();
    }
    private scheduleRenewal(leaseMs: number): void {
        if (this.closed) return;
        if (this.leaseTimer) clearTimeout(this.leaseTimer);
        const child = this.child, generation = this.generation;
        this.leaseTimer = setTimeout(() => {
            this.leaseTimer = undefined;
            if (this.feedbackSubmitting) return;
            void this.requestRaw({ renew_owner: {} }, child, generation).then(outcome => {
                if (outcome.status === 'refused') throw new WorkbenchOwnerError(outcome.code, `Workbench owner renewal refused: ${outcome.code}`, outcome.retryable);
                if (outcome.status !== 'owner_renewed') throw invalid('Workbench owner renewal failed.');
                this.scheduleRenewal(outcome.lease_ms);
            }).catch(error => this.lost(error as Error, child, generation));
        }, Math.max(100, Math.floor(leaseMs * 2 / 3)));
        this.leaseTimer.unref();
    }
    close(): void {
        if (this.closed) return;
        this.closed = true;
        if (this.leaseTimer) clearTimeout(this.leaseTimer);
        const child = this.child, stdin = child?.stdin;
        const error = invalid('Workbench owner closed.');
        for (const pending of this.pending.values()) { clearTimeout(pending.timer); pending.reject(error); }
        this.pending.clear(); this.previews.clear(); this.activeAttempt = undefined; this.hello = undefined; this.owner = undefined;
        this.generation++; this.conversationId = id(); this.child = undefined;
        if (child && stdin && child.exitCode === null) {
            const requestId = id(), body = Buffer.from(JSON.stringify({ id: requestId, request: { close_owner: {} } }), 'utf8');
            const frame = Buffer.alloc(4 + body.length); frame.writeUInt32BE(body.length); body.copy(frame, 4);
            // EOF and the close frame end the owner after any native delivery drains.
            const killTimer = setTimeout(() => child.kill(), this.feedbackSubmitting ? FEEDBACK_TIMEOUT_MS : 1_000);
            killTimer.unref();
            child.once('exit', () => clearTimeout(killTimer));
            stdin.write(frame, () => stdin.end());
        }
    }
}

function capability(value: WorkbenchClientCapability, workingDirectory: string): ComposerClient {
    const label = value.status_label ? value.adapter_id + ' · ' + value.status_label : value.adapter_id;
    return { id: value.adapter_id, label, version: value.adapter_version,
        executable: value.executable ?? 'Unknown', workingDirectory, destination: value.destination, billingMode: value.billing,
        editModes: value.edit_modes, supportsResume: value.adapter_id === 'claude', capabilitiesVerified: value.available,
        permissionRelay: value.edit_modes.includes('ask_before_editing'), ...(value.available ? {} : { unavailableReason: value.status_label ?? 'Client unavailable' }) };
}
