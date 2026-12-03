// SPDX-License-Identifier: Apache-2.0
import type {
    PermissionReview, PermissionLevel, WorkbenchOwnerEvent,
    AgentEvidence, AgentLocation, AgentCoverage, AgentCoverageReason, HistoryEntry,
    EvidenceOrigin, QualifiedOrigin, SelectedScopeObservation, TurnRequest, WorkbenchAdmissionBinding, WorkbenchFeedbackForm,
    WorkbenchFeedbackKind, WorkbenchFeedbackResult, WorkbenchFeedbackReview, WorkbenchTurnSnapshot, WorkbenchEditMode,
} from '../generated/i2';

import { evidenceRequest, type EvidenceObservation, type EvidenceRequest, type checkEvidenceCitations } from './evidenceReads';

export const WORKBENCH2_VIEW_TYPE = 'airk.workbench2';
export const MAX_QUERY_BYTES = 4096;
export interface IndexedRoot { readonly id: string; readonly name: string; readonly root: string }
export interface MissingRoot { readonly root: string; readonly name: string }
export interface SearchLocation {
    readonly id: string;
    readonly generation: number;
    readonly resultPointer?: string;
    readonly indexId: string;
    readonly indexName: string;
    readonly contentHash?: string;
    readonly root: string;
    readonly relative: string;
    readonly startLine: number;
    readonly endLine: number;
    readonly name: string;
    readonly role: string;
    readonly text: string;
    readonly sourceState: AgentLocation['source_state'];
    readonly coverage: AgentCoverage;
    readonly origin: QualifiedOrigin;
    readonly truncated: boolean;
}
export interface CoverageRow { readonly indexId: string; readonly name: string; readonly coverage: AgentCoverage; readonly reasons: readonly AgentCoverageReason[] }
export interface ContextDraft {
    readonly id: string;
    readonly nativeId: string;
    readonly label: string;
    readonly origin: EvidenceOrigin;
    readonly lines: { readonly first: number; readonly last: number } | null;
    readonly originalText: string;
    readonly text: string;
    readonly edit: 'original' | 'trimmed' | 'edited';
    readonly trimStart?: number;
    readonly trimEnd?: number;
    readonly removed: boolean;
    readonly pinned: boolean;
    readonly truncated: boolean;
    readonly revision: string;
}
export type PendingPermission = Extract<WorkbenchOwnerEvent, { kind: 'permission_request' }>;
export interface ComposerClient {
    readonly permission?: PermissionReview;
    readonly vendorVersion?: string;
    readonly id: string;
    readonly label: string;
    readonly version: string;
    readonly executable: string;
    readonly workingDirectory: string;
    readonly destination: string;
    readonly billingMode: string;
    readonly editModes: readonly WorkbenchEditMode[];
    readonly supportsResume: boolean;
    readonly capabilitiesVerified: boolean;
    readonly permissionRelay: boolean;
    readonly unavailableReason?: string;
}
export interface DraftHistory extends HistoryEntry { readonly kept: boolean }
export interface PreviewProjection {
    readonly permission?: PermissionReview;
    readonly request?: TurnRequest;
    readonly receipt: unknown;
    readonly binding?: WorkbenchAdmissionBinding;
    readonly draftRevision?: number;
    readonly clientId?: string;
    readonly askBeforeEditing?: boolean;
    readonly draftDigest?: string;
    readonly scope?: SelectedScopeObservation;
    readonly blocked?: { readonly reason: string; readonly pinIds: readonly string[]; readonly requiredBytes?: number; readonly budget?: number };
}
export interface ComposerState {
    readonly permission?: PermissionReview;
    readonly pendingPermissions?: readonly PendingPermission[];
    readonly revision: number;
    readonly prompt: string;
    readonly skillName: string;
    readonly skillText: string;
    readonly helpChat: boolean;
    readonly history: readonly DraftHistory[];
    readonly contextEnabled: boolean;
    readonly attachmentBudgetBytes: number;
    readonly askBeforeEditing: boolean;
    readonly items: readonly ContextDraft[];
    readonly clients: readonly ComposerClient[];
    readonly selectedClient: string;
    readonly preview?: PreviewProjection;
    readonly consumedPacketId?: string;
    readonly previewError?: string;
    readonly sending: boolean;
    readonly submission?: { readonly preview: PreviewProjection; readonly client: ComposerClient; readonly askBeforeEditing: boolean };
    readonly turn?: WorkbenchTurnSnapshot;
}
export interface FeedbackState {
    readonly open: boolean;
    readonly form?: WorkbenchFeedbackForm;
    readonly kind: WorkbenchFeedbackKind;
    readonly title: string;
    readonly fields: readonly string[];
    readonly includeDiagnostics: boolean;
    readonly review?: WorkbenchFeedbackReview;
    readonly consumedReviewId?: string;
    readonly duplicateWarningReviewId?: string;
    readonly confirmedDuplicateDigest?: string;
    readonly result?: WorkbenchFeedbackResult;
    readonly busy: boolean;
    readonly submitting: boolean;
    readonly error?: string;
}
export interface SearchState {
    readonly generation: number;
    readonly query: string;
    readonly busy: boolean;
    readonly initialized: boolean;
    readonly scoring?: import('../generated/i3').WorkbenchScoringStatus;
    readonly codeScoring?: import('../generated/i3').WorkbenchSearchScoring;
    readonly scoredCodeIds?: readonly string[];
    readonly exportReady?: boolean;
    readonly error?: string;
    readonly results: readonly SearchLocation[];
    readonly coverage: readonly CoverageRow[];
    readonly partial: boolean;
    readonly missing: readonly MissingRoot[];
    readonly roots: readonly IndexedRoot[];
    readonly context: readonly string[];
    readonly pinned: readonly string[];
    readonly composer: ComposerState;
    readonly feedback: FeedbackState;
    readonly scope?: SelectedScopeObservation;
    readonly searchRead?: EvidenceObservation;
    readonly evidence?: {
        readonly busy: boolean;
        readonly observations: readonly EvidenceObservation[];
        readonly batch?: Awaited<ReturnType<typeof checkEvidenceCitations>>;
        readonly hasNext?: boolean;
        readonly error?: string;
    };
    readonly sourceOpen?: { readonly citation: SearchLocation; readonly observation: EvidenceObservation; readonly dirty: boolean };
}
export type EvidenceMessage =
    | { readonly type: 'evidence.read'; readonly input: EvidenceRequest }
    | { readonly type: 'evidence.check'; readonly source: string; readonly indexId?: string }
    | { readonly type: 'evidence.next' }
    | { readonly type: 'evidence.export'; readonly target: 'evidence' | 'source' };
