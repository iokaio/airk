// SPDX-License-Identifier: Apache-2.0
import type { ImpactTask, ImpactView } from '../../../ui/src/workbench/impactTypes';
import type {
    PermissionReview, PermissionLevel, WorkbenchOwnerEvent,
    AgentEvidence, AgentLocation, AgentCoverage, HistoryEntry,
    EvidenceOrigin, QualifiedOrigin, SelectedScopeObservation, TurnRequest, WorkbenchAdmissionBinding, WorkbenchFeedbackForm,
    WorkbenchFeedbackKind, WorkbenchFeedbackResult, WorkbenchFeedbackReview, WorkbenchPublicationBinding, WorkbenchTurnSnapshot, WorkbenchEditMode,
} from '../generated/i2';

import { parseReviewListMessage, parseReviewMessage, type ReviewListMessage, type ReviewMessage, type ReviewProject } from './reviewIntents';
import { evidenceRequest, type EvidenceAnswer, type EvidenceBatch, type EvidenceFailure, type EvidenceObservation, type EvidenceRequest } from './evidenceReads';

export const WORKBENCH2_VIEW_TYPE = 'airk.workbench2';
export const MAX_QUERY_BYTES = 4096;
/** A message may be typed past what one turn can carry. The page then says by how much it must be shorter. */
export const MAX_DRAFT_BYTES = 256 * 1024;
export interface IndexedRoot { readonly id: string; readonly name: string; readonly root: string }
export interface MissingRoot { readonly root: string; readonly name: string }
export interface SearchLocation {
    readonly id: string;
    readonly generation: number;
    readonly resultPointer?: string;
    /** Other results of AIRK with the same lines. They are one row here, the first of them. */
    readonly mergedPointers?: readonly string[];
    readonly locator?: string;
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
    /** The text of these lines as the search returned it. A name that AIRK found has none. */
    readonly passage?: string;
    readonly sourceState: AgentLocation['source_state'];
    readonly coverage: AgentCoverage;
    readonly origin: QualifiedOrigin;
    readonly truncated: boolean;
}
/** What a search looks for. `Code` finds names, and the other two find text. */
export type EditorSearchKind = 'passages' | 'code' | 'documents';
/** The search that the results on view answer. */
export interface SearchAsk {
    readonly query: string;
    readonly kind: EditorSearchKind;
    /** One index of the project. */
    readonly scope?: string;
    /** A file or a branch of the project tree. */
    readonly within?: { readonly id: string; readonly label: string };
}
export interface RowProblem {
    readonly message: string;
    /** The same press would be refused again. */
    readonly refused?: boolean;
    /** The version of the result can no longer be read. The current one is a step of its own. */
    readonly newer?: boolean;
    /** What the failure itself says, for Details. */
    readonly technical?: string;
    readonly observation?: EvidenceObservation;
}
/** Opening, adding and opening the file are separate: each has its own progress and its own message. */
export interface ResultRowState {
    readonly opening?: boolean;
    readonly adding?: boolean;
    /** The passage is pinned when it arrives. */
    readonly pinning?: boolean;
    readonly openingFile?: boolean;
    /** `note` says why the text may differ from the index, or that it is of another version than the result named. */
    readonly opened?: { readonly text: string; readonly truncated: boolean; readonly note?: string; readonly observation: EvidenceObservation };
    readonly problems?: { readonly [action in 'open' | 'add' | 'file']?: RowProblem };
    /** The size of the part that was added, when AIRK cut the passage. */
    readonly kept?: number;
}
export interface WindowProject { readonly id: string; readonly name: string; readonly indexes: readonly { readonly id: string; readonly name: string }[] }
/** The first thing that this window still needs before it can search. */
export interface WindowStep {
    readonly id: 'connecting' | 'trust' | 'native' | 'install' | 'start' | 'service' | 'index' | 'indexing' | 'index-failed' | 'folders';
    readonly folder?: string;
    readonly done?: number;
    readonly total?: number;
    readonly message?: string;
}
export interface CoverageRow { readonly indexId: string; readonly name: string; readonly coverage: AgentCoverage; readonly reasons: readonly string[]; readonly summary?: string }
export interface ContextDraft {
    readonly id: string;
    readonly nativeId: string;
    readonly sourceHash?: string;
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
    /** The passage that the item holds. It stays the same when a later search finds the passage again. */
    readonly passage?: string;
    /** Only in the state that the page receives: the texts are empty until AIRK confirms the folder of this item. */
    readonly withheld?: boolean;
    /** Where its file is, so that it opens without the list that it was added from. */
    readonly file?: { readonly folder: string; readonly root: string; readonly relative: string };
}
/** What the last change that the Context page asked for did to the list. */
export interface ContextResult {
    readonly serial: number;
    readonly change: 'added' | 'present' | 'restored' | 'removed' | 'full' | 'missing' | 'forgotten' | 'pinned' | 'unpinned' | 'original' | 'trimmed' | 'edited';
    readonly id?: string;
    readonly title?: string;
    /** How many removed items are gone for good. */
    readonly forgotten?: number;
}
export type PendingPermission = Extract<WorkbenchOwnerEvent, { kind: 'permission_request' }>;
export interface ComposerClient {
    readonly permission?: PermissionReview;
    readonly vendorVersion?: string;
    readonly statusLabel?: string;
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
    readonly writeRootEnforced?: boolean;
    readonly unavailableReason?: string;
}
export interface DraftHistory extends HistoryEntry { readonly kept: boolean; /** The agent that answered. */ readonly agent?: string }
export interface PreviewProjection {
    readonly screenContextScoring?: import('../generated/i2').WorkbenchContextSelection;
    readonly permission?: PermissionReview;
    readonly readOnly?: boolean;
    readonly request?: TurnRequest;
    readonly receipt: unknown;
    readonly binding?: WorkbenchAdmissionBinding;
    readonly previewBinding?: WorkbenchPublicationBinding;
    readonly scopeNames?: {
        readonly projects: readonly { id: string; name?: string; members?: readonly string[] }[];
        readonly folders: readonly { id: string; name?: string }[];
    };
    readonly receiptAddress?: { readonly owner_generation:string; readonly conversation_id:string; readonly click_id:string };
    readonly draftRevision?: number;
    readonly clientId?: string;
    readonly askBeforeEditing?: boolean;
    readonly draftDigest?: string;
    readonly evidenceWarnings?: readonly import('../generated/i2').WorkbenchEvidenceWarning[];
    readonly snapshotWarnings?: readonly import('../generated/i2').WorkbenchSnapshotWarning[];
    readonly blocked?: { readonly reason: string; readonly pinIds: readonly string[]; readonly requiredBytes?: number; readonly budget?: number };
}
export interface ComposerState {
    readonly admissionWarnings?: readonly import('../generated/i2').WorkbenchSnapshotWarning[];
    readonly permission?: PermissionReview;
    readonly pendingPermissions?: readonly PendingPermission[];
    readonly revision: number;
    readonly prompt: string;
    readonly skillName: string;
    readonly skillText: string;
    readonly helpChat: boolean;
    readonly readOnly?: boolean;
    readonly history: readonly DraftHistory[];
    readonly contextEnabled: boolean;
    readonly attachmentBudgetBytes: number;
    readonly askBeforeEditing: boolean;
    /** The evidence for the next message. Items that the person removed come after the others, the oldest first. */
    readonly items: readonly ContextDraft[];
    readonly changed?: ContextResult;
    /** Why the excerpts are hidden: AIRK has not confirmed that the window's folders cover the items, or it has no folders. Without it they are covered. */
    readonly itemsCheck?: 'checking' | 'failed' | 'no_folders';
    readonly clients: readonly ComposerClient[];
    readonly selectedClient: string;
    readonly preview?: PreviewProjection;
    readonly consumedPacketId?: string;
    readonly previewError?: string;
    /** The preview did not leave this window, because the turn needs more bytes than one request can carry. */
    readonly tooLarge?: { readonly required: number; readonly allowed: number };
    readonly sending: boolean;
    readonly submission?: { readonly preview: PreviewProjection; readonly client: ComposerClient; readonly askBeforeEditing: boolean };
    readonly turn?: WorkbenchTurnSnapshot;
    readonly transcript?: {text:string;gap:boolean};
    /** The local folders of this window, and the one that the agent works in. */
    readonly folders?: readonly string[];
    readonly folder?: string;
    readonly includeBase?: boolean;
    readonly activity?: string;
    readonly checked?: boolean;
    readonly checking?: boolean;
    readonly checkFailed?: boolean;
    /** The saved permission of the chosen agent could not be read after a change. */
    readonly permissionUnknown?: boolean;
    readonly permissionChanged?: boolean;
    readonly replacedAgent?: string;
    readonly changingPermission?: boolean;
    readonly preparing?: boolean;
    /** The draft changed after `preview`. It stays on view and cannot be sent. */
    readonly previewStale?: boolean;
    readonly stopping?: boolean;
    readonly answering?: readonly string[];
    /** AIRK no longer holds the turn, so nobody can say how it ended. */
    readonly lost?: boolean;
    /** AIRK did not say whether the message was sent. */
    readonly unconfirmed?: boolean;
    /** The turn started before the folders of this window changed. Nothing that it says is shown. */
    readonly earlierScope?: boolean;
    readonly problem?: string;
    readonly hint?: string;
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
export interface TreeState {
    readonly label: string;
    readonly binding: string;
    readonly nodes: import('../../../ui/src/workbench/projectTreeTypes').ProjectTreeNode[];
    readonly problem?: string;
}
export interface ActivityProjection {rows:{id:string;witness:string;summary:string;gaps:string[];revision?:string;problem?:'Refused'|'Failed';files?:string}[];notices:string[]}
export type WorkbenchResultDestination = 'Search' | 'Evidence' | 'Context' | 'Activity' | 'Records' | 'Impact';

export interface SearchState {
    readonly navigation?: { destination: WorkbenchResultDestination; sequence: number; review?: RoleReview };
    readonly turnActivity?: {click:string; version:number; page?:ActivityProjection; notice?:string; /** AIRK has events after the ones that were read. */ more?:boolean; reading?:boolean; failure?:string};
    readonly tree?: TreeState;
    /** The project of this window that the person works in. Without one it is the window's first project. */
    readonly project?: string;
    readonly reviewProjects?: readonly ReviewProject[];
    readonly titleReads?: readonly EvidenceObservation[];
    readonly outlineEntries?: readonly { title: string; file: string; location: string; index: string }[];
    readonly outlineNotes?: readonly string[];
    readonly searchLimitNote?: string;
    /** Why local scoring was withheld from a stored-default read whose results are still shown. */
    readonly scoringWithheld?: string;
    /** The ordinary results came from a catalog revision or stored default other than the one resolved for the request. */
    readonly resultStale?: boolean;
    readonly generation: number;
    readonly query: string;
    readonly busy: boolean;
    readonly initialized: boolean;
    readonly scoring?: import('../generated/i3').WorkbenchScoringStatus;
    readonly codeScoring?: import('../generated/i3').WorkbenchSearchScoring;
    /** The row of each scored result. A result without a row of its own is null. */
    readonly scoredCodeIds?: readonly (string | null)[];
    readonly exportReady?: boolean;
    readonly error?: string;
    readonly asked?: SearchAsk;
    /** Why the search failed, apart from anything else that went wrong. */
    readonly failure?: { readonly code?: string; readonly message?: string; readonly transport?: boolean };
    readonly rest?: 'more' | 'cut';
    /** Why a list without a next page ends early. */
    readonly cut?: readonly string[];
    readonly loadingMore?: boolean;
    readonly moreError?: string;
    /** How many of the results the local model could order. Later pages come after them. */
    readonly scoredCount?: number;
    readonly rows?: Readonly<Record<string, ResultRowState>>;
    /** Results whose folder is not open in this window. */
    readonly elsewhere?: readonly string[];
    /** What could not be added, said after its result was gone. */
    readonly notices?: readonly string[];
    readonly recordScopeGeneration?: number;
    readonly recordTransferNotice?: string;
    readonly recordImportRecovery?: string;
    /** The source of a Context item that is being opened, or why it did not open. */
    readonly itemFile?: { readonly id: string; readonly busy?: boolean; readonly problem?: string; readonly technical?: string };
    /** Something other than a search or a turn that did not happen. */
    readonly problem?: string;
    readonly projects?: readonly WindowProject[];
    readonly step?: WindowStep;
    readonly collapsed?: boolean;
    /** The folders that no index covers were asked for. */
    readonly unindexed?: { readonly loading?: boolean; readonly error?: string };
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
        readonly busy: false | 'read' | 'continue' | 'check' | 'follow';
        readonly observations: readonly EvidenceObservation[];
        /** Its rows carry a handle instead of their place in the index. */
        readonly answer?: EvidenceAnswer;
        readonly failure?: EvidenceFailure;
        readonly rows?: Readonly<Record<string, ResultRowState>>;
        /** The folders of the last read, for a window whose folders are known only from its answers. */
        readonly folders?: readonly { readonly id: string; readonly name: string }[];
        /** The citations that are being checked. The result names them again. */
        readonly checking?: string;
        readonly batch?: EvidenceBatch;
        readonly checkProblem?: { readonly source: string; readonly message: string };
        readonly followups?: readonly { id: string; label: string }[];
        readonly omittedFollowups?: number;
    };
    readonly impact?: ImpactState;
    readonly sourceOpen?: { readonly citation: SearchLocation; readonly observation: EvidenceObservation; readonly dirty: boolean;
        readonly verification?: ReturnType<typeof import('../sourceVerification').nativeSavedSourceState> };
}
type ImpactAsked = { readonly task: ImpactTask; readonly index: string; readonly folder: string; readonly pasted: boolean };
export interface ImpactState {
    readonly busy?: 'read' | 'more';
    /** The last read that was asked for. `shown` is the one that `view` answers. */
    readonly asked: ImpactAsked;
    /** With `paste`, Git could not be read and the person can paste the changes. With `settings`, an agent tool is off. */
    readonly failure?: { readonly message: string; readonly reason?: string; readonly paste?: boolean; readonly settings?: boolean };
    /** Its rows carry a handle instead of their place in the index. */
    readonly view?: ImpactView;
    readonly shown?: ImpactAsked;
    readonly more?: boolean;
    readonly settings?: boolean;
    /** Whether the last page fits an evidence item, and what came of adding it. */
    readonly attach?: { readonly ready: boolean; readonly message?: string };
    readonly rows?: Readonly<Record<string, ResultRowState>>;
}
export type ImpactMessage =
    | { readonly type: 'impact.read'; readonly task: ImpactTask; readonly index: string; readonly input?: { readonly format: 'paths' | 'diff'; readonly text: string } }
    | { readonly type: 'impact.next' } | { readonly type: 'impact.attach' } | { readonly type: 'impact.export' } | { readonly type: 'impact.open' };
