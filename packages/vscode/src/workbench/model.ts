// SPDX-License-Identifier: Apache-2.0
import { nativeContextSelection } from '../scoringPresentation';
import { codeCoverageReasons, draftItems, nativeCodeLocation, publicationNotice, searchMemberCoverage, searchMemberPacket, searchMemberSummary, workerStartRefusal } from './searchProjection';
import type {
    AgentCli, PermissionChange, PermissionLevel, PermissionReview,
    AgentEvidence, SelectedScopeObservation, TurnRequest, WorkbenchFeedbackDraft, WorkbenchFeedbackForm,
    WorkbenchEvidenceWarning, WorkbenchFeedbackResult, WorkbenchFeedbackReview, WorkbenchPublicationBinding, WorkbenchTurnSnapshot,
} from '../generated/i2';
import { generatedEvidence, indexedRelativePath, type ComposerClient, type ComposerState, type ContextDraft, type ContextResult, type DraftHistory, type IndexedRoot, type MissingRoot, type PreviewProjection, type SearchLocation, type SearchState } from './contracts';

const object = (value: unknown): Record<string, unknown> => value && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : {};
const stringValue = (value: unknown): string | undefined => typeof value === 'string' ? value : undefined;
const nonnegative = (value: unknown): number | undefined => typeof value === 'number' && Number.isSafeInteger(value) && value >= 0 ? value : undefined;
const stringList = (value: unknown): string[] => Array.isArray(value) ? value.filter((item): item is string => typeof item === 'string') : [];

/** Production requests cross this owner port. Packet bytes and receipts remain native values. */
export interface WorkbenchNativePort {
    clients(): Promise<readonly ComposerClient[]>;
    permission?(agent: AgentCli, draft?: PermissionLevel): Promise<PermissionReview>;
    updatePermission?(review: PermissionReview, change: PermissionChange): Promise<PermissionReview>;
    pendingPermissions?(): Promise<{turn: WorkbenchTurnSnapshot; permissions: readonly import('./contracts').PendingPermission[]; transcript?:{text:string;gap:boolean}}>;
    answerPermission?(permissionId: string, choiceId: string): Promise<void>;
    prepare(draft: ComposerDraft, previewedRevision: unknown): Promise<unknown>;
    send(preview: PreviewProjection, client: ComposerClient, askBeforeEditing: boolean): Promise<WorkbenchTurnSnapshot>;
    /** Nothing comes back when the message was stopped before AIRK admitted it. It then never reaches the agent. */
    stop(turn?: WorkbenchTurnSnapshot): Promise<WorkbenchTurnSnapshot | undefined>;
    feedbackForm?(): Promise<WorkbenchFeedbackForm>;
    feedbackPrepare?(draft: WorkbenchFeedbackDraft): Promise<WorkbenchFeedbackReview>;
    feedbackSubmit?(reviewId: string, duplicateRiskDigest?: string): Promise<WorkbenchFeedbackResult>;
    feedbackDiscard?(): Promise<void>;
    isClosed?(): boolean;
    close?(): void;
}
export interface ComposerDraft {
    readonly permission?: PermissionReview;
    readonly prompt: string;
    readonly skill: { readonly name: string; readonly text: string } | null;
    readonly history: readonly DraftHistory[];
    readonly contextEnabled: boolean;
    readonly attachmentBudgetBytes: number;
    readonly items: readonly ContextDraft[];
    readonly client: ComposerClient | undefined;
    readonly askBeforeEditing: boolean;
    readonly scope: SelectedScopeObservation;
}
function turnRequest(value: unknown): TurnRequest | undefined {
    const request = object(value);
    if (request.schema !== 'airk.workbench.turn-request/1' || !stringValue(request.packet_id) || !stringValue(request.read_scope_id)
        || stringValue(request.destination) === undefined || stringValue(request.prompt) === undefined || !Array.isArray(request.history) || request.skill !== null && !Object.keys(object(request.skill)).length
        || typeof request.context_enabled !== 'boolean' || nonnegative(request.attachment_budget_bytes) === undefined
        || typeof request.attachment_utf8 !== 'string' || !stringValue(request.packet_sha256)) return undefined;
    return request as unknown as TurnRequest;
}
/** Validate only the UI-facing native envelope; the exact TurnRequest remains the generated I2 owner type. */
export function nativePreview(value: unknown): PreviewProjection {
    const envelope = object(value);
    const result = envelope.result === undefined ? envelope : object(envelope.result), outcome = object(result.outcome);
    const binding = envelope.binding === undefined ? undefined : object(envelope.binding);
    const screenContextScoring = nativeContextSelection(envelope.screen_context_scoring);
    if (envelope.binding !== undefined && !Object.keys(binding!).length) throw new Error('Native Workbench preparation returned an invalid admission binding.');
    if (outcome.status === 'ready') {
        const request = turnRequest(outcome.request), receipt = object(outcome.receipt);
        if (!request) throw new Error(`Native Workbench preparation returned an invalid frozen request: ${JSON.stringify(outcome.request)}`);
        if (!Object.keys(receipt).length) throw new Error('Native Workbench preparation omitted its receipt.');
        const previewBinding = object(envelope.preview_binding);
        const scope = object(previewBinding.scope), publication = object(previewBinding.publication_vector);
        const indexes = scope.index_ids;
        if (object(scope.selection).scope_identity !== request.read_scope_id || !Array.isArray(indexes)
            || !Array.isArray(publication.members) || publication.members.length !== indexes.length
            || !publication.members.every((member, index) => object(member).index_id === indexes[index])) {
            throw new Error('Native Workbench preparation omitted the complete publication binding.');
        }
        const evidenceWarnings = Array.isArray(envelope.evidence_warnings) ? envelope.evidence_warnings as WorkbenchEvidenceWarning[] : undefined;
        const address = object(envelope.receiptAddress);
        const { owner_generation, conversation_id, click_id } = address;
        const receiptAddress = typeof owner_generation === 'string' && typeof conversation_id === 'string' && typeof click_id === 'string'
            ? {owner_generation, conversation_id, click_id} : undefined;
        return { request, receipt, screenContextScoring, evidenceWarnings, receiptAddress, previewBinding: previewBinding as unknown as WorkbenchPublicationBinding,
            ...(binding ? { binding: binding as unknown as import('../generated/i2').WorkbenchAdmissionBinding } : {}) };
    }
    const reason = stringValue(outcome.reason);
    if (outcome.status === 'blocked' && reason) {
        const required = nonnegative(outcome.required_bytes), budget = nonnegative(outcome.attachment_budget_bytes);
        return { receipt: outcome, screenContextScoring, blocked: { reason, pinIds: stringList(outcome.pin_ids), ...(required !== undefined ? { requiredBytes: required } : {}), ...(budget !== undefined ? { budget } : {}) } };
    }
    throw new Error('Native Workbench preparation returned an invalid or unknown outcome.');
}
export function previewBytes(preview: PreviewProjection): number { return preview.request ? new TextEncoder().encode(preview.request.attachment_utf8).length : 0; }
export function receiptAttachmentBytes(preview: PreviewProjection): number | undefined { return nonnegative(object(preview.receipt).attachment_bytes); }
const helpChatSkill = { name: 'Help chat', text: 'Use AIRK release Help to answer the question and cite relevant topics.' };

