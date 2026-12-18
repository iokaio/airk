// SPDX-License-Identifier: Apache-2.0

import * as path from 'node:path';
import { createHash, randomBytes } from 'node:crypto';
import * as vscode from 'vscode';
import { bindAppearance, currentAppearance } from '../appearance';
import { ProjectDispositionRefused, type AirkctlSession } from '../airkctl/session';
import type { WorkbenchExportPage } from '../generated/i3';
import type { PermissionLevel, PermissionReview } from '../generated/i2';
import { WorkbenchOwnerClient, WorkbenchOwnerError, WorkbenchRequestTooLargeError, WorkbenchSendUnconfirmedError, WorkbenchSnapshotWarningError } from '../airkctl/workbenchOwner';
import { canonical } from '../evidenceRows';
import { AirkctlToolSession } from '../airkctl/tools';
import { citationRead, defaultCodeSearch, type EvidenceObservation, type EvidenceRequest } from './evidenceReads';
import { readEditorEvidence, WindowProjectTree, WorkbenchEvidenceController } from './evidencePanel';
import { IMPACT_COMMAND } from '../management/impact/impact';
import { WorkbenchImpactController } from '../workbenchImpact';
import type { AirkctlExplorerHost } from '../airkctl/features/explorerHost';
import { CONTEXT_FULL, contextScopeNotice, currentVersion, currentVersionNote, draftItems, EMPTY_PAGES, joinTrailPages, pageLimits, PASSAGE_OUT_OF_DATE, PASSAGE_UNCONFIRMED, projectEditorDocuments, projectEditorPassages, searchMemberPacket, turnActivityPage, turnSettled, VERSION_SUPERSEDED, workerStartRefusal, type PassageIndex, workbenchName } from './searchProjection';
import type { OpenDefaultSelection } from '../explorerContracts';
import { bindOpenScoring, combinedRows, openRevisionChanged, openScoringWithheld, originArgs, scoredSearch, scoringStatusLines, SEARCH_SCORING_META, windowSearchScope } from '../explorerSearch';
import { displayPath } from '../explorerSource';
import { nativeSavedSourceState, readResultBody } from '../sourceVerification';
import { confirmedNativeMetadata } from '../nativeMetadata';
import {
    composerEditMode, draftFor, editItem, forgetItems, includedContextItems, nativePreview, previewBytes,
    receiptAttachmentBytes, initialState, projectScoredCode, projectSearch, withQuery, type WorkbenchNativePort,
} from './model';
import { indexedRelativePath, parseWebviewMessage, type ComposerState, type ContextDraft, type EditorSearchKind, type IndexedRoot, type MissingRoot, type ResultRowState, type RowProblem, type SearchAsk, type SearchLocation, type SearchState, type WebviewMessage, type WindowStep } from './contracts';

import { evidencePayload } from './evidenceReads';
import { retiredReviewWrite, ScopedReviewOperations } from './reviewOperations';
import { readProjectRecords, RecordImports, RecordTransfers } from '../workbenchRecordOperations';
import { nativeExportDocument } from './export';
import type { Airkctl } from '../airkctl';
import { savedDecisions } from '../workbenchSavedDecisions';
import type { ReviewListMessage, ReviewListResult, ReviewProject } from './reviewIntents';
import { freshNonce, workbenchHtml } from './webview';
import { searchScoringSummary } from '../scoringPresentation';
import { contextMarks, failureOf, itemOf, linesOf, messageOf, passageOf, readFailure, withPage } from '../workbenchSearchRows';
import { activityInstructions, visibleInstruction } from './releaseInstructions';

const MAX_SELECTION = 32, KEPT_HISTORY = 32, TRAIL_PAGES = 10;
/** Opening a passage reads more of it than adding it keeps. */
const OPEN_BYTES = 32768;
const FOLDERS_CHANGED = 'The folders of this window changed.';
const PREVIEWED_AGAIN = 'Nothing was sent. The list of projects in AIRK changed after the preview, and the folders of this window are the same. Check the new preview, then press Send.';
/** A local answer comes sooner than this. After it, the read itself says what is wrong. */
const FOLLOW_WAIT_MS = 300;
/** The presses that read or write under the folders of this window. A search and a preview show first that they began. */
const FOLLOWED: ReadonlySet<string> = new Set(['search.more', 'row.open', 'row.newer', 'open', 'context', 'pin', 'composer.open', 'composer.send',
    'tree.overview', 'tree.refresh', 'tree.status', 'tree.expand', 'tree.manage', 'index.setup', 'turn.activity', 'review.call', 'review.list',
    'evidence.read', 'evidence.check', 'evidence.follow', 'evidence.next', 'impact.read', 'impact.next', 'impact.attach',
    'records.read', 'records.preview', 'records.save', 'records.import.preview', 'records.import.apply', 'records.import.check']);
/** The presses that read the contents of folders and need no row or reply of an earlier read. None of them reads folders that the person was not told of. */
const READS_FOLDERS: ReadonlySet<string> = new Set(['search', 'evidence.read', 'evidence.check', 'impact.read']);
const LEFT_EARLY = 'You left the page before the preview was ready. Preview this turn again.';
const FILE_LEFT = 'You left the page before the file was ready. Open it again.';
const STOPPED_EARLY = 'Stopped before the message was sent. Preview it again to send it.';
const ITEMS_UNCONFIRMED = 'AIRK could not confirm that this window can still read the selected evidence. Try Preview again.';
const IMPORT_SCOPE_CHANGED = 'Check Records in the original folder before importing that file again.';
/** Whether this person keeps the agent conversation collapsed, as the browser keeps it in its own storage. */
const CONVERSATION_COLLAPSED = 'airk.workbench.conversationCollapsed';
const TURN_LOST = 'AIRK lost contact with this turn. The agent may still have run. Check Activity before you send the message again.';
const SEND_UNCONFIRMED = 'Send is unconfirmed. AIRK is checking the turn.';
const READ_AGAIN = 'AIRK could not read this turn. It tries again.';
const STOP_REFUSED = 'The turn was not stopped. Press Stop again.', STOP_UNCONFIRMED = 'Stop could not be confirmed. Press Stop again.';
const ANSWER_ARRIVED = 'AIRK received your permission answer.', ANSWER_LOST = 'Your answer did not reach the agent. Choose again.';
const ANSWER_UNCONFIRMED = 'Your answer could not be confirmed. AIRK is checking the turn. You can stop it meanwhile.';
/** These matter only while the turn goes on. */
const TURN_PROBLEMS = [STOP_REFUSED, STOP_UNCONFIRMED, ANSWER_LOST, ANSWER_UNCONFIRMED];
/** Refusals that AIRK gives before it saves anything. After any other failure the change may have been saved. */
const UNCHANGED = ['workbench_permission_review_expired', 'settings_revision_changed'];
const codeOf = (error: unknown): string | undefined => {
    const code = record(error).code;
    return typeof code === 'string' ? code : undefined;
};
/** The turn goes on, or nobody can say that it ended. */
const turnRunning = ({ turn, unconfirmed, lost }: ComposerState): boolean => !lost && (!!unconfirmed
    || !!turn && (turn.agent_failure ? !turnSettled(turn) : turn.phase !== 'terminal' || turn.stop_status === 'stopping'));
const instructionOf = (base: boolean, activity: string): Pick<ComposerState, 'includeBase' | 'activity' | 'helpChat' | 'skillName' | 'skillText'> => {
    const helpChat = activity === 'Help chat';
    const skill = helpChat ? null : visibleInstruction(base, activityInstructions.find(row => row.name === activity));
    return { includeBase: base, activity, helpChat, skillName: skill?.name ?? '', skillText: skill?.text ?? '' };
};
type ConversationPermission = { agent: PermissionReview['policy']['agent']; saved: PermissionLevel | null; level: PermissionLevel; effective: PermissionLevel | null };
function conversationPermission(review?: PermissionReview): ConversationPermission | undefined {
    return review?.requested.source === 'draft'
        ? { agent: review.policy.agent, saved: review.policy.saved_level ?? null, level: review.requested.level, effective: review.effective ?? null } : undefined;
}
const blankState = (): SearchState => {
    const state = initialState();
    return { ...state, composer: { ...state.composer, ...instructionOf(true, '') } };
};
/** Everything that belongs to one search and to nothing else. */
const NO_RESULTS = {
    results: [], coverage: [], partial: false, initialized: false, error: undefined, failure: undefined, rest: undefined, cut: undefined, loadingMore: undefined,
    moreError: undefined, scoredCount: undefined, rows: undefined, scoring: undefined, codeScoring: undefined, scoredCodeIds: undefined,
    searchRead: undefined, titleReads: undefined, outlineEntries: undefined, outlineNotes: undefined, searchLimitNote: undefined,
    scoringWithheld: undefined, resultStale: undefined,
} satisfies Partial<SearchState>;
type AskedScope = { readonly project_ids: readonly string[]; readonly index_ids?: readonly string[]; readonly member_availability: 'report' };
interface SearchPages {
    readonly tool: 'airk_find_code' | 'airk_search' | 'airk_document_facts';
    readonly arguments: Record<string, unknown>;
    readonly scope: AskedScope;
    readonly cursor: string;
    read(payload: Record<string, unknown>, transport: AirkctlToolSession): Promise<Pick<SearchState, 'results' | 'coverage' | 'partial'>>;
}
const openCombinedScope = { project_ids: [], member_availability: 'report' } as const;
const inside = (child: string, parent: string): boolean => {
    const relative = path.relative(displayPath(parent), displayPath(child));
    return relative === '' || !relative.startsWith(`..${path.sep}`) && relative !== '..' && !path.isAbsolute(relative);
};
const record = (value: unknown): Record<string, unknown> => value && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : {};
const toolBody = (value: unknown): Record<string, unknown> => {
    const envelope = record(value), content = Array.isArray(envelope.content) ? envelope.content : [];
    const text = content.map(record).find(part => part.type === 'text')?.text;
    if (envelope.isError === true) {
        const error = record(readResultBody(envelope).error), refusal = workerStartRefusal(error);
        throw new Error(refusal ?? (typeof error.message === 'string' ? error.message : typeof text === 'string' ? text.slice(0, 4096) : 'AIRK refused the search. Try again.'), { cause: error });
    }
    if (typeof text !== 'string') {
        const error = record(readResultBody(envelope).error ?? envelope.error);
        throw new Error(typeof error.message === 'string' ? error.message : 'AIRK gave no complete answer. Try again.', { cause: error });
    }
    try { return record(JSON.parse(text)); } catch { throw new Error('AIRK gave an answer that this window cannot read. Try again.'); }
};

/** The prepared message is not the one that the person saw. */
const PREVIEW_DIFFERS = 'The prepared message differs from what you reviewed. Preview this turn again before you send it.';

/** Why the only folder of a read did not answer. */
const memberRefusal = ({ response }: EvidenceObservation): Record<string, unknown> | undefined => {
    const { members } = toolBody(response), member = record(Array.isArray(members) ? members[0] : undefined);
    return member.is_error === true || member.outcome === 'failed' ? record(searchMemberPacket(member).error) : undefined;
};

class SourceListError extends Error {}
class PassageReadError extends Error {
    constructor(readonly observation: EvidenceObservation, readonly refusal: unknown) { super(messageOf(refusal)); }
}
/** The index has published again, and its file changed since or cannot be compared. `newer` is the same lines in the current version. */
class SupersededRead extends PassageReadError {
    constructor(observation: EvidenceObservation, readonly newer: SearchLocation) { super(observation, new Error(VERSION_SUPERSEDED)); }
}
const rowProblem = (error: unknown, action = 'reading this passage'): RowProblem => error instanceof SupersededRead
    ? { message: VERSION_SUPERSEDED, newer: true, observation: error.observation } : error instanceof PassageReadError
    ? { ...readFailure(error.refusal, action), observation: error.observation } : readFailure(error, action);
const refusedRead = (error: unknown): Error =>
    new Error(workerStartRefusal(error) ?? String(record(error).message ?? 'AIRK refused the search. Try again.'), { cause: error });
/** A held item as the place that it was added from. */
const itemLocation = (item: ContextDraft, generation: number): SearchLocation => {
    const { origin, file, lines } = item;
    if ('screen_context' in origin || !file || !lines) throw new Error('This item has no file to open.');
    return { id: item.id, generation, indexId: origin.index_id, indexName: file.folder, root: file.root, relative: file.relative, startLine: lines.first, endLine: lines.last,
        name: item.label, role: '', text: item.originalText, sourceState: 'indexed_only', coverage: 'complete', truncated: item.truncated, origin,
        ...(item.sourceHash ? { contentHash: item.sourceHash } : {}) };
};
const notAdded = (row: SearchLocation, reason: string): string => 'Not added to context: ' + row.relative + ', ' + linesOf(row) + '. ' + reason;

/**
 * What the page may have of the evidence. Until AIRK confirms its folder, an excerpt stays here, with what the person
 * made of it. So does the evidence of a turn that was sent from earlier folders. Text from a screen belongs to the
 * folders of that moment, so it needs no check while they last, and stays here while there are none.
 */
function confirmedText(composer: ComposerState): ComposerState {
    const { itemsCheck, items, earlierScope, submission } = composer, request = submission?.preview.request;
    return { ...composer,
        ...(itemsCheck ? { items: items.map(item => 'screen_context' in item.origin && itemsCheck !== 'no_folders' ? item
            : { ...item, text: '', originalText: '', withheld: true }) } : {}),
        ...(earlierScope && submission && request ? { submission: { ...submission, preview: { ...submission.preview, request: { ...request, attachment_utf8: '' } } } } : {}) };
}

export interface WorkbenchSearchDependencies {
    readonly session: AirkctlSession;
    readonly recordOwner?: Pick<Airkctl, 'oneShot' | 'oneShotJson'>;
    readonly recipes?: (current: () => boolean, members: ReviewProject['members'],
        transfer?: { index: string; request: import('../workbenchRecipes').RecipeImportRequest }) => Promise<unknown>;
    readonly host: AirkctlExplorerHost;
    readonly output: Pick<vscode.OutputChannel, 'appendLine'>;
    readonly focusIndex?: (screen:'indexes'|'jobs',target:import('../management/contracts').IndexFocus)=>Promise<void>;
    readonly openIndexing?: (root: string) => Thenable<unknown> | Promise<unknown>;
    /** What the window still needs, from the same reads as the Setup view. */
    readonly setup?: {
        step(): WindowStep | undefined;
        readonly changed: vscode.Event<unknown>;
        visible(visible: boolean): void;
        next(step: WindowStep['id']): Promise<void>;
    };
    readonly native?: WorkbenchNativePort;
    readonly exportEvidence?: (pages: WorkbenchExportPage[], current: () => boolean) => Promise<void>;
}

export class WorkbenchSearchPanel implements vscode.Disposable {
    private panel?: vscode.WebviewPanel;
    private state: SearchState = blankState();
    private readonly evidenceTools = new WorkbenchEvidenceController({
        readScope: () => this.deps.host.windowScope.retryScope(),
        scopeArguments: () => this.evidenceScope(),
        transport: () => this.evidenceTransport(),
        current: () => this.state.evidence,
        changed: evidence => {
            if (!evidence.rows) this.endRows(id => !this.state.results.some(row => row.id === id));
            this.state = { ...this.state, evidence }; this.send();
        },
        folders: selection => this.evidenceFolders(selection),
        root: origin => this.knownRoot(origin),
    });
    private readonly impactTools = new WorkbenchImpactController({
        grant: () => {
            const held = record(this.deps.host.windowScope.retryScope()), selection = this.deps.host.windowScope.managementSelection?.();
            return vscode.workspace.isTrusted && selection && typeof held.scope_identity === 'string'
                ? { namespace: selection.namespace, revision: selection.expected_catalog_revision, identity: held.scope_identity, projects: selection.project_ids, indexes: selection.index_ids } : undefined;
        },
        project: () => this.currentProject(),
        folders: () => this.evidenceFolders(),
        sources: async (transport, index, project, current) => {
            const found = await this.tree.passageIndexes(transport, [index], new Map([[index, new Set([project])]]), () => current() && !this.disposed);
            return 'indexes' in found ? found.indexes[0].sources.map(row => ({ id: String(row.source_root_id), path: displayPath(String(row.original_root)) })) : [];
        },
        transport: () => this.evidenceTransport(),
        scope: () => this.deps.host.windowScope,
        control: request => this.deps.session.control(request),
        attach: (identity, text, label) => this.addScreenEvidence({ operation: 'review_changes', read_scope_id: identity }, text, label),
        current: () => this.state.impact,
        changed: impact => {
            if (!impact.rows) this.endRows(id => !this.state.results.some(row => row.id === id) && !this.evidenceTools.location(id));
            this.state = { ...this.state, impact }; this.send();
        },
    });
    private readonly tree = new WindowProjectTree({
        scope: () => {
            const owner = this.deps.host.windowScope, selection = owner.managementSelection?.(), summary = owner.searchScopeSummary();
            if (!vscode.workspace.isTrusted || !selection || !summary.active || summary.outOfDate || !summary.scopeIdentity ||
                selection.expected_catalog_revision !== summary.catalogRevision) return undefined;
            return {scope_identity:summary.scopeIdentity,window_scope_selection:selection};
        },
        folders: () => this.deps.host.windowScope.foldersId?.(),
        sameFolders: identity => !!this.deps.host.windowScope.sameFolders?.(identity),
        names: () => this.deps.host.windowScope.searchScopeChoices(),
        projectName: id => this.deps.host.windowScope.projectDisplayName(id),
        transport: selection => new AirkctlToolSession(this.deps.session,{window:true,requireWindowScope:selection},{
            windowReadScope:()=>this.deps.host.windowScope.retryScope(), windowReadFailed:code=>this.deps.host.windowScope.refused(code),
        }),
        changed: () => this.send(),
    });
    private readonly transfers = new RecordTransfers();
    private readonly imports = new RecordImports();
    private recordPageEpoch = 0;
    private recordScopeGeneration = 0;
    private reviewWorkProject?: string;
    private readonly reviews = new ScopedReviewOperations({
        current: projectId => {
            if (this.disposed || !this.panel?.visible) return;
            const selection=this.deps.host.windowScope.managementSelection?.();
            const project=this.tree.reviewProjects().find(row=>row.id===projectId);
            if (!vscode.workspace.isTrusted || !this.deps.host.trusted() || !selection || !project) return;
            return {selection,project,items:this.state.composer.items,unconfirmed:this.scope!==this.currentScope()||!!this.state.composer.itemsCheck};
        },
        confirm: async (title,detail) => await vscode.window.showWarningMessage(title,{modal:true,detail},'Confirm save')==='Confirm save',
        call: (project,request) => this.deps.session.projectDisposition(project,request),
    });
    private disposed = false;
    private generation = 0;
    private navigationSequence = 0;
    private searchRequest = 0;
    private readonly reviewSnapshots = new Map<string, string>();
    private reviewSnapshotProvider?: vscode.Disposable;
    private activeTransport?: AirkctlToolSession;
    private readonly outlineTransports = new Set<AirkctlToolSession>();
    private scoringObservation = 0;
    private permissionTimer?: ReturnType<typeof setTimeout>;
    private pages?: SearchPages;
    private laterReads: NonNullable<SearchState['searchRead']>[] = [];
    /** The last press on one row for one action. A later press, or Close, makes an earlier reply worthless. */
    private readonly rowTickets = new Map<string, number>();
    private ticket = 0;
    private openingFile = 0;
    /** The file that is checked before it opens, and where to say that it did not. */
    private checkingFile?: { readonly request: number; /** Another search does not end it. */ readonly kept: boolean; refuse(problem: RowProblem): void };
    private itemsTicket = 0;
    /** The folders that the state on view belongs to, as the service names them. */
    private scope?: string;
    private itemsRead?: Promise<void>;
    /** The folders that the window had last, and what left the context when they changed. */
    private lastFolders?: string;
    private departed = { gone: { folders: 0, paths: 0, screens: 0 }, message: false, changes: '', said: '' };
    private folderTicket = 0;
    /** Passages that are read to be added. Another search does not end them. */
    private readonly adding = new Map<string, { pinned: boolean; readonly row: SearchLocation; readonly rows: Set<string> }>();
    private chosenFolder?: string;
    private clientTicket = 0;
    private permissionTicket = 0;
    private heldPermission?: ConversationPermission;
    private permissionChanges: string[] = [];
    private readonly unknownPermissions = new Map<string, number>();
    private turnTicket = 0;
    private turnFailures = 0;
    private endedTurn?: string;
    private activityAutoRead?: string;
    private readonly unsureAnswers = new Set<string>();
    private scopeBusy = false;
    private repeatable = false;
    private following?: Promise<boolean>;
    private scopeTried = false;

