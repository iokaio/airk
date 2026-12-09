// SPDX-License-Identifier: Apache-2.0
import { READ_OPERATION_DEADLINE_MS, READ_TRANSPORT_DEADLINE_MS } from './generated/readBudget';
import * as nodePath from 'node:path';
import {randomUUID} from 'node:crypto';
import * as vscode from 'vscode';
import { ABOUT_LINKS, EngineHelpView, ExplorerViewState, HostMessage, MESSAGE_VERSION, scopeSpansIndexes, SearchSessionView, StatusSummary, WebviewMessage, WebviewMessageOf } from './explorerContracts';
import { ControlSource, ExplorerControl } from './explorerControl';
import { explorerError, ExplorerError } from './explorerErrors';
import { EvidenceClient, EvidenceFailure } from './explorerEvidence';
import { FEATURES } from './explorerFeatures';
import { ExplorerPanel } from './explorerPanel';
import { formatRoute, parseRoute, WORKSPACES } from './explorerRoutes';
import { continueFacts, FactHandles, runFacts, scoped } from './explorerFacts';
import { agentFactRequest, sessionsView, type AgentFactInput, type AgentFactView } from './agentFacts';
import { invalidAgentFactInput, runAgentFact } from './explorerAgentFacts';
import { checkCitations, inspect } from './explorerInspect';
import { managementView, panelDetails } from './explorerManagement';
import type { OpenDefaultSelection } from './explorerContracts';
import { bindOpenScoring, OPEN_RESULTS_STALE, openRevisionChanged, openScoringWithheld, type OpenScoringWithheld, originArgs, originatingResult, passageView, RefRegistry, scoredSearch, searchArgs, searchView, windowSearchScope } from './explorerSearch';
import { headline, headlineWork, statusSummary, scalarWithRetainedDetails } from './explorerStatus';
import { displayPath } from './explorerSource';
import { exportStrategy, importPlan, importRecipe, importStrategy, listWorkspaceFiles, loadWorkspaceFile, dirtyAt, openPlanDraft, openSource, savePlanInWorkspace } from './explorerWorkspaceIO';
import { renderPlan, RunResult, SearchRecipe, validatePlan, validateRecipe, validateStrategy } from './explorerStrategies';
import { runStrategy } from './explorerStrategyRunner';
import { SuggestionStore, suggestionsView } from './explorerSuggestions';
import { ReviewContext, reviewChanges, reviewImpact, reviewTests } from './explorerReview';
import { LaunchSpec } from './model';
import { saveStudioInWorkspace } from './explorerWorkspaceIO';
import type { AgentConfigHealth } from './agentConfigHealth';
import type { AgentConfigAlerts } from './explorerContracts';
import { validateStudio } from './explorerStrategies';
import type { ExplorerHandoff, SearchScopeSummary } from './explorerContracts';
import { IndexingCatalogController } from './indexingCatalogController';
import { CatalogObject, CatalogView, WindowContextDescriptor, validateNativeHostContext, validateWindowContext } from './indexingCatalog';
import { readLibrary } from './indexLibrary';
import type { AdminTarget } from './airkctl/features/adminOpener';
import { MANAGE_WORKSPACE_TRUST_COMMAND } from './explorerCommands';
import { NativeExecutionDisabled } from './nativeGate';
import type { AssistanceWindowStatus } from './explorerContracts';
import type { SearchDraft } from './explorerDrafts';
import { nativeSavedSourceState, readResultBody, verificationLabel } from './sourceVerification';
import { ServiceError } from './serviceClient';
import type { AgentClient, ReadRouteView, WorkAction } from './explorerContracts';
import type { CommandOutcome } from './airkctl/features/liveStatus';
import type { PilotViewContext } from './uiPilotContract';
import type { AdminUiContext } from './adminUiContract';

/** The narrow surface of the service extension that the Explorer may use. */
export interface ExplorerHost {
    /** Verified native installation for editor-local storage. */
    installationIdentity?(): string | undefined;
    /** Full verified I4 identity for in-memory evidence custody. */
    verifiedInstallationIdentity?(): string | undefined;
    catalogExport?(capture: Record<string, unknown>): Promise<string>;
    adminManagement?(input: unknown, view: () => Pick<AdminUiContext, 'epoch' | 'ready'>, onStatus?: (status: number) => void): Promise<unknown>;
    revokeAdminManagement?(): Promise<void>;
    /** Closed C9 read pilot; the owning host rechecks current context and native gates. */
    pilotRead?(input: unknown, view: () => PilotViewContext): Promise<unknown>;
    /** Private service/session generation identity; never sent to the webview. */
    pilotIdentity?(): object;
    /** Native Admin lifetime changes only with its actual I2 owner, not a repeated health probe. */
    adminManagementIdentity?(): object;
    /** Resolve an already reviewed selection against protected native HTTP setup. */
    prepareEvidenceConnection?(spec:LaunchSpec,client?:'airk-explorer'|'airk-workbench'):Promise<LaunchSpec>;
    /** Select the drafted indexes and index sets as the window search scope, then prefill an inert Workbench form. */
    prefillCombinedSearch?(search: SearchDraft): Promise<void>;
    resumeDefaultSearch?(): Promise<void>;
    /** Select the recommended scope as the window search scope, then prefill an inert Workbench form. */
    prefillRecommendedSearch?(search: SearchDraft): Promise<void>;
    /** The window search scope (U77, W4), when the host offers one. */
    readonly windowScope?: WindowScopeHost;
    /** Workbench entry for the granted window scope; reads under it name no selection. */
    windowScopeSpec?(): LaunchSpec | undefined;
    /** (U105) Workbench entry reading explicitly named indexes and index sets (`--index`/`--set`). */
    openSelectionSpec?(selection: { readonly indexes: readonly string[]; readonly sets: readonly string[] }, label: string): LaunchSpec | undefined;
    /** Trusted owning adapter supplies canonical identity; absence keeps window association controls gated. */
    windowContext?(): WindowContextDescriptor | undefined;
    windowContextObservation?(): CatalogObject | undefined;
    /** Stable window/workspace producer generation, independent of observed metadata. */
    windowContextIdentity?(): string;
    prepareWindowContext?(): Promise<void>;
    readonly onDidChangeWindowContext?: vscode.Event<void>;
    /** U103: `airk usage report` for one index of this window (complete native outcome). */
    usage?(project: string, days: number): Promise<CommandOutcome>;
    /** Step 5.2: `airk agents sessions` (read only): the client sessions AIRK tracks, as the complete command outcome. */
    agentSessions?(): Promise<CommandOutcome>;
    /** U103: this window's session status/job events and the service's recent log records. */
    activity?(): Promise<{ events: Record<string, unknown>[]; eventsOmitted: boolean; logs: CommandOutcome }>;
    /** U103: one everyday index action as an `airk` command (complete native outcome, refused or not). */
    workAction?(action: WorkAction, project: string, job?: string): Promise<CommandOutcome>;
    /** U104: Management › Agents: this folder's agent entries, Disconnect and the Connect hook. */
    readonly agents?: AgentsHost;
    /** U103: how the selected index is read without a chosen scope; `not_readable` refuses reads. */
    readRoute?(): ReadRouteView | undefined;
    /** U103: the Explorer selected this project; its index is read under the automatic scope. */
    followProject?(project: string | undefined): void;
    readonly extensionUri: vscode.Uri;
    readonly version: string;
    extensionUpdate?(): ExplorerViewState['extensionUpdate'];
    connectionCheck?(): ExplorerViewState['connectionCheck'];
    workbenchVisible?(): boolean;
    toggleWorkbench?(): Promise<void>;
    readonly onDidChangeWorkbenchVisibility?: vscode.Event<void>;
    startup?(): ExplorerViewState['startup'];
    runtimeUpgrade?(): ExplorerViewState['runtimeUpgrade'];
    reloadUpdatedExtension?(): Promise<void>;
    trusted(): boolean;
    workspaceTrusted?(): boolean;
    nativeExecutionEnabled?(): boolean;
    specs(): readonly LaunchSpec[];
    serviceRecovering?(): boolean;
    /** Registered project for the active editor's workspace folder, if any. */
    activeProject(): string | undefined;
    readonly onDidChangeSpecs: vscode.Event<void>;
    readonly control: ControlSource;
    log(line: string): void;
    setStatusBar(text: string, tooltip: string): void;
    /** Per-workspace storage for search recipes. */
    readonly workspaceState: Pick<vscode.Memento, 'get' | 'update'>;
    /** This window's agent drafts (Suggestions Inbox). */
    readonly suggestions: SuggestionStore;
    readonly handoffs?: HandoffPublisher;
    /** Host check of one project's agent files with native HTTP observations and the reconnect ledger. */
    agentConfigHealth?(root: string, check: () => void): Promise<AgentConfigHealth>;
    /** Current proactive agent-configuration alert, when findings remain. */
    agentConfigAlerts?(): AgentConfigAlerts | undefined;
    /** Read-only index library (U97): one native catalog `ControlMethod` through the window's metadata relay. */
    catalogControl?(method: Record<string, unknown>): Promise<Record<string, unknown>>;
    /** Open the standalone console in the default browser. */
    openAdmin?(target: AdminTarget): Promise<void>;
}

/** Management › Agents (U104, U110, airkctl/features/windowAgents.ts). */
export interface AgentsHost {
    read(): Promise<unknown>;
    /** Remove this folder's project-level entries for `client`. */
    disconnect(client: AgentClient): Promise<unknown>;
    /** Write `client`'s entry for this folder (URL and response mode only). */
    connect(client: AgentClient): Promise<unknown>;
}
/** Shares one reviewed Studio or Planner snapshot with a coding agent. */
export interface HandoffPublisher {
    share(kind: 'studio' | 'planner', revision: number, content: string, publication?: string): ExplorerHandoff | Promise<ExplorerHandoff>;
}
/** The window search scope (U77; contracts §2.5 W4, §3.7): existing indexes and
 * index sets chosen for this window through its `airk` session. */
export interface WindowScopeHost {
    available(): boolean;
    /** Changes with every published change. */
    readonly generation: number;
    /** Identity of the granted scope; a change invalidates evidence. */
    identity(): string | undefined;
    searchScopeChoices(): CatalogView['searchScope'] | undefined;
    searchScopeSummary(): SearchScopeSummary;
    /** Whether a local file is within the live Window grant, when its source paths can be verified. */
    containsFile?(file: string, current: () => boolean): Promise<boolean | undefined>;
    readSearchScope(kind?: 'indexes' | 'projects', next?: boolean): Promise<unknown>;
    /** Which index sets hold each index (U103: Apply checks an index-only pick before sending it). */
    readIndexSets?(): Promise<void>;
    applySearchScope(selection: Record<string, unknown>): Promise<Record<string, unknown>>;
    /** U104: save the checked indexes and the members of the checked sets as a new named index set. */
    saveIndexSet?(name: string, selection: Record<string, unknown>): Promise<Record<string, unknown>>;
    /** U105: set (`text`) or clear (undefined) an index's or index set's description. */
    describe?(kind: 'index' | 'set', id: string, text: string | undefined): Promise<Record<string, unknown>>;
    clearSearchScope(): Promise<void>;
    onDidChange(listener: () => void): { dispose(): void };
    /** The catalog-resolved selection of a stored workspace default at a catalog revision. */
    openDefaultSelection?(workspaceDefault: string): Promise<OpenDefaultSelection>;
    /** Re-resolve the folder's stored default after an Open read; false when it changed. */
    confirmWorkspaceDefault?(route: { readonly workspace?: string; readonly workspaceDefault?: string }): Promise<boolean>;
}

type CompletedSearch = Readonly<{
    installation: string | undefined;
    project: string;
    scope: string;
    publication: string | undefined;
    result: NonNullable<SearchSessionView['result']>;
}>;

const serializedSearchViewBytes = (view: unknown): number =>
    Buffer.byteLength(JSON.stringify({ v: MESSAGE_VERSION, type: 'search.session', session: view }), 'utf8');

