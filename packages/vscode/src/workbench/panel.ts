// SPDX-License-Identifier: Apache-2.0

import * as path from 'node:path';
import { createHash, randomBytes } from 'node:crypto';
import * as vscode from 'vscode';
import { bindAppearance, currentAppearance } from '../appearance';
import type { AirkctlSession } from '../airkctl/session';
import type { WorkbenchExportPage } from '../generated/i3';
import { WorkbenchOwnerClient, WorkbenchOwnerError, WorkbenchSnapshotWarningError } from '../airkctl/workbenchOwner';
import { canonical } from '../evidenceRows';
import { AirkctlToolSession } from '../airkctl/tools';
import { citationRead, defaultCodeSearch, type EvidenceRequest } from './evidenceReads';
import { readEditorEvidence, WindowProjectTree, WorkbenchEvidenceController } from './evidencePanel';
import { IMPACT_COMMAND } from '../management/impact/impact';
import type { AirkctlExplorerHost } from '../airkctl/features/explorerHost';
import { projectEditorPassages, turnActivityPage, workerStartRefusal } from './searchProjection';
import type { OpenDefaultSelection } from '../explorerContracts';
import { bindOpenScoring, combinedRows, openRevisionChanged, openScoringWithheld, originArgs, scoredSearch, scoringStatusLines, SEARCH_SCORING_META, windowSearchScope } from '../explorerSearch';
import { displayPath } from '../explorerSource';
import { nativeSavedSourceState, readResultBody } from '../sourceVerification';
import { materializeNativeMetadata } from '../nativeMetadata';
import {
    composerEditMode, draftFor, editItem, includedContextItems, nativePreview, previewBytes,
    receiptAttachmentBytes, initialState, projectScoredCode, projectSearch, withQuery, type WorkbenchNativePort,
} from './model';
import { indexedRelativePath, parseWebviewMessage, type ComposerState, type ContextDraft, type IndexedRoot, type MissingRoot, type SearchState, type WebviewMessage } from './contracts';

import { evidencePayload } from './evidenceReads';
import { ScopedReviewOperations } from './reviewOperations';
import type { ReviewListMessage, ReviewListResult } from './reviewIntents';
import { freshNonce, workbenchHtml } from './webview';
import { searchScoringSummary } from '../scoringPresentation';

const MAX_SELECTION = 32;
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
        const refusal = workerStartRefusal(readResultBody(envelope).error);
        throw new Error(refusal ?? (typeof text === 'string' ? text.slice(0, 4096) : 'AIRK refused the Workbench search.'));
    }
    if (typeof text !== 'string') throw new Error('AIRK returned no complete combined result.');
    try { return record(JSON.parse(text)); } catch { throw new Error('AIRK returned an invalid combined result.'); }
};

export interface WorkbenchSearchDependencies {
    readonly session: AirkctlSession;
    readonly host: AirkctlExplorerHost;
    readonly output: Pick<vscode.OutputChannel, 'appendLine'>;
    readonly focusIndex?: (screen:'indexes'|'jobs',target:import('../management/contracts').IndexFocus)=>Promise<void>;
    readonly openIndexing?: (root: string) => Thenable<unknown> | Promise<unknown>;
    readonly native?: WorkbenchNativePort;
    readonly exportEvidence?: (pages: WorkbenchExportPage[], current: () => boolean) => Promise<void>;
}