    private previewGeneration = 0;
    private feedbackGeneration = 0;
    private activityGeneration = 0;
    private native?: WorkbenchNativePort;
    private closingNative?: Promise<void>;
    private readonly listeners: vscode.Disposable[] = [];

    constructor(private readonly context: vscode.ExtensionContext, private readonly deps: WorkbenchSearchDependencies) {
        if (deps.native) this.native = deps.native;
        this.state = { ...this.state, collapsed: this.collapsedBefore() };
    }

    private collapsedBefore(): boolean { return this.context.globalState.get(CONVERSATION_COLLAPSED) === true; }

    isOpen(): boolean { return !!this.panel; }
    snapshot(): SearchState { return structuredClone(this.state); }

    async open(query?: string, source?: vscode.Uri): Promise<void> {
        if (this.disposed) throw new Error('AIRK Workbench is closed.');
        if (!this.panel) this.create();
        else this.panel.reveal(vscode.ViewColumn.Active, false);
        if (query) this.state = withQuery(this.state, query);
        this.send();
        void this.prepareWindow();
        if (query) await this.search(query, source);
    }

    async openDestination(destination: NonNullable<SearchState['navigation']>['destination'],
        review?: NonNullable<SearchState['navigation']>['review']): Promise<void> {
        if (this.disposed) throw new Error('AIRK Workbench is closed.');
        this.state = { ...this.state, navigation: { destination, sequence: ++this.navigationSequence, review } };
        await this.open();
    }

    projectChangeWouldLeaveWork(id: string): boolean {
        const c = this.state.composer;
        const project = this.currentProject();
        return !!this.panel && project !== id && (this.composerHasActiveTurn()
            || !!c.prompt.trim() || c.history.some(message => message.kept) || c.items.some(item => !item.removed)
            || c.preparing === true || !!c.preview
            || (!!project && this.reviewWorkProject === project) || this.reviews.hasPendingWrite()
            || this.imports.hasUnconfirmed() || this.transfers.hasUnconfirmed(project));
    }

    private composerHasActiveTurn(): boolean {
        const composer = this.state.composer;
        // A missing owner observation does not settle the attempt.
        return turnRunning({ ...composer, lost: false }) || composer.sending === true ||
            (composer.lost === true && !composer.turn && !!composer.submission);
    }

    async stopForProjectChange(): Promise<'settled' | 'lost' | 'unsettled'> {
        if (!this.composerHasActiveTurn()) return 'settled';
        const stop = await this.stopTurn();
        return !this.composerHasActiveTurn() ? 'settled' : stop === 'lost' ? 'lost' : 'unsettled';
    }

    discardProjectDraft(project = this.currentProject()): void {
        this.transfers.dismiss(project);
        this.reviewWorkProject = undefined;
        this.dropImport(this.imports.discard());
        this.cancelPreview();
        this.closeNative();
        this.state = { ...this.state, composer: this.composerForProjectChange(), turnActivity: undefined };
        this.send();
    }

    private composerForProjectChange(): ComposerState {
        const { selectedClient, askBeforeEditing, helpChat, readOnly, activity, includeBase, skillName, skillText,
            contextEnabled, attachmentBudgetBytes, permission } = this.state.composer;
        this.permissionTicket++;
        this.heldPermission ??= conversationPermission(permission);
        return { ...blankState().composer, selectedClient, askBeforeEditing, helpChat, readOnly, activity, includeBase,
            skillName, skillText, contextEnabled, attachmentBudgetBytes, permissionUnknown: !!this.heldPermission };
    }

    /** Opens the Workbench on a project that this window already searches. */
    async openProject(id: string, previousProject: string | undefined): Promise<boolean> {
        if (this.disposed || !vscode.workspace.isTrusted) return false;
        if (!this.deps.host.windowScope.managementSelection()?.project_ids.includes(id)) return false;
        this.chooseProject(id, previousProject);
        await this.open();
        return this.state.project === id;
    }

    /** A different project has its own conversation and activity. */
    private chooseProject(id: string, previousProject: string | undefined): void {
        if (previousProject === id) {
            this.state = { ...this.state, project: id };
            this.send();
            return;
        }
        this.searchRequest++;
        this.cancelRead();
        this.evidenceTools.cancel(); this.impactTools.cancel();
        this.cancelPreview();
        this.turnTicket++;
        this.clientTicket++;
        this.activityAutoRead = undefined;
        this.closeNative();
        const { query, feedback, navigation, collapsed, notices } = this.state;
        this.state = { ...blankState(), generation: ++this.generation, project: id, query, feedback, navigation, collapsed, notices,
            composer: this.composerForProjectChange() };
        this.send();
    }

    async addScreenEvidence(origin: import('../generated/i2').ScreenContextOrigin, text: string, label: string): Promise<void> {
        const current = () => vscode.workspace.isTrusted
            && (record(this.deps.host.windowScope.retryScope()).scope_identity === origin.read_scope_id || !!this.deps.host.windowScope.sameFolders?.(origin.read_scope_id));
        if (!current()) throw new Error("The window's folders changed. Read this page again, then add its result.");
        if (Buffer.byteLength(text, 'utf8') > 65536) throw new Error('This result is larger than one context item may be. Narrow the read, then add it.');
        await this.open();
        if (!current()) throw new Error("The window's folders changed before the result was added. Read this page again, then add it.");
        const id = randomBytes(16).toString('hex');
        const item: ContextDraft = { id, nativeId: id, label, origin: { screen_context: origin }, lines: null,
            originalText: text, text, edit: 'original', removed: false, pinned: false, truncated: false,
            revision: origin.read_scope_id };
        const { items, outcome } = draftItems.add([...this.state.composer.items], item);
        if (outcome === 'full') throw new Error(CONTEXT_FULL);
        this.composer({ items });
    }

    async openFeedback(): Promise<void> {
        await this.open();
        const { open, form: currentForm, error: currentError } = this.state.feedback;
        if (open && (currentForm || !currentError)) return;
        const captured = ++this.feedbackGeneration;
        this.state = { ...this.state, feedback: { ...this.state.feedback, open: true, error: undefined } };
        this.send();
        if (this.state.feedback.form) return;
        try {
            const form = await this.feedbackNative('form').feedbackForm!();
            if (captured !== this.feedbackGeneration || this.disposed) return;
            if (form.destination !== 'github.com/iokaio/airk-feedback') throw new Error('This feedback form does not send to the AIRK issue tracker, so it stays closed.');
            this.state = { ...this.state, feedback: { ...this.state.feedback, form } };
            this.send();
        } catch (error) {
            if (captured !== this.feedbackGeneration || this.disposed) return;
            this.feedbackError(error);
        }
    }

    private create(): void {
        this.attach(vscode.window.createWebviewPanel(WORKBENCH_VIEW_TYPE, 'AIRK Workbench', vscode.ViewColumn.Active, {
            enableScripts: true, enableCommandUris: false, retainContextWhenHidden: true, localResourceRoots: [],
        }));
    }

    async restore(panel: vscode.WebviewPanel): Promise<void> {
        if (this.panel || this.disposed) { panel.dispose(); return; }
        panel.webview.options = { enableScripts: true, enableCommandUris: false, localResourceRoots: [] };
        // The editor owns tab restoration. No query, approval, draft or turn token is serialized.
        this.state = { ...this.state, notices: ['Workbench reloaded. A search or turn still running was interrupted. See Activity for recorded turns.'] };
        this.attach(panel);
        this.send();
        void this.prepareWindow();
    }

    async prepareForReload(): Promise<void> {
        this.cancelRead();
        await this.closeNative();
    }

    private attach(panel: vscode.WebviewPanel): void {
        panel.iconPath = vscode.Uri.joinPath(this.context.extensionUri, 'images', 'airk.svg');
        panel.webview.html = workbenchHtml(freshNonce(), currentAppearance());
        this.panel = panel;
        this.scope = this.currentScope();
        this.deps.host.windowScope.noteFolders?.();
        this.lastFolders = this.foldersOf();
        const scopeListener = this.deps.host.windowScope.onDidChange?.(() => { this.followScope(); });
        if (scopeListener) this.listeners.push(scopeListener);
        const appearance = bindAppearance(panel.webview);
        const setup = this.deps.setup;
        if (setup) {
            setup.visible(true);
            this.listeners.push(setup.changed(() => { this.send(); void this.prepareWindow(); }));
        }
        this.listeners.push(appearance, panel.onDidChangeViewState(event => {
            setup?.visible(event.webviewPanel.visible);
            if (event.webviewPanel.visible) {
                appearance.refresh();
                this.send();
                void this.prepareWindow();
            }
        }), panel.webview.onDidReceiveMessage(raw => { if (appearance.receive(raw)) return; const message = parseWebviewMessage(raw); if (!message) { this.unreadable(panel, raw); return; } void this.receive(message).catch(error => this.refused(message, error)); }),
            panel.onDidDispose(() => {
                if (this.panel === panel) {
                    this.tree.clear(); this.reviews.clear(); this.panel = undefined; this.generation++; this.feedbackGeneration++; this.cancelRead(); this.evidenceTools.cancel(); this.impactTools.cancel(); this.closeNative();
                    this.deps.setup?.visible(false); this.adding.clear(); this.unknownPermissions.clear(); this.heldPermission = undefined;
                    this.activityAutoRead = undefined; this.turnTicket++; this.clientTicket++; this.permissionTicket++; this.itemsTicket++;
                    this.state = { ...blankState(), generation: this.generation, query: this.state.query, collapsed: this.collapsedBefore() };
                    for (const listener of this.listeners.splice(0)) listener.dispose();
                }
            }));
    }

    /** The folders that this window may read now. Without any, or in a workspace that is not trusted, nothing is read or shown. */
    private currentScope(): string | undefined {
        return vscode.workspace.isTrusted ? this.bound() : undefined;
    }
    /** The folders that a read is bound to. A change to another project gives them a new revision, and they stay the same folders. */
    private bound(): string | undefined {
        const owner = this.deps.host.windowScope, held = owner.retryScope();
        return held === undefined ? undefined : owner.foldersId?.() ? owner.identity() : JSON.stringify(held);
    }
    /**
     * Before AIRK reads again, the window takes the current revision of the catalog (decision 155). A service that does not
     * answer soon does not hold back the press: the read then says itself what it met. True when the window has other folders now.
     */
    private async followCatalog(): Promise<boolean> { return await this.foldersFound(this.checkCatalog()) === true; }
    private checkCatalog(): Promise<string | undefined> {
        return Promise.resolve(this.deps.host.windowScope.follow?.()).catch(() => undefined);
    }
    /** Undefined when the check did not answer soon. */
    private async foldersFound(check: Promise<string | undefined>): Promise<boolean | undefined> {
        let timer: ReturnType<typeof setTimeout> | undefined;
        const late = new Promise<'late'>(done => { timer = setTimeout(() => done('late'), FOLLOW_WAIT_MS); });
        const found = await Promise.race([check, late]);
        clearTimeout(timer);
        return found === 'late' ? undefined : found === 'changed' || found === 'gone';
    }
    /** A press that met other folders reads nothing in them. The page says so, and the person presses again. */
    private endPress(again: string): void {
        // The notice asks for another press only when it can name what changed.
        if (!this.departed.changes) this.state = { ...this.state, problem: FOLDERS_CHANGED + ' ' + again };
        this.send();
    }
    /** Screen items name the read scope that they came from. The same folders have a new one after another project changed. */
    private renewScreens(): void {
        const identity = record(this.deps.host.windowScope.retryScope()).scope_identity, { items } = this.state.composer;
        if (typeof identity !== 'string' || !items.some(({ origin }) => 'screen_context' in origin && origin.screen_context.read_scope_id !== identity)) return;
        this.state = { ...this.state, composer: { ...this.state.composer, items: items.map(item => 'screen_context' in item.origin
            ? { ...item, revision: identity, origin: { screen_context: { ...item.origin.screen_context, read_scope_id: identity } } } : item) } };
    }
    /** Every state that goes to the page passes here first, so none is sent under folders that the window no longer has. */
    private followScope(): boolean {
        const now = this.currentScope();
        if (now === this.scope) { if (now) { this.renewScreens(); this.deps.host.windowScope.noteFolders?.(); } return false; }
        this.scope = now;
        this.scopeChanged();
        return true;
    }
    /**
     * The folders of this window changed. The message, the agent and the evidence that can still be read stay. A turn
     * goes on, and is followed to its end without showing what it says about folders that this window left.
     */
    private scopeChanged(): void {
        this.recordScopeGeneration++;
        this.recordPageEpoch++;
        this.transfers.clear();
        const { query, project, collapsed, busy, composer, notices } = this.state, selection = this.scope ? this.deps.host.windowScope.managementSelection?.() : undefined;
        const running = this.composerHasActiveTurn(), searching = busy && !this.scopeBusy;
        this.tree.clear(); this.reviews.clear(); this.feedbackGeneration++; this.folderTicket++; this.clientTicket++; this.permissionTicket++;
        this.unknownPermissions.clear(); this.activityAutoRead = undefined;
        if (!running) { this.turnTicket++; this.closeNative(); }
        this.generation++; this.pages = undefined; this.rowTickets.clear(); this.newer.clear();
        this.cancelRead(); this.cancelPreview(); this.evidenceTools.cancel(); this.impactTools.cancel();
        // Without folders nothing is known. The evidence waits for the next ones.
        const identity = record(this.deps.host.windowScope.retryScope()).scope_identity;
        const items = !this.scope ? composer.items : composer.items.filter(({ origin }) => 'screen_context' in origin
            ? identity === origin.screen_context.read_scope_id || !!this.deps.host.windowScope.sameFolders?.(origin.screen_context.read_scope_id) : !selection || selection.index_ids.includes(origin.index_id)
                && (!origin.project_ids.length || origin.project_ids.some(id => selection.project_ids.includes(id))));
        const left = composer.items.filter(item => !item.removed && !items.includes(item));
        const screens = left.filter(({ origin }) => 'screen_context' in origin).length, gone = left.length - screens;
        const importDropped = selection && this.imports.selectionChanged(selection);
        const before = this.lastFolders, now = this.foldersOf(), changes = this.deps.host.windowScope.takeChanges?.() ?? '';
        this.deps.host.windowScope.noteFolders?.();
        this.lastFolders = now ?? before;
        this.departed = { gone: { folders: gone, paths: 0, screens }, message: !!now && !!before && (now !== before || !!changes) && !!composer.prompt.trim(), changes, said: '' };
        this.state = { ...this.state, notices: [...notices ?? [], ...(importDropped ? [IMPORT_SCOPE_CHANGED] : []), ...[...this.adding.values()].map(({ row }) => notAdded(row, FOLDERS_CHANGED))] };
        this.sayDeparted();
        const said = this.state.notices;
        this.adding.clear();
        const { transcript: _transcript, turn, submission, sending, unconfirmed, stopping, permission, ...draft } = composer;
        this.heldPermission ??= conversationPermission(permission);
        this.state = { ...blankState(), generation: this.generation, query, collapsed, notices: said,
            project: project && selection?.project_ids.includes(project) ? project : undefined,
            ...(searching ? { problem: FOLDERS_CHANGED + ' Search again.' } : {}),
            composer: { ...draft, items, itemsCheck: undefined, history: [], revision: draft.revision + 1, checked: false, checking: false, changingPermission: false, permissionUnknown: !!this.heldPermission,
                answering: [], pendingPermissions: [], preparing: false, preview: undefined, previewError: undefined, tooLarge: undefined, problem: undefined, hint: undefined,
                ...(running ? { turn, submission, sending, unconfirmed, stopping, earlierScope: true } : { turn: undefined, submission: undefined, sending: false }) } };
        // The check starts first, so that no excerpt of a folder that may have left goes to the page again.
        this.checkItems();
        this.send();
    }
    /**
     * A project can stay while its folders change. The catalog says which items the window still covers, and under which
     * of their projects. The others leave. Until that is known, nothing is prepared with them. Only that answer brings
     * their excerpts back.
     */
    private checkItems(): void {
        const owner = this.deps.host.windowScope, ticket = ++this.itemsTicket;
        const held = this.state.composer.items.flatMap(({ nativeId, origin }) => 'screen_context' in origin ? [] : [{ nativeId, origin }]);
        this.itemsRead = undefined;
        if (!this.scope) { this.turn({ itemsCheck: 'no_folders' }); return; }
        if (!held.length) {
            if (this.state.composer.itemsCheck) this.turn({ itemsCheck: undefined });
            return;
        }
        const read = owner.admissions(held.map(item => item.origin)), latest = () => !this.disposed && ticket === this.itemsTicket;
        this.turn({ itemsCheck: 'checking' });
        this.itemsRead = read.then(admissions => {
            if (!latest()) return;
            // An item without a place here was added since, under these folders. One that has none left leaves.
            const admitted = new Map(held.map(({ nativeId, origin: { project_ids: own } }, at) => {
                const { projects, whole } = admissions[at], kept = whole ? own : own.length ? own.filter(id => projects.includes(id)) : projects;
                return [nativeId, whole || kept.length ? kept : null];
            }));
            const { items } = this.state.composer, kept = items.flatMap(item => {
                const found = admitted.get(item.nativeId);
                if (found === null) return [];
                return !found || 'screen_context' in item.origin || found.length === item.origin.project_ids.length ? [item]
                    : [{ ...item, origin: { ...item.origin, project_ids: [...found] } }];
            });
            const gone = items.filter(item => !item.removed && admitted.get(item.nativeId) === null).length;
            if (gone) { this.departed.gone.paths += gone; this.sayDeparted(); }
            // A preview that waits for this goes on, unless it would now go out with less than the person chose.
            if (gone) this.composer({ items: kept, itemsCheck: undefined });
            else this.turn({ items: kept, itemsCheck: undefined });
        }, () => { if (latest()) this.turn({ itemsCheck: 'failed' }); });
    }

    private foldersOf(): string | undefined {
        const selection = this.deps.host.windowScope.managementSelection?.();
        return selection && JSON.stringify([[...selection.project_ids].sort(), [...selection.index_ids].sort()]);
    }
    /** One notice for one change of the folders. What the check of the paths finds later goes into the same one. */
    private sayDeparted(): void {
        const { gone, message, changes, said } = this.departed, text = contextScopeNotice('window', gone, message, changes);
        if (!text) return;
        this.departed.said = text;
        this.state = { ...this.state, notices: [...(this.state.notices ?? []).filter(row => row !== said), text] };
    }

    /** A window whose folder is indexed gets its own scope, so that opening the Workbench is enough to search. */
    private async prepareWindow(): Promise<void> {
        const step = this.deps.setup?.step()?.id;
        if (this.disposed || !this.panel?.visible || this.scopeBusy) return;
        if (step !== 'folders') {
            if (step !== 'connecting') this.scopeTried = false;
            return;
        }
        if (this.scopeTried) return;
        this.scopeTried = this.scopeBusy = true;
        this.send();
        try {
            await this.deps.host.ensureWorkspaceScope(undefined, true);
        } catch (error) {
            // The page then offers the choice of folders, which says more than this read does.
            this.deps.output.appendLine('AIRK Workbench could not choose folders for this window: ' + (codeOf(error) ?? messageOf(error)));
        } finally {
            this.scopeBusy = false;
            this.send();
        }
    }
    private step(): WindowStep | undefined {
        const step = this.deps.setup?.step();
        return step?.id === 'folders' && this.scopeBusy ? { id: 'connecting' } : step;
    }