export type EvidenceMessage =
    | { readonly type: 'evidence.read'; readonly input: EvidenceRequest }
    | { readonly type: 'evidence.check'; readonly source: string; readonly indexId?: string }
    | { readonly type: 'evidence.follow'; readonly id: string }
    | { readonly type: 'evidence.next' }
    | { readonly type: 'evidence.export'; readonly target: 'evidence' | 'source'; /** The result whose passage is exported. */ readonly id?: string };
import { parseRecordAction, parseRecordRead, type RecordActionMessage, type RecordReadMessage, type RoleReview } from '../workbenchRecordIntents';

export type WebviewMessage =
    | ReviewMessage | ReviewListMessage | RecordReadMessage | RecordActionMessage
    | { type: 'review.work-state'; project: string; dirty: boolean }
    | EvidenceMessage
    | { readonly type: 'management.open'; readonly screen: ManagementDestination }
    | { readonly type: 'tree.manage'; readonly id: string; readonly screen: 'indexes' | 'jobs' }
    | { readonly type: 'index.setup'; readonly indexId: string }
    | { readonly type: 'tree.refresh' | 'tree.overview' }
    | { readonly type: 'tree.status'; readonly id: string }
    | { readonly type: 'tree.expand'; readonly id: string; readonly more: boolean }
    | { readonly type: 'tree.search'; readonly id: string; readonly query: string }
    | { readonly type: 'turn.activity' }
    | ImpactMessage
    | { readonly type: 'ready' }
    | { readonly type: 'help' }
    | { readonly type: 'export' }
    | { readonly type: 'search'; readonly query: string; readonly kind?: EditorSearchKind; readonly scope?: string }
    | { readonly type: 'search.more' | 'search.clear' | 'folders.find' | 'folders.close' | 'setup.next' | 'setup.folders' }
    | { readonly type: 'row.open' | 'row.newer' | 'row.close'; readonly id: string }
    | { readonly type: 'row.dismiss'; readonly id: string; readonly action: 'open' | 'add' | 'file' }
    | { readonly type: 'project'; readonly id: string }
    | { readonly type: 'notice.close'; readonly text: string }
    | { readonly type: 'collapse'; readonly collapsed: boolean }
    | { readonly type: 'scoring.settings' }
    | { readonly type: 'open'; readonly id: string; readonly target?: 'source' }
    | { readonly type: 'context' | 'pin'; readonly id: string; /** What the person pressed: add or remove. Without it the item changes over. */ readonly on?: boolean }
    | { readonly type: 'index'; readonly root: string }
    | { readonly type: 'composer.prompt'; readonly text: string }
    | { readonly type: 'composer.skill'; readonly name: string; readonly text: string }
    | { readonly type: 'composer.context'; readonly enabled: boolean }
    | { readonly type: 'composer.instructions'; readonly base: boolean; readonly activity: string }
    | { readonly type: 'composer.folder'; readonly path: string }
    | { readonly type: 'composer.left' }
    /** The person went to another page, so a file that is still checked no longer takes the editor. */
    | { readonly type: 'page.left' }
    | { readonly type: 'composer.helpChat'; readonly enabled: boolean }
    | { readonly type: 'composer.budget'; readonly bytes: number }
    | { readonly type: 'composer.client'; readonly id: string }
    | { readonly type: 'composer.ask'; readonly enabled: boolean }
    | { readonly type: 'composer.level'; readonly level: PermissionLevel | 'read_only' }
    | { readonly type: 'composer.saveLevel' | 'composer.clearLevel' | 'composer.acknowledge' | 'composer.revoke' | 'composer.permissions' }
    | { readonly type: 'composer.answer'; readonly permissionId: string; readonly choiceId: string }
    | { readonly type: 'composer.history'; readonly index: number; readonly kept: boolean }
    | { readonly type: 'composer.item'; readonly id: string; readonly action: 'remove' | 'restore' | 'original' | 'trim' | 'edit' | 'pin'; readonly text?: string; readonly start?: number; readonly end?: number;
        /** What the person pressed: Pin or Unpin. Without it the item changes over. */ readonly on?: boolean }
    | { readonly type: 'composer.open'; readonly id: string }
    | { readonly type: 'composer.forget' }
    | { readonly type: 'composer.check' }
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
const searchKinds: readonly EditorSearchKind[] = ['passages', 'code', 'documents'];
const resultId = (value: unknown): value is string => typeof value === 'string' && /^[A-Za-z0-9_-]{1,96}$/.test(value);
const destinations = ['open', 'indexes', 'agents', 'service', 'jobs', 'workspace', 'help', 'scoring', 'records', 'impact'] as const;
type ManagementDestination = typeof destinations[number];
export function parseWebviewMessage(value: unknown): WebviewMessage | undefined {
    if (!value || typeof value !== 'object' || Array.isArray(value)) return undefined;
    const row = value as Record<string, unknown>, keys = Object.keys(row);
    switch (row.type) {
        case 'records.read': return parseRecordRead(row);
        case 'records.copy': case 'records.preview': case 'records.save': case 'records.recipes':
        case 'records.cancel-transfer': case 'records.dismiss-transfer':
        case 'records.import.preview': case 'records.import.apply': case 'records.import.check': case 'records.import.cancel':
            return parseRecordAction(row);
        case 'review.work-state':
            if (keys.length === 3 && typeof row.project === 'string' && /^prj_[a-f0-9]{32}$/.test(row.project) &&
                typeof row.dirty === 'boolean') return { type: row.type, project: row.project, dirty: row.dirty };
            return;
        case 'review.call': return parseReviewMessage(row);
        case 'review.list': return parseReviewListMessage(row);
        case 'management.open':
            return keys.length === 2 && destinations.includes(row.screen as ManagementDestination)
                ? { type: row.type, screen: row.screen as ManagementDestination } : undefined;
        case 'tree.status':
            return keys.length===2 && typeof row.id==='string' && /^[a-f0-9]{32}$/.test(row.id) ? {type:row.type,id:row.id} : undefined;
        case 'tree.manage':
            return keys.length===3 && typeof row.id==='string' && /^[a-f0-9]{32}$/.test(row.id) && (row.screen==='indexes'||row.screen==='jobs')
                ? {type:row.type,id:row.id,screen:row.screen} : undefined;
        case 'index.setup':
            return keys.length===2 && typeof row.indexId==='string' && /^idx_[a-f0-9]{32}$/.test(row.indexId)
                ? {type:row.type,indexId:row.indexId} : undefined;
        case 'turn.activity': case 'tree.overview': case 'tree.refresh': return keys.length === 1 ? { type: row.type } : undefined;
        case 'tree.expand': case 'tree.search': {
            if (keys.length !== 3 || typeof row.id !== 'string' || !/^[a-f0-9]{32}$/.test(row.id)) return undefined;
            if (row.type === 'tree.expand') return typeof row.more === 'boolean' ? { type: row.type, id: row.id, more: row.more } : undefined;
            const query = searchQuery(row.query);
            return query ? { type: row.type, id: row.id, query } : undefined;
        }
        case 'scoring.settings': return keys.length === 1 ? { type: row.type } : undefined;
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
        case 'evidence.follow':
            return keys.length === 2 && typeof row.id === 'string' && /^[a-f0-9]{32}$/.test(row.id) ? { type: row.type, id: row.id } : undefined;
        case 'impact.read': {
            const { task, index, input } = row, pasted = input as { format?: unknown; text?: unknown } | undefined;
            if (task !== 'changes' && task !== 'impact' && task !== 'tests' || typeof index !== 'string' || !/^idx_[a-f0-9]{32}$/.test(index)) return undefined;
            if (pasted === undefined) return keys.length === 3 ? { type: row.type, task, index } : undefined;
            const { format, text } = pasted ?? {};
            return keys.length === 4 && (format === 'paths' || format === 'diff') && typeof text === 'string' && !!text.trim() && utf8(text) <= 48 * 1024
                ? { type: row.type, task, index, input: { format, text } } : undefined;
        }
        case 'impact.open': case 'impact.next': case 'impact.attach': case 'impact.export':
        case 'evidence.next':
            return keys.length === 1 ? { type: row.type } : undefined;
        case 'evidence.export':
            if (row.target === 'source' && keys.length === 3 && resultId(row.id)) return { type: row.type, target: row.target, id: row.id };
            return keys.length === 2 && (row.target === 'evidence' || row.target === 'source') ? { type: row.type, target: row.target } : undefined;
        case 'search': {
            const query = searchQuery(row.query);
            if (!query) return undefined;
            if (keys.length === 2) return {type:'search', query};
            const kind = searchKinds.find(id => id === row.kind);
            if (!kind || keys.length !== (row.scope === undefined ? 3 : 4)) return undefined;
            if (row.scope === undefined) return {type:'search', query, kind};
            return typeof row.scope === 'string' && /^idx_[a-f0-9]{32}$/.test(row.scope) ? {type:'search', query, kind, scope:row.scope} : undefined;
        }
        case 'search.more': case 'search.clear': case 'folders.find': case 'folders.close': case 'setup.next': case 'setup.folders': case 'composer.left': case 'page.left':
            return keys.length === 1 ? { type: row.type } : undefined;
        case 'row.open': case 'row.newer': case 'row.close':
            return keys.length === 2 && resultId(row.id) ? { type: row.type, id: row.id } : undefined;
        case 'row.dismiss':
            return keys.length === 3 && resultId(row.id) && (row.action === 'open' || row.action === 'add' || row.action === 'file')
                ? { type: row.type, id: row.id, action: row.action } : undefined;
        case 'project':
            return keys.length === 2 && typeof row.id === 'string' && /^prj_[a-f0-9]{32}$/.test(row.id) ? { type: row.type, id: row.id } : undefined;
        case 'notice.close':
            return keys.length === 2 && typeof row.text === 'string' && row.text.length <= 8192 ? { type: row.type, text: row.text } : undefined;
        case 'collapse': return keys.length === 2 && typeof row.collapsed === 'boolean' ? { type: row.type, collapsed: row.collapsed } : undefined;
        case 'composer.folder':
            return keys.length === 2 && typeof row.path === 'string' && row.path.length > 0 && row.path.length <= 4096 && !/[\u0000-\u001f\u007f]/.test(row.path)
                ? { type: row.type, path: row.path } : undefined;
        case 'composer.instructions':
            return keys.length === 3 && typeof row.base === 'boolean' && typeof row.activity === 'string' && row.activity.length <= 128
                ? { type: row.type, base: row.base, activity: row.activity } : undefined;
        case 'open':
            if (row.target === 'source' && keys.length === 3 && typeof row.id === 'string' && /^[A-Za-z0-9_-]{1,96}$/.test(row.id))
                return {type:'open', id:row.id, target:'source'};
            return typeof row.id === 'string' && /^[A-Za-z0-9_-]{1,96}$/.test(row.id) && keys.length === 2 ? {type:'open', id:row.id} : undefined;
        case 'context': case 'pin':
            if (!resultId(row.id)) return undefined;
            if (keys.length === 3 && typeof row.on === 'boolean') return { type: row.type, id: row.id, on: row.on };
            return keys.length === 2 ? { type: row.type, id: row.id } : undefined;
        case 'index': return typeof row.root === 'string' && row.root.length > 0 && row.root.length <= 4096
            && !/[\u0000-\u001f\u007f]/.test(row.root) && keys.length === 2 ? { type: 'index', root: row.root } : undefined;
        case 'composer.prompt': return typeof row.text === 'string' && utf8(row.text) <= MAX_DRAFT_BYTES && keys.length === 2 ? { type: row.type, text: row.text } : undefined;
        case 'composer.skill': return typeof row.name === 'string' && typeof row.text === 'string' && utf8(row.name) <= 128 && utf8(row.text) <= 4096 && keys.length === 3 ? { type: row.type, name: row.name, text: row.text } : undefined;
        case 'composer.context': case 'composer.ask': case 'composer.helpChat': return typeof row.enabled === 'boolean' && keys.length === 2 ? { type: row.type, enabled: row.enabled } as WebviewMessage : undefined;
        case 'composer.budget': return Number.isSafeInteger(row.bytes) && Number(row.bytes) >= 4096 && Number(row.bytes) <= 32768 && keys.length === 2 ? { type: row.type, bytes: Number(row.bytes) } : undefined;
        case 'composer.level': return keys.length === 2 && (row.level === 'read_only' || row.level === 'full_access' || row.level === 'automatic' || row.level === 'ask_before_editing') ? { type: row.type, level: row.level } : undefined;
        case 'composer.answer': return keys.length === 3 && typeof row.permissionId === 'string' && /^[0-9a-f]{32}$/.test(row.permissionId)
            && (row.choiceId === 'allow' || row.choiceId === 'deny') ? { type: row.type, permissionId: row.permissionId, choiceId: row.choiceId } : undefined;
        case 'composer.saveLevel': case 'composer.clearLevel': case 'composer.acknowledge': case 'composer.revoke': case 'composer.permissions':
            return keys.length === 1 ? { type: row.type } : undefined;
        case 'composer.client': return typeof row.id === 'string' && row.id.length <= 128 && keys.length === 2 ? { type: row.type, id: row.id } : undefined;
        case 'composer.history': return Number.isSafeInteger(row.index) && Number(row.index) >= 0 && typeof row.kept === 'boolean' && keys.length === 3 ? { type: row.type, index: Number(row.index), kept: row.kept } : undefined;
        case 'composer.item': {
            if (typeof row.id !== 'string' || !/^[A-Za-z0-9_-]{1,96}$/.test(row.id) || !['remove', 'restore', 'original', 'trim', 'edit', 'pin'].includes(String(row.action))) return undefined;
            const allowed = row.action==='trim' ? ['type','id','action','start','end'] : row.action==='edit' ? ['type','id','action','text'] : row.action==='pin' ? ['type','id','action','on'] : ['type','id','action'];
            if (keys.some(key=>!allowed.includes(key))) return undefined;
            if (row.text !== undefined && (typeof row.text !== 'string' || utf8(row.text) > 65536) || row.on !== undefined && typeof row.on !== 'boolean') return undefined;
            if (row.start !== undefined && (!Number.isSafeInteger(row.start) || Number(row.start) < 0) || row.end !== undefined && (!Number.isSafeInteger(row.end) || Number(row.end) < 0)) return undefined;
            return { type: row.type, id: row.id, action: row.action, ...(typeof row.text === 'string' ? { text: row.text } : {}), ...(typeof row.on === 'boolean' ? { on: row.on } : {}), ...(row.start !== undefined ? { start: Number(row.start) } : {}), ...(row.end !== undefined ? { end: Number(row.end) } : {}) } as WebviewMessage;
        }
        case 'composer.open':
            return keys.length === 2 && resultId(row.id) ? { type: row.type, id: row.id } : undefined;
        case 'composer.forget': case 'composer.check': case 'composer.manageProfiles': case 'composer.clients': case 'composer.preview': case 'composer.propose': case 'composer.useDraft': case 'composer.send': case 'composer.stop':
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