export class WorkbenchSearchPanel implements vscode.Disposable {
    private panel?: vscode.WebviewPanel;
    private state: SearchState = initialState();
    private readonly evidenceTools = new WorkbenchEvidenceController({
        readScope: () => this.deps.host.windowScope.retryScope(),
        scopeArguments: () => this.deps.host.windowScope.readRoute()?.state === 'workspace' ? openCombinedScope : this.combinedScopeArguments(),
        transport: () => this.evidenceTransport(),
        current: () => this.state.evidence,
        changed: evidence => { this.state = { ...this.state, evidence }; this.send(); },
    });
    private readonly tree = new WindowProjectTree({
        scope: () => {
            const owner = this.deps.host.windowScope, selection = owner.managementSelection?.(), summary = owner.searchScopeSummary();
            if (!vscode.workspace.isTrusted || !selection || !summary.active || summary.outOfDate || !summary.scopeIdentity ||
                selection.expected_catalog_revision !== summary.catalogRevision) return undefined;
            return {scope_identity:summary.scopeIdentity,window_scope_selection:selection};
        },
        names: () => this.deps.host.windowScope.searchScopeChoices(),
        projectName: id => this.deps.host.windowScope.projectDisplayName(id),
        transport: selection => new AirkctlToolSession(this.deps.session,{window:true,requireWindowScope:selection},{
            windowReadScope:()=>this.deps.host.windowScope.retryScope(), windowReadFailed:code=>this.deps.host.windowScope.refused(code),
        }),
        changed: () => this.send(),
    });
    private readonly reviews = new ScopedReviewOperations({
        current: projectId => {
            if (this.disposed || !this.panel?.visible) return;
            const selection=this.deps.host.windowScope.managementSelection?.();
            const project=this.tree.reviewProjects().find(row=>row.id===projectId);
            if (!vscode.workspace.isTrusted || !this.deps.host.trusted() || !selection || !project) return;
            return {selection,project,items:this.state.composer.items};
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

    private previewGeneration = 0;
    private feedbackGeneration = 0;
    private activityGeneration = 0;
    private native?: WorkbenchNativePort;
    private readonly listeners: vscode.Disposable[] = [];

    constructor(private readonly context: vscode.ExtensionContext, private readonly deps: WorkbenchSearchDependencies) {
        if (deps.native) this.native = deps.native;
    }

    isOpen(): boolean { return !!this.panel; }
    snapshot(): SearchState { return structuredClone(this.state); }

    async open(query?: string, source?: vscode.Uri): Promise<void> {
        if (this.disposed) throw new Error('AIRK Workbench is closed.');
        if (!this.panel) this.create();
        else this.panel.reveal(vscode.ViewColumn.Active, false);
        if (query) this.state = withQuery(this.state, query);
        this.send();
        if (query) await this.search(query, source);
    }

    async openDestination(destination: NonNullable<SearchState['navigation']>['destination']): Promise<void> {
        if (this.disposed) throw new Error('AIRK Workbench is closed.');
        this.state = { ...this.state, navigation: { destination, sequence: ++this.navigationSequence } };
        await this.open();
    }

    /** Opens the Workbench on a project that this window already searches. */
    async openProject(id: string): Promise<boolean> {
        if (this.disposed || !vscode.workspace.isTrusted) return false;
        if (!this.deps.host.windowScope.managementSelection()?.project_ids.includes(id)) return false;
        this.chooseProject(id);
        await this.open();
        return this.state.project === id;
    }

    /** Another project starts with an empty list. The query, the draft and the chosen evidence stay. */
    private chooseProject(id: string): void {
        if (this.state.project === id) return;
        this.searchRequest++;
        this.cancelRead();
        this.evidenceTools.cancel();
        this.composer({});
        const { query, composer, context, pinned, feedback, navigation } = this.state;
        this.state = { ...initialState(), generation: ++this.generation, project: id, query, composer, context, pinned, feedback, navigation };
        this.send();
    }

    async addScreenEvidence(origin: import('../generated/i2').ScreenContextOrigin, text: string, label: string): Promise<void> {
        const current = () => vscode.workspace.isTrusted
            && record(this.deps.host.windowScope.retryScope()).scope_identity === origin.read_scope_id;
        if (!current()) throw new Error('The window scope changed. Read the screen again before attaching its result.');
        if (Buffer.byteLength(text, 'utf8') > 65536) throw new Error('Narrow the read to fit the evidence item limit.');
        await this.open();
        if (!current()) throw new Error('The window scope changed before the result was attached.');
        const items = this.state.composer.items;
        if (items.length >= 128) throw new Error('Remove an item before adding more context.');
        const id = randomBytes(16).toString('hex');
        const item: ContextDraft = { id, nativeId: id, label, origin: { screen_context: origin }, lines: null,
            originalText: text, text, edit: 'original', removed: false, pinned: false, truncated: false,
            revision: origin.read_scope_id };
        this.composer({ items: [...items, item] });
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
            if (form.destination !== 'github.com/iokaio/airk-feedback') throw new Error('The native feedback destination is not the pinned AIRK tracker.');
            this.state = { ...this.state, feedback: { ...this.state.feedback, form } };
            this.send();
        } catch (error) {
            if (captured !== this.feedbackGeneration || this.disposed) return;
            this.feedbackError(error);
        }
    }

    private create(): void {
        const panel = vscode.window.createWebviewPanel(WORKBENCH2_VIEW_TYPE_CONST, 'AIRK Workbench', vscode.ViewColumn.Active, {
            enableScripts: true, enableCommandUris: false, retainContextWhenHidden: true, localResourceRoots: [],
        });
        panel.iconPath = vscode.Uri.joinPath(this.context.extensionUri, 'images', 'airk.svg');
        panel.webview.html = workbenchHtml(freshNonce(), currentAppearance());
        this.panel = panel;
        let scope = JSON.stringify(this.deps.host.windowScope.retryScope());
        const scopeListener = this.deps.host.windowScope.onDidChange?.(() => {
            const current = JSON.stringify(this.deps.host.windowScope.retryScope());
            if (current === scope) return;
            scope = current;
            this.tree.clear(); this.reviews.clear(); this.feedbackGeneration++; this.closeNative();
            this.generation++;

            this.cancelRead(); this.cancelPreview(); this.evidenceTools.cancel();
            const { query, project } = this.state;
            this.state = { ...initialState(), generation: this.generation, query,
                project: project && this.deps.host.windowScope.managementSelection()?.project_ids.includes(project) ? project : undefined };
            this.send();
        });
        if (scopeListener) this.listeners.push(scopeListener);
        const appearance = bindAppearance(panel.webview);
        this.listeners.push(appearance, panel.onDidChangeViewState(event => {
            if (event.webviewPanel.visible) {
                appearance.refresh();
                this.send();
            }
        }), panel.webview.onDidReceiveMessage(raw => { if (appearance.receive(raw)) return; const message = parseWebviewMessage(raw); if (!message) { this.error('The Workbench request is invalid or exceeds its byte limit.'); return; } void this.receive(message).catch(error => this.error(error instanceof Error ? error.message : String(error))); }),
            panel.onDidDispose(() => {
                if (this.panel === panel) {
                    this.tree.clear(); this.reviews.clear(); this.panel = undefined; this.generation++; this.feedbackGeneration++; this.cancelRead(); this.evidenceTools.cancel(); this.closeNative();
                    this.state = { ...initialState(), generation: this.generation, query: this.state.query };
                    for (const listener of this.listeners.splice(0)) listener.dispose();
                }
            }));
    }

    async search(queryInput: string, source?: vscode.Uri): Promise<void> {
        const query = queryInput.trim();
        if (!query) { this.error('Enter a search query.'); return; }
        this.cancelRead();
        const request = ++this.searchRequest, panel = this.panel;
        await this.deps.host.ensureWorkspaceScope(source, true);
        if (request !== this.searchRequest || this.disposed || panel !== this.panel) return;
        const generation = ++this.generation;

        this.cancelPreview();
        this.state = { ...withQuery(this.state, query, true), generation, results: [], coverage: [], partial: false, initialized: false, scoring: undefined, codeScoring: undefined, scoredCodeIds: undefined, searchRead: undefined, titleReads: undefined, outlineEntries: undefined, outlineNotes: undefined, searchLimitNote: undefined, scoringWithheld: undefined, resultStale: undefined, sourceOpen: undefined, composer: { ...this.state.composer, revision: this.state.composer.revision + 1, preview: undefined, previewError: undefined } }; this.send();
        let transport: AirkctlToolSession | undefined;
        try {
            const owner = this.deps.host.windowScope;
            const route = owner.readRoute(), open = route?.state === 'workspace';
            const scope = JSON.stringify(owner.retryScope());
            const workspace = await this.workspaceIndexes();
            if (generation !== this.generation || this.disposed) return;
            if (!open && !workspace.indexes.length) {
                const { missing } = workspace;
                const route = this.deps.host.windowScope.readRoute();
                const error = route?.state === 'failed' || route?.state === 'not_readable' ? route.message
                    : missing.length ? 'No indexed folders are available yet. Index a listed workspace folder, then retry; the query is retained.'
                        : 'Choose a search scope for the active workspace.';
                this.state = { ...this.state, busy: false, initialized: true, error, results: [], coverage: [], partial: true, missing, roots: [] }; this.send(); return;
            }
            transport = this.evidenceTransport();
            this.activeTransport = transport;
            const argumentsForScope = open ? openCombinedScope : this.combinedScopeArguments();
            const expected = windowSearchScope(this.deps.host.windowScope.searchScopeSummary());
            if (!open && !expected) throw new Error('The live WindowScope authority is unavailable.');
            const captured = open ? await this.captureOpenScope(route) : undefined;
            if (generation !== this.generation || this.disposed) return;
            const observed = await readEditorEvidence(transport, defaultCodeSearch(query), argumentsForScope);
            if (generation !== this.generation || this.disposed) return;
            if (scope !== JSON.stringify(this.deps.host.windowScope.retryScope())) throw new Error('The workspace scope changed during the read.');
            this.state = { ...this.state, searchRead: observed.observation };
            const payload = toolBody(observed.observation.response);
            const refusal = workerStartRefusal(payload.error);
            if (refusal) throw Error(refusal);
            const metadata = record(record(observed.observation.response)._meta)[SEARCH_SCORING_META];
            const verified = materializeNativeMetadata(payload);
            const { scoring, scoringWithheld, resultStale } = open
                ? await this.openScoring(route, captured, metadata, verified) : { scoring: scoredSearch(metadata, verified, expected), scoringWithheld: undefined, resultStale: undefined };
            const selection = record(payload.selection);
            const indexes = open
                ? (await owner.openIndexRoots(selection.index_ids, record(selection.selection).catalog_revision))
                    .map(index => ({ ...index, root: displayPath(index.root) }))
                : workspace.indexes;
            if (generation !== this.generation || this.disposed || scope !== JSON.stringify(owner.retryScope())) return;
            const projected = projectSearch(payload, indexes, workspace.missing, this.state);
            const order = scoring ? projectScoredCode(payload, projected.results, scoring) : {};
            this.deps.host.windowScope.observeSelectedScope?.(payload.selection);
            this.state = { ...projected, ...order, searchRead: observed.observation, ...(scoringWithheld ? { scoringWithheld } : {}), ...(resultStale ? { resultStale } : {}) }; this.send();
            this.noteSearched();
            void this.refreshScoring(generation);
        } catch (error) {
            if (generation !== this.generation || this.disposed) return;
            this.error(error instanceof Error ? error.message : String(error));
        } finally {
            transport?.close();
            if (this.activeTransport === transport) this.activeTransport = undefined;
        }
    }

    /** Setup's "Search" step is done once an index has answered, even when nothing matched. */
    private noteSearched(): void {
        if (this.state.error || !this.state.coverage.some(row => row.coverage === 'complete' || row.coverage === 'partial')) return;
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

    private async searchNode(handle: string | undefined, query: string): Promise<void> {
        const request = ++this.searchRequest;
        if (!handle) await this.deps.host.ensureWorkspaceScope(undefined, true);
        if (this.disposed || request !== this.searchRequest) return;
        const node = handle ? this.tree.selection(handle) : undefined, owner = this.deps.host.windowScope;
        const selection = owner.managementSelection(), summary = windowSearchScope(owner.searchScopeSummary());
        const route = owner.readRoute(), open = !node && route?.state === 'workspace';
        if (!vscode.workspace.isTrusted || (!open && (!selection || !summary))) throw Error('Select a current workspace scope.');
        this.cancelRead();
        const generation = ++this.generation, binding = JSON.stringify(owner.retryScope());
        this.cancelPreview();
        this.state = {...this.state, generation, query, busy:true, results:[], coverage:[], error:undefined, sourceOpen:undefined,
            searchRead:undefined, titleReads:undefined, outlineEntries:undefined, outlineNotes:undefined, searchLimitNote:undefined, scoringWithheld:undefined, resultStale:undefined,
            codeScoring:undefined, scoredCodeIds:undefined,
            composer:{...this.state.composer, revision:this.state.composer.revision+1, preview:undefined, previewError:undefined}};
        this.send();
        const transport = open ? this.evidenceTransport() : new AirkctlToolSession(this.deps.session,{window:true,requireWindowScope:selection},{
            windowReadScope:()=>owner.retryScope(),windowReadFailed:code=>owner.refused(code),
        });
        this.activeTransport=transport;
        try {
            await owner.loadChoices();
            if (generation!==this.generation || binding!==JSON.stringify(owner.retryScope()) || !vscode.workspace.isTrusted) return;
            if (handle) this.tree.selection(handle);
            const projects = node ? [node.project] : selection?.project_ids ?? [];
            const scope = open ? openCombinedScope : {project_ids:projects,...(node?.index ? {index_ids:[node.index]} :
                !node ? {index_ids:selection?.index_ids} : {}),member_availability:'report'};
            const args = {
                query, limit: 32, max_bytes: 65536,
                ...(node?.root && {source_root_id: node.root}),
                ...(node?.file && {exact_path: node.file, origin_publication: node.publication}),
            };
            const captured = open ? await this.captureOpenScope(route) : undefined;
            if (generation!==this.generation || binding!==JSON.stringify(owner.retryScope())) return;
            const observed = await readEditorEvidence(transport,{tool:'airk_search',arguments:args},scope);
            if (generation!==this.generation || binding!==JSON.stringify(owner.retryScope())) return;
            if (handle) this.tree.selection(handle);
            this.state = { ...this.state, searchRead: observed.observation };
            const payload=toolBody(observed.observation.response), selected=record(payload.selection);
            const refusal = workerStartRefusal(payload.error);
            if (refusal) throw Error(refusal);
            const indexes=selected.index_ids;
            const stamp = record(selected.selection);
            if (!Array.isArray(indexes) || !indexes.length || !indexes.every(i=>typeof i==='string' && (open || summary?.indexes.includes(i)))
                || open && stamp.owner !== 'agent'
                || node?.index && (indexes.length!==1 || indexes[0]!==node.index)) throw Error('The search returned different indexes.');
            const verified = materializeNativeMetadata(payload);
            const metadata = record(record(observed.observation.response)._meta)[SEARCH_SCORING_META];
            const { scoring, scoringWithheld, resultStale } = open
                ? await this.openScoring(route, captured, metadata, verified)
                : { scoring: scoredSearch(metadata, verified, summary && {...summary,indexes:[...indexes],projects}), scoringWithheld: undefined, resultStale: undefined };
            const byIndex = new Map<string,Set<string>>();
            const openRoots = new Map<string,Set<string>>();
            for (const {row,origin,body} of combinedRows(verified) ?? []) {
                if (node && (!origin.project_ids.includes(node.project) || node.root && node.root!==origin.source_root_id ||
                    node.file && node.file!==record(row.citation).path || node.publication && node.publication!==origin.publication.token))
                    throw Error('The search returned a passage outside the selected node or publication.');
                if (open) {
                    const members = record(body.scope_observation).members;
                    const grant = Array.isArray(members) && members.map(record).find(member => member.index_id === origin.index_id);
                    const projects = grant && grant.memberships;
                    if (!indexes.includes(origin.index_id) || !Array.isArray(projects)
                        || (projects.length === 0) !== (origin.project_ids.length === 0)
                        || !origin.project_ids.every(id => projects.some(project => record(project).project_id === id))) {
                        throw Error('The search returned a passage outside the workspace default.');
                    }
                    const roots = openRoots.get(origin.index_id) ?? new Set<string>();
                    roots.add(origin.source_root_id);
                    openRoots.set(origin.index_id, roots);
                }
                const held = byIndex.get(origin.index_id) ?? new Set<string>();
                for (const project of origin.project_ids) held.add(project);
                byIndex.set(origin.index_id,held);
            }
            const current = () => vscode.workspace.isTrusted && !this.disposed && generation===this.generation
                && binding===JSON.stringify(owner.retryScope());
            const discovery = open ? undefined : await this.tree.passageIndexes(transport, [...indexes], byIndex, current);
            if (discovery && 'problem' in discovery) {
                if (current()) {
                    const message = discovery.problem.message + ' ' + discovery.problem.nextStep;
                    this.state = { ...this.state, searchLimitNote: message, partial: true };
                    this.error(message);
                }
                return;
            }
            const catalog = discovery?.indexes ?? await Promise.all((await owner.openIndexRoots(indexes, stamp.catalog_revision)).map(async index => {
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
            if(!current()) return;
            const { loadOutlines, ...projected } = projectEditorPassages(payload, catalog, query, generation);
            const results=projected.results.map(row=>{
                const retained=this.state.composer.items.find(item=>!('screen_context' in item.origin)
                    && item.origin.index_id===row.indexId && item.origin.source_root_id===row.origin.source_root_id
                    && item.origin.source_relative_path===row.origin.source_relative_path && item.revision===row.origin.publication.token
                    && item.lines?.first===row.startLine && item.lines.last===row.endLine);
                return retained ? {...row,id:retained.id} : row;
            });
            owner.observeSelectedScope?.(payload.selection);
            this.state={...this.state,...projected,results,busy:false,initialized:true,codeScoring:scoring,scoringWithheld,resultStale,
                roots:catalog.map(({id,name,root})=>({id,name,root})),
                scope:open ? selected as unknown as SearchState['scope'] : owner.selectedScopeObservation(), searchRead:observed.observation};
            this.send();
            this.noteSearched();
            // Optional source names cannot invalidate the retained search or its window grant.
            void loadOutlines(async (indexId, projectIds, path, revision, retain) => {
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
                this.state = { ...this.state, ...outlines, results: this.state.results.map((row, i) => ({ ...row, name: titles[i] })) };
                this.send();
            }).catch(() => { /* Optional presentation cannot report a search failure. */ });
        } catch(error) {
            if(generation===this.generation) this.error(error instanceof Error ? error.message : String(error));
        } finally {transport.close(); if(this.activeTransport===transport)this.activeTransport=undefined;}
    }

    private async refreshScoring(generation: number): Promise<void> {

        const observation = ++this.scoringObservation;
        const scope = this.deps.host.windowScope.selectedScopeObservation();
        if (!scope || !this.panel || !vscode.workspace.isTrusted || generation !== this.generation) return;
        const status = await vscode.commands.executeCommand<import('../generated/i3').WorkbenchScoringStatus | undefined>('airk.management2.readScoringStatus').then(
            value => value, () => undefined);
        if (!this.panel || this.disposed || observation !== this.scoringObservation || generation !== this.generation || !vscode.workspace.isTrusted
            || this.deps.host.windowScope.selectedScopeObservation()?.selection.scope_identity !== scope.selection.scope_identity) return;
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
        return this.state.results.find(row=>row.id===id) ?? this.tree.file(id,this.generation);
    }

    async openResult(id: string, inspect = false): Promise<void> {
        const result = this.location(id);
        if (!result) throw new Error('The selected Workbench result is no longer current. Search again.');
        const relative = indexedRelativePath(result.relative);
        if (!relative) throw new Error('The cited Workbench path is not a canonical indexed-relative path.');
        const sourceRoot = path.resolve(result.root), target = path.resolve(sourceRoot, ...(indexedRelativePath(result.origin.source_relative_path) ?? relative).split('/'));
        if (!inside(target, sourceRoot)) throw new Error('The cited Workbench path escapes its indexed source root.');
        const folder = (vscode.workspace.workspaceFolders ?? []).find(item => inside(result.root, item.uri.fsPath) || inside(item.uri.fsPath, result.root));
        if (!inspect && !folder) throw new Error('The indexed source is not open in this workspace window.');
        if (!inspect && folder && !inside(target, path.resolve(folder.uri.fsPath))) throw new Error('The cited Workbench path escapes its workspace folder.');
        const observed = await this.readCitedSource(result);
        const payload = toolBody(observed.observation.response);
        const members = Array.isArray(payload.members) ? payload.members.map(record) : [];
        if (members.length !== 1 || members[0].index_id !== result.indexId || members[0].outcome !== 'complete') {
            throw new Error('The cited index did not return a complete source observation.');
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
            throw new Error('The native response did not bind the exact cited source and hash.');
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
            const reason = savedState === 'changed_since_index' ? 'The saved source changed after indexing.'
                : savedState === 'missing' ? 'The saved source is missing.'
                : 'The saved source could not be verified at the cited publication.';
            throw new Error(reason);
        }
        const cited = path.resolve(original, ...sourceRelative.split('/'));
        const parent = (vscode.workspace.workspaceFolders ?? []).find(item =>
            item.uri.scheme === folder?.uri.scheme && inside(cited, path.resolve(item.uri.fsPath)));
        if (!inside(cited, original) || !parent) throw new Error('The verified source is outside this workspace.');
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
        if (!root || !relative || !locator.content_sha256 || !current()) throw new Error('The saved citation has no verifiable source in this scope.');
        const sourceRoot = displayPath(root.path), file = path.join(sourceRoot, ...relative.split('/'));
        if (!path.isAbsolute(sourceRoot) || !(vscode.workspace.workspaceFolders ?? []).some(item =>
            item.uri.scheme === 'file' && inside(file, path.resolve(item.uri.fsPath)))) {
            throw new Error('The cited source is outside this workspace.');
        }
        const capture = record(await this.deps.session.json([
            '--root', sourceRoot, 'citation', 'snapshot', '--known-hash', locator.content_sha256, `--path=${relative}`,
        ]));
        if (typeof capture.content !== 'string' || !current()) {
            throw new Error('The saved source or its review scope could not be verified.');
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
            if (!current()) throw new Error('The review scope changed before opening the source.');
            const line = locator.lines ? locator.lines.first - 1 : 0;
            await vscode.window.showTextDocument(document, { viewColumn: vscode.ViewColumn.Active, preview: true,
                selection: new vscode.Range(line, 0, line, 0) });
        } finally {
            this.reviewSnapshots.delete(key);
        }
    }

    private async listSavedDecisions(message: ReviewListMessage): Promise<void> {
        const panel = this.panel, owner = this.deps.host.windowScope;
        const selection = owner.managementSelection(), identity = owner.identity(), binding = JSON.stringify(owner.retryScope());
        if (!panel) return;
        const current = () => !!identity && !!selection && !this.disposed && this.panel === panel && panel.visible && vscode.workspace.isTrusted && this.deps.host.trusted()
            && identity === owner.identity() && binding === JSON.stringify(owner.retryScope())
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
        const transport = new AirkctlToolSession(this.deps.session, { window: true, requireWindowScope: selection }, {
            windowReadScope: () => owner.retryScope(), windowReadFailed: code => owner.refused(code),
        });
        try {
            const input = { view: 'project_list', project_id: message.project, classes: ['review_note'], cursor: message.cursor };
            const request = { name: 'read_work', arguments: {
                ...input, index_ids: [message.index], project_ids: [message.project], response_mode: 'full',
            } };
            const response = await transport.request('tools/call', request, 30000);
            if (!current()) { deliver(scopeChanged); return; }
            const packet = evidencePayload(response) ?? {}, page = record(packet.result);
            const next = page.next_cursor;
            if (packet.schema !== 'airk.workbench.read-work-list/2' || page.project_id !== message.project
                || page.disclosure !== 'titles_only' || !Array.isArray(page.records) || page.records.length > 50
                || (next !== null && (typeof next !== 'string' || !next || next === message.cursor || Buffer.byteLength(next) > 4096))) {
                throw Error('The service returned an invalid saved-decision list.');
            }
            let omitted = 0;
            const rows = page.records.flatMap(raw => {
                const item = record(raw), ref = record(item.ref), note = record(item.record);
                if (item.status === 'omitted' && (item.reason === 'outside_scope' || item.reason === 'scope_unverifiable')) {
                    omitted++;
                    return [];
                }
                if (item.status !== 'found' || item.index_id !== message.index || ref.class !== 'review_note'
                    || typeof ref.id !== 'string' || !/^[0-9a-f]{32}$/.test(ref.id) || !/[1-9a-f]/.test(ref.id)
                    || typeof note.title !== 'string' || !note.title || note.full_text !== null) throw Error('Saved decisions returned from another selection.');
                return [{ id: ref.id, title: note.title }];
            });
            deliver({ result: { rows, next, omitted, technical: { request, response } } });
        } catch {
            deliver({ error: 'Saved decisions could not be read in the selected folder.' });
        } finally {
            transport.close();
        }
    }

    private async receive(message: WebviewMessage): Promise<void> {
        if (message.type==='turn.activity') { await this.readTurnActivity(); return; }
        if (message.type==='review.list') { await this.listSavedDecisions(message); return; }
        if (message.type==='review.call') {
            const panel=this.panel, scope=this.deps.host.windowScope.identity();
            if (!panel || !scope) return;
            const current = () => this.panel === panel && vscode.workspace.isTrusted && scope === this.deps.host.windowScope.identity();
            const deliver=(value:object)=>{
                if (current()) {
                    void panel.webview.postMessage({type:'review.result',ticket:message.ticket,scope:message.scope,...value});
                }
            };
            try {
                const result = await this.reviews.perform(message);
                if (message.intent.action === 'open_source') {
                    if (result.status !== 'evidence_detail' || result.id !== message.intent.record) {
                        throw new Error('The saved citation is unavailable.');
                    }
                    await this.openReviewSource(result.locator, message.project, current);
                }
                deliver({result});
            }
            catch (error) { deliver({error:error instanceof Error?error.message:'The record request failed.'}); }
            return;
        }
        if (message.type === 'tree.overview') { await this.tree.prepareOverview(); return; }
        if (message.type === 'tree.refresh') { this.tree.clear(); this.send(); await this.tree.prepareOverview(); return; }
        if (message.type === 'tree.status') { await this.tree.readStatus(message.id); return; }
        if (message.type === 'tree.expand') { await this.tree.expand(message.id,message.more); return; }
        if (message.type === 'tree.search') { await this.searchNode(message.id,message.query); return; }
        if (message.type === 'tree.manage' || message.type === 'index.setup') {
            if (message.type==='index.setup' && !this.state.coverage.some(row=>row.indexId===message.indexId &&
                row.coverage!=='partial' && row.coverage!=='complete')) throw Error('Choose an unavailable index from the current search.');
            const target=this.tree.managementTarget(message.type==='tree.manage'?{id:message.id}:{index:message.indexId});
            if (!this.deps.focusIndex) throw Error('The index Management view is unavailable.');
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
                : message.target === 'source' ? this.state.sourceOpen
                : this.state.evidence;
            const captured = snapshot(), panel = this.panel, generation = this.generation;
            const scope = JSON.stringify(this.deps.host.windowScope.retryScope());
            const current = () => !!panel && panel === this.panel && generation === this.generation
                && scope === JSON.stringify(this.deps.host.windowScope.retryScope())
                && captured === snapshot() && !this.disposed && vscode.workspace.isTrusted;
            const pages = captured && ('observation' in captured ? [captured.observation]
                : 'observations' in captured ? [...captured.observations] : [captured]);
            if (!pages?.length || !this.deps.exportEvidence || !current()) throw Error('No retained Workbench evidence is available.');
            await this.deps.exportEvidence(pages, current);
            return;
        }
        if (message.type === 'help') {
            await vscode.commands.executeCommand('airk.management2.help');
            return;
        }
        if (message.type === 'impact.open') {
            await vscode.commands.executeCommand(IMPACT_COMMAND, 'workbench');
            return;
        }
        if (message.type === 'scoring.settings') {
            if (!this.state.initialized || !vscode.workspace.isTrusted || !this.deps.host.windowScope.selectedScopeObservation()) {
                throw new Error('Select an active Workbench search scope to review local scoring.');
            }
            const generation = this.generation;
            await vscode.commands.executeCommand('airk.management2.scoring');
            await this.refreshScoring(generation);
            return;
        }
        if (message.type === 'search') {
            if (message.kind === 'passages') await this.searchNode(undefined, message.query);
            else await this.search(message.query);
            return;
        }
        if (message.type === 'evidence.read' || message.type === 'evidence.check' || message.type === 'evidence.follow' || message.type === 'evidence.next') {
            await this.evidenceTools.run(message);
            return;
        }

        if (message.type === 'open') { await this.openResult(message.id, message.target === 'source'); return; }
        if (message.type === 'context' || message.type === 'pin') { await this.contextResult(message.id, message.type === 'pin'); return; }
        if (message.type === 'index') {
            const missing = this.state.missing.find(item => item.root === message.root);
            if (!missing) throw new Error('Choose Index this folder from the current missing-index list.');
            await (this.deps.openIndexing ? this.deps.openIndexing(missing.root) : vscode.commands.executeCommand('airk.management2.indexes'));
            this.state = withQuery(this.state, this.state.query); this.send();
            return;
        }
        if (message.type === 'composer.prompt') {
            this.composer({ prompt: message.text }); return;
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
            if (client) this.chooseClient(client, this.state.composer.clients);
            return;
        }
        if (message.type === 'composer.level' || message.type === 'composer.saveLevel' || message.type === 'composer.clearLevel'
            || message.type === 'composer.acknowledge' || message.type === 'composer.revoke') {
            await this.permissionPreference(message); return;
        }
        if (message.type === 'composer.permissions' || message.type === 'composer.answer') {
            const native = this.nativePort();
            if (!native.pendingPermissions) throw new Error('The current owner cannot read pending permissions.');
            if (message.type === 'composer.answer') {
                if (!native.answerPermission) throw new Error('The current owner cannot relay permission answers.');
                const offered = this.state.composer.pendingPermissions?.find(row => row.permission_id === message.permissionId);
                if (!offered?.options.some(option => option.choice_id === message.choiceId)) throw new Error('Refresh the pending permission before answering.');
                this.state = { ...this.state, composer: { ...this.state.composer, pendingPermissions: this.state.composer.pendingPermissions?.filter(row => row !== offered) } };
                this.send();
                await native.answerPermission(message.permissionId, message.choiceId);
            }
            await this.refreshPermissions(); return;
        }
        if (message.type === 'composer.ask') {
            if (this.state.composer.permission) await this.permissionPreference({ type: 'composer.level', level: message.enabled ? 'ask_before_editing' : 'automatic' });
            else this.composer({ askBeforeEditing: message.enabled }); return;
        }
        if (message.type === 'composer.history') {
            if (message.index >= this.state.composer.history.length) throw new Error('The selected history item is no longer current.');
            this.composer({ history: this.state.composer.history.map((item, index) => index === message.index ? { ...item, kept: message.kept } : item) }); return;
        }
        if (message.type === 'composer.item') {
            const items = editItem(this.state.composer, message.id, message.action, { text: message.text, start: message.start, end: message.end }).items;
            this.state = { ...this.state, context: items.filter(item => !item.removed).map(item => item.id), pinned: items.filter(item => item.pinned).map(item => item.id) };
            this.composer({ items }); return;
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
                throw new Error('That duplicate-risk warning is no longer current.');
            this.state = { ...this.state, feedback: { ...feedback, confirmedDuplicateDigest: message.digest, error: undefined } };
            this.send(); return;
        }
        if (message.type === 'feedback.prepare') { await this.prepareFeedback(message); return; }
        if (message.type === 'feedback.submit') { await this.submitFeedback(message.reviewId); return; }
    }

    private composer(change: Partial<ComposerState>): void {
        this.cancelPreview();
        this.state = { ...this.state, composer: { ...this.state.composer, ...change, revision: this.state.composer.revision + 1, preview: undefined, previewError: undefined } };
        this.send();
    }
    private async contextResult(id: string, pin: boolean): Promise<void> {
        const result = this.location(id);
        if (!result) throw new Error('The selected result is no longer current.');
        let item = this.state.composer.items.find(value => value.id === id);
        if (!item) {
            const observed = await this.readContextText(result);
            item = { id, nativeId: randomBytes(16).toString('hex'), label: result.name, origin: result.origin, sourceHash: result.contentHash,
                lines: { first: result.startLine, last: result.endLine }, originalText: observed.text,
                text: observed.text, edit: 'original', removed: false, pinned: pin, truncated: observed.truncated || result.truncated, revision: result.origin.publication.token };
        } else {
            item = pin ? { ...item, pinned: !item.pinned, removed: false } : { ...item, removed: !item.removed };
        }
        const currentResult = this.location(id);
        if (!currentResult || currentResult.generation !== result.generation || currentResult.origin.publication.token !== result.origin.publication.token) throw new Error('The originating selection changed. Add the current result again.');
        const items = [...this.state.composer.items.filter(value => value.id !== id), item];
        const context = items.filter(value => !value.removed).map(value => value.id);
        const pinned = items.filter(value => value.pinned).map(value => value.id);
        this.composer({ items, preview: undefined, previewError: undefined });
        this.state = { ...this.state, context, pinned };
        this.send();
    }
    private async readCitedSource(result: SearchState['results'][number]) {
        const panel = this.panel, generation = this.generation;
        if (!vscode.workspace.isTrusted || this.disposed || !panel || result.generation !== generation
            || !this.location(result.id)) throw new Error('The originating selection is no longer current.');
        const open = this.deps.host.windowScope.readRoute()?.state === 'workspace';
        const projects = result.origin.project_ids;
        const admitted = open ? this.state.scope : this.combinedScopeArguments();
        if (!admitted?.index_ids.includes(result.indexId) || (!open && !projects.length)
            || !projects.every(id => admitted.project_ids.includes(id))) {
            throw new Error('The cited origin is outside the current search scope.');
        }
        const input: EvidenceRequest = citationRead({ path: result.relative, revision: result.origin.publication.token,
            hash: result.contentHash, start: result.startLine, end: result.endLine });
        input.arguments = { ...input.arguments, ...originArgs(result.origin) };
        const transport = this.evidenceTransport(open && !projects.length ? result.indexId : undefined);
        const binding = JSON.stringify(this.deps.host.windowScope.retryScope());
        try {
            const response = await readEditorEvidence(transport, input, {
                index_ids: [result.indexId], project_ids: projects, member_availability: 'report',
            }, 30_000);
            if (!vscode.workspace.isTrusted || this.disposed || panel !== this.panel || generation !== this.generation
                || binding !== JSON.stringify(this.deps.host.windowScope.retryScope())
                || this.location(result.id)?.origin.publication.token !== result.origin.publication.token) {
                throw new Error('A newer search replaced this result, or its workspace scope changed.');
            }
            return response;
        } finally { transport.close(); }
    }

    private async readContextText(result: SearchState['results'][number]): Promise<{ text: string; truncated: boolean }> {
        const observed = await this.readCitedSource(result);
        const payload = toolBody(observed.observation.response);
        const members = Array.isArray(payload.members) ? payload.members.map(record) : [];
        if (members.length && (members.length !== 1 || members[0].index_id !== result.indexId)) throw new Error('AIRK returned crossed combined member identities for this exact source read.');
        const memberResult = members.length ? record(members[0].result) : payload;
        const structured = record(memberResult.structuredContent);
        const nested = Object.keys(structured).length ? structured : memberResult;
        const hit = Array.isArray(nested.hits) ? nested.hits[0] : undefined;
        if (!hit || typeof hit !== 'object' || typeof (hit as Record<string, unknown>).text !== 'string') throw new Error('AIRK returned no exact source excerpt for this result.');
        const row = hit as Record<string, unknown>;
        const citation = record(row.citation);
        if (citation.path !== undefined && citation.path !== result.relative) throw new Error('AIRK returned a different source for this citation.');
        if (citation.publication !== undefined && citation.publication !== result.origin.publication.token) throw new Error('AIRK returned a different indexed revision for this citation.');
        return { text: String(row.text), truncated: row.truncated === true };
    }
    private chooseClient(client: import('./contracts').ComposerClient | undefined, clients: ComposerState['clients']): void {
        const previous = this.state.composer;
        const same = !previous.selectedClient || previous.selectedClient === client?.id;
        const prior = previous.permission;
        const permission = same && prior?.requested.source === 'draft'
            && prior.policy.settings_revision === client?.permission?.policy.settings_revision ? { ...prior, action_token: client?.permission?.action_token } : client?.permission;
        const ask = permission ? permission.effective === 'ask_before_editing'
            : Boolean(client?.editModes.includes('ask_before_editing') && (!client.editModes.includes('automatic') || (same && previous.askBeforeEditing)));
        this.composer({ clients, selectedClient: client?.id ?? '', permission, askBeforeEditing: ask });
    }

    private async permissionPreference(message: Extract<WebviewMessage, { type: 'composer.level' | 'composer.saveLevel' | 'composer.clearLevel' | 'composer.acknowledge' | 'composer.revoke' | 'composer.permissions' }>): Promise<void> {
        const current = this.state.composer.permission, native = this.nativePort();
        if (!current || !native.permission || !native.updatePermission) throw new Error('Refresh the native permission settings first.');
        const generation = this.generation;
        let next;
        let clients = this.state.composer.clients;
        if (message.type === 'composer.level') next = await native.permission(current.policy.agent, message.level);
        else {
            const change: import('../generated/i2').PermissionChange = message.type === 'composer.saveLevel' ? { action: 'save', level: current.requested.level }
                : message.type === 'composer.clearLevel' ? { action: 'clear' }
                : message.type === 'composer.acknowledge' ? { action: 'acknowledge_full_access' } : { action: 'revoke_full_access' };
            if (change.action === 'acknowledge_full_access') {
                const panel = this.panel;
                const authorized = () => !!panel && panel === this.panel && panel.visible && !this.disposed
                    && vscode.workspace.isTrusted && generation === this.generation && this.state.composer.permission === current
                    && this.state.composer.selectedClient === current.policy.agent;
                if (!authorized()) return;
                const answer = await vscode.window.showWarningMessage('Full access lets the agent edit files and run commands without asking.',
                    { modal: true, detail: 'Acknowledge this risk in your AIRK owner settings. You can revoke it in Agent profiles.' }, 'Acknowledge Full access');
                if (answer !== 'Acknowledge Full access' || !authorized()) return;
            }
            const saved = await native.updatePermission(current, change);
            next = saved;
            clients = clients.map(client => client.id === saved.policy.agent ? {...client, permission: saved} : client);
            if ((change.action === 'acknowledge_full_access' || change.action === 'revoke_full_access') && current.requested.source === 'draft') {
                next = await native.permission(current.policy.agent, current.requested.level);
            }
        }
        if (this.disposed || generation !== this.generation || this.state.composer.permission !== current) return;
        this.composer({ clients, permission: next, askBeforeEditing: next.effective === 'ask_before_editing' });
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
                && now.receipt.click_id===click && now.receipt.read_scope_id===owner.searchScopeSummary().scopeIdentity
                && now.recording_address?.session_id===address?.session_id && now.recording_address?.index_id===address?.index_id;
        };
        if (!current()) return;
        if (!address || !live.index_ids.includes(address.index_id)) {
            this.state={...this.state,turnActivity:{click,version,notice:'Recording is off or unavailable in the current scope.'}};this.send();return;
        }
        const session=new AirkctlToolSession(this.deps.session,{window:true,requireWindowScope:live},{
            windowReadScope:()=>owner.retryScope(),windowReadFailed:code=>owner.refused(code),
        });
        try {
            const response=await session.request('tools/call',{name:'trail_query',arguments:{
                session:address.session_id,recording_index:address.index_id,capture:'outline'}},30000);
            const body=evidencePayload(response);
            if (!body || body.schema!=='airk.workbench.trail-query/1' || record(response).isError) throw Error('The trail read was unavailable.');
            const page=turnActivityPage(turn,body.result);
            if (!current()) return;
            const latest=(await this.nativePort().pendingPermissions?.())?.turn;
            if (!current()) return;
            if (!latest || latest.receipt.read_scope_id!==turn.receipt.read_scope_id || latest.receipt.owner_id!==turn.receipt.owner_id
                || latest.receipt.click_id!==click || latest.receipt.conversation_id!==turn.receipt.conversation_id
                || latest.recording_address?.index_id!==address.index_id || latest.recording_address?.session_id!==address.session_id) {
                throw Error('The recorded turn changed during the trail read.');
            }
            this.state={...this.state,turnActivity:{click,version,page}};this.send();
        } catch(error) {
            if(current()) {this.state={...this.state,turnActivity:{click,version,notice:error instanceof Error?error.message:'Recording unavailable.'}};this.send();}
        } finally {session.close();}
    }
    private async refreshPermissions(): Promise<void> {
        clearTimeout(this.permissionTimer);
        const native = this.nativePort(), captured = this.state.composer.turn;
        if (!native.pendingPermissions || !captured) return;
        const result = await native.pendingPermissions();
        if (this.disposed || this.state.composer.turn?.receipt.click_id !== captured.receipt.click_id) return;
        this.state = { ...this.state, composer: { ...this.state.composer, turn: result.turn, transcript:result.transcript, pendingPermissions: result.permissions } };
        this.send();
        clearTimeout(this.permissionTimer);
        if (result.turn.phase !== 'terminal' && result.turn.phase !== 'uncertain' && this.panel) {
            this.permissionTimer = setTimeout(() => {
                void this.refreshPermissions().catch(error => this.error(error instanceof Error ? error.message : String(error)));
            }, 1000);
        }
    }

    private async refreshClients(): Promise<void> {
        const captured = ++this.previewGeneration;
        this.state = { ...this.state, composer: { ...this.state.composer, preview: undefined, previewError: undefined } };
        this.send();
        try {
            this.workingDirectory();
            const clients = await this.nativePort().clients();
            if (captured !== this.previewGeneration) return;
            const current = this.state.composer.selectedClient;
            this.chooseClient(clients.find(client => client.id === current && client.capabilitiesVerified)
                ?? clients.find(client => client.capabilitiesVerified) ?? clients[0], clients);
        } catch (error) {
            if (captured !== this.previewGeneration || this.disposed) return;
            this.state = { ...this.state, composer: { ...this.state.composer, clients: [], selectedClient: '',
                previewError: error instanceof Error ? error.message : String(error) } };
            this.send();
        }
    }
    private async preparePreview(): Promise<void> {
        const captured = ++this.previewGeneration;
        this.state = { ...this.state, composer: { ...this.state.composer, preview: undefined, previewError: undefined } };
        this.send();
        try {
            this.workingDirectory();
            const composer = this.state.composer;
            if (!composer.clients.length) throw new Error('Choose or refresh clients before Preview.');
            const revision = composer.revision, scope = this.selectedScope();
            if (!scope) throw new Error('The native selected-scope observation is unavailable. Search the current scope again before Preview.');
            const draft = draftFor(composer, scope);
            const result = nativePreview(await this.nativePort().prepare(draft, revision));
            if (captured !== this.previewGeneration || revision !== this.state.composer.revision || this.state.composer.selectedClient !== composer.selectedClient
                || this.state.composer.askBeforeEditing !== composer.askBeforeEditing) return;
            if (result.request) {
                const actual = previewBytes(result), disclosed = receiptAttachmentBytes(result);
                if (disclosed !== actual) throw new Error(`Native preview receipt reports ${disclosed ?? 'unknown'} attachment bytes, not ${actual}.`);
            }
            const bound = { ...result, draftRevision: revision, clientId: composer.selectedClient,
                askBeforeEditing: composer.askBeforeEditing, permission: composer.permission, draftDigest: this.digestDraft(composer, scope) };
            if (captured !== this.previewGeneration || revision !== this.state.composer.revision) return;
            this.state = { ...this.state, composer: { ...this.state.composer, preview: bound, consumedPacketId: undefined, previewError: undefined } };
            this.send();
        } catch (error) {
            if (captured !== this.previewGeneration || this.disposed) return;
            this.state = { ...this.state, composer: { ...this.state.composer, preview: undefined, previewError: error instanceof Error ? error.message : String(error) } };
            this.send();
        }
    }
    private async sendTurn(): Promise<void> {
        if (this.state.composer.sending) throw new Error('A Send is already claiming the current preview.');
        this.workingDirectory();
        const preview = this.state.composer.preview, client = this.state.composer.clients.find(item => item.id === this.state.composer.selectedClient);
        if (!preview?.request || preview.blocked) throw new Error(preview?.blocked ? `Send is blocked: ${preview.blocked.reason}.` : 'Preview and freeze the native packet before Send.');
        if (!client) throw new Error('Choose a verified client before Send.');
        if (!client.capabilitiesVerified) throw new Error('The selected client capabilities are not verified.');
        const editMode = composerEditMode(preview.request.skill, this.state.composer.askBeforeEditing, this.state.composer.permission);
        if (editMode === 'full_access' && this.state.composer.permission?.policy.full_access_acknowledged !== true)
            throw new Error('Acknowledge the Full access warning before Send.');
        if (!client.editModes.includes(editMode) || editMode === 'ask_before_editing' && !client.permissionRelay) {
            const required = editMode === 'read_only' ? 'Help chat in read-only mode'
                : editMode === 'ask_before_editing' ? 'Ask before editing with a verified permission relay' : 'automatic edit mode';
            throw new Error(`The selected client does not support ${required}.`);
        }
        if (previewBytes(preview) !== receiptAttachmentBytes(preview)
            || createHash('sha256').update(preview.request.attachment_utf8, 'utf8').digest('hex') !== preview.request.packet_sha256) throw new Error('The native preview bytes or digest and receipt differ. Send is refused.');
        const scope = preview.previewBinding?.scope;
        const live = record(this.deps.host.windowScope.retryScope());
        if (!scope || live.scope_identity !== scope.selection.scope_identity)
            throw new WorkbenchOwnerError('workbench_scope_changed', 'The Workbench scope changed after Preview. Preview again before Send.');
        if (preview.draftRevision !== this.state.composer.revision || preview.clientId !== client.id || preview.askBeforeEditing !== this.state.composer.askBeforeEditing
            || preview.draftDigest !== this.digestDraft(this.state.composer, scope))
            throw new WorkbenchOwnerError('workbench_packet_binding_mismatch', 'The approved draft changed. Preview again before Send.');
        this.validatePreview(preview, client, editMode, scope);
        if (this.state.composer.consumedPacketId === preview.request.packet_id) throw new Error('That preview was already consumed. Preview again before Send.');
        const generation = this.previewGeneration;
        const submission = { preview, client, askBeforeEditing: this.state.composer.askBeforeEditing };
        this.state = { ...this.state, composer: { ...this.state.composer, sending: true, submission,
            preview: undefined, consumedPacketId: preview.request.packet_id, previewError: undefined, admissionWarnings: undefined } };
        this.send();
        try {
            const turn = await this.nativePort().send(submission.preview, submission.client, submission.askBeforeEditing);
            if (this.state.composer.submission !== submission) throw new Error('The active Send attempt changed before its receipt.');
            const receipt = turn.receipt;
            const binding = preview.binding;
            if (receipt.adapter_id !== (binding?.adapter_id ?? client.id) || receipt.adapter_version !== (binding?.adapter_version ?? client.version) || receipt.executable !== (binding?.executable ?? client.executable)
                || receipt.destination !== (binding?.destination ?? client.destination) || receipt.effective_edit_mode !== editMode
                || receipt.intended_write_folder !== (binding ? binding.intended_write_folder : client.workingDirectory) || receipt.packet_id !== preview.request.packet_id
                || receipt.packet_sha256 !== preview.request.packet_sha256 || receipt.read_scope_id !== preview.request.read_scope_id)
                throw new Error('The Workbench admission receipt differs from the approved packet/client binding.');
            this.state = { ...this.state, composer: { ...this.state.composer, sending: false, turn, admissionWarnings: turn.snapshot_warnings, transcript:undefined, pendingPermissions: [] } }; this.send();
            if (this.panel && this.nativePort().pendingPermissions) void this.refreshPermissions().catch(error => this.error(error instanceof Error ? error.message : String(error)));
        } catch (error) {
            if (error instanceof WorkbenchSnapshotWarningError) {
                const current = !this.disposed && generation === this.previewGeneration && this.state.composer.revision === preview.draftRevision;
                this.state = { ...this.state, composer: { ...this.state.composer, sending: false, submission: undefined,
                    consumedPacketId: undefined, preview: current ? {...preview, snapshotWarnings: error.sources} : undefined } };
                this.send();
                return;
            }
            this.state = { ...this.state, composer: { ...this.state.composer, sending: false, previewError: error instanceof Error ? error.message : String(error), submission } }; this.send();
        }
    }
    private async stopTurn(): Promise<void> {
        const turn = this.state.composer.turn;
        if (!turn && !this.state.composer.submission) throw new Error('There is no active turn to stop or reconcile.');
        const stopped = await this.nativePort().stop(turn);
        this.state = { ...this.state, composer: { ...this.state.composer, turn: stopped, sending: false } }; this.send();
    }
    private async prepareFeedback(draft: Extract<WebviewMessage, { type: 'feedback.prepare' }>): Promise<void> {
        const { open, busy, form, submitting } = this.state.feedback;
        if (!open || !form) throw new Error('Open the native feedback form before Preview.');
        if (busy || submitting) return;
        const native = this.feedbackNative('prepare');
        const kind = form.kinds.find(item => item.kind === draft.kind);
        if (!kind || kind.fields.length !== draft.fields.length) throw new Error('The feedback fields differ from the native form.');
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
                || review.notice !== form.notice) throw new Error('The native feedback preview changed its form binding.');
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
            throw new Error('Prepare and review the exact feedback text before Submit.');
        if (review.redactions.length) throw new Error('Remove the detected secret before Submit.');
        if (feedback.consumedReviewId === reviewId || feedback.busy || feedback.submitting)
            throw new Error('That reviewed feedback draft was already submitted or is submitting.');
        const warningShown = feedback.duplicateWarningReviewId === reviewId;
        const duplicateDigest = warningShown && feedback.confirmedDuplicateDigest === review.review_sha256
            ? review.review_sha256 : undefined;
        if (warningShown && !duplicateDigest) throw new Error('Confirm the duplicate risk for this exact review before Submit.');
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
            throw new Error(`The native feedback ${action} owner is unavailable.`);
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
        const scoringLines = this.state.scoring && scoringStatusLines(this.state.scoring);
        const codeScoringMessage = this.state.codeScoring && searchScoringSummary(this.state.codeScoring);
        void this.panel?.webview.postMessage({ type: 'state', state: { ...this.state, scoringLines, codeScoringMessage, tree:this.tree.forDisplay(this.state), reviewProjects:this.tree.reviewProjects(), exportReady: !!this.state.searchRead && !!this.deps.exportEvidence } });
    }
    private cancelRead(): void {
        this.activeTransport?.close();
        this.activeTransport = undefined;
        for (const transport of this.outlineTransports) transport.close();
        this.outlineTransports.clear();
    }
    private cancelPreview(): void { this.previewGeneration++; }
    private digestDraft(composer: ComposerState, scope: import('../generated/i2').SelectedScopeObservation): string {
        return createHash('sha256').update(canonical(draftFor(composer, scope)), 'utf8').digest('hex');
    }
    private validatePreview(preview: NonNullable<ComposerState['preview']>, client: import('./contracts').ComposerClient, editMode: import('../generated/i2').EditMode, scope: import('../generated/i2').SelectedScopeObservation): void {
        const request = preview.request!, receipt = record(preview.receipt);
        const composer = this.state.composer, draft = draftFor(composer, scope);
        if (request.destination !== client.destination || request.prompt !== draft.prompt
            || request.attachment_budget_bytes !== draft.attachmentBudgetBytes || request.context_enabled !== draft.contextEnabled
            || receipt.destination !== request.destination || receipt.packet_id !== request.packet_id || receipt.packet_sha256 !== request.packet_sha256
            || receipt.attachment_bytes !== previewBytes(preview)) throw new Error('The native preview bindings or receipt differ from the approved draft. Send is refused.');
        if (receipt.context_enabled !== request.context_enabled || receipt.attachment_budget_bytes !== request.attachment_budget_bytes) throw new Error('The native receipt context capture differs from the approved preview.');
        if (preview.binding && (preview.binding.adapter_id !== client.id || preview.binding.adapter_version !== client.version
            || preview.binding.destination !== client.destination || preview.binding.executable !== client.executable
            || (editMode !== 'read_only' && draft.permission && preview.binding.permission_revision !== draft.permission.policy.settings_revision)
            || preview.binding.effective_edit_mode !== editMode || preview.binding.turn_kind !== (editMode === 'read_only' ? 'read_only' : 'work')
            || JSON.stringify(preview.binding.history) !== JSON.stringify({ kind: 'fresh' }))) throw new Error('The native preview binding differs from the selected client, scope or mode.');
        const history = draft.history.filter(item => item.kept).map(({ role, text }) => ({ role, text }));
        if (JSON.stringify(request.history) !== JSON.stringify(history)) throw new Error('The native history differs from the approved preview.');
        if (draft.skill ? request.skill?.name !== draft.skill.name || request.skill?.text !== draft.skill.text : request.skill !== null) throw new Error('The native skill differs from the approved preview.');
        if (editMode === 'ask_before_editing' && !client.editModes.includes('ask_before_editing')) throw new Error('Ask before editing requires a verified permission relay.');
    }
    private combinedScopeArguments(): { project_ids: string[]; index_ids: string[]; member_availability: 'report' } {
        const retry = record(this.deps.host.windowScope.retryScope()), selection = record(retry.window_scope_selection);
        if (!Array.isArray(selection.project_ids) || !selection.project_ids.every(value => typeof value === 'string')
            || !Array.isArray(selection.index_ids) || !selection.index_ids.every(value => typeof value === 'string'))
            throw new Error('The live WindowScope selection is unavailable. Choose a search scope before searching.');
        return { project_ids: [...selection.project_ids], index_ids: [...selection.index_ids], member_availability: 'report' };
    }
    private workingDirectory(): string {
        const folder = (vscode.workspace.workspaceFolders ?? []).find(item => item.uri.scheme === 'file');
        if (!folder) throw new Error('Open a local workspace folder before Preview or Send.');
        return folder.uri.fsPath;
    }
    private nativePort(): WorkbenchNativePort {
        if (this.native && !this.native.isClosed?.()) return this.native;
        return this.native = new WorkbenchOwnerClient(this.deps.session, () => this.workingDirectory());
    }
    private selectedScope(): import('../generated/i2').SelectedScopeObservation | undefined {
        return this.deps.host.windowScope.selectedScopeObservation();
    }
    private closeNative(): void {
        clearTimeout(this.permissionTimer);
        const native = this.native;
        native?.close?.();
        this.native = this.deps.native;
    }
    dispose(): void { if (this.disposed) return; this.disposed = true; this.reviewSnapshotProvider?.dispose(); this.reviewSnapshots.clear(); this.tree.clear(); this.reviews.clear(); this.generation++; this.feedbackGeneration++; this.cancelRead(); this.evidenceTools.cancel(); this.closeNative(); for (const listener of this.listeners.splice(0)) listener.dispose(); this.panel?.dispose(); this.panel = undefined; }
}

const WORKBENCH2_VIEW_TYPE_CONST = 'airk.workbench2';