    /** The page turns to the new search at once, before the folders are checked. The message and its preview stay as they are. */
    private async begin(asked: SearchAsk, source?: vscode.Uri, ensure = true): Promise<number | undefined> {
        const request = ++this.searchRequest, panel = this.panel;
        const start = () => {
            this.cancelRead();
            this.repeatable = true;
            this.pages = undefined;
            this.laterReads = [];
            this.endRows(id => !this.keptPlace(id));
            if (!this.checkingFile?.kept) this.openingFile++;
            this.state = { ...this.state, ...NO_RESULTS, generation: ++this.generation, query: asked.query, asked, busy: true, sourceOpen: undefined, problem: undefined };
            this.send();
            return this.generation;
        };
        const generation = start();
        if (!ensure) return generation;
        const current = () => request === this.searchRequest && !this.disposed && panel === this.panel, waited = this.scopeBusy;
        let check: Promise<string | undefined> = Promise.resolve(undefined), found: boolean | undefined;
        this.scopeBusy = true;
        try {
            check = this.checkCatalog();
            found = await this.foldersFound(check);
            await this.deps.host.ensureWorkspaceScope(source, true);
        } catch (error) {
            if (current()) this.searchFailed(error);
            return undefined;
        } finally {
            this.scopeBusy = waited;
        }
        if (!current()) return undefined;
        if (this.generation === generation) return generation;
        // The folders that this press chose by itself, for a window without any or for a file in another one, are no change.
        found ??= await this.foldersFound(check);
        if (!current()) return undefined;
        if (found && this.scope) { this.endPress('Search again.'); return undefined; }
        return start();
    }
    /**
     * The catalog can change while a search waits for its reply. With the same folders that search goes out once more.
     * A second refusal is shown.
     */
    private async searchAgain(generation: number, scope: unknown): Promise<boolean> {
        if (!this.repeatable) return false;
        this.repeatable = false;
        const owner = this.deps.host.windowScope;
        await this.followCatalog();
        return generation === this.generation && !this.disposed && vscode.workspace.isTrusted
            && typeof scope === 'string' && record(owner.retryScope()).scope_identity !== scope && !!owner.sameFolders?.(scope);
    }
    private searchFailed(error: unknown, change: Partial<SearchState> = {}): void {
        this.state = { ...this.state, ...change, busy: false, initialized: true, error: messageOf(error), failure: failureOf(error) };
        this.send();
    }
    currentProject(): string | undefined {
        const projects = this.deps.host.windowScope.managementSelection?.()?.project_ids ?? [];
        return projects.find(id => id === this.state.project) ?? projects[0];
    }
    /** What one search reads: the folders of the current project, or one of them. */
    private searchScope(index?: string): AskedScope {
        const window = this.combinedScopeArguments(), project = this.currentProject() ?? window.project_ids[0];
        if (index) {
            if (!window.index_ids.includes(index)) throw new Error('This window no longer searches that folder. Choose another one.');
            return { project_ids: [project], index_ids: [index], member_availability: 'report' };
        }
        return window.project_ids.length > 1 ? { project_ids: [project], member_availability: 'report' } : window;
    }
    /** A search of a part of the window answers for that part, and for nothing outside it. */
    private answeredScope(payload: Record<string, unknown>, asked: AskedScope): ReturnType<typeof windowSearchScope> {
        const window = windowSearchScope(this.deps.host.windowScope.searchScopeSummary()), answered = record(payload.selection).index_ids;
        if (!window || asked.project_ids.length === window.projects.length && asked.index_ids?.length === window.indexes.length) return window;
        if (!Array.isArray(answered) || !answered.length || !answered.every((id): id is string => typeof id === 'string' && window.indexes.includes(id))
            || asked.index_ids && (answered.length !== asked.index_ids.length || !asked.index_ids.every(id => answered.includes(id)))) {
            throw new Error('AIRK answered for other folders than the ones you searched. Search again.');
        }
        return { ...window, indexes: [...answered], projects: [...asked.project_ids] };
    }
    /** No folder answered. The first one says why. */
    private unanswered(payload: Record<string, unknown>): SearchState['failure'] {
        const { results, coverage } = this.state;
        if (results.length || !coverage.length || coverage.some(row => row.coverage === 'complete' || row.coverage === 'partial')) return undefined;
        const error = (Array.isArray(payload.members) ? payload.members : []).map(member => record(searchMemberPacket(record(member)).error))
            .find(value => typeof value.code === 'string');
        return { ...(error ? { code: String(error.code) } : {}), message: typeof error?.message === 'string' ? error.message : coverage[0].reasons[0] };
    }

    /** Searches for code. The other kinds read passages of text, in `searchNode`. */
    async search(queryInput: string, source?: vscode.Uri, index?: string): Promise<void> {
        const query = queryInput.trim();
        if (!query) { this.error('Enter a search query.'); return; }
        const generation = await this.begin({ query, kind: 'code', ...(index ? { scope: index } : {}) }, source);
        if (generation !== undefined) { await this.findCode(generation, query, index); await this.readOn(generation); }
    }
    private async findCode(generation: number, query: string, index?: string): Promise<void> {
        const sent = record(this.deps.host.windowScope.retryScope()).scope_identity;
        let transport: AirkctlToolSession | undefined;
        try {
            const owner = this.deps.host.windowScope;
            const route = owner.readRoute(), open = route?.state === 'workspace';
            const scope = this.bound();
            const workspace = await this.workspaceIndexes();
            if (generation !== this.generation || this.disposed) return;
            if (!open && !workspace.indexes.length) {
                const { missing } = workspace;
                const route = owner.readRoute(), chosen = !!owner.searchScopeSummary().indexIds?.length;
                // Without the list, every folder looks as if it had no index. So the list comes first.
                this.searchFailed(new Error(route?.state === 'failed' || route?.state === 'not_readable' ? route.message
                    : chosen && !owner.searchScopeChoices() ? 'AIRK could not read the list of indexed folders. Search again.'
                    : chosen ? 'AIRK could not find the folders of this window in the list of indexed folders. Choose folders for this window again.'
                    : missing.length ? 'No indexed folders are available yet. Index a listed workspace folder, then retry; the query is retained.'
                        : 'Choose folders for this window first.'), { partial: true, missing, roots: [] });
                return;
            }
            transport = this.evidenceTransport();
            this.activeTransport = transport;
            const asked: AskedScope = open ? openCombinedScope : this.searchScope(index);
            if (!open && !windowSearchScope(owner.searchScopeSummary())) throw new Error('Choose folders for this window, then search again.');
            const captured = open ? await this.captureOpenScope(route) : undefined;
            if (generation !== this.generation || this.disposed) return;
            const request = defaultCodeSearch(query);
            const observed = await readEditorEvidence(transport, request, { ...asked });
            if (generation !== this.generation || this.disposed) return;
            if (scope !== this.bound()) throw new Error(FOLDERS_CHANGED + ' Search again.');
            this.state = { ...this.state, searchRead: observed.observation };
            const payload = toolBody(observed.observation.response);
            const refusal = workerStartRefusal(payload.error);
            if (refusal) throw new Error(refusal, { cause: payload.error });
            const metadata = record(record(observed.observation.response)._meta)[SEARCH_SCORING_META];
            const verified = confirmedNativeMetadata(payload);
            const { scoring, scoringWithheld, resultStale } = open
                ? await this.openScoring(route, captured, metadata, verified)
                : { scoring: scoredSearch(metadata, verified, this.answeredScope(verified, asked)), scoringWithheld: undefined, resultStale: undefined };
            const selection = record(payload.selection);
            const indexes = open
                ? (await owner.openIndexRoots(selection.index_ids, record(selection.selection).catalog_revision))
                    .map(index => ({ ...index, root: displayPath(index.root) }))
                : workspace.indexes;
            if (generation !== this.generation || this.disposed || scope !== this.bound()) return;
            const projected = projectSearch(payload, indexes, workspace.missing, this.state);
            if (projected.error) throw new Error(projected.error, { cause: payload.error });
            const order = scoring ? projectScoredCode(payload, projected.results, scoring) : {};
            owner.observeSelectedScope?.(payload.selection);
            this.state = { ...this.state, ...projected, ...order, scoringWithheld, resultStale,
                ...(scoring ? { scoredCount: projected.results.length } : {}) };
            this.state = { ...this.state, failure: this.unanswered(payload), ...this.keepPages('airk_find_code', request.arguments, asked, payload, async page => {
                if (!open) scoredSearch(undefined, confirmedNativeMetadata(page), this.answeredScope(page, asked));
                const next = projectSearch(page, indexes, workspace.missing, this.state);
                if (next.error) throw new Error(next.error, { cause: page.error });
                return { ...next, results: next.results.map(row => ({ ...row, id: randomBytes(16).toString('hex') })) };
            }) };
            this.send();
            this.noteSearched();
            void this.refreshScoring(generation);
        } catch (error) {
            if (await this.searchAgain(generation, sent)) return this.findCode(generation, query, index);
            if (generation !== this.generation || this.disposed) return;
            this.searchFailed(error);
        } finally {
            transport?.close();
            if (this.activeTransport === transport) this.activeTransport = undefined;
        }
    }

    /** The service keeps the place in a long list. The page only asks for what follows. */
    private keepPages(tool: SearchPages['tool'], args: Record<string, unknown>, scope: AskedScope, payload: Record<string, unknown>, read: SearchPages['read']): Pick<SearchState, 'rest' | 'cut'> {
        const { cursor, rest, cut } = pageLimits(payload);
        this.pages = cursor ? { tool, arguments: args, scope, cursor, read } : undefined;
        return { rest, cut };
    }
    /** An empty page that goes on is no answer yet, so the search reads on by itself. */
    private async readOn(generation: number): Promise<void> {
        if (generation === this.generation && !this.disposed && !this.state.results.length && this.state.rest === 'more') await this.loadMore();
    }
    private async loadMore(): Promise<void> {
        const { generation } = this, owner = this.deps.host.windowScope, shown = this.state.results.length;
        let { pages } = this;
        if (!pages || this.state.loadingMore || this.state.busy) return;
        const binding = this.bound();
        const current = () => generation === this.generation && !this.disposed && pages === this.pages;
        this.state = { ...this.state, loadingMore: true, moreError: undefined };
        this.send();
        let transport: AirkctlToolSession | undefined;
        try {
            transport = this.evidenceTransport();
            this.activeTransport = transport;
            for (let read = 0; read < EMPTY_PAGES && pages && this.state.results.length === shown; read++) {
                const { observation } = await readEditorEvidence(transport, { tool: pages.tool, arguments: { ...pages.arguments, cursor: pages.cursor } }, { ...pages.scope });
                if (!current()) return;
                if (!vscode.workspace.isTrusted || binding !== this.bound()) throw new Error(FOLDERS_CHANGED + ' Search again.');
                const payload = toolBody(observation.response);
                if (payload.error) throw refusedRead(payload.error);
                const page = await pages.read(payload, transport);
                if (!current()) return;
                this.laterReads.push(observation);
                this.state = { ...this.state, ...withPage(this.state, page), ...this.keepPages(pages.tool, pages.arguments, pages.scope, payload, pages.read) };
                pages = this.pages;
            }
            this.state = { ...this.state, loadingMore: false };
            this.send();
        } catch (error) {
            if (!current()) return;
            const { transport: unreached, message } = failureOf(error);
            this.state = { ...this.state, loadingMore: false, moreError: unreached ? 'AIRK could not reach its local service.' : message ?? 'The next page could not be read.' };
            this.send();
        } finally {
            transport?.close();
            if (this.activeTransport === transport) this.activeTransport = undefined;
        }
    }

    /** Setup's "Search" step is done once an index has answered, even when nothing matched. */
    private noteSearched(): void {
        if (this.state.failure || !this.state.coverage.some(row => row.coverage === 'complete' || row.coverage === 'partial')) return;
        void vscode.commands.executeCommand('setContext', 'airk.setup.searched', true);
    }

    /** The stored default's exact catalog selection, resolved before an Open read is sent (bindOpenScoring). */
    private async captureOpenScope(route: { readonly state: string; readonly workspaceDefault?: string } | undefined) {
        if (route?.state !== 'workspace' || !route.workspaceDefault) return undefined;
        try { return await this.deps.host.windowScope.openDefaultSelection(route.workspaceDefault); }
        catch { return undefined; }
    }
    /** Scoring is display enrichment: anything short of an exact binding withholds it and keeps the results. */
    private async openScoring(route: { readonly state: string; readonly workspace?: string; readonly workspaceDefault?: string } | undefined,
        captured: OpenDefaultSelection | undefined, metadata: unknown, verified: Record<string, unknown>,
    ): Promise<{ scoring?: ReturnType<typeof scoredSearch>; scoringWithheld?: string; resultStale?: boolean }> {
        // Every Open reply, scored or not, is checked against the request-time revision and stored default.
        if (metadata === undefined) {
            const stale = openRevisionChanged(verified, captured) || route?.state !== 'workspace'
                || await Promise.resolve().then(() => this.deps.host.windowScope.confirmWorkspaceDefault(route)).then(same => !same, () => true);
            return stale ? { resultStale: true } : {};
        }
        const bound = bindOpenScoring(verified, captured);
        // As in the Explorer, a catalog or default change also marks the ordinary results stale.
        if ('withheld' in bound) return { scoringWithheld: openScoringWithheld(bound.withheld), resultStale: bound.withheld === 'catalog_changed' };
        if (route?.state !== 'workspace' || !await this.deps.host.windowScope.confirmWorkspaceDefault(route)) {
            return { scoringWithheld: openScoringWithheld('default_changed'), resultStale: true };
        }
        try { return { scoring: scoredSearch(metadata, verified, bound.scope) }; }
        catch { return { scoringWithheld: openScoringWithheld('selection_differs') }; }
    }

    private async searchNode(handle: string | undefined, query: string, kind: 'passages' | 'documents' = 'passages', indexId?: string): Promise<void> {
        const label = () => { try { return handle ? this.tree.selection(handle).label : ''; } catch { return ''; } };
        const generation = await this.begin({ query, kind, ...(indexId ? { scope: indexId } : {}), ...(handle ? { within: { id: handle, label: label() } } : {}) }, undefined, !handle);
        if (generation !== undefined) { await this.findText(generation, handle, query, kind, indexId); await this.readOn(generation); }
    }
    private async findText(generation: number, handle: string | undefined, query: string, kind: 'passages' | 'documents', indexId?: string): Promise<void> {
        const find = () => { try { return handle ? this.tree.selection(handle) : undefined; } catch { return undefined; } };
        const node = find(), GONE = 'This item is no longer in the project tree. Refresh the tree, then search again.';
        const owner = this.deps.host.windowScope, binding = this.bound(), sent = record(owner.retryScope()).scope_identity;
        const current = () => vscode.workspace.isTrusted && !this.disposed && generation === this.generation
            && binding === this.bound();
        let transport: AirkctlToolSession | undefined;
        try {
            if (handle && !node) throw new Error(GONE);
            const selection = owner.managementSelection(), summary = windowSearchScope(owner.searchScopeSummary());
            const route = owner.readRoute(), open = !node && route?.state === 'workspace';
            if (!vscode.workspace.isTrusted || (!open && (!selection || !summary))) throw new Error('Choose folders for this window, then search again.');
            transport = open ? this.evidenceTransport() : new AirkctlToolSession(this.deps.session, { window: true, requireWindowScope: selection }, {
                windowReadScope: () => owner.retryScope(), windowReadFailed: code => owner.refused(code),
            });
            this.activeTransport = transport;
            await owner.loadChoices();
            if (!current()) return;
            if (handle && !find()) throw new Error(GONE);
            const asked: AskedScope = open ? openCombinedScope
                : node ? { project_ids: [node.project], ...(node.index ? { index_ids: [node.index] } : {}), member_availability: 'report' } : this.searchScope(indexId);
            const tool = kind === 'passages' ? 'airk_search' as const : 'airk_document_facts' as const;
            const args = kind === 'documents' ? { name: query, limit: 32, max_bytes: 65536, compact: false } : {
                query, limit: 32, max_bytes: 65536,
                ...(node?.root && { source_root_id: node.root }),
                ...(node?.file && { exact_path: node.file, origin_publication: node.publication }),
            };
            const captured = open ? await this.captureOpenScope(route) : undefined;
            if (!current()) return;

            /** Checks which folders answered, and reads the source folders that the passages come from. */
            const admit = async (payload: Record<string, unknown>, metadata: unknown, channel: AirkctlToolSession) => {
                const selected = record(payload.selection), indexes = selected.index_ids, stamp = record(selected.selection);
                if (!Array.isArray(indexes) || !indexes.length || !indexes.every(i => typeof i === 'string' && (open || summary?.indexes.includes(i)))
                    || open && stamp.owner !== 'agent'
                    || asked.index_ids && !open && (indexes.length !== asked.index_ids.length || !asked.index_ids.every(id => indexes.includes(id)))) {
                    throw new Error('AIRK answered for other folders than the ones you searched. Search again.');
                }
                const verified = confirmedNativeMetadata(payload);
                const scored = open
                    ? await this.openScoring(route, captured, metadata, verified)
                    : { scoring: scoredSearch(metadata, verified, summary && { ...summary, indexes: [...indexes], projects: [...asked.project_ids] }), scoringWithheld: undefined, resultStale: undefined };
                const byIndex = new Map<string, Set<string>>();
                const openRoots = new Map<string, Set<string>>();
                for (const { row, origin, body } of combinedRows(verified) ?? []) {
                    if (node && (!origin.project_ids.includes(node.project) || node.root && node.root !== origin.source_root_id ||
                        node.file && node.file !== record(row.citation).path || node.publication && node.publication !== origin.publication.token))
                        throw new Error('AIRK answered for other folders than the ones you searched. Search again.');
                    if (open) {
                        const members = record(body.scope_observation).members;
                        const grant = Array.isArray(members) && members.map(record).find(member => member.index_id === origin.index_id);
                        const projects = grant && grant.memberships;
                        if (!indexes.includes(origin.index_id) || !Array.isArray(projects)
                            || (projects.length === 0) !== (origin.project_ids.length === 0)
                            || !origin.project_ids.every(id => projects.some(project => record(project).project_id === id))) {
                            throw new Error('AIRK answered for other folders than the ones you searched. Search again.');
                        }
                        const roots = openRoots.get(origin.index_id) ?? new Set<string>();
                        roots.add(origin.source_root_id);
                        openRoots.set(origin.index_id, roots);
                    }
                    const held = byIndex.get(origin.index_id) ?? new Set<string>();
                    for (const project of origin.project_ids) held.add(project);
                    byIndex.set(origin.index_id, held);
                }
                const discovery = open ? undefined : await this.tree.passageIndexes(channel, [...indexes], byIndex, current);
                if (discovery && 'problem' in discovery) throw new SourceListError(discovery.problem.message + ' ' + discovery.problem.nextStep);
                const catalog: readonly PassageIndex[] = discovery?.indexes ?? await Promise.all((await owner.openIndexRoots(indexes, stamp.catalog_revision)).map(async index => {
                    const sources = await Promise.all([...openRoots.get(index.id) ?? []].map(root => owner.openSourceRoot(index.id, root, stamp.catalog_revision)));
                    const projects = [...byIndex.get(index.id) ?? []];
                    if (!projects.length) return { ...index, sources, open: true as const };
                    const memberships = await Promise.all(projects.map(project => owner.openMembership(index.id, project, stamp.catalog_revision)));
                    return { ...index, sources: memberships.flatMap(member => sources.flatMap(source => {
                        const scope = Array.isArray(member.scope) ? member.scope.filter(atom => record(atom).source_root_id === source.id) : [];
                        return scope.length ? [{ index_id: index.id, project_id: member.project_id, source_root_id: source.id,
                            original_root: source.canonical_path, aliases: source.aliases, scope }] : [];
                    })) };
                }));
                return { selected, catalog, ...scored };
            };

            const observed = await readEditorEvidence(transport, { tool, arguments: args }, { ...asked });
            if (!current()) return;
            if (handle && !find()) throw new Error(GONE);
            this.state = { ...this.state, searchRead: observed.observation };
            const payload = toolBody(observed.observation.response);
            if (payload.error) throw refusedRead(payload.error);
            const { selected, catalog, scoring, scoringWithheld, resultStale } = await admit(payload, record(record(observed.observation.response)._meta)[SEARCH_SCORING_META], transport);
            if (!current()) return;
            const { loadOutlines, ...projected } = kind === 'passages' ? projectEditorPassages(payload, catalog, query, generation)
                : { ...projectEditorDocuments(payload, catalog, generation), loadOutlines: undefined };
            owner.observeSelectedScope?.(payload.selection);
            this.state = { ...this.state, ...projected, busy: false, initialized: true, codeScoring: scoring, scoringWithheld, resultStale,
                ...(scoring ? { scoredCount: projected.results.length } : {}),
                roots: catalog.map(({ id, name, root }) => ({ id, name, root })), scope: selected as unknown as SearchState['scope'] };
            this.state = { ...this.state, failure: this.unanswered(payload), ...this.keepPages(tool, args, asked, payload, async (page, channel) => {
                const { catalog } = await admit(page, undefined, channel);
                return kind === 'passages' ? projectEditorPassages(page, catalog, query, generation) : projectEditorDocuments(page, catalog, generation);
            }) };
            this.send();
            this.noteSearched();
            const outlined = projected.results.map(row => row.id);
            // Optional source names cannot invalidate the retained search or its window grant.
            void loadOutlines?.(async (indexId, projectIds, path, revision, retain) => {
                const outlineTransport = open
                    ? this.evidenceTransport(projectIds.length ? undefined : indexId, false)
                    : new AirkctlToolSession(this.deps.session, { window: true, requireWindowScope: selection }, {
                        windowReadScope: () => current() ? owner.retryScope() : undefined,
                    });
                this.outlineTransports.add(outlineTransport);
                try {
                    const read = await readEditorEvidence(outlineTransport, { tool: 'airk_outline', arguments: {
                        path, origin_publication: revision, compact: false, limit: 100, max_bytes: 16384,
                    } }, { project_ids: [...projectIds], index_ids: [indexId], member_availability: 'report' }, 15000);
                    retain(read.observation);
                    return read.payload;
                } finally {
                    outlineTransport.close();
                    this.outlineTransports.delete(outlineTransport);
                }
            }, current, ({ titles, ...outlines }) => {
                // More results can follow the ones that the titles belong to.
                const names = new Map(outlined.map((id, at) => [id, titles[at]]));
                this.state = { ...this.state, ...outlines, results: this.state.results.map(row => ({ ...row, name: names.get(row.id) ?? row.name })) };
                this.send();
            }).catch(() => { /* Optional presentation cannot report a search failure. */ });
        } catch (error) {
            if (await this.searchAgain(generation, sent)) return this.findText(generation, handle, query, kind, indexId);
            if (generation !== this.generation || this.disposed) return;
            this.searchFailed(error, error instanceof SourceListError ? { searchLimitNote: error.message, partial: true } : {});
        } finally {
            transport?.close();
            if (this.activeTransport === transport) this.activeTransport = undefined;
        }
    }