export function composerEditMode(skill: { name: string } | null, askBeforeEditing: boolean, permission?: PermissionReview) {
    return skill?.name === helpChatSkill.name ? 'read_only' : permission?.effective ?? (askBeforeEditing ? 'ask_before_editing' : 'automatic');
}

export function draftFor(state: ComposerState, scope: SelectedScopeObservation, clients = state.clients): ComposerDraft {
    const skill = state.helpChat ? helpChatSkill : state.skillName || state.skillText ? { name: state.skillName, text: state.skillText } : null;
    const help = skill?.name === helpChatSkill.name;
    return { prompt: state.prompt, skill, permission: state.permission,
        history: help ? [] : state.history, contextEnabled: !help && state.contextEnabled, attachmentBudgetBytes: state.attachmentBudgetBytes,
        items: help ? [] : state.items.filter(item => !item.removed), client: clients.find(client => client.id === state.selectedClient), askBeforeEditing: state.askBeforeEditing, scope };
}
export function initialComposer(): ComposerState {
    return { revision: 0, prompt: '', skillName: '', skillText: '', helpChat: false, history: [], contextEnabled: true, attachmentBudgetBytes: 4096,
        askBeforeEditing: false, items: [], clients: [], selectedClient: '', sending: false };
}
export function initialFeedback(): import('./contracts').FeedbackState {
    return { open: false, kind: 'feedback', title: '', fields: [], includeDiagnostics: false, busy: false, submitting: false };
}
export function includedContextItems(state: ComposerState): ContextDraft[] {
    const preview = state.preview, request = preview?.request, receipt = object(preview?.receipt);
    if (!state.contextEnabled || state.previewStale || !request || preview?.blocked || !Array.isArray(receipt.included_item_ids)) return [];
    const included = new Set(receipt.included_item_ids.filter((id): id is string => typeof id === 'string'));
    return state.items.filter(item => !item.removed && included.has(item.nativeId));
}
function utf8Trim(text: string, start: number, end: number): string | undefined {
    const bytes = new TextEncoder().encode(text);
    if (start < 0 || end <= start || end > bytes.length) return undefined;
    try { return new TextDecoder('utf-8', { fatal: true }).decode(bytes.subarray(start, end)); }
    catch { return undefined; }
}
type ItemEdit = { text?: string; start?: number; end?: number; on?: boolean };
/** Changes one item of the draft, and says what came of it. */
export function editItem(state: ComposerState, id: string, action: 'remove' | 'restore' | 'original' | 'trim' | 'edit' | 'pin', input: ItemEdit = {}): ComposerState {
    const items = [...state.items], item = items.find(row => row.id === id);
    const done = (next: readonly ContextDraft[], change: ContextResult['change'], more: Partial<ContextResult> = {}): ComposerState => ({ ...state, items: next,
        changed: { serial: (state.changed?.serial ?? 0) + 1, change, id, title: item?.label, ...more },
        ...(next === state.items ? {} : { preview: undefined, previewError: undefined }) });
    const changed = (next: Partial<ContextDraft>, change: ContextResult['change']) => done(items.map(row => row === item ? { ...row, ...next } : row), change);
    if (action === 'remove' || action === 'restore') {
        const result = action === 'remove' ? draftItems.remove(items, id) : draftItems.restore(items, id);
        return done(result.items === items ? state.items : result.items, result.outcome, result.forgotten ? { forgotten: 1 } : {});
    }
    if (!item || item.removed) return done(state.items, 'missing');
    switch (action) {
        case 'original': return changed({ text: item.originalText, edit: 'original', trimStart: undefined, trimEnd: undefined }, 'original');
        case 'pin': {
            const pinned = input.on ?? !item.pinned;
            return changed({ pinned }, pinned ? 'pinned' : 'unpinned');
        }
        case 'edit': {
            if (typeof input.text !== 'string') return state;
            return changed({ text: input.text, edit: 'edited', trimStart: undefined, trimEnd: undefined }, 'edited');
        }
        case 'trim': {
            const text = typeof input.start === 'number' && typeof input.end === 'number' ? utf8Trim(item.originalText, input.start, input.end) : undefined;
            if (text === undefined) throw new Error('Select text in the original excerpt.');
            return changed({ text, edit: 'trimmed', trimStart: input.start, trimEnd: input.end }, 'trimmed');
        }
    }
}
/** The removed items are gone for good. What goes out stays the same, and so does its preview. */
export function forgetItems(state: ComposerState): ComposerState {
    const { items, forgotten } = draftItems.forget(state.items);
    return { ...state, items, changed: { serial: (state.changed?.serial ?? 0) + 1, change: 'forgotten', forgotten } };
}
const text = (value: unknown, fallback: string, maximum = 4096): string => typeof value === 'string' && value ? value.slice(0, maximum) : fallback;
const id = (generation: number, index: string, member: number, location: number): string => `${generation}-${index.slice(-12)}-${member}-${location}`;
const publicationMembers = (payload: Record<string, unknown>): Record<string, unknown>[] => {
    const vector = object(payload.publication_vector);
    return Array.isArray(vector.members) ? vector.members.map(object) : [];
};