export type WebviewMessage =
    | EvidenceMessage
    | { readonly type: 'impact.open' }
    | { readonly type: 'ready' }
    | { readonly type: 'help' }
    | { readonly type: 'export' }
    | { readonly type: 'search'; readonly query: string }
    | { readonly type: 'scoring.review' }
    | { readonly type: 'open'; readonly id: string }
    | { readonly type: 'context'; readonly id: string }
    | { readonly type: 'pin'; readonly id: string }
    | { readonly type: 'index'; readonly root: string }
    | { readonly type: 'composer.prompt'; readonly text: string }
    | { readonly type: 'composer.skill'; readonly name: string; readonly text: string }
    | { readonly type: 'composer.context'; readonly enabled: boolean }
    | { readonly type: 'composer.helpChat'; readonly enabled: boolean }
    | { readonly type: 'composer.budget'; readonly bytes: number }
    | { readonly type: 'composer.client'; readonly id: string }
    | { readonly type: 'composer.ask'; readonly enabled: boolean }
    | { readonly type: 'composer.level'; readonly level: PermissionLevel }
    | { readonly type: 'composer.saveLevel' | 'composer.clearLevel' | 'composer.acknowledge' | 'composer.revoke' | 'composer.permissions' }
    | { readonly type: 'composer.answer'; readonly permissionId: string; readonly choiceId: string }
    | { readonly type: 'composer.history'; readonly index: number; readonly kept: boolean }
    | { readonly type: 'composer.item'; readonly id: string; readonly action: 'remove' | 'restore' | 'trim' | 'edit' | 'pin'; readonly text?: string; readonly start?: number; readonly end?: number }
    | { readonly type: 'composer.manageProfiles' }
    | { readonly type: 'composer.clients' }
    | { readonly type: 'composer.preview' }
    | { readonly type: 'composer.propose' }
    | { readonly type: 'composer.useDraft' }
    | { readonly type: 'composer.send' }
    | { readonly type: 'composer.stop' }
    | { readonly type: 'feedback.open' }
    | { readonly type: 'feedback.close' }
    | { readonly type: 'feedback.confirmUncertain'; readonly reviewId: string; readonly digest: string }
    | { readonly type: 'feedback.prepare'; readonly kind: WorkbenchFeedbackKind; readonly title: string; readonly fields: readonly string[]; readonly includeDiagnostics: boolean }
    | { readonly type: 'feedback.submit'; readonly reviewId: string };