    private async refreshScoring(generation: number): Promise<void> {

        const observation = ++this.scoringObservation;
        const owner = this.deps.host.windowScope, scope = owner.searchScopeSummary().scopeIdentity;
        if (!scope || !this.state.scope || !this.panel || !vscode.workspace.isTrusted || generation !== this.generation) return;
        const status = await vscode.commands.executeCommand<import('../generated/i3').WorkbenchScoringStatus | undefined>('airk.management2.readScoringStatus').then(
            value => value, () => undefined);
        if (!this.panel || this.disposed || observation !== this.scoringObservation || generation !== this.generation || !vscode.workspace.isTrusted
            || owner.searchScopeSummary().scopeIdentity !== scope) return;
        this.state = { ...this.state, scoring: status };
        this.send();
    }

    private evidenceTransport(originIndex?: string, observeRefusal = true): AirkctlToolSession {
        const route = this.deps.host.windowScope.readRoute();
        const workspace = route?.state === 'workspace' ? route.workspace : undefined;
        const selection = workspace ? originIndex ? { open: { indexes: [originIndex], sets: [] } } : { workspace } : { window: true };
        return new AirkctlToolSession(this.deps.session, selection, {
            windowReadScope: () => this.deps.host.windowScope.retryScope(),
            windowReadFailed: observeRefusal ? code => this.deps.host.windowScope.refused(code) : undefined,
        });
    }

    async workspaceIndexes(): Promise<{ indexes: IndexedRoot[]; missing: MissingRoot[] }> {
        const owner = this.deps.host.windowScope;
        const automatic = owner.automaticIndex();
        await owner.loadChoices();
        const choices = owner.searchScopeChoices();
        const selected = new Set(owner.searchScopeSummary().indexIds ?? []);
        const folders = (vscode.workspace.workspaceFolders ?? []).filter(folder => folder.uri.scheme === 'file' || folder.uri.scheme === 'vscode-remote');
        const catalogIndexes = (choices?.indexes ?? []).flatMap(value => {
            const item = record(value), backing = record(item.backing), id = item.id;
            if (typeof id !== 'string' || typeof backing.root !== 'string' || item.tombstone === true) return [];
            const root = displayPath(backing.root);
            return [{ id, root, name: typeof item.name === 'string' ? item.name : path.basename(root) }];
        });
        const indexes = automatic ? [{ ...automatic, root: displayPath(automatic.root) }]
            : catalogIndexes.filter(index => selected.has(index.id)).slice(0, MAX_SELECTION);
        const indexedRoots = [...catalogIndexes, ...indexes].map(index => path.resolve(index.root));
        const missing: MissingRoot[] = [];
        for (const folder of folders) {
            const whole = folder.uri.fsPath;
            // Nothing in this folder is indexed yet, so one index for all of it is the next step.
            if (!indexedRoots.some(indexed => inside(indexed, whole) || inside(whole, indexed))) {
                missing.push({ root: whole, name: path.basename(whole) });
                continue;
            }
            let entries: [string, vscode.FileType][] = [];
            try { entries = await vscode.workspace.fs.readDirectory(folder.uri); }
            catch { /* A provider that cannot enumerate still gets exact indexed roots, without inventing missing ones. */ }
            for (const [name, type] of entries) {
                if (name.startsWith('.') || !(type & vscode.FileType.Directory) || (type & vscode.FileType.SymbolicLink)) continue;
                const root = vscode.Uri.joinPath(folder.uri, name).fsPath;
                if (!indexedRoots.some(indexed => inside(indexed, root) || inside(root, indexed))) missing.push({ root, name });
            }
        }
        const unique = [...new Map(missing.map(row => [path.resolve(row.root), row])).values()];
        return { indexes, missing: unique };
    }

    private location(id: string) {
        return this.state.results.find(row=>row.id===id) ?? this.keptPlace(id) ?? this.tree.file(id,this.generation);
    }
    /** The place of a row on the Evidence page or of an Impact result. A new search does not take it away. */
    private keptPlace(id: string): SearchLocation | undefined { return this.evidenceTools.location(id) ?? this.impactTools.location(id); }
    /** What an earlier press on these rows still finds is dropped. */
    private endRows(ended: (id: string) => boolean): void {
        for (const id of this.rowTickets.keys()) if (ended(id)) this.rowTickets.delete(id);
    }
    /** What one read of the Evidence page covers: the folders of the current project, or those of the workspace default. */
    private evidenceScope(): Record<string, unknown> {
        if (this.deps.host.windowScope.readRoute()?.state === 'workspace') return openCombinedScope;
        const window = this.combinedScopeArguments(), project = this.currentProject();
        if (window.project_ids.length < 2 || !project) return window;
        const indexes = this.tree.projectIndexes().find(row => row.id === project)?.indexes ?? [];
        return { project_ids: [project], ...(indexes.length ? { index_ids: indexes.map(row => row.id) } : {}), member_availability: 'report' };
    }
    private async evidenceFolders(selection?: Record<string, unknown>): Promise<readonly { id: string; name: string }[]> {
        const owner = this.deps.host.windowScope;
        if (owner.readRoute()?.state === 'workspace') {
            if (!selection) return this.state.evidence?.folders ?? this.state.roots;
            const roots = await owner.openIndexRoots(selection.index_ids, record(selection.selection).catalog_revision).catch(() => []);
            return roots.map(({ id, name }) => ({ id, name }));
        }
        const project = this.currentProject(), listed = this.tree.projectIndexes().find(row => row.id === project)?.indexes;
        if (listed?.length) return listed;
        const names = owner.searchScopeChoices()?.indexes ?? [];
        return this.combinedScopeArguments().index_ids.map(id => ({ id, name: workbenchName('index', id, names.find(row => row.id === id)?.name) }));
    }
    private knownRoot(origin: SearchLocation['origin']): string | undefined {
        const root = this.tree.reviewProjects().flatMap(project => project.members).find(member => member.id === origin.index_id)
            ?.roots.find(candidate => candidate.id === origin.source_root_id);
        return root && displayPath(root.path);
    }
    /** A passage of an evidence read does not say where its folder is. The catalog does. */
    private async sourceRoot({ origin }: SearchLocation): Promise<string> {
        const known = this.knownRoot(origin);
        if (known) return known;
        const owner = this.deps.host.windowScope, { index_id, source_root_id, project_ids } = origin;
        if (owner.readRoute()?.state === 'workspace') {
            const revision = record((this.evidenceTools.selection ?? this.state.scope)?.selection).catalog_revision;
            return displayPath(String((await owner.openSourceRoot(index_id, source_root_id, revision)).canonical_path));
        }
        const transport = this.evidenceTransport();
        try {
            await owner.loadChoices();
            const found = await this.tree.passageIndexes(transport, [index_id], new Map([[index_id, new Set(project_ids)]]), () => !this.disposed);
            const source = 'indexes' in found ? found.indexes[0]?.sources.find(row => row.source_root_id === source_root_id) : undefined;
            if (typeof source?.original_root !== 'string') throw new Error('AIRK could not find the folder of this file. Refresh the project files, then open it again.');
            return displayPath(source.original_root);
        } finally { transport.close(); }
    }

    /** The folder of a result has to be open in this window before VS Code can show its file. */
    private inWindow(result: SearchLocation): boolean {
        const target = path.resolve(result.root, ...(indexedRelativePath(result.origin.source_relative_path) ?? '').split('/'));
        return (vscode.workspace.workspaceFolders ?? []).some(folder => inside(target, path.resolve(folder.uri.fsPath)));
    }
    /** Only the last press opens a file. An earlier one that is still checked does not take the editor. */
    private async openFile(id: string, item?: ContextDraft): Promise<void> {
        const request = ++this.openingFile, prior = Object.entries({ ...this.state.rows, ...this.state.evidence?.rows, ...this.state.impact?.rows }).find(([, row]) => row.openingFile)?.[0];
        if (prior) this.row(prior, { openingFile: false });
        if (item || this.state.itemFile) this.state = { ...this.state, itemFile: item && { id, busy: true } };
        if (item) this.send();
        const shown = !item && this.row(id, { openingFile: true }, 'file');
        const refuse = (problem: RowProblem) => {
            if (shown) { this.row(id, { openingFile: false }, 'file', problem); return; }
            const { message, technical } = problem;
            this.state = { ...this.state, ...(item ? { itemFile: { id, problem: message, technical } } : { problem: message }) };
            this.send();
        };
        this.checkingFile = { request, kept: !!item || !!this.keptPlace(id), refuse };
        const latest = () => {
            if (request !== this.openingFile) return false;
            this.checkingFile = undefined;
            return true;
        };
        try {
            if (item) await this.openLocation(itemLocation(item, this.generation), false, latest, true);
            else await this.openResult(id, false, latest);
            if (request !== this.openingFile) return;
            if (item) { this.state = { ...this.state, itemFile: undefined }; this.send(); }
            else this.row(id, { openingFile: false });
        } catch (error) {
            if (request !== this.openingFile) return;
            const problem = item ? rowProblem(error, 'opening this file') : this.problemOf(id, error, 'opening this file');
            refuse(item && problem.newer ? { ...problem, message: VERSION_SUPERSEDED + ' Search again to open the current file.' } : problem);
        } finally {
            // A read that has failed is over as well. A later press has its own marker.
            if (this.checkingFile?.request === request) this.checkingFile = undefined;
        }
    }
    /** A file that is still checked when the person goes to another page stays closed, and its row says so. */
    private leaveFile(): void {
        const file = this.checkingFile;
        this.checkingFile = undefined;
        if (!file || file.request !== this.openingFile) return;
        this.openingFile++;
        file.refuse({ message: FILE_LEFT });
    }
    /** The last press on a row decides. What an earlier one finds later is dropped. */
    private press(id: string): () => boolean {
        const mine = ++this.ticket;
        this.rowTickets.set(id, mine);
        return () => this.rowTickets.get(id) === mine;
    }
    /** Changes what one result shows. Without `problem`, the last problem of `action` goes. */
    private row(id: string, change: Partial<ResultRowState>, action?: 'open' | 'add' | 'file', problem?: RowProblem): boolean {
        const page = this.evidenceTools.location(id) ? 'evidence' as const : this.impactTools.location(id) ? 'impact' as const : undefined, surface = page && this.state[page];
        if (page ? !surface : !this.state.results.some(row => row.id === id)) return false;
        const shown = surface ? surface.rows : this.state.rows;
        const held = shown?.[id] ?? {}, rows = { ...shown, [id]: { ...held, ...change, ...(action ? { problems: { ...held.problems, [action]: problem } } : {}) } };
        this.state = { ...this.state, ...(page ? { [page]: { ...surface, rows } } : { rows }) };
        this.send();
        return true;
    }
    private async openPassage(id: string): Promise<void> {
        const result = this.state.results.find(row => row.id === id) ?? this.evidenceTools.location(id);
        if (!result) return;
        const current = this.press(id);
        this.row(id, { opening: true }, 'open');
        try {
            const { text, truncated, note, observation } = await this.readPassage(result, OPEN_BYTES, !!this.evidenceTools.location(id));
            if (current()) this.row(id, { opening: false, opened: { text, truncated, note, observation } });
        } catch (error) {
            if (current()) this.row(id, { opening: false }, 'open', this.problemOf(id, error));
        }
    }
    private readonly newer = new Map<string, SearchLocation>();
    /** A row whose version is gone keeps the current one for the person to ask for. */
    private problemOf(id: string, error: unknown, action?: string): RowProblem {
        const problem = rowProblem(error, action);
        if (!(error instanceof SupersededRead)) return problem;
        if (this.impactTools.location(id)) return { ...problem, newer: undefined, message: VERSION_SUPERSEDED + ' Read the impact again.' };
        this.newer.set(id, error.newer);
        return problem;
    }
    /** The person asked for the lines as the index holds them now. They are another citation, so a result becomes that one. */
    private async openNewer(id: string): Promise<void> {
        const newer = this.newer.get(id), kept = !!this.evidenceTools.location(id);
        if (!newer || !this.location(id)) return;
        const current = this.press(id);
        this.row(id, { opening: true, problems: undefined });
        try {
            const { text, truncated, observation, place } = await this.readPassage(newer, OPEN_BYTES, kept);
            if (!current()) return;
            this.newer.delete(id);
            if (!kept) this.state = { ...this.state, results: this.state.results.map(row => row.id !== id ? row
                : { ...place, name: path.posix.basename(place.relative), role: 'Passage', locator: linesOf(place), text, passage: truncated ? undefined : text }) };
            this.row(id, { opening: false, opened: { text, truncated, note: currentVersionNote(place.origin.publication.token), observation } });
        } catch (error) {
            if (current()) this.row(id, { opening: false }, 'open', this.problemOf(id, error));
        }
    }

    async openResult(id: string, inspect = false, latest = () => true): Promise<void> {
        const result = this.location(id);
        if (!result) throw new Error('This result is no longer in the list. Search again, then open it.');
        await this.openLocation(result, inspect, latest, !!this.keptPlace(id));
    }
    /** Checks the source of a citation, and opens it at the cited line. With `keep`, a later search does not end the check. */
    private async openLocation(result: SearchLocation, inspect: boolean, latest: () => boolean, keep = false): Promise<void> {
        const relative = indexedRelativePath(result.relative);
        if (!relative) throw new Error('AIRK could not confirm the source of this passage. Search again, then open it.');
        if (!result.root) result = { ...result, root: await this.sourceRoot(result) };
        const sourceRoot = path.resolve(result.root), target = path.resolve(sourceRoot, ...(indexedRelativePath(result.origin.source_relative_path) ?? relative).split('/'));
        if (!inside(target, sourceRoot)) throw new Error('This file is outside its indexed folder, so AIRK does not open it.');
        const folder = (vscode.workspace.workspaceFolders ?? []).find(item => inside(result.root, item.uri.fsPath) || inside(item.uri.fsPath, result.root));
        if (!inspect && !folder) throw new Error('The folder of this file is not open in this VS Code window.');
        if (!inspect && folder && !inside(target, path.resolve(folder.uri.fsPath))) throw new Error('The folder of this file is not open in this VS Code window.');
        let observed: { observation: EvidenceObservation } = await this.readCitedSource(result, undefined, keep);
        if (!latest()) return;
        if (memberRefusal(observed.observation)) {
            const now = await this.currentPlace(result, undefined, keep);
            if (!latest()) return;
            if (now && now.place.contentHash !== result.contentHash) throw new SupersededRead(observed.observation, now.place);
            if (now) { result = now.place; observed = now; }
        }
        const payload = toolBody(observed.observation.response);
        const members = Array.isArray(payload.members) ? payload.members.map(record) : [];
        if (members.length !== 1 || members[0].index_id !== result.indexId || members[0].outcome !== 'complete') {
            throw new Error('AIRK could not confirm the source of this passage. Search again, then open it.');
        }
        const wrapper = record(members[0].result);
        const member = wrapper.structuredContent ? record(wrapper.structuredContent) : wrapper;
        const read = record(member.read);
        const hit = Array.isArray(member.hits) ? record(member.hits[0]) : {};
        const indexed = record(hit.citation);
        const ranked = Array.isArray(payload.ranking) ? payload.ranking.map(record) : [];
        const origin = record(ranked.find(row => row.index_id === result.indexId)?.origin);
        const original = typeof read.original_root === 'string' ? displayPath(read.original_root) : '';
        const sourceRelative = indexedRelativePath(origin.source_relative_path);
        const hash = typeof indexed.content_hash === 'string' ? indexed.content_hash : '';
        if (read.status !== 'content' || read.requested_path !== relative || read.resolved_path !== relative || indexed.path !== relative
            || origin.source_root_id !== result.origin.source_root_id || sourceRelative !== result.origin.source_relative_path
            || !sourceRelative || !path.isAbsolute(original) || !/^[a-f0-9]{64}$/.test(hash)
            || result.contentHash && result.contentHash !== hash) {
            throw new Error('AIRK could not confirm the source of this passage. Search again, then open it.');
        }
        const savedState = nativeSavedSourceState({
            content_hash: hash,
            source: { root: read.original_root, relative_path: sourceRelative },
            source_verification: member.source_verification,
        }, hash, result.origin.publication.token);
        const selected = { ...result, contentHash: hash, text: typeof hit.text === 'string' ? hit.text : result.text,
            sourceState: savedState === 'matches_index' ? 'current' as const : result.sourceState };
        this.state = { ...this.state, sourceOpen: { citation: selected, observation: observed.observation, dirty: false, verification: savedState } };
        this.send();
        if (inspect) return;
        if (savedState !== 'matches_index') {
            const reason = savedState === 'changed_since_index' ? 'The saved file changed after it was indexed. Update the index, then search again.'
                : savedState === 'missing' ? 'The saved file is missing. Update the index, then search again.'
                : 'AIRK could not compare the saved file with the indexed version. Search again, then open it.';
            throw new Error(reason);
        }
        const cited = path.resolve(original, ...sourceRelative.split('/'));
        const parent = (vscode.workspace.workspaceFolders ?? []).find(item =>
            item.uri.scheme === folder?.uri.scheme && inside(cited, path.resolve(item.uri.fsPath)));
        if (!inside(cited, original) || !parent) throw new Error('The folder of this file is not open in this VS Code window.');
        const uri = vscode.Uri.joinPath(parent.uri, path.relative(displayPath(parent.uri.fsPath), cited));
        const dirty = vscode.workspace.textDocuments.some(document => document.uri.toString() === uri.toString() && document.isDirty);
        this.state = { ...this.state, sourceOpen: { citation: selected, observation: observed.observation, dirty, verification: savedState } };
        this.send();
        if (/\.(txt|md|rs|ts|tsx|js|jsx|json|toml|yaml|yml|py|c|h|cpp|cc|java|kt|go|cs)$/i.test(result.relative)) {
            await vscode.window.showTextDocument(uri, { viewColumn: vscode.ViewColumn.Active, preview: true, selection: new vscode.Range(result.startLine - 1, 0, result.startLine - 1, 0), preserveFocus: false });
        } else {
            await vscode.commands.executeCommand('vscode.open', uri, { viewColumn: vscode.ViewColumn.Active });
        }
        this.deps.output.appendLine(`AIRK Workbench opened ${result.relative}:${result.startLine}${dirty ? ' (unsaved editor content retained)' : ''}.`);
    }