export function projectSearch(payload: Record<string, unknown>, indexes: readonly IndexedRoot[], missing: readonly MissingRoot[], prior?: SearchState): SearchState {
    const evidence = generatedEvidence(payload.agent_evidence), byId = new Map(indexes.map(index => [index.id, index]));
    const generation = prior?.generation ?? 0;
    const scopeValue = object(payload.selection);
    const scope = scopeValue.selection && scopeValue.identity && Array.isArray(scopeValue.index_ids) && Array.isArray(scopeValue.project_ids)
        ? scopeValue as unknown as SelectedScopeObservation : undefined;
    if (!evidence) {
        return { generation, query: prior?.query ?? '', busy: false, initialized: true, error: workerStartRefusal(payload.error) ?? 'AIRK returned no versioned combined agent evidence.', results: [], coverage: [], partial: true, missing, roots: indexes, context: prior?.context ?? [], pinned: prior?.pinned ?? [], composer: prior?.composer ?? initialComposer(), feedback: prior?.feedback ?? initialFeedback(), ...(scope ? { scope } : {}) };
    }
    const vectorMembers = publicationMembers(payload);
    const coverage = evidence.members.map((member, i) => {
        const head = vectorMembers[i];
        const notice = publicationNotice(head?.index_id === member.index_id ? head : {});
        const native = Array.isArray(payload.members) ? object(payload.members[i]) : {};
        const reasons = codeCoverageReasons(native, member.reasons);
        const state = searchMemberCoverage(native, searchMemberPacket(native),
            notice && member.coverage === 'complete' ? 'unavailable' : member.coverage);
        return {indexId:member.index_id, name:byId.get(member.index_id)?.name ?? 'Folder unavailable',
            coverage:state, reasons:notice ? [notice,...reasons] : reasons, summary: ''};
    });
    const results: SearchLocation[] = [];
    // AIRK lists a definition and its uses one by one.
    const rows = new Map<string, number>();
    for (const [memberIndex, member] of evidence.members.entries()) {
        const index = byId.get(member.index_id);
        const head = vectorMembers[memberIndex];
        if (!index || head?.index_id !== member.index_id || publicationNotice(head)) continue;
        const publication = object(head.publication);
        const nativeMember = Array.isArray(payload.members) ? object(payload.members[memberIndex]) : {};
        let invalid = false;
        for (const [locationIndex, location] of member.locations.entries()) {
            const hit = nativeCodeLocation(payload, memberIndex, location.result_pointer, location.indexed_range);
            const relative = indexedRelativePath(hit?.path);
            if (!hit || !relative || location.origin.index_id !== member.index_id
                || location.origin.publication_ref.member !== memberIndex
                || !member.admitted_source_root_ids.includes(location.origin.source_root_id)
                || typeof publication.collection !== 'string' || !publication.collection
                || nativeMember.is_error === true || (nativeMember.outcome !== undefined && nativeMember.outcome !== 'complete')) {
                invalid = true;
                continue;
            }
            const native = hit.row;
            const name = text(native.name, relative.split('/').at(-1)!);
            const {start, end} = location.indexed_range;
            const lines = JSON.stringify([member.index_id, location.origin.source_root_id, relative, start, end]), shown = rows.get(lines);
            if (shown !== undefined) {
                const row = results[shown];
                results[shown] = { ...row, mergedPointers: [...row.mergedPointers ?? [], location.result_pointer] };
                continue;
            }
            rows.set(lines, results.length);
            results.push({ id: id(generation, member.index_id, memberIndex, locationIndex), generation, resultPointer: location.result_pointer, indexId: member.index_id, indexName: index.name, root: index.root, relative,
                startLine: start, endLine: end, name, role: text(hit.role, 'Code', 128), text: text(native.why, text(native.signature, ''), 1024), sourceState: location.source_state, coverage: member.coverage,
                truncated: native.truncated === true,
                ...(typeof native.content_hash === 'string' ? { contentHash: native.content_hash } : {}),
                origin: { index_id: member.index_id, source_root_id: location.origin.source_root_id, project_ids: [...location.origin.project_ids], source_relative_path: location.origin.source_relative_path,
                    publication: publication as SearchLocation['origin']['publication'] } });
        }
        if (invalid) {
            const row = coverage[memberIndex];
            if (row.coverage === 'complete') row.coverage = 'partial';
            row.reasons = [...row.reasons, 'unverified citation'];
        }
    }
    for (const [position, row] of coverage.entries()) {
        const packet = Array.isArray(payload.members) ? object(payload.members[position]) : {};
        const head = vectorMembers[position];
        row.summary = searchMemberSummary(row.name, packet, searchMemberPacket(packet), head?.index_id === row.indexId ? head : undefined,
            { state: row.coverage, reasons: row.reasons });
    }
    const query = text(object(object(payload.request)).query, prior?.query ?? '');
    return { generation, query, busy: false, initialized: true, results, coverage, partial: payload.partial === true
        || evidence.continuation.state !== 'complete' || coverage.some(row => row.coverage !== 'complete'), missing, roots: indexes,
        context: prior?.context.filter(item => results.some(result => result.id === item)) ?? [], pinned: prior?.pinned.filter(item => results.some(result => result.id === item)) ?? [],
        composer: prior?.composer ?? initialComposer(), feedback: prior?.feedback ?? initialFeedback(), ...(scope ? { scope } : {}) };
}
export { projectScoredCode } from '../explorerSearch';
export function initialState(): SearchState {
    return { generation: 0, query: '', busy: false, initialized: false, results: [], coverage: [], partial: false, missing: [], roots: [], context: [], pinned: [], composer: initialComposer(), feedback: initialFeedback() };
}
export function withQuery(state: SearchState, query: string, busy = false): SearchState { return { ...state, query, busy, error: undefined }; }
export function toggle(state: SearchState, target: 'context' | 'pinned', id: string): SearchState {
    if (!state.results.some(result => result.id === id)) return state;
    const values = state[target];
    return { ...state, [target]: values.includes(id) ? values.filter(value => value !== id) : [...values, id] } as SearchState;
}
export function coverageLabel(evidence: Pick<AgentEvidence, 'continuation'>): string {
    return evidence.continuation.state === 'complete' ? 'Complete coverage' : `Partial coverage: ${evidence.continuation.reason.replaceAll('_', ' ')}`;
}