export type HostMessage = { readonly type: 'state'; readonly state: SearchState };

export function utf8(value: string): number { return new TextEncoder().encode(value).length; }
export function searchQuery(value: unknown): string | undefined {
    if (typeof value !== 'string' || /[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f]/.test(value) || utf8(value.trim()) > MAX_QUERY_BYTES) return undefined;
    return value.trim();
}
/** One canonical collection-relative slash path; it never authorizes an absolute or redirected source. */
export function indexedRelativePath(value: unknown): string | undefined {
    if (typeof value !== 'string' || !value || value.length > 4096 || value.includes('\\') || value.includes(':') || value.startsWith('/')
        || /[\u0000-\u001f\u007f]/.test(value) || value.split('/').some(part => !part || part === '.' || part === '..')) return undefined;
    return value;
}
export function parseWebviewMessage(value: unknown): WebviewMessage | undefined {
    if (!value || typeof value !== 'object' || Array.isArray(value)) return undefined;
    const row = value as Record<string, unknown>, keys = Object.keys(row);
    switch (row.type) {
        case 'scoring.review': return keys.length === 1 ? { type: row.type } : undefined;
        case 'ready': case 'help': case 'export': return keys.length === 1 ? { type: row.type } : undefined;
        case 'evidence.read': {
            const input = evidenceRequest(row.tool, row.arguments);
            return keys.length === 3 && input && utf8(JSON.stringify(input.arguments)) <= 30 * 1024 ? { type: row.type, input } : undefined;
        }
        case 'evidence.check':
            return typeof row.source === 'string' && utf8(row.source) <= 65536
                && (keys.length === 2 && row.indexId === undefined || keys.length === 3
                    && typeof row.indexId === 'string' && /^idx_[a-f0-9]{32}$/.test(row.indexId))
                ? { type: row.type, source: row.source, ...(typeof row.indexId === 'string' ? { indexId: row.indexId } : {}) } : undefined;
        case 'impact.open':
        case 'evidence.next':
            return keys.length === 1 ? { type: row.type } : undefined;
        case 'evidence.export':
            return keys.length === 2 && (row.target === 'evidence' || row.target === 'source') ? { type: row.type, target: row.target } : undefined;
        case 'search': { const query = searchQuery(row.query); return query !== undefined && keys.length === 2 ? { type: 'search', query } : undefined; }
        case 'open': case 'context': case 'pin': return typeof row.id === 'string' && /^[A-Za-z0-9_-]{1,96}$/.test(row.id) && keys.length === 2 ? { type: row.type, id: row.id } as WebviewMessage : undefined;
        case 'index': return typeof row.root === 'string' && row.root.length > 0 && row.root.length <= 4096
            && !/[\u0000-\u001f\u007f]/.test(row.root) && keys.length === 2 ? { type: 'index', root: row.root } : undefined;
        case 'composer.prompt': return typeof row.text === 'string' && utf8(row.text) <= 8192 && keys.length === 2 ? { type: row.type, text: row.text } : undefined;
        case 'composer.skill': return typeof row.name === 'string' && typeof row.text === 'string' && utf8(row.name) <= 128 && utf8(row.text) <= 4096 && keys.length === 3 ? { type: row.type, name: row.name, text: row.text } : undefined;
        case 'composer.context': case 'composer.ask': case 'composer.helpChat': return typeof row.enabled === 'boolean' && keys.length === 2 ? { type: row.type, enabled: row.enabled } as WebviewMessage : undefined;
        case 'composer.budget': return Number.isSafeInteger(row.bytes) && Number(row.bytes) >= 4096 && Number(row.bytes) <= 32768 && keys.length === 2 ? { type: row.type, bytes: Number(row.bytes) } : undefined;
        case 'composer.level': return keys.length === 2 && (row.level === 'full_access' || row.level === 'automatic' || row.level === 'ask_before_editing') ? { type: row.type, level: row.level } : undefined;
        case 'composer.answer': return keys.length === 3 && typeof row.permissionId === 'string' && /^[0-9a-f]{32}$/.test(row.permissionId)
            && (row.choiceId === 'allow' || row.choiceId === 'deny') ? { type: row.type, permissionId: row.permissionId, choiceId: row.choiceId } : undefined;
        case 'composer.saveLevel': case 'composer.clearLevel': case 'composer.acknowledge': case 'composer.revoke': case 'composer.permissions':
            return keys.length === 1 ? { type: row.type } : undefined;
        case 'composer.client': return typeof row.id === 'string' && row.id.length <= 128 && keys.length === 2 ? { type: row.type, id: row.id } : undefined;
        case 'composer.history': return Number.isSafeInteger(row.index) && Number(row.index) >= 0 && typeof row.kept === 'boolean' && keys.length === 3 ? { type: row.type, index: Number(row.index), kept: row.kept } : undefined;
        case 'composer.item': {
            if (typeof row.id !== 'string' || !/^[A-Za-z0-9_-]{1,96}$/.test(row.id) || !['remove', 'restore', 'trim', 'edit', 'pin'].includes(String(row.action))) return undefined;
            if (row.text !== undefined && (typeof row.text !== 'string' || utf8(row.text) > 65536)) return undefined;
            if (row.start !== undefined && (!Number.isSafeInteger(row.start) || Number(row.start) < 0) || row.end !== undefined && (!Number.isSafeInteger(row.end) || Number(row.end) < 0)) return undefined;
            return { type: row.type, id: row.id, action: row.action, ...(typeof row.text === 'string' ? { text: row.text } : {}), ...(row.start !== undefined ? { start: Number(row.start) } : {}), ...(row.end !== undefined ? { end: Number(row.end) } : {}) } as WebviewMessage;
        }
        case 'composer.manageProfiles': case 'composer.clients': case 'composer.preview': case 'composer.propose': case 'composer.useDraft': case 'composer.send': case 'composer.stop':
            return keys.length === 1 ? { type: row.type } as WebviewMessage : undefined;
        case 'feedback.open': case 'feedback.close':
            return keys.length === 1 ? { type: row.type } : undefined;
        case 'feedback.confirmUncertain':
            return typeof row.digest === 'string' && /^[0-9a-f]{64}$/.test(row.digest)
                && typeof row.reviewId === 'string' && /^[0-9a-f]{32}$/.test(row.reviewId) && keys.length === 3
                ? { type: row.type, reviewId: row.reviewId, digest: row.digest } : undefined;
        case 'feedback.prepare':
            return (row.kind === 'bug' || row.kind === 'feature' || row.kind === 'feedback')
                && typeof row.title === 'string' && utf8(row.title) <= 120 && Array.isArray(row.fields) && row.fields.length <= 8
                && row.fields.every(field => typeof field === 'string' && utf8(field) <= 4096)
                && typeof row.includeDiagnostics === 'boolean' && keys.length === 5
                ? { type: row.type, kind: row.kind, title: row.title, fields: row.fields as string[], includeDiagnostics: row.includeDiagnostics } : undefined;
        case 'feedback.submit':
            return typeof row.reviewId === 'string' && /^[0-9a-f]{32}$/.test(row.reviewId) && keys.length === 2
                ? { type: row.type, reviewId: row.reviewId } : undefined;
        default: return undefined;
    }
}
export function generatedEvidence(value: unknown): AgentEvidence | undefined {
    if (!value || typeof value !== 'object' || Array.isArray(value)) return undefined;
    const evidence = value as Partial<AgentEvidence>;
    return evidence.schema === 'airk.combined.agent-evidence/1' && evidence.operation === 'find_code' && Array.isArray(evidence.members) ? evidence as AgentEvidence : undefined;
}