    private async openReviewSource(locator: import('../generated/i2').SourceLocator, projectId: string, current: () => boolean): Promise<void> {
        const project = this.tree.reviewProjects().find(row => row.id === projectId);
        const root = project?.members.find(member => member.id === locator.index_id)?.roots
            .find(candidate => candidate.id === locator.source_root_id && !candidate.missing);
        const relative = indexedRelativePath(locator.source_relative_path);
        if (!root || !relative || !locator.content_sha256 || !current()) throw new Error('The file of this citation is not in the folders of this window.');
        const sourceRoot = displayPath(root.path), file = path.join(sourceRoot, ...relative.split('/'));
        if (!path.isAbsolute(sourceRoot) || !(vscode.workspace.workspaceFolders ?? []).some(item =>
            item.uri.scheme === 'file' && inside(file, path.resolve(item.uri.fsPath)))) {
            throw new Error('The folder of this file is not open in this VS Code window.');
        }
        const capture = record(await this.deps.session.json([
            '--root', sourceRoot, 'citation', 'snapshot', '--known-hash', locator.content_sha256, `--path=${relative}`,
        ]));
        if (typeof capture.content !== 'string' || !current()) {
            throw new Error('AIRK could not read the cited version of this file. Open the review again, then try once more.');
        }
        const scheme = 'airk-citation-snapshot';
        const uri = vscode.Uri.file(file).with({ scheme, query: randomBytes(16).toString('hex') });
        this.reviewSnapshotProvider ??= vscode.workspace.registerTextDocumentContentProvider(scheme, {
            provideTextDocumentContent: target => this.reviewSnapshots.get(target.toString()),
        });
        const key = uri.toString();
        this.reviewSnapshots.set(key, capture.content);
        try {
            const document = await vscode.workspace.openTextDocument(uri);
            if (!current()) throw new Error("The window's folders changed before the file opened. Open the review again.");
            const line = locator.lines ? locator.lines.first - 1 : 0;
            await vscode.window.showTextDocument(document, { viewColumn: vscode.ViewColumn.Active, preview: true,
                selection: new vscode.Range(line, 0, line, 0) });
        } finally {
            this.reviewSnapshots.delete(key);
        }
    }

    private async listSavedDecisions(message: ReviewListMessage): Promise<void> {
        const panel = this.panel, owner = this.deps.host.windowScope;
        const selection = owner.managementSelection(), identity = owner.identity(), binding = this.bound();
        if (!panel) return;
        const current = () => !!identity && !!selection && !this.disposed && this.panel === panel && panel.visible && vscode.workspace.isTrusted && this.deps.host.trusted()
            && identity === owner.identity() && binding === this.bound()
            && this.tree.reviewProjects().some(project => project.id === message.project && project.binding === message.scope
                && project.members.some(member => member.id === message.index));
        const scopeChanged = { error: 'The workspace changed. Choose a folder and find saved decisions again.' };
        const deliver = (value: { result: ReviewListResult } | { error: string }) => {
            if (!this.disposed && this.panel === panel) void panel.webview.postMessage({
                type: 'review.list.result', ticket: message.ticket, scope: message.scope, ...(current() ? value : scopeChanged),
            });
        };
        if (!selection || !current() || !selection.project_ids.includes(message.project) || !selection.index_ids.includes(message.index)) {
            deliver(scopeChanged);
            return;
        }
        const readable = this.tree.reviewProjects().find(project => project.id === message.project)!.members.map(member => member.id)
            .filter(id => selection.index_ids.includes(id));
        // A list of several folders can be refused for one of them. Only the chosen folder's own refusal says that the window is out of date.
        const transport = (indexes: readonly string[]) => new AirkctlToolSession(this.deps.session, { window: true, requireWindowScope: selection }, {
            windowReadScope: () => owner.retryScope(),
            windowReadFailed: code => { if (indexes.length === 1) owner.refused(code); },
        });
        try {
            deliver({ result: await savedDecisions(transport, message.project, message.index, readable, message.cursor) });
        } catch {
            deliver({ error: 'Saved decisions could not be read in the selected folder.' });
        }
    }

    private dropImport(dropped: boolean): void {
        if (dropped && !this.state.notices?.includes(IMPORT_SCOPE_CHANGED)) {
            this.state = { ...this.state, notices: [...this.state.notices ?? [], IMPORT_SCOPE_CHANGED] };
        }
    }

    /** A review form waits for a reply to its request, so it gets one even when the request cannot be read. */
    private unreadable(panel: vscode.WebviewPanel, raw: unknown): void {
        const error = 'The Workbench request is invalid or exceeds its byte limit.', { type, ticket, scope } = record(raw);
        if (type === 'review.call') void panel.webview.postMessage({ type: 'review.result', ticket, scope, error, noSave: true });
        this.error(error);
    }

    private async receive(message: WebviewMessage): Promise<void> {
        this.followScope();
        // A later press waits too, so each one still comes after the one before it. Stop and an answer to the agent never wait.
        if (FOLLOWED.has(message.type)) this.following ??= this.followCatalog().finally(() => { this.following = undefined; });
        if (this.following && !message.type.startsWith('feedback.') && message.type !== 'composer.stop' && message.type !== 'composer.answer') {
            const found = await this.following;
            if (this.disposed) return;
            if (found && this.scope && READS_FOLDERS.has(message.type)) {
                if (message.type === 'search') this.state = { ...this.state, query: message.query };
                this.endPress(message.type === 'search' ? 'Search again.' : 'Try again.');
                return;
            }
        }
        if (this.disposed) return;
        if (message.type === 'records.read' || message.type === 'records.copy' || message.type === 'records.preview'
            || message.type === 'records.save' || message.type === 'records.recipes'
            || message.type === 'records.import.preview' || message.type === 'records.import.apply'
            || message.type === 'records.import.check' || message.type === 'records.import.cancel'
            || message.type === 'records.cancel-transfer' || message.type === 'records.dismiss-transfer') {
            const panel = this.panel, owner = this.deps.host.windowScope;
            const selection = owner.managementSelection(), identity = owner.identity(), epoch = this.recordPageEpoch;
            const project = this.tree.reviewProjects().find(row => row.id === message.project && row.binding === message.scope);
            const current = () => !!identity && this.panel === panel && !!panel?.visible && !this.disposed
                && !this.step() && vscode.workspace.isTrusted && this.deps.host.trusted() && owner.identity() === identity
                && this.currentProject() === message.project && this.recordPageEpoch === epoch;
            const deliver = (value: object) => {
                if (this.panel === panel) void panel?.webview.postMessage({ type: 'records.result', ticket: message.ticket, ...value });
            };
            try {
                if (!selection || !project) throw Error('Choose a project with readable folders.');
                if (!current()) throw Error('Open this project to use its records.');
                let result: unknown;
                switch (message.type) {
                    case 'records.read':
                        result = await readProjectRecords(this.deps.session, message, project, selection,
                            () => owner.retryScope(), current, this.deps.recordOwner);
                        break;
                    case 'records.copy':
                        if (!this.deps.recordOwner) throw Error('The record export is unavailable.');
                        result = await nativeExportDocument(this.deps.recordOwner, message.exportRequest);
                        break;
                    case 'records.preview': case 'records.save':
                        if (!this.deps.recordOwner) throw Error('The record export is unavailable.');
                        result = await this.transfers.run(this.deps.recordOwner, message.record, message.type === 'records.save', project, selection, current);
                        break;
                    case 'records.dismiss-transfer':
                        this.transfers.dismiss(project.id);
                        this.send();
                        break;
                    case 'records.cancel-transfer':
                        this.transfers.clear(project.id);
                        this.send();
                        break;
                    case 'records.import.preview': case 'records.import.apply':
                    case 'records.import.check': case 'records.import.cancel': {
                        const recipes = this.deps.recipes;
                        if (!recipes) throw Error('Recipe imports are unavailable.');
                        result = await this.imports.run(message, project, selection, current,
                            request => recipes(current, project.members, { index: message.index, request }));
                        break;
                    }
                    case 'records.recipes':
                        if (!this.deps.recipes || selection.project_ids.length !== 1 || selection.project_ids[0] !== project.id)
                            throw Error('Choose this project in the window before opening recipe actions.');
                        await this.deps.recipes(current, project.members);
                        break;
                }
                if (current() || message.type === 'records.save') deliver({ result });
            } catch (error) {
                deliver({ error: current() || message.type === 'records.save' ? messageOf(error) : 'The project changed. Try again in its Records or Activity page.' });
            } finally {
                if (message.type === 'records.save' || message.type === 'records.import.apply' ||
                    message.type === 'records.import.check' || message.type === 'records.import.preview') this.send();
            }
            return;
        }
        if (message.type === 'review.work-state') {
            if (message.project === this.currentProject()) {
                this.reviewWorkProject = message.dirty ? message.project : undefined;
            }
            return;
        }
        if (message.type==='turn.activity') { await this.readTurnActivity(); return; }
        if (message.type==='review.list') { await this.listSavedDecisions(message); return; }
        if (message.type==='review.call') {
            const panel=this.panel, scope=this.deps.host.windowScope.identity(), epoch = this.recordPageEpoch;
            if (!panel) return;
            if (!scope) {
                void panel.webview.postMessage({ type: 'review.result', ticket: message.ticket, scope: message.scope, error: 'The review scope changed.', noSave: true });
                return;
            }
            const writing = message.intent.action === 'save' || message.intent.action === 'accept_case';
            const samePanel = () => this.panel === panel && vscode.workspace.isTrusted && this.deps.host.trusted();
            const current = () => samePanel() && scope === this.deps.host.windowScope.identity()
                && (message.intent.action !== 'open_source' || epoch === this.recordPageEpoch);
            const deliver=(value:object)=>{
                if (current() || (writing && samePanel())) {
                    void panel.webview.postMessage({type:'review.result',ticket:message.ticket,scope:message.scope,...value});
                }
            };
            try {
                const result = await this.reviews.perform(message);
                if (message.intent.action === 'open_source') {
                    if (result.status !== 'evidence_detail' || result.id !== message.intent.record) {
                        throw new Error('This citation is no longer in the review. Open the review again.');
                    }
                    await this.openReviewSource(result.locator, message.project, () => current() && panel.visible);
                }
                deliver({ result: writing && !current() ? retiredReviewWrite(result) : result });
            }
            catch (error) {
                // The page of a review has no Details for its source, so the full text of the failure goes to the output.
                const failed = message.intent.action === 'open_source' ? readFailure(error, 'opening this file') : undefined;
                if (failed?.technical) this.deps.output.appendLine('AIRK Workbench could not open the source of a review: ' + failed.technical);
                const reason = failed?.message ?? (error instanceof Error ? error.message : 'The record request failed.');
                const noSave = reason === 'Save cancelled.' || error instanceof ProjectDispositionRefused;
                // The old address only needs the disposition of the write after admission changes.
                deliver({ error: writing && !current() ? 'The review scope changed.' : reason, ...(noSave && { noSave }) });
            }
            return;
        }
        if (message.type === 'tree.overview') { await this.tree.prepareOverview(); return; }
        if (message.type === 'tree.refresh') { this.tree.clear(); this.send(); await this.tree.prepareOverview(); return; }
        if (message.type === 'tree.status') { await this.tree.readStatus(message.id); return; }
        if (message.type === 'tree.expand') { await this.tree.expand(message.id,message.more); return; }
        if (message.type === 'tree.search') { await this.searchNode(message.id,message.query); return; }
        if (message.type === 'tree.manage' || message.type === 'index.setup') {
            if (message.type==='index.setup' && !this.state.coverage.some(row=>row.indexId===message.indexId &&
                row.coverage!=='partial' && row.coverage!=='complete')) throw Error('This folder is no longer among those that the search could not read. Search again.');
            const target=this.tree.managementTarget(message.type==='tree.manage'?{id:message.id}:{index:message.indexId});
            if (!this.deps.focusIndex) throw Error('Management cannot open from this window. Reload the window, then try again.');
            await this.deps.focusIndex(message.type==='tree.manage'?message.screen:'indexes',target);
            return;
        }
        if (message.type === 'management.open') {
            await vscode.commands.executeCommand('airk.management2.' + message.screen);
            return;
        }
        if (message.type === 'ready') { this.send(); return; }
        if (message.type === 'export' || message.type === 'evidence.export') {
            const snapshot = () => message.type === 'export' ? this.state.searchRead
                : message.target === 'source' ? message.id ? this.state.rows?.[message.id]?.opened : this.state.sourceOpen
                : this.state.evidence;
            const captured = snapshot(), panel = this.panel, generation = this.generation;
            const scope = this.bound();
            const current = () => !!panel && panel === this.panel && generation === this.generation
                && scope === this.bound()
                && captured === snapshot() && !this.disposed && vscode.workspace.isTrusted;
            const pages = captured && (captured === this.state.searchRead ? [this.state.searchRead, ...this.laterReads] : 'observation' in captured ? [captured.observation]
                : 'observations' in captured ? [...captured.observations] : [captured]);
            if (!pages?.length || !this.deps.exportEvidence || !current()) throw Error('There is nothing to export. Read the evidence again, then export it.');
            await this.deps.exportEvidence(pages, current);
            return;
        }
        if (message.type === 'help') {
            await vscode.commands.executeCommand('airk.management2.help');
            return;
        }
        if (message.type === 'impact.read' || message.type === 'impact.next') { await this.impactTools.run(message); return; }
        if (message.type === 'impact.attach') { await this.impactTools.attach(); return; }
        if (message.type === 'impact.export') {
            const pages = this.impactTools.observations(), scope = this.bound();
            const current = () => pages === this.impactTools.observations() && scope === this.bound() && !this.disposed && vscode.workspace.isTrusted;
            if (!pages.length || !this.deps.exportEvidence) throw new Error('Read the impact first, then export it.');
            await this.deps.exportEvidence([...pages], current);
            return;
        }
        if (message.type === 'impact.open') {
            await vscode.commands.executeCommand(IMPACT_COMMAND, 'workbench');
            return;
        }
        if (message.type === 'scoring.settings') {
            if (!vscode.workspace.isTrusted) throw new Error('Trust this workspace first.');
            if (!this.state.initialized || !this.state.scope) {
                throw new Error('Search the project before you review local scoring.');
            }
            const generation = this.generation;
            await vscode.commands.executeCommand('airk.management2.scoring');
            await this.refreshScoring(generation);
            return;
        }
        if (message.type === 'search') {
            if (message.kind === 'passages' || message.kind === 'documents') await this.searchNode(undefined, message.query, message.kind, message.scope);
            else await this.search(message.query, undefined, message.scope);
            return;
        }
        if (message.type === 'search.more') { await this.loadMore(); return; }
        if (message.type === 'search.clear') {
            this.searchRequest++; this.generation++;
            this.cancelRead();
            this.pages = undefined;
            this.state = { ...this.state, ...NO_RESULTS, generation: this.generation, busy: false, query: '', asked: undefined, sourceOpen: undefined };
            this.send(); return;
        }
        if (message.type === 'row.open') { await this.openPassage(message.id); return; }
        if (message.type === 'row.newer') { await this.openNewer(message.id); return; }
        if (message.type === 'row.close') { this.press(message.id); this.row(message.id, { opening: false, opened: undefined }, 'open'); return; }
        if (message.type === 'row.dismiss') { this.row(message.id, {}, message.action); return; }
        if (message.type === 'notice.close') {
            const { notices = [], problem } = this.state, at = notices.indexOf(message.text);
            this.state = { ...this.state, notices: notices.filter((_, index) => index !== at), problem: problem === message.text ? undefined : problem };
            this.send(); return;
        }
        if (message.type === 'collapse') {
            this.state = { ...this.state, collapsed: message.collapsed }; this.send();
            void Promise.resolve(this.context.globalState.update(CONVERSATION_COLLAPSED, message.collapsed)).catch(error =>
                this.deps.output.appendLine('AIRK Workbench could not remember the conversation choice: ' + messageOf(error)));
            return;
        }
        if (message.type === 'project') {
            if (!this.deps.host.windowScope.managementSelection?.()?.project_ids.includes(message.id)) throw new Error('This window no longer searches that project. Choose another one.');
            await vscode.commands.executeCommand('airk.workbench2.open', message.id);
            return;
        }
        if (message.type === 'setup.folders') { await vscode.commands.executeCommand('airk.management2.workspace'); return; }
        if (message.type === 'setup.next') {
            const step = this.step();
            if (step) await this.deps.setup?.next(step.id);
            return;
        }
        if (message.type === 'folders.close') { this.folderTicket++; this.state = { ...this.state, unindexed: undefined }; this.send(); return; }
        if (message.type === 'folders.find') { await this.findFolders(); return; }
        if (message.type === 'evidence.read' || message.type === 'evidence.check' || message.type === 'evidence.follow' || message.type === 'evidence.next') {
            await this.evidenceTools.run(message);
            return;
        }

        if (message.type === 'open') { await (message.target === 'source' ? this.openResult(message.id, true) : this.openFile(message.id)); return; }
        if (message.type === 'context' || message.type === 'pin') { await this.contextResult(message.id, message.type === 'pin', message.on); return; }
        if (message.type === 'index') {
            const missing = this.state.missing.find(item => item.root === message.root);
            if (!missing) throw new Error('This folder is no longer listed as not indexed. Search again.');
            await (this.deps.openIndexing ? this.deps.openIndexing(missing.root) : vscode.commands.executeCommand('airk.management2.indexes'));
            return;
        }
        if (message.type === 'composer.prompt') {
            if (message.text !== this.state.composer.prompt) this.composer({ prompt: message.text });
            else this.send();
            return;
        }
        if (message.type === 'composer.instructions') { this.composer(instructionOf(message.base, message.activity)); return; }
        if (message.type === 'composer.folder') {
            if (!this.folders().includes(message.path)) throw new Error('That folder is no longer open in this window. Choose another one.');
            this.chosenFolder = message.path;
            this.composer({ clients: this.state.composer.clients.map(client => ({ ...client, workingDirectory: message.path })) });
            return;
        }
        if (message.type === 'page.left') {
            this.recordPageEpoch++;
            this.transfers.clear(this.currentProject());
            this.send();
            this.leaveFile();
            return;
        }
        if (message.type === 'composer.left') {
            const { preparing, preview } = this.state.composer;
            if (!preparing && !preview) return;
            // Send stays off until the person has seen what goes out.
            this.cancelPreview();
            this.turn({ preview: undefined, previewStale: false, problem: LEFT_EARLY });
            return;
        }
        if (message.type === 'composer.skill') {
            this.composer({ skillName: message.name, skillText: message.text }); return;
        }
        if (message.type === 'composer.helpChat') {
            this.composer({ helpChat: message.enabled }); return;
        }
        if (message.type === 'composer.context') {
            this.composer({ contextEnabled: message.enabled }); return;
        }
        if (message.type === 'composer.budget') {
            this.composer({ attachmentBudgetBytes: message.bytes }); return;
        }
        if (message.type === 'composer.client') {
            const client = this.state.composer.clients.find(row => row.id === message.id);
            if (client) {
                const { selectedClient, clients, permission } = this.state.composer;
                const lost = !clients.some(row => row.id === selectedClient && row.executable !== 'Unknown');
                const held = lost ? this.heldPermission ?? conversationPermission(permission) : undefined;
                this.heldPermission = undefined;
                const ticket = ++this.permissionTicket;
                this.chooseClient(client, clients);
                if (held) await this.restorePermission(held, client, () => ticket === this.permissionTicket && !this.disposed);
            }
            return;
        }
        if (message.type === 'composer.level' || message.type === 'composer.saveLevel' || message.type === 'composer.clearLevel'
            || message.type === 'composer.acknowledge' || message.type === 'composer.revoke') {
            await this.permissionPreference(message); return;
        }
        if (message.type === 'composer.permissions') {
            if (!this.nativePort().pendingPermissions) throw new Error('AIRK cannot read the waiting permission requests. Restart AIRK Workbench, then try again.');
            await this.readTurn(); return;
        }
        if (message.type === 'composer.answer') { await this.answerPermission(message.permissionId, message.choiceId); return; }
        if (message.type === 'composer.ask') {
            if (this.state.composer.permission) await this.permissionPreference({ type: 'composer.level', level: message.enabled ? 'ask_before_editing' : 'automatic' });
            else this.composer({ askBeforeEditing: message.enabled, readOnly: false }); return;
        }
        if (message.type === 'composer.history') {
            if (message.index >= this.state.composer.history.length) throw new Error('This earlier turn is no longer in the list. Choose another one.');
            this.composer({ history: this.state.composer.history.map((item, index) => index === message.index ? { ...item, kept: message.kept } : item) }); return;
        }
        if (message.type === 'composer.item') {
            const { items, changed } = editItem(this.state.composer, message.id, message.action, message);
            if (items === this.state.composer.items) this.turn({ changed });
            else this.composer({ items, changed });
            return;
        }
        if (message.type === 'composer.forget') { this.turn(forgetItems(this.state.composer)); return; }
        if (message.type === 'composer.check') { if (this.state.composer.itemsCheck === 'failed') this.checkItems(); return; }
        if (message.type === 'composer.open') {
            const item = this.state.composer.items.find(row => row.id === message.id);
            if (!item) throw new Error('This item is no longer in context.');
            await this.openFile(message.id, item);
            return;
        }
        if (message.type === 'composer.manageProfiles') { await vscode.commands.executeCommand('airk.management2.agents'); return; }
        if (message.type === 'composer.clients') { await this.refreshClients(); return; }
        if (this.state.feedback.submitting && (message.type === 'composer.preview' || message.type === 'composer.send')) return;
        if (message.type === 'composer.preview') { await this.preparePreview(); return; }
        if (message.type === 'composer.propose') {
            if (!includedContextItems(this.state.composer).length) { this.composer({ previewError: 'Preview and include context before proposing options.' }); return; }
            const query = this.state.query || 'the selected evidence';
            this.composer({ prompt: `Propose options for ${query}. Use only the selected context.` }); return;
        }
        if (message.type === 'composer.useDraft') {
            const labels = includedContextItems(this.state.composer).map(item => 'screen_context' in item.origin
                ? item.label : item.origin.source_relative_path + ':' + (item.lines?.first ?? 1));
            if (!labels.length) { this.composer({ previewError: 'Preview and include context before using it in a draft.' }); return; }
            this.composer({ prompt: `Use the selected evidence in a draft for: ${labels.join(', ')}` }); return;
        }
        if (message.type === 'composer.send') { await this.sendTurn(); return; }
        if (message.type === 'composer.stop') { await this.stopTurn(); return; }
        if (message.type === 'feedback.open') { await this.openFeedback(); return; }
        if (message.type === 'feedback.close') {
            const captured = ++this.feedbackGeneration;
            const { submitting } = this.state.feedback;
            this.state = { ...this.state, feedback: { ...this.state.feedback, open: false, review: undefined,
                consumedReviewId: undefined, duplicateWarningReviewId: undefined, confirmedDuplicateDigest: undefined,
                result: undefined, error: undefined, busy: false } };
            this.send();
            if (!submitting) {
                try { await this.native?.feedbackDiscard?.(); }
                catch (error) { if (captured === this.feedbackGeneration && !this.disposed) this.feedbackError(error); }
            }
            return;
        }
        if (message.type === 'feedback.confirmUncertain') {
            const feedback = this.state.feedback, review = feedback.review;
            if (!feedback.open || feedback.busy || review?.review_id !== message.reviewId
                || feedback.duplicateWarningReviewId !== message.reviewId || review.review_sha256 !== message.digest)
                throw new Error('This warning belongs to an earlier preview. Preview the feedback again.');
            this.state = { ...this.state, feedback: { ...feedback, confirmedDuplicateDigest: message.digest, error: undefined } };
            this.send(); return;
        }
        if (message.type === 'feedback.prepare') { await this.prepareFeedback(message); return; }
        if (message.type === 'feedback.submit') { await this.submitFeedback(message.reviewId); return; }
    }