const RECIPES_KEY = 'airk.explorer.searchRecipes';
const DISMISSED_NOTICES_KEY = 'airk.explorer.dismissedNotices';
const DISMISSED_NOTICES_LIMIT = 512;
function validNoticeKey(key: unknown): key is string {
    return typeof key === 'string' && key.length > 0 && key.length <= 8192
        && !/[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f]/.test(key) && new TextEncoder().encode(key).length <= 8192;
}
const RECIPE_LIMIT = 50;
interface ContextObservation {
    owner: string; attempts: number; deadline: number;
    state: 'idle' | 'reading' | 'waiting' | 'complete' | 'stopped'; retryAt?: number;
}
const CONTEXT_OBSERVATION_ATTEMPTS = 8;
const CONTEXT_OBSERVATION_BUDGET_MS = READ_OPERATION_DEADLINE_MS;

export interface ExplorerSnapshotListener { (state: ExplorerViewState): void }

/**
 * Owns the Explorer panel, its evidence session and the published view state. All
 * AIRK work goes through the existing control facade or the evidence session; the
 * webview only renders state and sends validated, typed requests.
 */
export class ExplorerController implements vscode.Disposable {
    private readonly control: ExplorerControl;
    private readonly indexing: IndexingCatalogController;
    private indexingDelivery?: { panel: number; tag: string };
    private readonly panel: ExplorerPanel;
    private readonly listeners: vscode.Disposable[] = [];
    private readonly snapshotListeners = new Set<ExplorerSnapshotListener>();
    private readonly refs = new RefRegistry();
    private readonly facts = new FactHandles(this.refs);
    private lastStrategyRun?:{project:string;selection:number;result:RunResult};
    private evidence?: EvidenceClient;
    private selected?: string;
    private selectedSpecIdentity?:string;
    private selectedInstallation?: string;
    private readonly sourceFiles = new Map<string, string>();
    private selectionEpoch = 0;
    private pilotEpoch = 0;
    private adminEpoch = 0;
    private adminOwner?: { identity: object | undefined; key: string };
    private pilotOwner?: { identity: object | undefined; key: string };
    private searchState?: SearchSessionView;
    private completedSearch?: CompletedSearch;
    private searchSequence = 0;
    private status?: StatusSummary;
    private statusFor?: string;
    private statusIdentity?: string;
    private observedIdentity?: string;
    private contextObservation?: ContextObservation;
    private contextObservationRead?: Promise<void>;
    private contextObservationTimer?: ReturnType<typeof setTimeout>;
    private panelVisible = false;
    private statusLoading?: Promise<void>;
    private statusLoadingKind?: 'scalar' | 'details';
    private retainedDetails?: { project: string; binding: string; identity?: string; summary: StatusSummary; settings?: string };
    private notice?: ExplorerError;
    private noticeWrites: Promise<void> = Promise.resolve();
    private revision = 0;
    private route = '#overview';
    private retained?: { dispose(): void };
    private managementOpen = false;
    private scopeIdentity?: string;
    private scopeSuspended = false;
    /** The current identity is a stored workspace default route, not a window lease. */
    private scopeFromRoute = false;
    private lastAutomaticStatusCheck = 0;
    private disposed = false;

    constructor(private readonly host: ExplorerHost) {
        this.control = new ExplorerControl(host.control, host.version);
        const control=this.control;
        this.indexing = new IndexingCatalogController({ get control(){return control.catalog;}, identity: () => JSON.stringify([this.control.observationIdentity,this.host.windowContextIdentity?.()]),
            authorized: () => !this.disposed && this.host.trusted() && !this.host.extensionUpdate?.(), evidenceEpoch:()=>this.selectionEpoch, windowContext:()=>this.host.windowContext?.(),windowContextObservation:()=>this.host.windowContextObservation?.(),canReadWindowContext:()=>!!this.host.prepareWindowContext&&this.host.nativeExecutionEnabled?.()!==false,changed: () => this.publish() });
        this.panel = new ExplorerPanel(host.extensionUri, {
            message: message => { void this.handle(message); },
            visible: visible => this.visibility(visible),
            rejected: () => host.log('AIRK Explorer ignored an unrecognized webview message.'),
        });
        this.listeners.push(this.control.onDidChange(() => this.observedControl()), host.onDidChangeSpecs(() => this.specsChanged()), host.suggestions.onDidChange(() => this.publish()));
        if(host.onDidChangeWorkbenchVisibility)this.listeners.push(host.onDidChangeWorkbenchVisibility(()=>this.publish()));
        if (host.windowScope) {
            const summary = host.windowScope.searchScopeSummary();
            const window = windowSearchScope(summary);
            const workspace = !window && summary.route?.state === 'workspace' ? summary.route : undefined;
            this.scopeIdentity = JSON.stringify(window ?? workspace);
            this.scopeFromRoute = workspace !== undefined;
            this.listeners.push(host.windowScope.onDidChange(() => this.searchScopeChanged()));
        }
        if(host.onDidChangeWindowContext)this.listeners.push(host.onDidChangeWindowContext(()=>{this.publish();this.observeConnectedContext();}));
        this.selectDefault();
        this.rememberSource(vscode.window.activeTextEditor);
        const editorChanges = vscode.window.onDidChangeActiveTextEditor?.(editor => { if (this.rememberSource(editor)) { this.publish(); } });
        if (editorChanges) { this.listeners.push(editorChanges); }
        this.publish();
        this.observeConnectedContext();
    }

    /** Reveal the Explorer, optionally at a route from the manifest. */
    open(route?: string): void {
        this.rememberSource(vscode.window.activeTextEditor);
        if (route && parseRoute(route)) { this.route = formatRoute(parseRoute(route)!); }
        this.panel.reveal();
        this.panel.post({ v: MESSAGE_VERSION, type: 'navigate', route: this.route });
        this.publish();
        void this.loadStatus();
        this.observeConnectedContext(true);
    }

