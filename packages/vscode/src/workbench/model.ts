// SPDX-License-Identifier: Apache-2.0
import { nativeContextSelection } from '../scoringPresentation';
import { publicationNotice } from './searchProjection';
import type {
    AgentCli, PermissionChange, PermissionLevel, PermissionReview,
    AgentEvidence, SelectedScopeObservation, TurnRequest, WorkbenchFeedbackDraft, WorkbenchFeedbackForm,
    WorkbenchEvidenceWarning, WorkbenchFeedbackResult, WorkbenchFeedbackReview, WorkbenchPublicationBinding, WorkbenchTurnSnapshot,
} from '../generated/i2';
import { generatedEvidence, indexedRelativePath, type ComposerClient, type ComposerState, type ContextDraft, type DraftHistory, type IndexedRoot, type MissingRoot, type PreviewProjection, type SearchLocation, type SearchState } from './contracts';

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
    stop(turn?: WorkbenchTurnSnapshot): Promise<WorkbenchTurnSnapshot>;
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
        items: help ? [] : state.items, client: clients.find(client => client.id === state.selectedClient), askBeforeEditing: state.askBeforeEditing, scope };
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
    if (!state.contextEnabled || !request || preview?.blocked || !Array.isArray(receipt.included_item_ids)) return [];
    const included = new Set(receipt.included_item_ids.filter((id): id is string => typeof id === 'string'));
    return state.items.filter(item => !item.removed && included.has(item.nativeId));
}
function utf8Trim(text: string, start: number, end: number): string | undefined {
    const bytes = new TextEncoder().encode(text);
    if (start < 0 || end <= start || end > bytes.length) return undefined;
    try { return new TextDecoder('utf-8', { fatal: true }).decode(bytes.subarray(start, end)); }
    catch { return undefined; }
}
export function editItem(state: ComposerState, id: string, action: 'remove' | 'restore' | 'trim' | 'edit' | 'pin', input: { text?: string; start?: number; end?: number } = {}): ComposerState {
    const items = state.items.map(item => {
        if (item.id !== id) return item;
        switch (action) {
            case 'remove': return { ...item, removed: true };
            case 'restore': return { ...item, removed: false };
            case 'pin': return { ...item, pinned: !item.pinned };
            case 'edit': return typeof input.text === 'string' ? { ...item, text: input.text, edit: 'edited' as const } : item;
            case 'trim': {
                const text = typeof input.start === 'number' && typeof input.end === 'number' ? utf8Trim(item.originalText, input.start, input.end) : undefined;
                return text !== undefined ? { ...item, text, edit: 'trimmed' as const, trimStart: input.start, trimEnd: input.end } : item;
            }
        }
    });
    return { ...state, items, preview: undefined, previewError: undefined };
}
export function resolvePointer(value: unknown, pointer: string): unknown {
    if (!pointer.startsWith('/')) return undefined;
    let current: unknown = value;
    for (const encoded of pointer.slice(1).split('/')) {
        const key = encoded.replaceAll('~1', '/').replaceAll('~0', '~');
        if (Array.isArray(current) && /^\d+$/.test(key)) current = current[Number(key)];
        else if (current && typeof current === 'object' && !Array.isArray(current) && Object.hasOwn(current, key)) current = (current as Record<string, unknown>)[key];
        else return undefined;
    }
    return current;
}
const text = (value: unknown, fallback: string, maximum = 4096): string => typeof value === 'string' && value ? value.slice(0, maximum) : fallback;
const line = (value: unknown, fallback: number): number => typeof value === 'number' && Number.isSafeInteger(value) && value > 0 ? value : fallback;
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
        return { generation, query: prior?.query ?? '', busy: false, initialized: true, error: 'AIRK returned no versioned combined agent evidence.', results: [], coverage: [], partial: true, missing, roots: indexes, context: prior?.context ?? [], pinned: prior?.pinned ?? [], composer: prior?.composer ?? initialComposer(), feedback: prior?.feedback ?? initialFeedback(), ...(scope ? { scope } : {}) };
    }
    const vectorMembers = publicationMembers(payload);
    const coverage = evidence.members.map((member, i) => {
        const head = vectorMembers[i];
        const notice = publicationNotice(head?.index_id === member.index_id ? head : {});
        return {indexId:member.index_id, name:byId.get(member.index_id)?.name ?? member.index_id,
            coverage:notice && member.coverage === 'complete' ? 'unavailable' as const : member.coverage,
            reasons:notice ? [notice,...member.reasons] : member.reasons};
    });
    const results: SearchLocation[] = [];
    for (const [memberIndex, member] of evidence.members.entries()) {
        const index = byId.get(member.index_id);
        if (!index) continue;
        for (const [locationIndex, location] of member.locations.entries()) {
            const native = object(resolvePointer(payload, location.result_pointer));
            const relative = indexedRelativePath(native.path);
            if (!relative) continue;
            const head = vectorMembers[memberIndex];
            if (location.origin.publication_ref.member !== memberIndex || head?.index_id !== member.index_id || publicationNotice(head)) continue;
            const publication = object(head.publication);
            if (!publication.collection || typeof publication.collection !== 'string') continue;
            const indexed = location.indexed_range;
            const name = text(native.name, relative);
            const start = line(native.line, indexed.start), end = line(object(native.range).end, indexed.end);
            results.push({ id: id(generation, member.index_id, memberIndex, locationIndex), generation, resultPointer: location.result_pointer, indexId: member.index_id, indexName: index.name, root: index.root, relative,
                startLine: start, endLine: end, name, role: text(native.role, 'evidence', 128), text: text(native.why, text(native.signature, ''), 1024), sourceState: location.source_state, coverage: member.coverage,
                truncated: native.truncated === true,
                ...(typeof native.content_hash === 'string' ? { contentHash: native.content_hash } : {}),
                origin: { index_id: member.index_id, source_root_id: location.origin.source_root_id, project_ids: [...location.origin.project_ids], source_relative_path: location.origin.source_relative_path,
                    publication: publication as SearchLocation['origin']['publication'] } });
        }
    }
    const query = text(object(object(payload.request)).query, prior?.query ?? '');
    return { generation, query, busy: false, initialized: true, results, coverage, partial: payload.partial === true
        || evidence.continuation.state !== 'complete' || coverage.some(row => row.coverage !== 'complete'), missing, roots: indexes,
        context: prior?.context.filter(item => results.some(result => result.id === item)) ?? [], pinned: prior?.pinned.filter(item => results.some(result => result.id === item)) ?? [],
        composer: prior?.composer ?? initialComposer(), feedback: prior?.feedback ?? initialFeedback(), ...(scope ? { scope } : {}) };
}
export function projectScoredCode(
    payload: Record<string, unknown>,
    ordinary: readonly SearchLocation[],
    scoring: import('../generated/i3').WorkbenchSearchScoring,
): Pick<SearchState, 'scoredCodeIds' | 'codeScoring'> {
    if (scoring.state !== 'scored') return { codeScoring: scoring };
    const ranking = payload.ranking;
    if (!Array.isArray(ranking)) throw new Error('The native code ranking was missing.');
    const byPointer = new Map(ordinary.map(row => [row.resultPointer, row]));
    const ids = scoring.scored.map(({ ordinary_rank }) => {
        const item = object(ranking[ordinary_rank - 1]);
        const row = typeof item.result_pointer === 'string' && byPointer.get(item.result_pointer);
        if (!row || row.indexId !== item.index_id) throw new Error('The scored code result was not in the ordinary view.');
        return row.id;
    });
    if (new Set(ids).size !== ids.length) throw new Error('The native code ranking repeated a result.');
    return { codeScoring: scoring, scoredCodeIds: ids };
}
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