    /** Something that the message goes out with changed. Its preview stays on view, marked as out of date, and cannot be sent. */
    private composer(change: Partial<ComposerState>): void {
        const { preview, preparing, previewStale, revision } = this.state.composer;
        this.cancelPreview();
        this.turn({ previewStale: previewStale || !!preview || !!preparing, problem: undefined, preview: preview?.blocked ? undefined : preview,
            ...change, revision: revision + 1, previewError: undefined, tooLarge: undefined });
    }
    /** What the page shows of the agent and its turn. The message that goes out stays the same. */
    private turn(change: Partial<ComposerState>): void {
        this.state = { ...this.state, composer: { ...this.state.composer, ...change } };
        this.send();
    }
    /** A failure belongs to what was asked. It never ends a search or a turn that goes on. */
    private refused(message: WebviewMessage, error: unknown): void {
        if (this.disposed || !this.panel) return;
        if (message.type.startsWith('composer.')) { this.turn({ problem: messageOf(error) }); return; }
        if (message.type.startsWith('feedback.')) { this.feedbackError(error); return; }
        if (message.type === 'search' || message.type === 'tree.search') { this.searchFailed(error); return; }
        this.state = { ...this.state, problem: message.type === 'open' ? readFailure(error, 'opening this file').message : messageOf(error) };
        this.send();
    }
    private async findFolders(): Promise<void> {
        const ticket = ++this.folderTicket;
        this.state = { ...this.state, unindexed: { loading: true } };
        this.send();
        let error: string | undefined, missing = this.state.missing;
        try { ({ missing } = await this.workspaceIndexes()); }
        catch (reason) { error = messageOf(reason); }
        if (ticket !== this.folderTicket || this.disposed) return;
        this.state = { ...this.state, missing, unindexed: { error } };
        this.send();
    }

    /** Adds a passage, or takes it back. Without `on`, the passage changes over. The last press decides, also while the passage is read. */
    private async contextResult(id: string, pin: boolean, on?: boolean): Promise<void> {
        const result = this.location(id);
        if (!result) throw new Error('This result is no longer in the list. Search again to add it.');
        const passage = passageOf(result), items = () => [...this.state.composer.items];
        const held = itemOf(items(), passage), active = !!held && !held.removed, waiting = this.adding.get(passage);
        const pinned = (value: boolean) => this.composer({ items: items().map(item => item === held ? { ...item, pinned: value } : item) });
        const refuse = (reason: RowProblem, rows: Iterable<string> = [id]) => {
            let shown = false;
            for (const row of rows) shown = this.row(row, { adding: false }, 'add', reason) || shown;
            if (shown) return;
            this.state = { ...this.state, notices: [...this.state.notices ?? [], notAdded(result, reason.message)] };
            this.send();
        };
        if (!(on ?? !(pin ? active && held.pinned || waiting?.pinned : active || waiting))) {
            if (waiting && pin) { waiting.pinned = false; for (const row of waiting.rows) this.row(row, { pinning: false }); }
            else if (waiting) { this.adding.delete(passage); for (const row of waiting.rows) this.row(row, { adding: false }, 'add'); }
            if (active && pin) pinned(false);
            else if (active) this.composer({ items: draftItems.remove(items(), held.id).items });
            return;
        }
        if (held) {
            if (active) { if (pin && !held.pinned) pinned(true); }
            else {
                const restored = draftItems.restore(items(), held.id, pin);
                if (restored.outcome === 'full') { refuse({ message: CONTEXT_FULL }); return; }
                this.composer({ items: restored.items });
            }
            this.row(id, {}, 'add');
            return;
        }
        // The passage is read once, also when it is on view twice.
        if (waiting && this.location(waiting.row.id)) {
            waiting.pinned ||= pin;
            waiting.rows.add(id);
            for (const row of waiting.rows) this.row(row, { adding: true, pinning: waiting.pinned, kept: undefined }, 'add');
            return;
        }
        pin ||= !!waiting?.pinned;
        if (!draftItems.room(items(), id)) { refuse({ message: CONTEXT_FULL }); return; }
        const ask = { pinned: pin, row: result, rows: new Set([id]) }, wanted = () => this.adding.get(passage) === ask;
        this.adding.set(passage, ask);
        this.row(id, { adding: true, pinning: pin, kept: undefined }, 'add');
        let read: Awaited<ReturnType<WorkbenchSearchPanel['readPassage']>>;
        try {
            read = await this.readPassage(result, undefined, true);
        } catch (error) {
            if (!wanted()) return;
            this.adding.delete(passage);
            refuse(this.problemOf(id, error), ask.rows);
            return;
        }
        if (!wanted()) return;
        this.adding.delete(passage);
        // The same passage or others may have arrived meanwhile.
        const added = draftItems.add(items(), { id: items().some(row => row.id === id) ? randomBytes(16).toString('hex') : id, nativeId: randomBytes(16).toString('hex'),
            label: result.name, origin: read.place.origin, sourceHash: read.place.contentHash, passage, lines: { first: result.startLine, last: read.last },
            file: { folder: result.indexName, root: result.root, relative: result.relative },
            originalText: read.text, text: read.text, edit: 'original', removed: false, pinned: ask.pinned, truncated: read.truncated, revision: read.place.origin.publication.token });
        if (added.outcome === 'full') { refuse({ message: CONTEXT_FULL }, ask.rows); return; }
        this.composer({ items: added.items });
        for (const row of ask.rows) this.row(row, { adding: false, kept: read.truncated ? Buffer.byteLength(read.text, 'utf8') : undefined }, 'add');
    }
    /** Reads the exact lines of a result. With `keep`, a later search does not end the read. */
    private async readCitedSource(result: SearchLocation, bytes?: number, keep = false, current = false) {
        const panel = this.panel, generation = this.generation, listed = this.location(result.id)?.origin.publication.token;
        if (!vscode.workspace.isTrusted || this.disposed || !panel || !keep && (result.generation !== generation
            || !listed)) throw new Error('This result is no longer in the list. Search again to add it.');
        const open = this.deps.host.windowScope.readRoute()?.state === 'workspace';
        const projects = result.origin.project_ids;
        // A workspace default is known from its answers: to the last search, and to the last evidence read.
        const admitted = open ? [this.state.scope, this.evidenceTools.selection] : [this.combinedScopeArguments()];
        const covers = (ids: unknown, wanted: readonly string[]) => Array.isArray(ids) && wanted.every(id => ids.includes(id));
        if (!open && !projects.length || !admitted.some(scope => covers(scope?.index_ids, [result.indexId]) && covers(scope?.project_ids, projects))) {
            throw new Error('This result is outside what this window searches now. Search again.');
        }
        const input: EvidenceRequest = citationRead({ path: result.relative, revision: result.origin.publication.token,
            hash: result.contentHash, start: result.startLine, end: result.endLine });
        input.arguments = { ...input.arguments, ...originArgs(result.origin), ...(bytes ? { max_bytes: bytes } : {}) };
        // Without a version, AIRK answers from the one that the index holds now.
        if (current) for (const named of ['revision', 'known_hash', 'origin_publication']) delete input.arguments[named];
        const transport = this.evidenceTransport(open && !projects.length ? result.indexId : undefined);
        const binding = this.bound();
        try {
            const response = await readEditorEvidence(transport, input, {
                index_ids: [result.indexId], project_ids: projects, member_availability: 'report',
            }, 30_000);
            if (!vscode.workspace.isTrusted || this.disposed || panel !== this.panel
                || binding !== this.bound()
                || !keep && (generation !== this.generation || this.location(result.id)?.origin.publication.token !== listed)) {
                throw new Error("A newer search replaced this result, or the window's folders changed. Search again.");
            }
            return response;
        } finally { transport.close(); }
    }

    private async readPassage(result: SearchLocation, bytes?: number, keep = false) {
        const { observation } = await this.readCitedSource(result, bytes, keep);
        try { return { ...this.citedPassage(result, observation), observation, place: result }; }
        catch (error) {
            // A read that AIRK refused as a whole says nothing about the version.
            if (!Array.isArray(toolBody(observation.response).members)) throw new PassageReadError(observation, error);
            // The index keeps only its newest version. An unchanged file holds the same lines there, and a search result keeps the text that it found.
            const now = await this.currentPlace(result, bytes, keep), refusal = memberRefusal(observation);
            if (now && result.contentHash === now.place.contentHash) return { ...this.citedPassage(now.place, now.observation), observation: now.observation, place: now.place };
            if (result.passage !== undefined && (now || refusal && refusal.retryable !== true)) {
                return { text: result.passage, truncated: false, last: result.endLine, observation, place: result, note: now ? PASSAGE_OUT_OF_DATE : PASSAGE_UNCONFIRMED };
            }
            throw now ? new SupersededRead(observation, now.place) : new PassageReadError(observation, error);
        }
    }
    /** The same lines in the version that the index holds now. */
    private async currentPlace(result: SearchLocation, bytes?: number, keep = false): Promise<{ place: SearchLocation; observation: EvidenceObservation } | undefined> {
        let observation: EvidenceObservation;
        try { ({ observation } = await this.readCitedSource(result, bytes, keep, true)); } catch { return undefined; }
        const payload = toolBody(observation.response), now = currentVersion(payload, result.indexId);
        if (!now || now.revision === result.origin.publication.token && now.hash !== result.contentHash) return undefined;
        const [entry] = record(payload.publication_vector).members as unknown[], publication = record(entry).publication as SearchLocation['origin']['publication'];
        return { observation, place: { ...result, passage: undefined, contentHash: now.hash, origin: { ...result.origin, publication } } };
    }
    private citedPassage(result: SearchLocation, observation: EvidenceObservation): { text: string; truncated: boolean; last: number } {
        const payload = toolBody(observation.response);
        const members = Array.isArray(payload.members) ? payload.members.map(record) : [];
        if (members.length && (members.length !== 1 || members[0].index_id !== result.indexId)) throw new Error('AIRK answered for another folder than the one of this passage. Search again.');
        const memberResult = members.length ? record(members[0].result) : payload;
        const structured = record(memberResult.structuredContent);
        const nested = Object.keys(structured).length ? structured : memberResult;
        const hit = Array.isArray(nested.hits) ? nested.hits[0] : undefined;
        if (!hit || typeof hit !== 'object' || typeof (hit as Record<string, unknown>).text !== 'string') throw new Error('AIRK found no text for this passage. Search again.');
        const row = hit as Record<string, unknown>;
        const citation = record(row.citation);
        if (citation.path !== undefined && citation.path !== result.relative) throw new Error('AIRK answered for another file than the one of this passage. Search again.');
        if (citation.publication !== undefined && citation.publication !== result.origin.publication.token) throw new Error('This file was indexed again after the search. Search again.');
        // A long passage comes back with the lines that fit.
        const end = citation.end_line, last = row.truncated === true && Number.isSafeInteger(end) && Number(end) >= result.startLine && Number(end) <= result.endLine
            ? Number(end) : result.endLine;
        return { text: String(row.text), truncated: row.truncated === true, last };
    }
    private chooseClient(client: import('./contracts').ComposerClient | undefined, clients: ComposerState['clients']): void {
        const previous = this.state.composer;
        const same = !previous.selectedClient || previous.selectedClient === client?.id;
        const prior = previous.permission;
        const permission = same && prior?.requested.source === 'draft'
            && prior.policy.settings_revision === client?.permission?.policy.settings_revision ? { ...prior, action_token: client?.permission?.action_token } : client?.permission;
        const ask = permission ? permission.effective === 'ask_before_editing'
            : Boolean(client?.editModes.includes('ask_before_editing') && (!client.editModes.includes('automatic') || (same && previous.askBeforeEditing)));
        this.composer({ clients, selectedClient: client?.id ?? '', permission, askBeforeEditing: ask,
            permissionUnknown: !!client && this.unknownPermissions.has(client.id), permissionChanged: false, replacedAgent: undefined });
    }

    private async restorePermission(held: ConversationPermission, client: ComposerState['clients'][number], current: () => boolean): Promise<void> {
        const policy = client.permission?.policy;
        const replacement = client.id !== held.agent;
        this.composer({ permission: undefined, permissionUnknown: true });
        try {
            if (!policy) throw Error('Missing permission policy');
            const { agent, saved_level: saved } = policy;
            const reconsider = replacement || (saved ?? null) !== held.saved;
            const cap = reconsider ? saved ?? 'full_access' : 'full_access';
            const before = reconsider ? held.effective ?? held.level : held.level;
            const level = cap === 'ask_before_editing' || cap === 'automatic' && before === 'full_access' ? cap : before;
            const review = await this.nativePort().permission?.(agent, level);
            if (!review || review.policy.settings_revision !== policy.settings_revision) throw Error('Permission policy changed');
            if (!current()) return;
            this.heldPermission = undefined;
            this.composer({ permission: review, permissionUnknown: false, askBeforeEditing: review.effective === 'ask_before_editing',
                permissionChanged: level !== held.level || (review.effective ?? null) !== held.effective,
                replacedAgent: replacement ? held.agent : undefined });
        } catch {
            if (!current()) return;
            this.heldPermission = held;
            this.turn({ permissionUnknown: true });
        }
    }