    /** Studio and Planner draft revisions last reported by the webview (for agent draft conflicts). */
    draftRevisions: { studio?: number; planner?: number } = {};
    /** Publication of the selected project's last status, if observed. */
    get publication(): string | undefined {
        return this.host.trusted() && this.statusFor===this.selected
            && this.statusIdentity===this.control.observationIdentity ? this.status?.publication : undefined;
    }
    get assistanceStatus(): Pick<AssistanceWindowStatus, 'active_route' | 'binding_generation' | 'blockers' | 'selected_project'> {
        return { active_route: this.route.replace(/^#/, ''), binding_generation: this.selectionEpoch, selected_project: this.selected,
            blockers: [...(!this.host.trusted() ? ['WORKSPACE_UNTRUSTED'] : []), ...(!this.selected ? ['NO_PROJECT'] : []),
                ...(!this.panelOpen ? ['EXPLORER_CLOSED'] : []), ...(this.notice ? [this.notice.code] : [])] };
    }

    /** Open the Explorer with the Suggestions Inbox showing. */
    showInbox(): void {
        this.panel.reveal();
        this.panel.post({ v: MESSAGE_VERSION, type: 'inbox' });
    }

    /** Whether the Explorer panel is open in this window (reported to Explorer Assistance). */
    get panelOpen(): boolean { return this.panel.open; }

    /** Open Search with a query typed outside the panel; the webview runs it like any search. */
    search(query: string): void {
        this.open('#search/query');
        if (query.trim() && query.length <= 4096) { this.panel.post({ v: MESSAGE_VERSION, type: 'search', query }); }
    }

    onSnapshot(listener: ExplorerSnapshotListener): vscode.Disposable {
        this.snapshotListeners.add(listener); listener(this.snapshot());
        return { dispose: () => { this.snapshotListeners.delete(listener); } };
    }

    snapshot(): ExplorerViewState {
        const projects = this.host.trusted() ? this.control.projects() : [];
        const startup=this.host.startup?.();
        const runtimeUpgrade=this.host.trusted()?this.host.runtimeUpgrade?.():undefined;
        const connection=this.host.trusted()?this.control.connection():this.host.workspaceTrusted?.()===false?'untrusted':'disconnected';
        return {
            ...(this.host.pilotRead ? { pilot: { epoch: this.pilotContext().epoch, available: !this.disposed && this.host.trusted() && this.host.nativeExecutionEnabled?.() !== false } } : {}),
            ...(this.host.adminManagement ? { adminManagement: { epoch: this.adminContext().epoch,
                available: !this.disposed && this.host.trusted() && this.host.nativeExecutionEnabled?.() !== false } } : {}),
            revision: this.revision,
            extensionVersion: this.host.version,
            workbenchVisible: this.host.workbenchVisible?.()??false,
            ...(this.host.extensionUpdate?.() ? { extensionUpdate: this.host.extensionUpdate() } : {}),
            connectionCheck: this.host.connectionCheck?.(),
            startup,
            runtimeUpgrade,
            ...(this.host.trusted() && this.host.agentConfigAlerts?.() ? { agentConfigAlerts: this.host.agentConfigAlerts() } : {}),
            trusted: this.host.trusted(),
            workspaceTrusted: this.host.workspaceTrusted?.(),
            nativeExecutionEnabled: this.host.nativeExecutionEnabled?.(),
            connection: connection==='connecting'&&(startup?.failed||runtimeUpgrade?.stage==='failed')?'disconnected':connection,
            projects,
            ...(this.control.observedAt() !== undefined ? { projectsObservedAt: this.control.observedAt() } : {}),
            ...(this.selected ? { selectedProject: this.selected } : {}),
            ...(this.selected && this.host.trusted() && this.sourceFiles.get(this.selected) ? { sourceFile: this.sourceFiles.get(this.selected) } : {}),
            selectionEpoch: this.selectionEpoch,
            ...(this.host.trusted() && this.status && this.statusFor === this.selected && this.statusIdentity === this.control.observationIdentity ? { status: this.status } : {}),
            features: FEATURES,
            indexing: this.indexingView(),
            ...(this.host.trusted() && this.host.windowScope ? { searchScope: this.host.windowScope.searchScopeSummary() } : {}),
            ...(this.notice ? { notice: this.notice } : {}),
            dismissedNotices: this.dismissedNotices(),
            ...(this.control.message() ? { controlMessage: this.control.message()!.slice(0, 600) } : {}),
            ...(this.control.morePages() ? { moreProjects: true } : {}),
            ...(this.managementOpen && this.host.trusted() ? { management: managementView(this.control.state) } : {}),
            ...(this.host.trusted() ? { suggestions: suggestionsView(this.host.suggestions.list()) } : {}),
            ...(this.host.trusted() ? { workspaceFolders: workspaceFolders() } : {}),
        };
    }

    private dismissedNotices(): string[] {
        const stored = this.host.workspaceState.get<unknown>(DISMISSED_NOTICES_KEY);
        return Array.isArray(stored) ? [...new Set(stored.filter(validNoticeKey))] : [];
    }

    /** Serialize preference writes so rapid dismissals cannot overwrite each other. */
    private dismissNotice(key: string): Promise<void> {
        const write = this.noticeWrites.then(async () => {
            if (this.disposed) { throw new EvidenceFailure(explorerError('CLIENT_NOT_AUTHORIZED')); }
            if (!validNoticeKey(key)) { throw new Error('Notice dismissal key must contain 1–8192 UTF-8 bytes.'); }
            const keys = this.dismissedNotices();
            if (!keys.includes(key)) {
                if (keys.length >= DISMISSED_NOTICES_LIMIT) { throw new Error('Explorer has reached its limit of 512 dismissed notices. This notice was not dismissed.'); }
                await this.host.workspaceState.update(DISMISSED_NOTICES_KEY, [...keys, key]);
            }
            this.publish();
        });
        this.noticeWrites = write.catch(() => undefined);
        return write;
    }

    private publish(): void {
        if (this.disposed) { return; }
        this.revision++;
        const state = this.snapshot();
        // Routine scalar console updates do not resend retained catalog pages or previews.
        const {indexing,...scalarState}=state;
        this.panel.post({ v: MESSAGE_VERSION, type: 'state', state: scalarState });
        if(indexing){
            const tag=JSON.stringify([indexing.generation,indexing.adviceGeneration,indexing.busy,indexing.error,indexing.pending,indexing.review?.previewDigest,this.host.windowScope?.generation]);
            if(this.indexingDelivery?.panel!==this.panel.generation||this.indexingDelivery.tag!==tag){
                this.indexingDelivery={panel:this.panel.generation,tag};
                this.panel.post({v:MESSAGE_VERSION,type:'indexing.session',session:indexing});
            }
        }
        for (const listener of this.snapshotListeners) { listener(state); }
        const project = state.projects.find(entry => entry.project === state.selectedProject);
        const { word } = headline(state.connection, state.status, state.projects.length, headlineWork(project, state.searchScope?.route ?? this.host.readRoute?.()));
        this.host.setStatusBar(`AIRK: ${word}`, project ? `AIRK Explorer · ${project.name} · ${word}` : `AIRK Explorer · ${word}`);
    }

    private visibility(visible: boolean): void {
        this.panelVisible = visible;
        if (!visible) { this.clearContextObservationTimer(); }
        if (!visible && !this.panel.open) { this.managementOpen = false; }
        if (visible && !this.retained) { this.retained = this.control.retain(); void this.loadStatus(); }
        else if (!visible && this.retained) { this.retained.dispose(); this.retained = undefined; }
        if (visible) { this.observeConnectedContext(); }
    }

    private selectDefault(): void {
        const specs = this.host.specs();
        if (this.selected && specs.some(spec => spec.service?.project === this.selected)) { return; }
        const active = this.host.activeProject();
        this.select(active && specs.some(spec => spec.service?.project === active) ? active : specs[0]?.service?.project);
    }

    private select(project: string | undefined): void {
        if (project === this.selected) { return; }
        this.selected = project;
        this.host.followProject?.(project);
        this.selectedSpecIdentity=JSON.stringify(this.host.specs().find(spec=>spec.service?.project===project));
        this.selectedInstallation = this.host.verifiedInstallationIdentity?.();
        this.selectionEpoch++;
        this.indexing.clearEvidenceRecommendations();
        this.invalidateSearch(false);
        this.evidence?.dispose(); this.evidence = undefined;
        this.status = undefined; this.statusFor = undefined; this.notice = undefined;
    }

    private specsChanged(): void {
        const spec = this.selected ? this.host.specs().find(entry => entry.service?.project === this.selected) : undefined;
        // A changed launcher binding (runtime upgrade, storage change) invalidates the session.
        const identity=JSON.stringify(spec);
        const installation = this.host.verifiedInstallationIdentity?.();
        if (identity!==this.selectedSpecIdentity || installation !== this.selectedInstallation) {
            this.selectedSpecIdentity=identity;
            this.selectedInstallation = installation;
            this.evidence?.dispose(); this.evidence = undefined;
            this.selectionEpoch++; this.status = undefined; this.statusFor = undefined;
            this.indexing.clearEvidenceRecommendations();
            this.retainedDetails=undefined;this.statusIdentity=undefined;
            this.invalidateSearch(false);
        }
        this.selectDefault();
        this.publish();
        if (this.panel.open) { void this.loadStatus(); }
        this.observeConnectedContext();
    }

    /** A granted, changed or released window search scope changes what every read
     * returns: evidence, status, search state and references start again. */
    private searchScopeChanged(): void {
        if (this.disposed) { return; }
        const summary = this.host.windowScope?.searchScopeSummary();
        // A lost lease is still being reconciled. A different effective scope,
        // including an explicit Clear, invalidates the retained evidence below.
        // Without a window lease, a stored workspace default is the identity. While that route is
        // unresolved (capability absent during reconnect, or a failed re-resolution) the user's
        // scope has not changed, so the retained search stays as stale evidence.
        const window = windowSearchScope(summary), route = summary?.route;
        const unresolved = this.scopeFromRoute && !window && (route === undefined || route.state === 'failed');
        const suspended = !!this.scopeIdentity && (route?.state === 'checking' || this.host.serviceRecovering?.() === true || unresolved);
        const identity = suspended ? this.scopeIdentity : JSON.stringify(window ?? (route?.state === 'workspace' ? route : undefined));
        if (!suspended) { this.scopeFromRoute = !window && route?.state === 'workspace'; }
        let retainedSearch: SearchSessionView | undefined;
        if (identity !== this.scopeIdentity || suspended && !this.scopeSuspended) {
            this.scopeIdentity = identity;
            this.evidence?.dispose(); this.evidence = undefined;
            this.selectionEpoch++; this.status = undefined; this.statusFor = undefined; this.notice = undefined;
            this.indexing.clearEvidenceRecommendations();
            this.retainedDetails = undefined; this.statusIdentity = undefined;
            retainedSearch = this.invalidateSearch(suspended);
            if (this.panel.open && !suspended) { void this.loadStatus(); }
        }
        this.scopeSuspended = suspended;
        this.publish();
        if (retainedSearch && this.searchState === retainedSearch) {
            this.panel.post({ v: MESSAGE_VERSION, type: 'search.session', session: retainedSearch });
        }
    }

    /** Recommendations and reviews from the catalog controller, with the window search scope choices. */
    private indexingView(): CatalogView {
        const view = this.indexing.snapshot(), choices = this.host.trusted() ? this.host.windowScope?.searchScopeChoices() : undefined;
        return choices ? { ...view, searchScope: choices } : view;
    }
    private scopeHost(): WindowScopeHost {
        const scope = this.host.windowScope;
        if (!scope?.available()) { throw new EvidenceFailure(explorerError('CAPABILITY_DISABLED', 'The window search scope is not available from this AIRK Service (window-scope/1).')); }
        return scope;
    }
    /** A scope failure keeps its native code; only an absent capability is CAPABILITY_DISABLED. */
    private async scopeWork<T>(work: () => Promise<T>): Promise<T> {
        try { return await work(); }
        catch (error) {
            if (error instanceof EvidenceFailure) { throw error; }
            const code = (error as { code?: unknown })?.code, message = error instanceof Error ? error.message : String(error);
            throw new EvidenceFailure({ code: typeof code === 'string' && /^[a-z0-9_]{1,128}$/.test(code) ? code : 'TOOL_ERROR', message: message.slice(0, 600) },
                (error as { nativeResponse?: Record<string, unknown> })?.nativeResponse);
        }
    }

    private searchReadScope(project: string, scope = windowSearchScope(this.host.windowScope?.searchScopeSummary())): string {
        const route = this.host.readRoute?.();
        return JSON.stringify(scope ?? (route?.state === 'workspace' ? route : { project, index: route?.indexId }));
    }

    private ownedSearch(scope?: string): CompletedSearch | undefined {
        const completed = this.completedSearch;
        return completed?.publication !== undefined && completed.project === this.selected
            && completed.installation === this.host.verifiedInstallationIdentity?.()
            && (scope === undefined || completed.scope === scope) ? completed : undefined;
    }

    private invalidateSearch(keepPrior: boolean, scope?: string, interrupted = true): SearchSessionView | undefined {
        this.facts.clear();
        if (keepPrior && this.searchState && this.host.trusted() && this.host.nativeExecutionEnabled?.() !== false
            && (!this.searchState.result || this.ownedSearch(scope))) {
            const resultStale = this.searchState.result !== undefined && (interrupted || this.searchState.resultStale === true);
            return this.searchState = { ...this.searchState, selectionEpoch: this.selectionEpoch, resultStale };
        }
        this.searchSequence++;
        this.searchState = undefined;
        this.completedSearch = undefined;
        this.refs.clear();
        return undefined;
    }

    private observedControl(): void {
        let retainedSearch: SearchSessionView | undefined;
        if(this.observedIdentity!==this.control.observationIdentity){
            this.observedIdentity=this.control.observationIdentity;
            this.status=undefined;this.statusFor=undefined;this.statusIdentity=undefined;this.notice=undefined;
            this.lastAutomaticStatusCheck=0;
            this.evidence?.dispose(); this.evidence=undefined;
            this.selectionEpoch++;
            const spec = this.searchState && this.host.specs().find(entry => entry.service?.project === this.selected);
            const recovering = this.host.serviceRecovering?.() === true;
            const sameInstallation = this.selectedInstallation === this.host.verifiedInstallationIdentity?.();
            const sameBinding = !!spec && JSON.stringify(spec) === this.selectedSpecIdentity;
            // A stored-default route that is still re-resolving cannot name a different scope yet.
            const routeState = this.host.readRoute?.()?.state;
            const unresolved = this.scopeFromRoute && (routeState === undefined || routeState === 'failed' || routeState === 'checking')
                && !windowSearchScope(this.host.windowScope?.searchScopeSummary());
            const scope = this.selected && !recovering && !this.scopeSuspended && !unresolved ? this.searchReadScope(this.selected) : undefined;
            retainedSearch = this.invalidateSearch(sameInstallation && (recovering || sameBinding), scope, recovering || this.scopeSuspended);
        }
        // Refresh published status when the cached console reports a different publication.
        const row = this.control.projects().find(entry => entry.project === this.selected);
        if (this.retained&&this.panel.open&&(Date.now()-this.lastAutomaticStatusCheck>=5000
            ||row?.publication&&this.status?.publication&&row.publication!==this.status.publication)) {
            this.lastAutomaticStatusCheck=Date.now();void this.loadStatus();
        }
        this.publish();
        if (retainedSearch && this.searchState === retainedSearch) {
            this.panel.post({ v: MESSAGE_VERSION, type: 'search.session', session: retainedSearch });
        }
        this.observeConnectedContext();
    }

    private contextObservationOwner(): string | undefined {
        const identity = this.control.observationIdentity;
        return this.disposed || !this.host.trusted() || this.host.extensionUpdate?.() || this.host.nativeExecutionEnabled?.() === false
            || !this.control.state.connected || !identity || !this.host.prepareWindowContext
            // Native window ownership is independent of the selected evidence
            // view. A scope change can change that view without replacing its host.
            ? undefined : JSON.stringify([identity, this.host.windowContextIdentity?.() ?? this.selectionEpoch]);
    }
    private completeWindowContextObservation():boolean {
        try{
            const descriptor=validateWindowContext(this.host.windowContext?.()),observation=this.host.windowContextObservation?.();
            if(observation?.status!=='catalog_host_context')return false;
            const native=validateNativeHostContext(observation.descriptor),capabilities=observation.capabilities;
            if(!capabilities||typeof capabilities!=='object'||Array.isArray(capabilities))return false;
            const contract=(capabilities as CatalogObject).policy_contract;
            return native.host===descriptor.host&&native.key===descriptor.key&&typeof contract==='number'&&Number.isSafeInteger(contract)&&contract>=0;
        }catch{return false;}
    }
    private clearContextObservationTimer(): void {
        if (this.contextObservationTimer !== undefined) { clearTimeout(this.contextObservationTimer); this.contextObservationTimer = undefined; }
    }
    private scheduleContextObservation(observation: ContextObservation): void {
        if (!this.panelVisible || this.contextObservation !== observation || this.contextObservationTimer !== undefined) { return; }
        const delay = Math.max(0, (observation.retryAt ?? Date.now()) - Date.now());
        if (observation.attempts >= CONTEXT_OBSERVATION_ATTEMPTS || Date.now() + delay >= observation.deadline) {
            observation.state = 'stopped';
            this.host.log('AIRK connected-runtime capability observation exhausted its bounded retry budget.');
            return;
        }
        this.contextObservationTimer = setTimeout(() => {
            this.contextObservationTimer = undefined;
            if (this.panelVisible && this.contextObservation === observation && observation.owner === this.contextObservationOwner()) { this.observeConnectedContext(); }
        }, delay);
        this.contextObservationTimer.unref?.();
    }

    /** Observe native capabilities; only known read-only/pre-query refusals may retry. */
    private observeConnectedContext(retry=false):void {
        const owner = this.contextObservationOwner();
        if (!owner) { this.clearContextObservationTimer(); this.contextObservation = undefined; return; }
        if (this.contextObservation?.owner !== owner) {
            this.clearContextObservationTimer();
            this.contextObservation = { owner, attempts: 0, deadline: Date.now() + CONTEXT_OBSERVATION_BUDGET_MS, state: 'idle' };
        }
        let observation = this.contextObservation;
        // An explicit read can finish while the automatic observer is backing
        // off. Its current authenticated result satisfies the same owner; do
        // not later reread a newer catalog clock and retire an active review.
        if(!this.contextObservationRead&&this.completeWindowContextObservation()){
            this.clearContextObservationTimer();observation.state='complete';return;
        }
        if (retry && !this.contextObservationRead && !this.host.windowContextObservation?.()
            && ['complete', 'stopped'].includes(observation.state)) {
            observation = this.contextObservation = { owner, attempts: 0, deadline: Date.now() + CONTEXT_OBSERVATION_BUDGET_MS, state: 'idle' };
        }
        if (this.contextObservationRead || observation.state === 'complete' || observation.state === 'stopped') { return; }
        if (observation.state === 'waiting') {
            if (!this.panelVisible) { return; }
            if (Date.now() >= observation.deadline || observation.attempts >= CONTEXT_OBSERVATION_ATTEMPTS) { observation.state = 'stopped'; return; }
            if (Date.now() < (observation.retryAt ?? 0)) { this.scheduleContextObservation(observation); return; }
        }
        this.clearContextObservationTimer();
        observation.state = 'reading'; observation.attempts++;
        const current = () => this.contextObservation === observation && owner === this.contextObservationOwner();
        const read = Promise.resolve().then(() => current() ? this.host.prepareWindowContext!() : undefined).then(() => {
            if (current()) { observation.state = 'complete'; this.publish(); }
        }, error => {
            if (!current()) { return; }
            this.host.log(`AIRK connected-runtime capability observation failed: ${String(error)}`);
            if (error instanceof ServiceError && !error.outcomeUnknown
                && ['console_queue_full', 'catalog_control_connection_unavailable'].includes(error.code)) {
                observation.state = 'waiting';
                observation.retryAt = Date.now() + Math.min(4000, 250 * 2 ** (observation.attempts - 1));
                this.scheduleContextObservation(observation);
            } else { observation.state = 'stopped'; }
        }).finally(() => {
            if (this.contextObservationRead === read) { this.contextObservationRead = undefined; }
            // An old owner finishing cannot hydrate the replacement window; its
            // release may admit one fresh observation for the current owner.
            if (this.contextObservation !== observation || owner !== this.contextObservationOwner()) { this.observeConnectedContext(); }
        });
        this.contextObservationRead = read;
    }

    /** Observe source editors, ignoring webview focus loss and foreign projects. */
    private rememberSource(editor: vscode.TextEditor | undefined): boolean {
        if (!editor || !['file', 'vscode-remote'].includes(editor.document.uri.scheme) || !this.host.trusted()) { return false; }
        let changed = false;
        for (const spec of this.host.specs()) {
            if (!spec.service) { continue; }
            const relative = this.relativeSource(spec, editor.document.uri.fsPath);
            if (relative && this.sourceFiles.get(spec.service.project) !== relative) {
                this.sourceFiles.set(spec.service.project, relative); changed = true;
            }
        }
        while (this.sourceFiles.size > 64) { this.sourceFiles.delete(this.sourceFiles.keys().next().value!); }
        return changed;
    }

    private relativeSource(spec: LaunchSpec, file: string): string | undefined {
        const relative = nodePath.relative(displayPath(spec.root), displayPath(file));
        if (!relative || relative === '..' || relative.startsWith(`..${nodePath.sep}`) || nodePath.isAbsolute(relative)) { return undefined; }
        return relative.split(nodePath.sep).join('/');
    }

    /** Retain a per-project target while the Explorer occupies the active editor group. */
    private activeRelativePath(): string | undefined {
        return this.selected ? this.sourceFiles.get(this.selected) : undefined;
    }

    private pilotContext(): PilotViewContext {
        const identity = this.host.pilotIdentity?.();
        const key = JSON.stringify([this.selectionEpoch, this.panel.generation, this.host.trusted(), this.host.nativeExecutionEnabled?.() !== false]);
        if (!this.pilotOwner || identity !== this.pilotOwner.identity || key !== this.pilotOwner.key) {
            this.pilotOwner = { identity, key }; this.pilotEpoch++;
        }
        return { epoch: this.pilotEpoch, ...(this.selected ? { binding: this.selected } : {}), available: !this.disposed };
    }
    private adminContext(): Pick<AdminUiContext, 'epoch' | 'ready'> {
        if (!this.host.trusted() || this.host.nativeExecutionEnabled?.() === false)
            void this.host.revokeAdminManagement?.().catch(() => this.host.log('AIRK: captured Admin close was not confirmed.'));
        const identity = this.host.adminManagementIdentity?.() ?? this.host.pilotIdentity?.();
        const key = JSON.stringify([this.panel.generation, this.host.trusted(), this.host.nativeExecutionEnabled?.() !== false]);
        if (!this.adminOwner || identity !== this.adminOwner.identity || key !== this.adminOwner.key) {
            this.adminOwner = { identity, key }; this.adminEpoch++;
        }
        return { epoch: this.adminEpoch, ready: !this.disposed };
    }
    private requireProject(): string {
        if (!this.selected) { throw new EvidenceFailure(explorerError('NO_PROJECT')); }
        return this.selected;
    }
    private requireAuthorization(native=false): void {
        if(this.disposed)throw new EvidenceFailure(explorerError('CLIENT_NOT_AUTHORIZED'));
        if(!this.host.trusted())throw new EvidenceFailure(explorerError(this.host.workspaceTrusted?.()===false?'WORKSPACE_UNTRUSTED':'CLIENT_NOT_AUTHORIZED'));
        if(native&&this.host.nativeExecutionEnabled?.()===false)throw new NativeExecutionDisabled();
    }

    /** An unresolved automatic target never falls back to another read route. */
    private notReadable(): ReadRouteView | undefined {
        const route = this.host.readRoute?.();
        return route && ['not_readable', 'checking', 'failed'].includes(route.state) && !this.host.windowScope?.identity() ? route : undefined;
    }
    /** One agent fact read: validated first, then sent through the evidence session; a refusal returns with its native reply. */
    private async agentFact(input: AgentFactInput): Promise<AgentFactView> {
        let request;
        try { request = agentFactRequest(input); } catch (error) { throw invalidAgentFactInput(error); }
        return (await runAgentFact(this.session(), request, `agent:${request.read}`)).view;
    }
    /** The evidence session for the selected project, created lazily. */
    protected session(): EvidenceClient {
        this.requireAuthorization(true);
        const unreadable = this.notReadable();
        if (unreadable) { throw new EvidenceFailure(explorerError('index_read_unavailable', unreadable.message ?? (unreadable.state === 'not_readable'
            ? 'This index is in no index set. Make it readable in the Index library.' : 'The requested index scope is being checked or could not be resolved.'))); }
        const spec = this.host.specs().find(entry => entry.service?.project === this.selected);
        if (!spec) { throw new EvidenceFailure(explorerError('NO_PROJECT')); }
        if (!this.evidence) { this.evidence = new EvidenceClient(spec, this.host.version,{resolveConnection:this.host.prepareEvidenceConnection?.bind(this.host)}); }
        return this.evidence;
    }

    private detailSettingsKey(project: string): string | undefined {
        const object = (value: unknown): Record<string, unknown> => value && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : {};
        const state = this.control.state;
        const page = state.inactiveProjects ? state.activePage : state.page;
        const row = page?.projects.find(entry => object(object(entry.project).registration).binding === project);
        const snapshot = object(object(row?.inspection).snapshot);
        return typeof snapshot.incarnation === 'string' && typeof snapshot.settings_digest === 'string'
            ? JSON.stringify([snapshot.incarnation, snapshot.settings_digest, snapshot.vectors_enabled]) : undefined;
    }

    private loadStatus(kind: 'scalar' | 'details' = 'scalar'): Promise<void> {
        if (this.disposed) { return Promise.resolve(); }
        if (this.statusLoading) {
            if (kind !== 'details' || this.statusLoadingKind !== 'scalar') { return this.statusLoading; }
            const project = this.selected, epoch = this.selectionEpoch, identity = this.control.observationIdentity;
            const generation = this.panel.generation;
            const spec = JSON.stringify(this.host.specs().find(entry => entry.service?.project === project));
            return this.statusLoading.then(() => {
                if (!this.disposed && this.host.trusted() && this.panel.open && generation === this.panel.generation
                    && project === this.selected && epoch === this.selectionEpoch && identity === this.control.observationIdentity
                    && spec === JSON.stringify(this.host.specs().find(entry => entry.service?.project === project))) {
                    return this.loadStatus('details');
                }
            });
        }
        const project = this.selected;
        const epoch = this.selectionEpoch;
        const spec = this.host.specs().find(entry => entry.service?.project === project);
        if (!project || !this.host.trusted() || !spec) { return Promise.resolve(); }
        // Unresolved or unreadable target: the Overview names the cause; no read is sent.
        if (this.notReadable()) { return Promise.resolve(); }
        const binding = JSON.stringify(spec), generation = this.panel.generation;
        const identity = this.control.observationIdentity;
        const settings = this.detailSettingsKey(project);
        const bound = () => !this.disposed && this.host.trusted() && project === this.selected
            && identity === this.control.observationIdentity && epoch === this.selectionEpoch
            && (kind !== 'details' || settings === this.detailSettingsKey(project))
            && JSON.stringify(this.host.specs().find(entry => entry.service?.project === project)) === binding;
        const current = () => bound() && this.panel.open && generation === this.panel.generation;
        this.statusLoadingKind = kind;
        this.statusLoading = (async () => {
            try {
                const result = await this.session().call(kind === 'details' ? 'airk_diagnostics' : 'airk_status',
                    { response_mode: 'full' }, { timeout: kind === 'details' ? 90000 : 15000, supersede: 'status' });
                if (current()) {
                    const raw = result.payload.observed_unix_ms;
                    const received = Date.now();
                    const observed = kind === 'scalar' && typeof raw === 'number'
                        && Number.isSafeInteger(raw) && raw >= 0 ? Math.min(raw, received) : received;
                    const summary = statusSummary(result.payload, observed, result.rawPayload);
                    if (kind === 'details') { this.retainedDetails = { project, binding, identity, summary: { ...summary, detailsObservedAt: observed }, settings }; }
                    const prior = this.retainedDetails;
                    const detail = prior?.project === project && prior.binding === binding && prior.identity === identity
                        ? prior.summary : undefined;
                    this.status = kind === 'details' ? { ...summary, detailsObservedAt: observed } : scalarWithRetainedDetails(summary, detail, prior?.settings === this.detailSettingsKey(project));
                    this.statusFor = project; this.statusIdentity = identity; this.notice = undefined;
                }
            } catch (error) {
                if (current() && error instanceof EvidenceFailure && error.nativeResponse) {
                    const body = error.nativePayload ?? readResultBody(error.nativeResponse);
                    if (body.schema === 'airk.combined-read/1') {
                        this.status = statusSummary(body, Date.now(), error.nativeResponse);
                        this.statusFor = project; this.statusIdentity = identity;
                    } else if (error.nativePayload && !Object.keys(body).length) {
                        this.status = { ...statusSummary({}, Date.now()), nativeFailure: error.nativeResponse };
                        this.statusFor = project; this.statusIdentity = identity;
                    }
                }
                if (current() && failure(error).code !== 'NO_PROJECT') { this.notice = failure(error); }
            } finally {
                this.statusLoading = undefined; this.statusLoadingKind = undefined;
                if (current()) { this.publish(); }
                // A new visible recipient/binding gets its OWN observation. Do
                // not publish the old response into a recreated panel or trust scope.
                if (!this.disposed && this.host.trusted() && this.retained && this.panel.open
                    && (!bound() || generation !== this.panel.generation)) { void this.loadStatus(); }
            }
        })();
        return this.statusLoading;
    }

    private respond(requestId: string, outcome: { data: unknown } | { error: ExplorerError }): void {
        const message: HostMessage = 'data' in outcome
            ? { v: MESSAGE_VERSION, type: 'result', requestId, ok: true, data: outcome.data }
            : { v: MESSAGE_VERSION, type: 'result', requestId, ok: false, error: outcome.error };
        this.panel.post(message);
    }

    private async handle(message: WebviewMessage): Promise<void> {
        if (this.disposed) { return; }
        const epoch = this.selectionEpoch;
        const panelGeneration = this.panel.generation;
        try {
            const data = await this.dispatch(message);
            // Native catalog handlers fence their control/window owner and
            // exact reviewed inputs internally. Evidence discovery or selection
            // can change while those operations return their committed receipt.
            // Recommendation reads/actions still belong to the evidence epoch.
            const catalogManagement=message.type.startsWith('indexing.')&&!message.type.startsWith('indexing.recommendations')||message.type==='library.read';
            // A draft can install its transient grant and an independent Search can
            // resume the saved scope before taking its own evidence epoch.
            const managementOrLocal=['admin.session','admin.call','admin.close','admin.catalogExport','pilot.read','admin.open','manage.command','work.action','work.usage','work.activity','work.sessions','agents.read','agents.connect','agents.disconnect','notice.dismiss','details.copy','workbench.toggle','workbench.focus','extension.reload','indexing.recommendations.use','suggestions.resolve'].includes(message.type);
            if (epoch !== this.selectionEpoch && !catalogManagement&&!managementOrLocal&&!['project.select', 'status.refresh', 'source.choose', 'search.run'].includes(message.type)) { throw new EvidenceFailure(explorerError('REQUEST_SUPERSEDED')); }
            if (message.type !== 'ready' && panelGeneration === this.panel.generation) { this.respond(message.requestId, { data: data ?? null }); }
        } catch (error) {
            if (panelGeneration === this.panel.generation) { this.respond(message.requestId, { error: failure(error) }); }
        }
    }

    protected async dispatch(message: WebviewMessage): Promise<unknown> {
        if(this.disposed)throw new EvidenceFailure(explorerError('CLIENT_NOT_AUTHORIZED'));
        if(message.type.startsWith('indexing.'))this.requireAuthorization(true);
        switch (message.type) {
            case 'admin.catalogExport': {
                this.requireAuthorization(true);
                if (!this.host.catalogExport) throw new EvidenceFailure(explorerError('CAPABILITY_DISABLED'));
                const current = () => !this.disposed && this.adminContext().epoch === message.epoch;
                if (!current()) throw new EvidenceFailure(explorerError('REQUEST_SUPERSEDED'));
                const document = await this.host.catalogExport(message.capture);
                this.requireAuthorization(true);
                if (!current()) throw new EvidenceFailure(explorerError('REQUEST_SUPERSEDED'));
                return document;
            }
            case 'admin.session': case 'admin.call': case 'admin.close': {
                if (message.type !== 'admin.close') this.requireAuthorization(true);
                if (!this.host.adminManagement) throw new EvidenceFailure(explorerError('CAPABILITY_DISABLED'));
                const panel = this.panel.generation;
                const pending = this.host.adminManagement(message, () => ({ ...this.adminContext(), ready: !this.disposed && panel === this.panel.generation }), status => {
                    if (status === 401 && !this.disposed && panel === this.panel.generation && message.epoch === this.adminContext().epoch)
                        this.panel.post({ v: 1, type: 'admin.ended', epoch: message.epoch, status: 401 });
                });
                if (message.type !== 'admin.close') return pending;
                try { return await pending; }
                finally { this.adminOwner = undefined; this.publish(); }
            }
            case 'pilot.read': {
                this.requireAuthorization(true);
                if (!this.host.pilotRead) throw new EvidenceFailure(explorerError('CAPABILITY_DISABLED', 'The shared read preview is not available in this host.'));
                const panel = this.panel.generation;
                return this.host.pilotRead(message, () => ({ ...this.pilotContext(), available: !this.disposed && panel === this.panel.generation }));
            }
            case 'notice.dismiss': return this.dismissNotice(message.key);
            case 'indexing.recommendations':{
                return this.indexing.recommendations(async()=>{
                    const result=await this.session().call('airk_query_scope',{...message.arguments,view:'recommendations',max_bytes:65536},{supersede:'recommendations'});
                    return result.payload;
                });
            }
            case 'indexing.recommendations.dismiss': return this.indexing.dismissRecommendations();
            case 'indexing.recommendations.copy':
            case 'indexing.recommendations.use': {
                const prior=this.indexing.snapshot().recommendations;
                const scopeEpoch=this.selectionEpoch;
                const adviceCurrent=this.indexing.recommendationGuard();
                if(prior?.schema!=='airk.recommendations/1')throw new Error('Read current recommendations first.');
                const selection=prior.selected as CatalogObject;
                const choice={project_ids:selection.project_ids,index_ids:selection.index_ids,member_availability:selection.member_availability};
                // Revalidate the exact selection and current grants before an action.
                const current=(await this.session().call('airk_query_scope',{view:'recommendations',selection:choice,max_bytes:65536},{supersede:'recommendations'})).payload;
                this.requireAuthorization(true);
                adviceCurrent();
                if(scopeEpoch!==this.selectionEpoch||this.indexing.snapshot().recommendations!==prior)throw new Error('Recommendations changed; refresh before acting.');
                if(current.scope_identity!==prior.scope_identity||current.catalog_revision!==prior.catalog_revision)throw new Error('Recommendations changed; refresh before acting.');
                if(message.type==='indexing.recommendations.copy'){
                    const instructions=current.instructions as CatalogObject;
                    if(instructions.status!=='available'||typeof instructions.text!=='string')throw new Error('Scope instructions unavailable.');
                    await vscode.env.clipboard.writeText(instructions.text);return {copied:true};
                }
                // Prefill Workbench with the reviewed selection for this search.
                if(!this.host.prefillRecommendedSearch||!this.host.windowScope?.available())throw new EvidenceFailure(explorerError('CAPABILITY_DISABLED','The window search scope is not available from this AIRK Service (window-scope/1).'));
                await this.scopeWork(()=>this.host.prefillRecommendedSearch!({query:'',mode:'lexical',limit:12,maxBytes:8192,fullChunks:false,...choice} as SearchDraft));
                return {prefilled:true};
            }
            case 'workspace.manageTrust':
                if(this.disposed)throw new EvidenceFailure(explorerError('CLIENT_NOT_AUTHORIZED'));
                if(this.host.workspaceTrusted?.()!==false&&!this.host.trusted())throw new EvidenceFailure(explorerError('CLIENT_NOT_AUTHORIZED'));
                await vscode.commands.executeCommand(MANAGE_WORKSPACE_TRUST_COMMAND);return;
            // The window search scope (U77): choices are read read-only through the session; Apply grants
            // them with scope_select and nothing selected releases (scope_release). Index sets are created in the Index library.
            case 'indexing.scope.read': {
                const scope=this.scopeHost();
                await this.scopeWork(()=>scope.readSearchScope(message.kind,message.next));
                if(!message.next||!this.host.windowScope?.searchScopeChoices()?.indexSets)await scope.readIndexSets?.();
                return this.indexingView();
            }
            // Nothing selected releases the scope (the Overview and Search "Clear"); reads return to the selected project.
            case 'indexing.scope.apply': {
                const scope=this.scopeHost();
                return this.scopeWork(()=>scope.applySearchScope(message.selection));
            }
            case 'indexing.scope.saveSet': {
                const scope=this.scopeHost();
                if(!scope.saveIndexSet)throw new EvidenceFailure(explorerError('CAPABILITY_DISABLED','Creating index sets is not available in this window.'));
                return this.scopeWork(()=>scope.saveIndexSet!(message.name,message.selection));
            }
            case 'indexing.scope.describe': {
                const scope=this.scopeHost();
                if(!scope.describe)throw new EvidenceFailure(explorerError('CAPABILITY_DISABLED','Editing descriptions is not available in this window.'));
                return this.scopeWork(()=>scope.describe!(message.kind,message.id,message.text));
            }
            case 'library.read': {
                this.requireAuthorization(true);
                if(!this.host.catalogControl)throw new EvidenceFailure(explorerError('CAPABILITY_DISABLED','The index library is not available in this window.'));
                const {method,kind,id,after,revision}=message;
                // Complete native response or error; a failed read never becomes an empty library.
                return readLibrary({method,...(kind?{kind}:{}),...(id?{id}:{}),...(after?{after}:{}),...(revision!==undefined?{revision}:{})},
                    value=>this.host.catalogControl!(value));
            }
            case 'admin.open': {
                this.requireAuthorization(true);
                if(!this.host.openAdmin)throw new EvidenceFailure(explorerError('CAPABILITY_DISABLED','AIRK Admin cannot be opened from this window.'));
                await this.host.openAdmin({ page: 'overview' });
                return {requested:true};
            }
            case 'details.copy': {
                this.requireAuthorization();
                const status=message.project===this.selected&&this.statusFor===this.selected&&this.statusIdentity===this.control.observationIdentity?this.status:undefined;
                const text=panelDetails(managementView(this.control.state),message.section,this.host.version,message.project,status);
                await vscode.env.clipboard.writeText(text);return {copied:true};
            }
            case 'workbench.focus':
                await vscode.commands.executeCommand('airk.workbench.focus');
                return { requested: true };
            case 'workbench.toggle':
                await this.host.toggleWorkbench?.();
                this.publish();return;
            case 'extension.reload':
                if(this.host.extensionUpdate?.())await this.host.reloadUpdatedExtension?.();
                return;
            case 'help.choose': {
                const route = parseRoute(message.route)!;
                const workspace = WORKSPACES.find(entry => entry.id === route.workspace)!;
                const tab = workspace.tabs.find(entry => entry.id === route.tab);
                const screen = `${workspace.title}${tab ? ` › ${tab.title}` : ''}`;
                const choice = await vscode.window.showQuickPick([
                    { label: `Help for ${screen}`, description: 'Guidance for the screen you are on', destination: 'screen' as const },
                    { label: 'Browse all help', description: 'Search all Explorer and AIRK engine guidance', destination: 'general' as const },
                ], { title: 'AIRK Help', placeHolder: 'Choose screen guidance or general help' });
                return choice?.destination ?? null;
            }
            case 'source.choose': {
                this.requireAuthorization();
                const project = this.requireProject(), epoch = this.selectionEpoch;
                const spec = this.host.specs().find(entry => entry.service?.project === project);
                if (!spec) { throw new EvidenceFailure(explorerError('NO_PROJECT')); }
                const tabs = vscode.window.tabGroups?.all.flatMap(group => group.tabs.flatMap(tab => {
                    const input = tab.input as { uri?: vscode.Uri; modified?: vscode.Uri } | undefined;
                    return input?.uri ?? input?.modified ?? [];
                })) ?? vscode.workspace.textDocuments.map(document => document.uri);
                const openFiles = [...new Map(tabs.filter(uri => ['file', 'vscode-remote'].includes(uri.scheme)).map(uri => [`${uri.scheme}:${uri.fsPath}`, uri])).values()];
                const items = openFiles.map(uri => {
                    const owner = this.host.specs().find(entry => entry.service && this.relativeSource(entry, uri.fsPath));
                    return { label: nodePath.basename(uri.fsPath), description: uri.fsPath,
                        detail: owner ? `Project: ${owner.name ?? owner.collection}${owner.service?.project !== project ? ' · switches the selected project' : ''}` : 'Outside the open AIRK projects; choose its project before examining indexed evidence', uri, owner };
                });
                const picked = await vscode.window.showQuickPick([...items, { label: 'Choose another file…', description: 'Browse files in the selected project', uri: undefined, owner: spec }],
                    { title: 'AIRK source file', placeHolder: 'Choose an open editor file, or browse for another file', matchOnDescription: true });
                if (!picked) { return; }
                const [file] = picked.uri ? [picked.uri] : await vscode.window.showOpenDialog({ title: 'Choose source file for AIRK Explorer', canSelectMany: false, canSelectFiles: true, canSelectFolders: false, defaultUri: vscode.Uri.file(displayPath(spec.root)) }) ?? [];
                if (!file) { return; }
                if (this.disposed || !this.host.trusted() || epoch !== this.selectionEpoch) { throw new EvidenceFailure(explorerError('STALE_BINDING')); }
                const owner = picked.uri ? picked.owner : spec;
                const relative = owner && ['file', 'vscode-remote'].includes(file.scheme) ? this.relativeSource(owner, file.fsPath) : undefined;
                if (!relative) { throw new EvidenceFailure(explorerError('NO_SOURCE_FILE', 'Choose a file inside the selected project.')); }
                if (owner?.service?.project !== project) { this.select(owner!.service!.project); }
                this.sourceFiles.set(owner!.service!.project, relative); this.publish();
                return;
            }
            case 'help.openExternal': {
                const key = (message as WebviewMessageOf<'help.openExternal'>).destination as keyof typeof ABOUT_LINKS;
                return { opened: await vscode.env.openExternal(vscode.Uri.parse(ABOUT_LINKS[key].url)) };
            }
            case 'ready':
                this.indexingDelivery=undefined;
                this.publish(); this.panel.post({ v: MESSAGE_VERSION, type: 'navigate', route: this.route });
                if (this.searchState) { this.panel.post({ v: MESSAGE_VERSION, type: 'search.session', session: this.searchState }); }
                return;
            case 'nav.go': {
                const route = parseRoute(message.route);
                if (!route) { throw new EvidenceFailure(explorerError('INVALID_MESSAGE')); }
                this.route = formatRoute(route); return;
            }
            case 'project.select': {
                const typed = message as WebviewMessageOf<'project.select'>;
                if (!this.host.specs().some(spec => spec.service?.project === typed.project)) { throw new EvidenceFailure(explorerError('NO_PROJECT')); }
                this.select(typed.project); this.publish(); await this.loadStatus(); return;
            }
            case 'status.refresh': await Promise.all([this.loadStatus('details'), this.control.refresh()]); return;
            case 'manage.observe': {
                this.managementOpen = (message as WebviewMessageOf<'manage.observe'>).open;
                this.publish(); return;
            }
            case 'manage.command': {
                this.requireAuthorization();
                const command=(message as WebviewMessageOf<'manage.command'>).command;
                return (await vscode.commands.executeCommand(command)) ?? undefined;
            }
            // U103: everyday actions on the selected index; the complete native outcome returns, refused or not.
            case 'work.action': {
                this.requireAuthorization(true);
                if(!this.host.workAction)throw new EvidenceFailure(explorerError('CAPABILITY_DISABLED','Index actions are not available in this window.'));
                if(!this.host.specs().some(spec=>spec.service?.project===message.project))throw new EvidenceFailure(explorerError('NO_PROJECT'));
                if((message.action==='retry'||message.action==='cancel')&&!message.job)throw new EvidenceFailure(explorerError('INVALID_MESSAGE','Choose the job to retry or cancel.'));
                const outcome=await this.host.workAction(message.action,message.project,message.job);
                this.publish();
                if(this.panel.open)void this.loadStatus();
                return outcome;
            }
            case 'work.usage': {
                this.requireAuthorization(true);
                if(!this.host.usage)throw new EvidenceFailure(explorerError('CAPABILITY_DISABLED','Usage is not available in this window.'));
                return this.host.usage(this.requireProject(),message.days);
            }
            case 'work.activity': {
                this.requireAuthorization(true);
                if(!this.host.activity)throw new EvidenceFailure(explorerError('CAPABILITY_DISABLED','Activity is not available in this window.'));
                return this.host.activity();
            }
            // Step 5.2: the tracked client sessions; the complete command outcome maps to the shared view.
            case 'work.sessions': {
                this.requireAuthorization(true);
                if(!this.host.agentSessions)throw new EvidenceFailure(explorerError('CAPABILITY_DISABLED','Tracked sessions are not available in this window.'));
                return sessionsView(await this.host.agentSessions());
            }
            // U104, U105: Management › Agents. Failures keep their native code (scopeWork).
            case 'agents.read':
            case 'agents.connect':
            case 'agents.disconnect': {
                this.requireAuthorization(true);
                const agents=this.host.agents;
                if(!agents)throw new EvidenceFailure(explorerError('CAPABILITY_DISABLED','Agent connections are not available in this window.'));
                switch(message.type){
                    case 'agents.read': return this.scopeWork(()=>agents.read());
                    case 'agents.connect': return this.scopeWork(()=>agents.connect(message.client));
                    case 'agents.disconnect': return this.scopeWork(()=>agents.disconnect(message.client));
                }
                throw new EvidenceFailure(explorerError('INVALID_MESSAGE'));
            }
            case 'search.form': {
                const { project, selectionEpoch, query, mode, pathPrefix, limit, maxBytes, fullChunks, limitPerIndex } = message;
                if (project !== this.requireProject() || selectionEpoch !== this.selectionEpoch) { throw new EvidenceFailure(explorerError('REQUEST_SUPERSEDED')); }
                this.searchState = { ...this.searchState, project, selectionEpoch, form: { query, mode, pathPrefix, limit, maxBytes, fullChunks, ...(limitPerIndex !== undefined ? { limitPerIndex } : {}) }, busy: this.searchState?.busy ?? false, page: this.searchState?.page ?? 0 };
                return;
            }
            case 'search.page': {
                if (message.project !== this.requireProject() || message.selectionEpoch !== this.selectionEpoch || !this.searchState) { throw new EvidenceFailure(explorerError('REQUEST_SUPERSEDED')); }
                const last = Math.max(0, Math.ceil((this.searchState.result?.hits.length ?? 0) / 20) - 1);
                this.searchState = { ...this.searchState, page: Math.min(message.page, last) };
                return;
            }
            case 'search.run': {
                const typed = message as WebviewMessageOf<'search.run'>;
                this.requireAuthorization(true);
                if (this.host.resumeDefaultSearch) await this.scopeWork(() => this.host.resumeDefaultSearch!());
                const project = this.requireProject();
                if (this.searchState?.result) { this.searchState = { ...this.searchState, resultStale: true }; }
                const installation = this.host.verifiedInstallationIdentity?.();
                if (this.host.verifiedInstallationIdentity && installation === undefined) {
                    throw new EvidenceFailure(explorerError('SERVICE_UNAVAILABLE'));
                }
                // (U107) Max results per index applies only to a read that spans several indexes: the window's search scope.
                if (typed.limitPerIndex !== undefined && !(this.host.trusted() && scopeSpansIndexes(this.host.windowScope?.searchScopeSummary()))) {
                    throw new EvidenceFailure(explorerError('CAPABILITY_DISABLED', 'Max results per index applies only while the search scope spans several indexes.'));
                }
                const args = searchArgs(typed);
                const window = this.host.windowScope;
                const scope = windowSearchScope(window?.searchScopeSummary());
                const route = this.host.readRoute?.();
                const open = !scope && route?.state === 'workspace' ? route : undefined;
                if (window?.available() && !scope && !open) {
                    throw new EvidenceFailure(explorerError('SCOPE_NOT_GRANTED', 'Choose a live WindowScope search selection.'));
                }
                if (scope) {
                    args.index_ids = scope.indexes;
                    args.project_ids = scope.projects;
                    args.member_availability = 'report';
                    args.response_mode = 'full';
                } else if (open) {
                    // A stored workspace default reads exactly as the CLI's folder search does: the
                    // full native body, with any scoring bound to that admitted Open selection.
                    args.response_mode = 'full';
                }
                const beforeScope = this.searchReadScope(project, scope), connection = this.control.observationIdentity;
                const prior = this.ownedSearch(beforeScope);
                if (this.completedSearch && !prior) { this.invalidateSearch(false); }
                const selectionEpoch = this.selectionEpoch, sequence = ++this.searchSequence;
                const binding = JSON.stringify(this.host.specs().find(entry => entry.service?.project === project));
                const { query, mode, limit, maxBytes, fullChunks, limitPerIndex } = typed;
                this.searchState = { project, selectionEpoch,
                    form: { query, mode, limit, maxBytes, fullChunks, pathPrefix: typed.pathPrefix ?? '', ...(limitPerIndex !== undefined ? { limitPerIndex } : {}) },
                    busy: true, page: this.searchState?.page ?? 0, ...(prior ? { result: prior.result, resultStale: true } : {}) };
                const publish = () => { this.panel.post({ v: MESSAGE_VERSION, type: 'search.session', session: this.searchState! }); };
                const ownsSearch = () => !this.disposed && this.host.trusted() && this.host.nativeExecutionEnabled?.() !== false
                    && project === this.selected && sequence === this.searchSequence && this.searchState?.project === project
                    && installation === this.host.verifiedInstallationIdentity?.();
                const current = () => ownsSearch() && selectionEpoch === this.selectionEpoch && connection === this.control.observationIdentity
                    && beforeScope === this.searchReadScope(project)
                    && JSON.stringify(this.host.specs().find(entry => entry.service?.project === project)) === binding;
                publish();
                try {
                    // Resolve the default's exact selection before sending; scoring never binds to anything the reply supplies.
                    const owner = this.host.windowScope;
                    const captured = open?.workspaceDefault && owner?.openDefaultSelection
                        ? await Promise.resolve().then(() => owner.openDefaultSelection!(open.workspaceDefault!)).catch(() => undefined) : undefined;
                    if (!current()) { throw new EvidenceFailure(explorerError('REQUEST_SUPERSEDED')); }
                    const result = await this.session().call('airk_search', args, { supersede: 'search', timeout: READ_TRANSPORT_DEADLINE_MS });
                    if (!current()) { throw new EvidenceFailure(explorerError('REQUEST_SUPERSEDED')); }
                    const status = this.statusFor === project && this.statusIdentity === this.control.observationIdentity ? this.status : undefined;
                    let scoring: ReturnType<typeof scoredSearch>, withheld: OpenScoringWithheld | undefined, stale = false;
                    if (open && result.scoring !== undefined) {
                        // Scoring is display enrichment: anything short of an exact binding withholds it and keeps the results.
                        const bound = bindOpenScoring(result.payload, captured);
                        if ('withheld' in bound) { withheld = bound.withheld; }
                        else if (!await owner?.confirmWorkspaceDefault?.(open)) { withheld = 'default_changed'; }
                        else {
                            try { scoring = scoredSearch(result.scoring, result.payload, bound.scope); }
                            catch { withheld = 'selection_differs'; }
                        }
                        if (!current()) { throw new EvidenceFailure(explorerError('REQUEST_SUPERSEDED')); }
                    } else if (open) {
                        // An unscored Open reply is still checked against the request-time revision and stored default.
                        stale = openRevisionChanged(result.payload, captured)
                            || await Promise.resolve().then(() => owner?.confirmWorkspaceDefault?.(open)).then(same => same === false, () => true);
                        if (!current()) { throw new EvidenceFailure(explorerError('REQUEST_SUPERSEDED')); }
                    } else {
                        scoring = scoredSearch(result.scoring, result.payload, scope);
                    }
                    let view = searchView(project, typed, result.payload, result.publication, this.refs,
                        { ...(status?.semantic ? { semantic: status.semantic } : {}), ...(status?.vectorsEnabled !== undefined ? { vectorsEnabled: status.vectorsEnabled } : {}) }, result.rawPayload, scoring, !!open);
                    if (withheld) view = { ...view, warnings: [openScoringWithheld(withheld), ...view.warnings] };
                    else if (stale) view = { ...view, warnings: [OPEN_RESULTS_STALE, ...view.warnings] };
                    const completed = { ...this.searchState!, result: view, resultStale: stale || withheld === 'catalog_changed' || withheld === 'default_changed', page: 0, busy: false };
                    if (serializedSearchViewBytes(completed) > 3 * 65_536 + 4_096) {
                        this.refs.clear();
                        throw new EvidenceFailure(explorerError('TOOL_ERROR', 'Search exceeded the presentation byte limit.'));
                    }
                    const vector = result.payload.schema === 'airk.combined-read/1' ? result.payload.publication_vector : undefined;
                    const publication = view.publication ?? (vector && typeof vector === 'object' && !Array.isArray(vector)
                        ? JSON.stringify(vector) : undefined);
                    this.completedSearch = Object.freeze({ installation, project, scope: beforeScope, publication, result: view });
                    this.searchState = completed; publish();
                    // Search evidence travels once through search.session. The
                    // correlated response only releases the requesting waiter.
                    return { completed: true };
                } catch (error) {
                    const refusal = failure(error);
                    if (ownsSearch()) {
                        this.searchState = { ...this.searchState!, busy: false, resultStale: this.searchState!.result !== undefined,
                            ...(current() || refusal.retryable ? { error: refusal.message, failure: refusal }
                                : { error: explorerError('REQUEST_SUPERSEDED').message }),
                            ...((current() || refusal.retryable) && error instanceof EvidenceFailure && error.nativeResponse ? { nativeFailure: error.nativeResponse } : {}) };
                        publish();
                    }
                    throw error;
                }
            }
            case 'evidence.expand': {
                const typed = message as WebviewMessageOf<'evidence.expand'>;
                const project = this.requireProject();
                const ref = this.refs.get(typed.ref, project);
                if (!ref.publication) { throw new EvidenceFailure(explorerError('EVIDENCE_MISMATCH')); }
                const infoResult = await this.session().call('airk_file_info', { path: ref.path, revision: ref.publication, known_hash: ref.contentHash, ...originArgs(ref.origin) });
                const info = originatingResult(infoResult.payload, ref.origin);
                if ((info.publication ?? infoResult.publication) !== ref.publication) { throw new EvidenceFailure(explorerError('EVIDENCE_MISMATCH')); }
                // Extracted coordinates have no host-known page boundary: keep one cited line.
                const sourceLines = info.payload.line_basis === 'source';
                const result = await this.session().call('airk_context', { path: ref.path, line: ref.startLine,
                    before: sourceLines ? typed.before : 0, after: sourceLines ? typed.after : 0, revision: ref.publication, known_hash: ref.contentHash, max_bytes: 32768, ...originArgs(ref.origin) }, { timeout: READ_TRANSPORT_DEADLINE_MS });
                const selected = originatingResult(result.payload, ref.origin);
                if ((selected.publication ?? result.publication) !== ref.publication) { throw new EvidenceFailure(explorerError('EVIDENCE_MISMATCH')); }
                return passageView(project, result.payload, result.publication, this.refs);
            }
            case 'source.open': {
                const typed = message as WebviewMessageOf<'source.open'>;
                const project = this.requireProject();
                const ref = this.refs.get(typed.ref, project);
                // The location on disk comes from AIRK's own file record, never from the webview.
                const native=await this.session().call('airk_file_info', { path: ref.path, ...originArgs(ref.origin) }, { timeout: READ_TRANSPORT_DEADLINE_MS });
                const selected=originatingResult(native.payload,ref.origin),info=selected.payload;
                const source = info.source as Record<string, unknown> | undefined;
                if (!source || typeof source.root !== 'string' || typeof source.relative_path !== 'string') {
                    throw new EvidenceFailure(explorerError('TOOL_ERROR', 'AIRK did not report a source location for this file.'));
                }
                return openSource({ root: source.root, relative: source.relative_path, contentHash: ref.contentHash, startLine: ref.startLine,
                    savedState:nativeSavedSourceState(info,ref.contentHash,selected.publication??native.publication),nativeResult:native.rawPayload??native.payload,
                    nativeMessage:info.content_hash!==ref.contentHash?'The indexed hash changed since this citation; a saved-source comparison for that older hash is unavailable.':verificationLabel(info.source_verification),
                    ...(typeof info.line_basis === 'string' ? { lineBasis: info.line_basis } : {}) });
            }
            case 'code.symbols': {
                const typed = message as WebviewMessageOf<'code.symbols'>, project = this.requireProject();
                return runFacts(this.session(), this.facts, project, { tool: 'airk_symbols', limit: typed.limit,
                    args: scoped({ limit: typed.limit, max_bytes: 16384, ...(typed.name?.trim() ? { name: typed.name.trim() } : {}) }, typed.pathPrefix) });
            }
            case 'code.facts': {
                const typed = message as WebviewMessageOf<'code.facts'>, project = this.requireProject();
                return runFacts(this.session(), this.facts, project, { tool: 'airk_code_facts', limit: typed.limit,
                    args: scoped({ name: typed.name.trim(), limit: typed.limit, max_bytes: 32768 }, typed.pathPrefix) });
            }
            case 'code.references': {
                const typed = message as WebviewMessageOf<'code.references'>, project = this.requireProject();
                return runFacts(this.session(), this.facts, project, { tool: 'airk_references', limit: typed.limit,
                    args: scoped({ name: typed.name.trim(), limit: typed.limit, max_bytes: 16384 }, typed.pathPrefix) });
            }
            case 'code.relationships': {
                const typed = message as WebviewMessageOf<'code.relationships'>, project = this.requireProject();
                const symbol = this.facts.symbols.get(typed.symbol, project);
                return runFacts(this.session(), this.facts, project, { tool: 'airk_relationships', limit: typed.limit,
                    args: { symbol: symbol.symbolId, direction: typed.direction, hops: typed.hops, limit: typed.limit, max_bytes: 16384, ...originArgs(symbol.origin) } });
            }
            case 'code.outline': {
                const typed = message as WebviewMessageOf<'code.outline'>, project = this.requireProject();
                const ref = typed.ref ? this.refs.get(typed.ref, project) : undefined;
                const path = ref?.path ?? this.activeRelativePath();
                if (!path) { throw new EvidenceFailure(explorerError('NO_SOURCE_FILE')); }
                return runFacts(this.session(), this.facts, project, { tool: 'airk_outline', limit: 100, args: { path, limit: 100, max_bytes: 32768, ...originArgs(ref?.origin) } });
            }
            // Step 5.2: the agent facts of the chosen file, an outline row or a symbol, through `tools call` like every read.
            case 'agent.tests': {
                const typed = message as WebviewMessageOf<'agent.tests'>, project = this.requireProject();
                const ref = typed.ref ? this.refs.get(typed.ref, project) : undefined;
                return this.agentFact({ read: 'tests', ...(ref?.path ?? this.activeRelativePath() ? { path: ref?.path ?? this.activeRelativePath() } : {}), ...(typed.symbol ? { symbol: typed.symbol } : {}) });
            }
            case 'agent.related': {
                const typed = message as WebviewMessageOf<'agent.related'>, project = this.requireProject();
                const ref = typed.ref ? this.refs.get(typed.ref, project) : undefined;
                const path = ref?.path ?? this.activeRelativePath();
                // A described change names no file; an outline row names its line; a typed symbol names itself; else the file.
                return this.agentFact(typed.change ? { read: 'related', change: typed.change, ...(typed.purpose ? { purpose: typed.purpose } : {}), ...(typed.detail ? { detail: true } : {}) }
                    : { read: 'related', ...(path ? { path } : {}), ...(ref ? { line: ref.startLine } : {}), ...(typed.symbol ? { symbol: typed.symbol } : {}),
                        ...(typed.purpose ? { purpose: typed.purpose } : {}), ...(typed.detail ? { detail: true } : {}) });
            }
            case 'agent.map': {
                this.requireProject();
                return this.agentFact({ read: 'map', focus: (message as WebviewMessageOf<'agent.map'>).focus });
            }
            case 'docs.facts': {
                const typed = message as WebviewMessageOf<'docs.facts'>, project = this.requireProject();
                return runFacts(this.session(), this.facts, project, { tool: 'airk_document_facts', limit: typed.limit,
                    args: scoped({ limit: typed.limit, max_bytes: 32768, ...(typed.kind !== 'any' ? { kind: typed.kind } : {}),
                        ...(typed.name?.trim() ? { name: typed.name.trim() } : {}) }, typed.pathPrefix) });
            }
            case 'evidence.inspect': {
                const typed = message as WebviewMessageOf<'evidence.inspect'>, project = this.requireProject();
                const path = typed.ref ? undefined : this.activeRelativePath();
                if (!typed.ref && !path) { throw new EvidenceFailure(explorerError('NO_SOURCE_FILE')); }
                return inspect(this.session(), this.refs, project, typed.ref, dirtyFile, path);
            }
            case 'evidence.check': {
                const typed = message as WebviewMessageOf<'evidence.check'>, project = this.requireProject();
                return checkCitations(this.session(), this.refs, project, typed.text, dirtyFile);
            }
            case 'help.engine': {
                const typed = message as WebviewMessageOf<'help.engine'>;
                this.requireProject();
                if ([typed.topic, typed.command, typed.tool].filter(Boolean).length > 1) { throw new EvidenceFailure(explorerError('INVALID_MESSAGE', 'Choose one help selector.')); }
                const result = await this.session().call('airk_help', { ...(typed.topic ? { topic: typed.topic } : {}), ...(typed.command ? { command: typed.command } : {}),
                    ...(typed.tool ? { tool: typed.tool } : {}), ...(typed.startLine ? { start_line: typed.startLine } : {}), max_bytes: 16384 }, { timeout: READ_TRANSPORT_DEADLINE_MS });
                return engineHelp(result.payload);
            }
            case 'list.more': {
                const typed = message as WebviewMessageOf<'list.more'>;
                return continueFacts(this.session(), this.facts, this.requireProject(), typed.more);
            }
            case 'strategy.run': {
                const typed = message as WebviewMessageOf<'strategy.run'>, project = this.requireProject(),selection=this.selectionEpoch;
                const checked = validateStrategy(typed.strategy);
                if (!checked.ok) { throw new EvidenceFailure(explorerError('INVALID_SCHEMA', checked.errors.slice(0, 5).join('; '))); }
                const result=await runStrategy({ strategy: checked.strategy, params: textRecord(typed.params, 8), scope: textRecord(typed.scope, 1) },
                    { session: this.session(), facts: this.facts, project, extensionVersion: this.host.version, dirty: dirtyAt });
                if(!this.host.trusted()||selection!==this.selectionEpoch||this.requireProject()!==project)throw new EvidenceFailure(explorerError('STALE_BINDING'));
                const captured={...result,hostRunId:randomUUID().replaceAll('-','')};this.lastStrategyRun={project,selection,result:structuredClone(captured)};return captured;
            }
            case 'strategy.run.export':{
                const saved=this.lastStrategyRun,typed=message as WebviewMessageOf<'strategy.run.export'>;
                const current=()=>{if(!this.host.trusted()||!saved||saved.project!==this.requireProject()||saved.selection!==this.selectionEpoch||saved.result.hostRunId!==typed.runId||saved.result.manifest.evidenceDigest!==typed.digest)throw new EvidenceFailure(explorerError('STALE_BINDING'));};current();
                const text=JSON.stringify(saved!.result,null,2)+'\n';
                if(typed.format==='copy'){await vscode.env.clipboard.writeText(text);current();return {copied:true};}
                const target=await vscode.window.showSaveDialog({title:'Export complete strategy run and native source checks',filters:{JSON:['json']}});if(!target)return {saved:false};current();
                await vscode.workspace.fs.writeFile(target,new TextEncoder().encode(text));return {saved:true};
            }
            case 'strategy.export': {
                const checked = validateStrategy((message as WebviewMessageOf<'strategy.export'>).strategy);
                if (!checked.ok) { throw new EvidenceFailure(explorerError('INVALID_SCHEMA', checked.errors.slice(0, 5).join('; '))); }
                return exportStrategy(checked.strategy);
            }
            case 'strategy.import': return (await importStrategy()) ?? null;
            case 'studio.save': {
                const typed = message as WebviewMessageOf<'studio.save'>, epoch = this.selectionEpoch;
                const document = validateStudio(typed.document);
                if (!document) { throw new EvidenceFailure(explorerError('INVALID_SCHEMA', 'Invalid Studio document.')); }
                const root = this.host.specs().find(spec => spec.service?.project === this.selected)?.root;
                if (!root) { throw new EvidenceFailure(explorerError('STALE_BINDING')); }
                return saveStudioInWorkspace(document, typed.name, root, typed.expectedHash,
                    () => this.host.trusted() && !this.disposed && epoch === this.selectionEpoch && this.draftRevisions.studio === typed.revision);
            }
            case 'clipboard.write': await vscode.env.clipboard.writeText((message as WebviewMessageOf<'clipboard.write'>).text); return;
            case 'suggestions.get': {
                const item = this.host.trusted() ? this.host.suggestions.get((message as WebviewMessageOf<'suggestions.get'>).id) : undefined;
                if (!item) { throw new EvidenceFailure(explorerError('PROPOSAL_EXPIRED', 'This suggestion is no longer available.')); }
                return { id: item.id, title: item.draft.title, status: item.status, client: item.client.name, warnings: item.warnings,
                    ...(item.targetRevision !== undefined ? { targetRevision: item.targetRevision } : {}), ...(item.draft.evidence ? { evidence: item.draft.evidence } : {}), body: item.draft.body };
            }
            case 'suggestions.resolve': {
                const typed = message as WebviewMessageOf<'suggestions.resolve'>;
                this.requireAuthorization();
                const item = this.host.suggestions.get(typed.id);
                const current = item?.kind === 'strategy' ? this.draftRevisions.studio : item?.kind === 'plan' ? this.draftRevisions.planner : undefined;
                if (typed.status === 'applied' && current !== undefined && typed.targetRevision !== current) { throw new EvidenceFailure(explorerError('PROPOSAL_CONFLICT')); }
                if (typed.status === 'applied' && item?.draft.body.kind === 'search' && item.draft.body.search.project_ids) {
                    const status = this.host.suggestions.status(typed.id)?.status;
                    if (status !== 'pending_review' && status !== 'deferred') { throw new EvidenceFailure(explorerError('PROPOSAL_EXPIRED')); }
                    // Prefill Workbench with the reviewed selection for this search.
                    if (!this.host.prefillCombinedSearch || !this.host.windowScope?.available()) { throw new EvidenceFailure(explorerError('CAPABILITY_DISABLED', 'The window search scope is not available from this AIRK Service (window-scope/1), so this draft cannot be applied.')); }
                    if (!this.host.suggestions.resolve(typed.id, 'applied')) { throw new EvidenceFailure(explorerError('PROPOSAL_EXPIRED')); }
                    const search = item.draft.body.search;
                    try { await this.scopeWork(() => this.host.prefillCombinedSearch!(search)); }
                    catch (error) { this.host.suggestions.resolve(typed.id, 'conflicted'); throw error; }
                    return;
                }
                if (!this.host.suggestions.resolve(typed.id, typed.status)) { throw new EvidenceFailure(explorerError('PROPOSAL_EXPIRED', 'This suggestion was already resolved or has expired.')); }
                return;
            }
            case 'suggestions.discardAll': return { discarded: this.host.suggestions.discardAll() };
            case 'suggestions.applied': {
                const typed = message as WebviewMessageOf<'suggestions.applied'>;
                if (!this.host.trusted() || !this.host.suggestions.acknowledge(typed.id, typed.revision)) { throw new EvidenceFailure(explorerError('PROPOSAL_CONFLICT')); }
                return;
            }
            case 'handoff.share': {
                const typed = message as WebviewMessageOf<'handoff.share'>;
                if (!this.host.trusted() || !this.host.handoffs) { throw new EvidenceFailure(explorerError('CAPABILITY_DISABLED')); }
                const owner = this.selectionEpoch;
                const approved = await vscode.window.showWarningMessage('Share this Explorer text with a coding agent?', { modal: true,
                    detail: 'Only this complete snapshot will be available through an expiring token for ten minutes. Review the displayed text before sharing; the agent cannot read other drafts with it.' }, 'Share snapshot');
                if (approved !== 'Share snapshot') { return { shared: false }; }
                if (owner !== this.selectionEpoch) { throw new EvidenceFailure(explorerError('STALE_BINDING')); }
                const value = await this.host.handoffs.share(typed.kind as 'studio' | 'planner', typed.revision, typed.content, typed.publication);
                return { shared: true, token: value.token, content_sha256: value.content_sha256, expires_unix_ms: value.expires_unix_ms };
            }
            case 'suggestions.revisions': {
                const typed = message as WebviewMessageOf<'suggestions.revisions'>;
                this.draftRevisions = { studio: typed.studio, planner: typed.planner }; return;
            }
            case 'review.changes': return reviewChanges(this.reviewContext(), message);
            case 'review.impact': return reviewImpact(this.reviewContext());
            case 'review.tests': return reviewTests(this.reviewContext());
            case 'recipes.list': return this.recipes();
            case 'recipes.save': {
                const recipe = validateRecipe((message as WebviewMessageOf<'recipes.save'>).recipe);
                if (!recipe) { throw new EvidenceFailure(explorerError('INVALID_SCHEMA', 'The recipe has unknown fields or invalid values.')); }
                const expected = (message as WebviewMessageOf<'recipes.save'>).expected;
                if (expected !== undefined && expected !== JSON.stringify(this.recipes().find(entry => entry.name === recipe.name) ?? null)) {
                    throw new EvidenceFailure(explorerError('PROPOSAL_CONFLICT', 'The saved recipe changed while importing. Refresh and review it again.'));
                }
                const others = this.recipes().filter(entry => entry.name !== recipe.name);
                if (others.length >= RECIPE_LIMIT) { throw new EvidenceFailure(explorerError('INVALID_SCHEMA', `At most ${RECIPE_LIMIT} recipes are kept; delete one first.`)); }
                await this.host.workspaceState.update(RECIPES_KEY, [...others, recipe].sort((a, b) => a.name.localeCompare(b.name)));
                return this.recipes();
            }
            case 'recipes.delete': {
                const name = (message as WebviewMessageOf<'recipes.delete'>).name;
                await this.host.workspaceState.update(RECIPES_KEY, this.recipes().filter(entry => entry.name !== name));
                return this.recipes();
            }
            case 'planner.openDraft': return openPlanDraft(this.planMarkdown((message as WebviewMessageOf<'planner.openDraft'>).plan));
            case 'planner.import': return (await importPlan()) ?? null;
            case 'files.list': {
                this.requireAuthorization();
                const typed = message as WebviewMessageOf<'files.list'>;
                return listWorkspaceFiles(typed.kind, typed.directory, typed.workspace, typed.offset,
                    this.host.specs().find(spec => spec.service?.project === this.selected)?.root);
            }
            case 'files.load': {
                this.requireAuthorization();
                const typed = message as WebviewMessageOf<'files.load'>;
                return loadWorkspaceFile(typed.kind, typed.workspace, typed.path);
            }
            case 'recipes.import': {
                this.requireAuthorization();
                return (await importRecipe()) ?? null;
            }
            case 'recipes.export': {
                this.requireAuthorization();
                const recipe = validateRecipe(message.recipe), epoch = this.selectionEpoch;
                if (!recipe) { throw new EvidenceFailure(explorerError('INVALID_SCHEMA')); }
                const name = recipe.name.toLowerCase().replace(/[^a-z0-9]+/g, '-').slice(0, 80) || 'search';
                return savePlanInWorkspace(JSON.stringify(recipe, null, 2) + '\n', `${name}.recipe.airk.json`,
                    () => this.host.trusted() && !this.disposed && epoch === this.selectionEpoch,
                    { title: 'Export AIRK search recipe', filters: { 'AIRK recipe JSON': ['json'] }, directory: '.airk/recipes' });
            }
            case 'planner.exportJSON': {
                const typed = message as WebviewMessageOf<'planner.exportJSON'>, checked = validatePlan(typed.plan), epoch = this.selectionEpoch;
                if (!checked.ok) { throw new EvidenceFailure(explorerError('INVALID_SCHEMA', checked.errors.slice(0, 5).join('; '))); }
                if (checked.plan.project && checked.plan.project !== this.selected) { throw new EvidenceFailure(explorerError('STALE_BINDING')); }
                return savePlanInWorkspace(JSON.stringify(checked.plan, null, 2) + '\n', typed.fileName,
                    () => this.host.trusted() && !this.disposed && epoch === this.selectionEpoch && this.draftRevisions.planner === typed.revision,
                    { title: 'Export AIRK plan JSON', filters: { 'AIRK plan JSON': ['json'] } });
            }
            case 'planner.saveInWorkspace': {
                const typed = message as WebviewMessageOf<'planner.saveInWorkspace'>;
                this.requireAuthorization();
                if (typed.plan.project && typed.plan.project !== this.selected) { throw new EvidenceFailure(explorerError('STALE_BINDING')); }
                const epoch = this.selectionEpoch;
                // The revision comes back unchanged so the webview can ignore a result for an older draft.
                return { ...(await savePlanInWorkspace(this.planMarkdown(typed.plan), typed.fileName,
                    () => this.host.trusted() && !this.disposed && epoch === this.selectionEpoch && this.draftRevisions.planner === typed.revision)), revision: typed.revision };
            }
            default: throw new EvidenceFailure(explorerError('CAPABILITY_DISABLED', `${(message as WebviewMessage).type} is not available in this build.`));
        }
    }

    private reviewContext(): ReviewContext {
        const project = this.requireProject();
        const spec = this.host.specs().find(entry => entry.service?.project === project)!;
        return { session: this.session(), handles: this.facts, project, root: displayPath(spec.root) };
    }

    /** Stored recipes, revalidated on every read so a damaged entry is dropped rather than run. */
    private recipes(): SearchRecipe[] {
        const stored = this.host.workspaceState.get<unknown[]>(RECIPES_KEY, []);
        return (Array.isArray(stored) ? stored : []).flatMap(entry => { const recipe = validateRecipe(entry); return recipe ? [recipe] : []; }).slice(0, RECIPE_LIMIT);
    }

    /** Plans are rendered on the host from a validated plan, never from webview-supplied Markdown. */
    private planMarkdown(value: Record<string, unknown>): string {
        const checked = validatePlan(value);
        if (!checked.ok) { throw new EvidenceFailure(explorerError('INVALID_SCHEMA', checked.errors.slice(0, 5).join('; '))); }
        return renderPlan(checked.plan, { workspace: vscode.workspace.name ?? 'workspace', extensionVersion: this.host.version,
            ...(this.publication ? { currentPublication: this.publication } : {}) });
    }

    /** Pending UI preferences finish before a replacement controller reads them. */
    async finishPendingNoticeWrites(): Promise<void> { this.dispose(); await this.noticeWrites; }
    dispose(): void {
        if (this.disposed) { return; }
        this.disposed = true;
        this.clearContextObservationTimer(); this.contextObservation = undefined;
        this.retained?.dispose();
        this.evidence?.dispose();
        this.panel.dispose();
        for (const listener of this.listeners.splice(0)) { listener.dispose(); }
        this.snapshotListeners.clear();
    }
}

/** airk_help reply → Explorer view; the guidance text is shown verbatim as text. */
function engineHelp(payload: Record<string, unknown>): EngineHelpView {
    const topics = (Array.isArray(payload.topics) ? payload.topics : []).flatMap(raw => {
        const entry = raw && typeof raw === 'object' ? raw as Record<string, unknown> : {};
        return typeof entry.id === 'string' ? [{ id: entry.id.slice(0, 64), title: typeof entry.title === 'string' ? entry.title.slice(0, 160) : entry.id.slice(0, 64) }] : [];
    });
    return { topic: typeof payload.topic === 'string' ? payload.topic : 'overview', title: typeof payload.title === 'string' ? payload.title.slice(0, 200) : 'AIRK help',
        content: typeof payload.content === 'string' ? payload.content.slice(0, 32768) : '', ...(typeof payload.version === 'string' ? { version: payload.version } : {}),
        topics, truncated: payload.truncated === true || payload.next_line != null,
        ...(Number.isSafeInteger(payload.start_line) && Number(payload.start_line) > 0 ? { startLine: Number(payload.start_line) } : {}),
        ...(Number.isSafeInteger(payload.next_line) && Number(payload.next_line) > 0 ? { nextLine: Number(payload.next_line) } : {}),
        ...(typeof payload.command === 'string' ? { command: payload.command } : {}), ...(typeof payload.tool === 'string' ? { tool: payload.tool } : {}) };
}

/** A flat record of short strings (strategy parameters or scope); anything else is refused. */
function textRecord(value: Record<string, unknown>, limit: number): Record<string, string> {
    const entries = Object.entries(value);
    if (entries.length > limit || entries.some(([key, item]) => !/^[A-Za-z][A-Za-z0-9]{0,31}$/.test(key) || typeof item !== 'string' || item.length > 1024)) {
        throw new EvidenceFailure(explorerError('INVALID_SCHEMA', 'Parameters must be short text values.'));
    }
    return Object.fromEntries(entries) as Record<string, string>;
}

/** True when an open editor holds unsaved edits for this file. */
function dirtyFile(file: string): boolean {
    const fold = (value: string) => process.platform === 'win32' ? value.toLowerCase() : value;
    return vscode.workspace.textDocuments.some(document => document.uri.scheme === 'file' && fold(document.uri.fsPath) === fold(file) && document.isDirty);
}

/** This window's local folders, as `airk admin --for-folder` takes them. */
function workspaceFolders(): string[] {
    return (vscode.workspace.workspaceFolders ?? []).filter(folder => folder.uri.scheme === 'file').map(folder => folder.uri.fsPath);
}

export function failure(error: unknown): ExplorerError {
    if (error instanceof EvidenceFailure) { return error.error; }
    const code = error && typeof error === 'object' && typeof (error as { code?: unknown }).code === 'string' ? (error as { code: string }).code : 'TOOL_ERROR';
    return explorerError(code, error instanceof Error ? error.message : undefined);
}