    private async permissionPreference(message: Extract<WebviewMessage, { type: 'composer.level' | 'composer.saveLevel' | 'composer.clearLevel' | 'composer.acknowledge' | 'composer.revoke' | 'composer.permissions' }>): Promise<void> {
        const composer = this.state.composer;
        if (composer.permissionUnknown || turnRunning(composer) || composer.sending) return;
        if (message.type === 'composer.level' && message.level === 'read_only') {
            const client = composer.clients.find(row => row.id === composer.selectedClient);
            if (!client?.editModes.includes('read_only') || composer.changingPermission) return;
            this.permissionTicket++;
            this.heldPermission = undefined;
            this.composer({ readOnly: true, permission: client.permission, permissionChanged: false, replacedAgent: undefined });
            return;
        }
        if (composer.readOnly && message.type === 'composer.saveLevel') return;
        const current = composer.permission, native = this.nativePort();
        if (!current || !native.permission || !native.updatePermission) throw new Error('Press Refresh agents to read the permission again.');
        const { agent, settings_revision } = current.policy;
        const change: import('../generated/i2').PermissionChange | undefined = message.type === 'composer.saveLevel' ? { action: 'save', level: current.requested.level }
            : message.type === 'composer.clearLevel' ? { action: 'clear' }
            : message.type === 'composer.acknowledge' ? { action: 'acknowledge_full_access' }
            : message.type === 'composer.revoke' ? { action: 'revoke_full_access' } : undefined;
        if (change?.action === 'acknowledge_full_access') {
            const panel = this.panel, generation = this.generation;
            const authorized = () => !!panel && panel === this.panel && panel.visible && !this.disposed
                && vscode.workspace.isTrusted && generation === this.generation && this.state.composer.permission === current
                && this.state.composer.selectedClient === agent;
            if (!authorized()) return;
            const answer = await vscode.window.showWarningMessage('Full access lets the agent edit files and run commands without asking.',
                { modal: true, detail: 'Acknowledge this risk in your AIRK owner settings. You can revoke it in Agent profiles.' }, 'Acknowledge Full access');
            if (answer !== 'Acknowledge Full access' || !authorized()) return;
        }
        const ticket = ++this.permissionTicket, latest = () => !this.disposed && ticket === this.permissionTicket;
        const forMessage = current.requested.source === 'draft' ? current.requested.level : undefined;
        const level = message.type === 'composer.level' && message.level !== 'read_only' ? message.level : undefined;
        this.permissionChanges.push(agent);
        this.composer({ changingPermission: true });
        const done = (next: Partial<ComposerState>) => { if (latest()) this.composer({ ...next, changingPermission: false }); };
        const shown = (permission: typeof current): Partial<ComposerState> => ({ permission, askBeforeEditing: permission.effective === 'ask_before_editing' });
        let saved: typeof current | undefined, next: typeof current;
        try {
            saved = change && await native.updatePermission(current, change);
            next = saved ?? await native.permission(agent, level ?? forMessage);
        } catch (error) {
            // The next try needs the setting as it is now, and the page shows that one.
            const present = change && await native.permission(agent, forMessage).catch(() => undefined);
            if (change && !present) {
                // What is on view may be out of date, so it is not used until the agents are read again.
                this.unknownPermissions.set(agent, this.clientTicket);
                done({ permissionUnknown: this.unknownPermissions.has(this.state.composer.selectedClient), problem: UNCHANGED.includes(codeOf(error) ?? '') ? 'The permission was not changed. Press Refresh agents before you try again.'
                    : 'The change could not be confirmed. Press Refresh agents to see the setting that is in effect.' });
                return;
            }
            done({ ...(present ? shown(present) : {}), problem: present && present.policy.settings_revision !== settings_revision
                ? 'The change could not be confirmed. The setting that is in effect now is shown.' : 'The permission was not changed. Try again.' });
            return;
        }
        let unread = false;
        if (forMessage && (change?.action === 'acknowledge_full_access' || change?.action === 'revoke_full_access')) {
            next = await native.permission(agent, forMessage).catch(() => { unread = true; return next; });
        }
        const permission = saved;
        done({ ...shown(next), ...(level ? { readOnly: false } : {}), permissionChanged: false, replacedAgent: undefined, ...(permission ? { clients: this.state.composer.clients.map(client => client.id === agent ? { ...client, permission } : client) } : {}),
            ...(unread ? { problem: 'The change is saved. The permission for this message could not be read, so choose it again.' } : {}) });
    }

    private async readTurnActivity(): Promise<void> {
        const turn=this.state.composer.turn, owner=this.deps.host.windowScope, panel=this.panel;
        const live=owner.managementSelection?.(), address=turn?.recording_address;
        if (!turn || !live || !panel) return;
        const click=turn.receipt.click_id, scope=owner.identity(), version=++this.activityGeneration;
        const current=()=>{
            const now=this.state.composer.turn;
            return version===this.activityGeneration && vscode.workspace.isTrusted && this.panel===panel && scope===owner.identity() && !!now
                && now.receipt.owner_id===turn.receipt.owner_id && now.receipt.conversation_id===turn.receipt.conversation_id
                && now.receipt.click_id===click && (now.receipt.read_scope_id===owner.searchScopeSummary().scopeIdentity || !!owner.sameFolders?.(now.receipt.read_scope_id))
                && now.recording_address?.session_id===address?.session_id && now.recording_address?.index_id===address?.index_id;
        };
        if (!current()) return;
        if (!address || !live.index_ids.includes(address.index_id)) {
            this.state={...this.state,turnActivity:{click,version,notice:'Recording is off or unavailable in the current scope.'}};this.send();return;
        }
        const show=(value:Partial<NonNullable<SearchState['turnActivity']>>)=>{
            const held=this.state.turnActivity?.click===click ? this.state.turnActivity : undefined;
            this.state={...this.state,turnActivity:{page:held?.page,more:held?.more,...value,click,version}};this.send();
        };
        // What was read stays on view during the next read.
        show({reading:true});
        const session=new AirkctlToolSession(this.deps.session,{window:true,requireWindowScope:live},{
            windowReadScope:()=>owner.retryScope(),windowReadFailed:code=>owner.refused(code),
        });
        try {
            const pages:unknown[]=[];
            let cursor:string|undefined;
            do {
                const response=await session.request('tools/call',{name:'trail_query',arguments:{
                    session:address.session_id,recording_index:address.index_id,capture:'outline',limit:100,...(cursor && {cursor})}},30000);
                if (!current()) return;
                const body=evidencePayload(response);
                if (!body || body.schema!=='airk.workbench.trail-query/1' || record(response).isError) throw Error('The activity of this turn could not be read.');
                const page=record(body.result);
                pages.push(page);
                cursor=typeof page.next_cursor==='string' && page.next_cursor ? page.next_cursor : undefined;
            } while (cursor && pages.length<TRAIL_PAGES);
            const page=turnActivityPage(turn,joinTrailPages(turn,pages));
            const observed=await this.nativePort().pendingPermissions?.(), latest=observed?.turn;
            if (!current()) return;
            if (!latest || latest.receipt.read_scope_id!==turn.receipt.read_scope_id || latest.receipt.owner_id!==turn.receipt.owner_id
                || latest.receipt.click_id!==click || latest.receipt.conversation_id!==turn.receipt.conversation_id
                || latest.recording_address?.index_id!==address.index_id || latest.recording_address?.session_id!==address.session_id) {
                throw Error('This turn changed while its activity was read. Try again.');
            }
            // The read of the turn took its news with it, so the page shows that too. It comes last: an ended turn is read once more.
            show({page,more:!!cursor});
            this.observed(observed);
        } catch(error) {
            if(current()) show({failure:failureOf(error).transport ? 'AIRK could not reach its local service.' : messageOf(error)});
        } finally {session.close();}
    }
    /** Shows what a read of the turn found. Only a turn of these folders says what it says. */
    private observed(result: Awaited<ReturnType<NonNullable<WorkbenchNativePort['pendingPermissions']>>>): void {
        const { composer } = this.state, hidden = composer.earlierScope, waits = new Set(result.permissions.map(row => row.permission_id));
        const unsure = [...this.unsureAnswers], lost = unsure.some(id => waits.has(id));
        this.unsureAnswers.clear();
        const ended = result.turn.phase === 'terminal';
        this.turn({ turn: result.turn, transcript: hidden ? undefined : result.transcript, pendingPermissions: hidden || ended ? [] : result.permissions,
            sending: false, unconfirmed: false, lost: false, answering: (composer.answering ?? []).filter(id => !unsure.includes(id)),
            ...(composer.hint === SEND_UNCONFIRMED || composer.hint === READ_AGAIN || ended ? { hint: undefined } : {}),
            ...(unsure.length ? { problem: lost ? ANSWER_LOST : composer.problem === ANSWER_UNCONFIRMED ? undefined : composer.problem } : {}) });
        if (!turnRunning(this.state.composer)) this.turnEnded(result);
        this.maybeReadTurnActivity(result.turn);
    }
    private maybeReadTurnActivity(turn: import('../generated/i2').WorkbenchTurnSnapshot): void {
        if (this.state.composer.earlierScope || !turn.recording_address) return;
        const finished = turn.phase === 'terminal' && turn.stop_status !== 'stopping';
        const key = turn.receipt.click_id + ':' + (finished ? 'terminal' : 'live');
        if (this.activityAutoRead === key) return;
        // A read that is still pending belongs to its own turn. It holds up neither the next turn nor the last read of an ended one.
        if (!finished && this.state.turnActivity?.click === turn.receipt.click_id) return;
        this.activityAutoRead = key;
        void this.readTurnActivity();
    }
    private turnEnded({ turn, transcript }: Awaited<ReturnType<NonNullable<WorkbenchNativePort['pendingPermissions']>>>): void {
        const click = turn.receipt.click_id;
        if (this.endedTurn === click) return;
        this.endedTurn = click;
        this.unsureAnswers.clear();
        const { submission, history, prompt, earlierScope, problem } = this.state.composer;
        const over = { answering: [], stopping: false, ...(TURN_PROBLEMS.includes(problem ?? '') ? { problem: undefined } : {}) };
        if (earlierScope) {
            // The next turn starts with the folders that the window has now.
            this.closeNative();
            this.turn({ ...over, checked: false });
            return;
        }
        const sent = submission?.preview.request?.prompt ?? '';
        const said = [...(sent ? [{ role: 'user' as const, text: sent, kept: false }] : []),
            ...(transcript?.text ? [{ role: 'assistant' as const, text: transcript.text, kept: false, agent: submission?.client.id }] : [])];
        // An answered message is done. After a stop or a failure it stays, to be sent again.
        this.composer({ ...over, history: [...history, ...said].slice(-KEPT_HISTORY), preview: undefined, previewStale: false,
            ...(turn.terminal_kind === 'completed' && prompt === sent ? { prompt: '' } : {}) });
    }
    /** Reads the turn until it ends. A read that fails is made again, and the page says so meanwhile. Answers whether the turn was read. */
    private async readTurn(lostObservation?: () => void): Promise<boolean> {
        clearTimeout(this.permissionTimer);
        const native = this.nativePort(), { submission, turn, unconfirmed } = this.state.composer;
        if (!native.pendingPermissions || !turn && !unconfirmed) return false;
        const ticket = ++this.turnTicket;
        const current = () => !this.disposed && ticket === this.turnTicket && this.state.composer.submission === submission;
        const again = (wait: number) => {
            clearTimeout(this.permissionTimer);
            if (this.panel) this.permissionTimer = setTimeout(() => { void this.readTurn(); }, wait);
        };
        let result: Awaited<ReturnType<typeof native.pendingPermissions>>;
        try {
            result = await native.pendingPermissions();
        } catch (error) {
            if (!current()) return false;
            if (codeOf(error) === 'workbench_turn_lost') {
                const ended = this.state.composer.turn;
                if (ended && !turnRunning({ ...this.state.composer, lost: false })) {
                    // AIRK already said that the turn ended, so a session that is gone afterwards changes nothing.
                    this.turn({ pendingPermissions: [], hint: undefined });
                    this.turnEnded({ turn: ended, permissions: [], transcript: this.state.composer.transcript });
                    return false;
                }
                lostObservation?.();
                this.unsureAnswers.clear();
                this.turn({ sending: false, unconfirmed: false, lost: true, stopping: false, pendingPermissions: [], answering: [], hint: undefined, problem: TURN_LOST });
                return false;
            }
            this.turn({ hint: unconfirmed ? SEND_UNCONFIRMED : READ_AGAIN });
            again(Math.min(15_000, 1000 * 2 ** Math.min(++this.turnFailures, 4)));
            return false;
        }
        if (!current()) return false;
        this.turnFailures = 0;
        this.observed(result);
        if (turnRunning(this.state.composer)) again(result.turn.phase === 'uncertain' ? 5000 : 1000);
        return true;
    }
    private async answerPermission(permissionId: string, choiceId: string): Promise<void> {
        const native = this.nativePort(), { submission, answering = [], pendingPermissions = [] } = this.state.composer;
        if (!native.answerPermission) throw new Error('AIRK cannot send this answer to the agent. Restart AIRK Workbench, then try again.');
        if (answering.includes(permissionId)) return;
        if (!pendingPermissions.find(row => row.permission_id === permissionId)?.options.some(option => option.choice_id === choiceId))
            throw new Error('The agent no longer waits for this answer.');
        const live = () => !this.disposed && this.state.composer.submission === submission && turnRunning(this.state.composer);
        const settled = () => (this.state.composer.answering ?? []).filter(id => id !== permissionId);
        const asks = () => this.state.composer.pendingPermissions?.some(row => row.permission_id === permissionId);
        this.turn({ answering: [...answering, permissionId], problem: undefined, hint: undefined });
        let failure: unknown;
        try { await native.answerPermission(permissionId, choiceId); }
        catch (error) { failure = error; }
        if (!live()) return;
        if (!failure) {
            this.turn({ answering: settled(), pendingPermissions: this.state.composer.pendingPermissions?.filter(row => row.permission_id !== permissionId), hint: ANSWER_ARRIVED });
            await this.readTurn();
            return;
        }
        // The turn knows whether the agent still waits. An answer is never sent again without a press.
        const read = await this.readTurn();
        if (!live()) return;
        if (!read) {
            this.unsureAnswers.add(permissionId);
            this.turn({ problem: ANSWER_UNCONFIRMED });
            return;
        }
        const code = codeOf(failure), expired = code === 'workbench_permission_stale', again = !expired && asks();
        this.turn({ answering: settled(), problem: again ? code === 'workbench_permission_choice_refused' ? 'That answer was refused. Choose another one.' : ANSWER_LOST
            : expired ? 'The permission request changed or expired.' : 'The agent no longer waits for this answer.' });
    }

    /** Looks for the agents again. The chosen agent and the message stay, and so does a preview that still holds. */
    private async refreshClients(): Promise<void> {
        const ticket = ++this.clientTicket, changes = this.permissionChanges.length;
        this.turn({ checking: true, checkFailed: false, problem: undefined });
        let read: ComposerState['clients'];
        try {
            read = await this.nativePort().clients();
        } catch (error) {
            if (ticket !== this.clientTicket || this.disposed) return;
            this.composer({ checking: false, checked: true, checkFailed: true, clients: [], problem: 'Could not check the agents. ' + messageOf(error) });
            return;
        }
        if (ticket !== this.clientTicket || this.disposed) return;
        const { clients: shown, selectedClient: chosen, permission } = this.state.composer, before = shown.find(client => client.id === chosen);
        // A permission that was changed during the check is newer than the one in the reply.
        const changed = new Set(this.permissionChanges.slice(changes));
        const clients = read.map(client => changed.has(client.id) ? { ...client, permission: shown.find(row => row.id === client.id)?.permission ?? client.permission } : client);
        // Only a person without an agent gets one. Another choice is never replaced, also when its agent is gone.
        const next = chosen ? clients.find(client => client.id === chosen) : clients.find(client => client.capabilitiesVerified) ?? clients.find(client => client.executable !== 'Unknown');
        const same = before && next && next.version === before.version && next.capabilitiesVerified === before.capabilitiesVerified && next.workingDirectory === before.workingDirectory
            && next.editModes.join() === before.editModes.join() && next.permission?.policy.settings_revision === before.permission?.policy.settings_revision;
        for (const [id, recorded] of [...this.unknownPermissions]) {
            if (recorded < ticket && read.some(row => row.id === id && !!row.permission)) this.unknownPermissions.delete(id);
        }
        const checked = { checking: false, checked: true, permissionUnknown: this.unknownPermissions.has(next?.id ?? chosen) };
        const held = this.heldPermission ?? (!same && conversationPermission(permission));
        if (next && held && !changed.has(next.id)) {
            const choice = this.permissionTicket;
            const current = () => ticket === this.clientTicket && choice === this.permissionTicket && !this.disposed;
            this.turn({ clients });
            await this.restorePermission(held, next, current);
            if (ticket === this.clientTicket && !this.disposed) this.turn({ checking: false, checked: true });
        } else if (next && (same || changed.has(next.id))) {
            this.turn({ ...checked, clients, permission: permission && { ...permission, action_token: next.permission?.action_token } });
        }
        else if (next) { this.chooseClient(next, clients); this.turn(checked); }
        else {
            if (held) this.heldPermission = held;
            this.composer({ ...checked, clients, selectedClient: chosen, permission: undefined,
                permissionUnknown: !!held || checked.permissionUnknown });
        }
    }
    /** Preview names the folders that the agent may read. Without a search they are read here. */
    private async readScope(): Promise<import('../generated/i2').SelectedScopeObservation> {
        const owner = this.deps.host.windowScope, project = this.currentProject();
        if (!this.selectedScope() && project) {
            const transport = this.evidenceTransport();
            try {
                // In a window with one folder, AIRK names the folders only in the answer that also says whether they are watched.
                const { payload } = await readEditorEvidence(transport, { tool: 'airk_query_scope', arguments: { view: 'indexes', project_id: project, include_watch: true, limit: 1, max_bytes: 4096 } }, {}, 30_000);
                owner.observeSelectedScope?.(payload.selection);
            } finally { transport.close(); }
        }
        const scope = this.selectedScope();
        if (!scope) throw new Error(project ? 'AIRK could not confirm the folders of this window. Preview again.' : 'Choose folders for this window first.');
        return scope;
    }
    /** AIRK can know of other folders before this window does. Its refusal then counts like that of a read. */
    private async asked<T>(answer: Promise<T>): Promise<T> {
        try { return await answer; }
        catch (error) {
            const owner = this.deps.host.windowScope;
            if (codeOf(error) === 'workbench_scope_changed' && await owner.follow?.() !== 'same') owner.refused?.('scoped_read_unavailable');
            throw error;
        }
    }
    private requireCheckedItems(): void {
        const { itemsCheck } = this.state.composer;
        if (itemsCheck) throw new Error(itemsCheck === 'no_folders' ? 'Choose folders for this window first.' : ITEMS_UNCONFIRMED);
    }
    private async preparePreview(): Promise<void> {
        const captured = ++this.previewGeneration, { preview: prior, previewStale } = this.state.composer;
        // A review that is out of date stays on view until the next one replaces it.
        const shown = previewStale && prior ? { preview: prior, previewStale: true } : { preview: undefined, previewStale: false };
        this.turn({ preparing: true, ...shown, previewError: undefined, tooLarge: undefined, problem: undefined });
        try {
            if (this.state.composer.itemsCheck === 'failed') this.checkItems();
            await this.itemsRead;
            if (captured !== this.previewGeneration || this.disposed) return;
            await this.followCatalog();
            if (captured !== this.previewGeneration || this.disposed) return;
            this.requireCheckedItems();
            const { helpChat, readOnly, permissionUnknown, permission } = this.state.composer;
            if (!helpChat && permissionUnknown) throw new Error('Press Refresh agents to read the permission again.');
            if (!helpChat && !readOnly && permission && !permission.effective) throw new Error('Choose a permission before you preview.');
            this.workingDirectory();
            if (!this.state.composer.clients.length) throw new Error('Choose an agent before you preview. If the list is empty, press Refresh agents.');
            const scope = await this.readScope();
            if (captured !== this.previewGeneration || this.disposed) return;
            const composer = this.state.composer, revision = composer.revision;
            const draft = draftFor(composer, scope);
            if (composer.readOnly && !draft.client?.editModes.includes('read_only'))
                throw new Error('Read only is unavailable for this agent. Choose another permission or agent.');
            const result = nativePreview(await this.asked(this.nativePort().prepare(draft, revision)));
            const scopeNames = result.previewBinding
                ? await this.deps.host.windowScope.previewScopeNames?.(result.previewBinding.scope) : undefined;
            if (captured !== this.previewGeneration || revision !== this.state.composer.revision || this.state.composer.selectedClient !== composer.selectedClient
                || this.state.composer.askBeforeEditing !== composer.askBeforeEditing) return;
            if (result.request) {
                const actual = previewBytes(result), disclosed = receiptAttachmentBytes(result);
                if (disclosed !== actual) throw new Error('The size of the prepared message does not match its text. Preview this turn again.');
            }
            const bound = { ...result, scopeNames, draftRevision: revision, clientId: composer.selectedClient,
                askBeforeEditing: composer.askBeforeEditing, permission: composer.permission, readOnly: composer.readOnly, draftDigest: this.digestDraft(composer, scope) };
            this.turn({ preparing: false, preview: bound, previewStale: false, consumedPacketId: undefined, previewError: undefined });
        } catch (error) {
            if (captured !== this.previewGeneration || this.disposed) return;
            this.turn({ preparing: false, ...shown, ...(error instanceof WorkbenchRequestTooLargeError
                ? { tooLarge: { required: error.required, allowed: error.allowed } } : { previewError: messageOf(error) }) });
        }
    }
    /** Nothing went out. The person sees the new preview and decides again. */
    private async previewAgain(): Promise<void> {
        await this.preparePreview();
        if (this.state.composer.preview && !this.state.composer.previewError) this.turn({ problem: PREVIEWED_AGAIN });
    }
    private async sendTurn(): Promise<void> {
        if (this.state.composer.sending) return;
        if (turnRunning(this.state.composer)) throw new Error('A turn is still running. Stop it, or wait until it ends.');
        this.workingDirectory();
        if (this.state.composer.previewStale) throw new WorkbenchOwnerError('workbench_packet_binding_mismatch', 'The message changed after the preview. Preview it again before you send it.');
        const preview = this.state.composer.preview, client = this.state.composer.clients.find(item => item.id === this.state.composer.selectedClient);
        if (!preview?.request || preview.blocked) throw new Error(preview?.blocked ? 'This preview is blocked. Change the message or its context, then preview again.' : 'Preview this turn before you send it.');
        if (!client) throw new Error('Choose an agent before you send.');
        if (!client.capabilitiesVerified) throw new Error('AIRK could not check what this agent can do. Press Refresh agents, then preview again.');
        const editMode = composerEditMode(preview.request.skill, this.state.composer.askBeforeEditing, this.state.composer.permission, this.state.composer.readOnly);
        if (editMode === 'full_access' && this.state.composer.permission?.policy.full_access_acknowledged !== true)
            throw new Error('Acknowledge the Full access warning before you send.');
        if (!client.editModes.includes(editMode) || editMode === 'ask_before_editing' && !client.permissionRelay) {
            const required = editMode === 'read_only' ? 'Read only'
                : editMode === 'ask_before_editing' ? 'Ask before editing' : 'automatic edits';
            throw new Error(`This agent does not support ${required}. Choose another agent or another permission.`);
        }
        if (previewBytes(preview) !== receiptAttachmentBytes(preview)
            || createHash('sha256').update(preview.request.attachment_utf8, 'utf8').digest('hex') !== preview.request.packet_sha256) throw new Error(PREVIEW_DIFFERS);
        const scope = preview.previewBinding?.scope;
        const live = record(this.deps.host.windowScope.retryScope());
        if (scope && live.scope_identity !== scope.selection.scope_identity && this.deps.host.windowScope.sameFolders?.(scope.selection.scope_identity)) {
            await this.previewAgain();
            return;
        }
        if (!scope || live.scope_identity !== scope.selection.scope_identity)
            throw new WorkbenchOwnerError('workbench_scope_changed', "The window's folders changed after the preview. Preview again before you send.");
        if (preview.draftRevision !== this.state.composer.revision || preview.clientId !== client.id || preview.askBeforeEditing !== this.state.composer.askBeforeEditing
            || preview.draftDigest !== this.digestDraft(this.state.composer, scope))
            throw new WorkbenchOwnerError('workbench_packet_binding_mismatch', 'The message changed after the preview. Preview it again before you send it.');
        this.validatePreview(preview, client, editMode, scope);
        if (this.state.composer.consumedPacketId === preview.request.packet_id) throw new Error('This preview was already sent. Preview again before you send another turn.');
        const generation = this.previewGeneration;
        const submission = { preview, client, askBeforeEditing: this.state.composer.askBeforeEditing };
        clearTimeout(this.permissionTimer);
        this.turnTicket++;
        this.turnFailures = 0;
        this.unsureAnswers.clear();
        const earlier = { turn: this.state.composer.turn, transcript: this.state.composer.transcript, lost: this.state.composer.lost, earlierScope: this.state.composer.earlierScope };
        this.turn({ sending: true, submission, preview: undefined, consumedPacketId: preview.request.packet_id, previewError: undefined, admissionWarnings: undefined,
            turn: undefined, transcript: undefined, lost: false, earlierScope: false, unconfirmed: false, stopping: false, pendingPermissions: [], answering: [], problem: undefined, hint: undefined });
        try {
            const turn = await this.asked(this.nativePort().send(submission.preview, submission.client, submission.askBeforeEditing));
            if (this.state.composer.submission !== submission) throw new Error('This turn was replaced before the agent confirmed it.');
            const receipt = turn.receipt;
            const binding = preview.binding;
            if (receipt.adapter_id !== (binding?.adapter_id ?? client.id) || receipt.adapter_version !== (binding?.adapter_version ?? client.version) || receipt.executable !== (binding?.executable ?? client.executable)
                || receipt.destination !== (binding?.destination ?? client.destination) || receipt.effective_edit_mode !== editMode
                || receipt.intended_write_folder !== (binding ? binding.intended_write_folder : client.workingDirectory) || receipt.packet_id !== preview.request.packet_id
                || receipt.packet_sha256 !== preview.request.packet_sha256 || receipt.read_scope_id !== preview.request.read_scope_id)
                throw new Error('The agent confirmed another message than the one you approved. Stop this turn, then preview it again.');
            this.turn({ sending: false, turn, admissionWarnings: this.state.composer.earlierScope ? undefined : turn.snapshot_warnings });
            this.maybeReadTurnActivity(turn);
            if (this.panel) void this.readTurn();
        } catch (error) {
            if (this.state.composer.submission !== submission || this.disposed) return;
            if (error instanceof WorkbenchSnapshotWarningError) {
                const current = !this.disposed && generation === this.previewGeneration && this.state.composer.revision === preview.draftRevision;
                this.turn({ ...earlier, sending: false, submission: undefined,
                    consumedPacketId: undefined, preview: current ? {...preview, snapshotWarnings: error.sources} : undefined });
                return;
            }
            if (error instanceof WorkbenchSendUnconfirmedError) {
                // The agent may have the message. The turn says so, and until then nothing is sent again.
                this.turn({ sending: false, unconfirmed: true, hint: SEND_UNCONFIRMED });
                void this.readTurn();
                return;
            }
            if (this.state.composer.earlierScope) {
                this.closeNative();
                this.turn({ sending: false, submission: undefined, turn: undefined, transcript: undefined, earlierScope: false, checked: false });
                return;
            }
            const owner = this.deps.host.windowScope, sent = scope.selection.scope_identity;
            if (codeOf(error) === 'workbench_scope_changed' && owner.sameFolders?.(sent) && record(owner.retryScope()).scope_identity !== sent) {
                this.turn({ ...earlier, sending: false, submission: undefined });
                await this.previewAgain();
                return;
            }
            this.turn({ ...earlier, sending: false, previewError: messageOf(error) });
        }
    }
    private async stopTurn(): Promise<'lost' | void> {
        const { turn, submission, stopping } = this.state.composer;
        if (!turn && !submission) throw new Error('No turn is running.');
        if (stopping) return;
        const current = () => !this.disposed && this.state.composer.submission === submission;
        this.turn({ stopping: true, problem: undefined });
        let stopLost = false;
        try {
            const stopped = await this.nativePort().stop(turn);
            if (!current()) return;
            if (!stopped) {
                // The message never went out, so there is no turn to follow. The earlier one has ended and does not come back.
                if (this.state.composer.earlierScope) this.closeNative();
                this.turn({ submission: undefined, turn: undefined, transcript: undefined, sending: false, stopping: false, problem: STOPPED_EARLY,
                    ...(this.state.composer.earlierScope ? { earlierScope: false, checked: false } : {}) });
                return;
            }
            this.turn({ turn: stopped, stopping: false, sending: false });
        } catch (error) {
            if (!current()) return;
            const code = codeOf(error);
            stopLost = code === 'workbench_turn_lost';
            // Only AIRK's own refusal says that nothing changed.
            this.turn({ stopping: false, ...(turnRunning(this.state.composer) || this.state.composer.sending
                ? { problem: code?.startsWith('workbench_') && code !== 'workbench_owner_invalid_response' ? STOP_REFUSED : STOP_UNCONFIRMED } : {}) });
        }
        let readLost = false;
        await this.readTurn(() => { readLost = true; });
        if (current() && stopLost && readLost) return 'lost';
    }
    private async prepareFeedback(draft: Extract<WebviewMessage, { type: 'feedback.prepare' }>): Promise<void> {
        const { open, busy, form, submitting } = this.state.feedback;
        if (!open || !form) throw new Error('Open the feedback form before you preview it.');
        if (busy || submitting) return;
        const native = this.feedbackNative('prepare');
        const kind = form.kinds.find(item => item.kind === draft.kind);
        if (!kind || kind.fields.length !== draft.fields.length) throw new Error('The feedback form changed. Open it again.');
        const captured = ++this.feedbackGeneration;
        this.state = { ...this.state, feedback: { ...this.state.feedback, kind: draft.kind, title: draft.title,
            fields: [...draft.fields], includeDiagnostics: draft.includeDiagnostics, review: undefined,
            consumedReviewId: undefined, duplicateWarningReviewId: undefined, confirmedDuplicateDigest: undefined,
            result: undefined, busy: true, error: undefined } };
        this.send();
        try {
            const review = await native.feedbackPrepare!({ kind: draft.kind, title: draft.title, fields: [...draft.fields],
                include_diagnostics: draft.includeDiagnostics });
            if (captured !== this.feedbackGeneration || this.disposed) return;
            if (review.kind !== draft.kind || review.destination !== form.destination
                || review.notice !== form.notice) throw new Error('The feedback form changed after this preview. Preview the feedback again.');
            this.state = { ...this.state, feedback: { ...this.state.feedback, review, busy: false } };
            this.send();
        } catch (error) {
            if (captured !== this.feedbackGeneration || this.disposed) return;
            this.feedbackError(error);
        }
    }
    private async submitFeedback(reviewId: string): Promise<void> {
        const feedback = this.state.feedback, review = feedback.review;
        if (!feedback.open || !review || review.review_id !== reviewId)
            throw new Error('Preview the feedback and read it before you submit.');
        if (review.redactions.length) throw new Error('Remove the secret that AIRK found before you submit.');
        if (feedback.consumedReviewId === reviewId || feedback.busy || feedback.submitting)
            throw new Error('This feedback was already submitted, or is being submitted.');
        const warningShown = feedback.duplicateWarningReviewId === reviewId;
        const duplicateDigest = warningShown && feedback.confirmedDuplicateDigest === review.review_sha256
            ? review.review_sha256 : undefined;
        if (warningShown && !duplicateDigest) throw new Error('Confirm that this may be a duplicate before you submit.');
        const native = this.feedbackNative('submit'), captured = ++this.feedbackGeneration, panel = this.panel;
        this.state = { ...this.state, feedback: { ...feedback, consumedReviewId: reviewId, busy: true, submitting: true,
            duplicateWarningReviewId: undefined, confirmedDuplicateDigest: undefined, error: undefined } };
        this.send();
        try {
            const result = await native.feedbackSubmit!(reviewId, duplicateDigest);
            if (captured !== this.feedbackGeneration || this.disposed) return;
            this.state = { ...this.state, feedback: { ...this.state.feedback, result, review } };
        } catch (error) {
            if (captured !== this.feedbackGeneration || this.disposed) return;
            if (error instanceof WorkbenchOwnerError && error.code === 'feedback_duplicate_risk_unconfirmed') {
                this.state = { ...this.state, feedback: { ...this.state.feedback,
                    consumedReviewId: undefined, duplicateWarningReviewId: reviewId } };
            } else {
                this.state = { ...this.state, feedback: { ...this.state.feedback,
                    error: error instanceof Error ? error.message : String(error) } };
            }
        } finally {
            if (!this.disposed && this.panel === panel) {
                this.state = { ...this.state, feedback: { ...this.state.feedback, busy: false, submitting: false } };
                this.send();
            }
        }
    }
    private feedbackNative(action: 'form' | 'prepare' | 'submit'): WorkbenchNativePort & {
        feedbackForm: NonNullable<WorkbenchNativePort['feedbackForm']>;
        feedbackPrepare: NonNullable<WorkbenchNativePort['feedbackPrepare']>;
        feedbackSubmit: NonNullable<WorkbenchNativePort['feedbackSubmit']>;
    } {
        const native = this.nativePort();
        if (!native.feedbackForm || !native.feedbackPrepare || !native.feedbackSubmit)
            throw new Error('AIRK cannot open feedback now. Restart AIRK Workbench, then try again.');
        return native as ReturnType<WorkbenchSearchPanel['feedbackNative']>;
    }
    private feedbackError(error: unknown): void {
        this.state = { ...this.state, feedback: { ...this.state.feedback, busy: false, error: error instanceof Error ? error.message : String(error) } };
        this.send();
    }
    private error(message: string): void {
        this.state = { ...this.state, busy: false, initialized: true, error: message }; this.send();
    }
    private send(): void {
        if (this.followScope()) return;
        const places = this.evidenceTools.locations(), marks = contextMarks(this.state.composer.items, [...this.state.results, ...places]);
        this.state = { ...this.state, ...marks };
        if (!this.panel) return;
        const scoringLines = this.state.scoring && scoringStatusLines(this.state.scoring);
        const codeScoringMessage = this.state.codeScoring && searchScoringSummary(this.state.codeScoring);
        const folders = this.folders(), project = this.currentProject(), reviewProjects = this.tree.reviewProjects();
        const scope = this.deps.host.windowScope.managementSelection?.();
        const currentReview = reviewProjects.find(row => row.id === project);
        if (scope && currentReview) this.dropImport(this.imports.reconcile(currentReview, scope));
        void this.panel.webview.postMessage({ type: 'state', state: { ...this.state, scoringLines, codeScoringMessage, tree:this.tree.forDisplay(this.state), reviewProjects,
            recordScopeGeneration: this.recordScopeGeneration, recordTransferNotice: this.transfers.notice(project), recordImportRecovery: project && this.imports.recovery(project),
            projects: this.tree.projectIndexes(), project, step: this.step(), elsewhere: [...this.state.results, ...[...places, ...this.impactTools.locations()].filter(row => row.root)].filter(row => !this.inWindow(row)).map(row => row.id),
            composer: { ...confirmedText(this.state.composer), folders, folder: this.folder() },
            exportReady: !!this.state.searchRead && !!this.deps.exportEvidence } });
    }
    private cancelRead(): void {
        this.activeTransport?.close();
        this.activeTransport = undefined;
        for (const transport of this.outlineTransports) transport.close();
        this.outlineTransports.clear();
    }
    private cancelPreview(): void {
        this.previewGeneration++;
        if (this.state.composer.preparing) this.state = { ...this.state, composer: { ...this.state.composer, preparing: false } };
    }
    private digestDraft(composer: ComposerState, scope: import('../generated/i2').SelectedScopeObservation): string {
        return createHash('sha256').update(canonical(draftFor(composer, scope)), 'utf8').digest('hex');
    }
    private validatePreview(preview: NonNullable<ComposerState['preview']>, client: import('./contracts').ComposerClient, editMode: import('../generated/i2').EditMode, scope: import('../generated/i2').SelectedScopeObservation): void {
        const request = preview.request!, receipt = record(preview.receipt);
        const composer = this.state.composer, draft = draftFor(composer, scope);
        if (request.destination !== client.destination || request.prompt !== draft.prompt
            || request.attachment_budget_bytes !== draft.attachmentBudgetBytes || request.context_enabled !== draft.contextEnabled
            || receipt.destination !== request.destination || receipt.packet_id !== request.packet_id || receipt.packet_sha256 !== request.packet_sha256
            || receipt.attachment_bytes !== previewBytes(preview)) throw new Error(PREVIEW_DIFFERS);
        if (receipt.context_enabled !== request.context_enabled || receipt.attachment_budget_bytes !== request.attachment_budget_bytes) throw new Error(PREVIEW_DIFFERS);
        if (preview.binding && (preview.binding.adapter_id !== client.id || preview.binding.adapter_version !== client.version
            || preview.binding.destination !== client.destination || preview.binding.executable !== client.executable
            || (editMode !== 'read_only' && draft.permission && preview.binding.permission_revision !== draft.permission.policy.settings_revision)
            || preview.binding.effective_edit_mode !== editMode || preview.binding.turn_kind !== (editMode === 'read_only' ? 'read_only' : 'work')
            || JSON.stringify(preview.binding.history) !== JSON.stringify({ kind: 'fresh' }))) throw new Error(PREVIEW_DIFFERS);
        const history = draft.history.filter(item => item.kept).map(({ role, text }) => ({ role, text }));
        if (JSON.stringify(request.history) !== JSON.stringify(history)) throw new Error(PREVIEW_DIFFERS);
        if (draft.skill ? request.skill?.name !== draft.skill.name || request.skill?.text !== draft.skill.text : request.skill !== null) throw new Error(PREVIEW_DIFFERS);
        if (editMode === 'ask_before_editing' && !client.editModes.includes('ask_before_editing')) throw new Error('This agent does not support Ask before editing. Choose another agent or another permission.');
    }
    private combinedScopeArguments(): { project_ids: string[]; index_ids: string[]; member_availability: 'report' } {
        const retry = record(this.deps.host.windowScope.retryScope()), selection = record(retry.window_scope_selection);
        if (!Array.isArray(selection.project_ids) || !selection.project_ids.every(value => typeof value === 'string')
            || !Array.isArray(selection.index_ids) || !selection.index_ids.every(value => typeof value === 'string'))
            throw new Error('Choose folders for this window before you search.');
        return { project_ids: [...selection.project_ids], index_ids: [...selection.index_ids], member_availability: 'report' };
    }
    private folders(): string[] {
        return (vscode.workspace.workspaceFolders ?? []).filter(item => item.uri.scheme === 'file').map(item => item.uri.fsPath);
    }
    /** The folder that the agent works in. It is the first one of the window until another is chosen. */
    private folder(): string {
        const folders = this.folders();
        return folders.find(folder => folder === this.chosenFolder) ?? folders[0] ?? '';
    }
    private workingDirectory(): string {
        const folder = this.folder();
        if (!folder) throw new Error('Open a folder in VS Code before you preview or send.');
        return folder;
    }
    private nativePort(): WorkbenchNativePort {
        if (this.native && !this.native.isClosed?.()) return this.native;
        return this.native = new WorkbenchOwnerClient(this.deps.session, () => this.folder());
    }
    private selectedScope(): import('../generated/i2').SelectedScopeObservation | undefined {
        return this.deps.host.windowScope.selectedScopeObservation();
    }
    private closeNative(): Promise<void> | undefined {
        clearTimeout(this.permissionTimer);
        const native = this.native;
        this.native = this.deps.native;
        const closing = native?.close?.();
        if (closing) this.closingNative = closing;
        return this.closingNative;
    }
    dispose(): void { if (this.disposed) return; this.disposed = true; this.reviewSnapshotProvider?.dispose(); this.reviewSnapshots.clear(); this.tree.clear(); this.reviews.clear(); this.generation++; this.feedbackGeneration++; this.cancelRead(); this.evidenceTools.cancel(); this.impactTools.cancel(); this.closeNative(); for (const listener of this.listeners.splice(0)) listener.dispose(); this.panel?.dispose(); this.panel = undefined; }
}

export const WORKBENCH_VIEW_TYPE = 'airk.workbench2';
