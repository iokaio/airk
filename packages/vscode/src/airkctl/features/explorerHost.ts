// SPDX-License-Identifier: Apache-2.0
//! Explorer and Workbench host over the `airkctl` facade (plan §8.1, §10.3
//! "features"). Reads use the window session; management (index library,
//! storage, service, recovery, agents) is in the admin pages, so the control
//! source here is read-only and every management action answers with the Open
//! AIRK Admin guidance instead of a second implementation. U103: the Explorer
//! shows live progress, job, watch and pause state (liveStatus.ts), usage and
//! recent activity, and runs the everyday index actions (index now, pause,
//! resume, watch on/off, retry, cancel) as `airkctl` commands. The window
//! search scope (W4), Assistance drafts and handoffs use the session's window
//! plane when their capabilities are advertised (windowScope.ts,
//! windowAssistance.ts). U104: Management › Agents lists and disconnects this
//! folder's agent entries (windowAgents.ts), and the search scope creates index
//! sets through `airkctl library set-create`. U110: the applied search scope is
//! the workspace default of this window's folders (`airkctl scope default`), and
//! the search scope edits descriptions through `airkctl library describe`.
import * as path from 'node:path';
import * as vscode from 'vscode';
import type { AgentConfigHealth } from '../../agentConfigHealth';
import type { ExplorerHost, HandoffPublisher } from '../../explorerController';
import type { ReadRouteView, WorkAction } from '../../explorerContracts';
import type { SearchDraft } from '../../explorerDrafts';
import type { ControlSource } from '../../explorerControl';
import { SuggestionStore } from '../../explorerSuggestions';
import type { LaunchSpec } from '../../model';
import type { ConsolePage, RecordValue } from '../../serviceClient';
import type { ConsoleObservation, ServiceConsoleState } from '../../serviceConsoleView';
import { AirkctlUnavailable, type Airkctl, type AirkctlState } from '../index';
import type { AdminOpener, AdminTarget } from './adminOpener';
import { libraryCommands, openSelectionSpec, WindowScope } from './windowScope';
import { WindowAgents } from './windowAgents';
import { HANDOFF_CAPABILITY, WindowAssistance, WindowHandoffs } from './windowAssistance';
import { commandOutcome, LiveStatus, liveRow, LOGS_ARGV, usageArgv, workActionArgv, type CommandOutcome, type LiveObservation } from './liveStatus';
import { SESSIONS_ARGV } from '../../agentFacts';
import { createUiPilotReader } from '../../uiPilotHost';
import { AdminUiHost } from '../../adminUiHost';
import { nativeExportDocument } from '../../workbench/export';
import type { WorkbenchExportRequest } from '../../generated/i3';
import type { AdminUiContext } from '../../adminUiContract';
import type { PilotViewContext } from '../../uiPilotContract';

/** The Workbench side of the window search scope: prefills an inert search form under it. */
export interface WindowScopeWorkbench { prefillWindowSearch(search: SearchDraft): Promise<void> }

/** One registered project as `airkctl projects --output json` lists it. */
export interface ProjectRow { project: string; root: string; data_root: string; collection: string; name?: string }

/** Parse the `projects` document; malformed rows are dropped, never invented. */
export function projectRows(value: unknown): ProjectRow[] {
    const projects = value && typeof value === 'object' ? (value as { projects?: unknown }).projects : undefined;
    if (!Array.isArray(projects)) { return []; }
    return projects.flatMap(row => {
        const item = row as Record<string, unknown>;
        return typeof item?.project === 'string' && /^[0-9a-f]{64}$/.test(item.project) && typeof item.root === 'string'
            && typeof item.data_root === 'string' && typeof item.collection === 'string'
            ? [{ project: item.project, root: item.root, data_root: item.data_root, collection: item.collection, ...(typeof item.name === 'string' ? { name: item.name } : {}) }]
            : [];
    });
}
const within = (child: string, parent: string) => {
    const relative = path.relative(process.platform === 'win32' ? parent.toLowerCase() : parent, process.platform === 'win32' ? child.toLowerCase() : child);
    return relative === '' || !relative.startsWith('..') && !path.isAbsolute(relative);
};
/** Launch specs for the projects that belong to this window's folders; all
 * projects when none does (the user still chooses what to read). */
export function specsFor(rows: readonly ProjectRow[], folders: readonly string[], airkctl: string, program: string): LaunchSpec[] {
    const related = rows.filter(row => folders.some(folder => within(row.root, folder) || within(folder, row.root)));
    return (related.length ? related : rows).map(row => ({
        command: airkctl, root: row.root, dataDir: row.data_root, collection: row.collection,
        name: row.name ?? (path.basename(row.root) || row.collection), service: { installDir: program, project: row.project },
    }));
}

const observation = (state: ConsoleObservation['state'], value?: RecordValue, code?: string): ConsoleObservation =>
    ({ state, ...(value ? { value } : {}), ...(code ? { code } : {}), checkedAt: Date.now() });
/** The console state the Explorer renders from the facade state. Rows carry the live native
 * Progress and Watch reads of `live` (U103), so project summaries, work progress and the
 * overview's watching, paused and current-job facts show real observations; `events` are
 * this window's session status/job events. */
export function consoleState(state: AirkctlState, rows: readonly ProjectRow[], trusted: boolean, revision: number,
    live: (binding: string) => LiveObservation | undefined = () => undefined, events: readonly RecordValue[] = [], eventsOmitted = false): ServiceConsoleState {
    const connected = state.kind === 'ready';
    const health = connected && state.health && typeof state.health === 'object'
        ? observation('live', { observation: state.health as RecordValue }) : observation('unavailable', undefined, state.kind);
    const page: ConsolePage | undefined = connected ? {
        revision, cached: true, observed_unix_ms: Date.now(), after: null,
        projects: rows.map(row => liveRow({ binding: row.project, root: row.root, data_root: row.data_root, collection: row.collection }, live(row.project))),
    } : undefined;
    return {
        revision: String(revision), trusted, busy: state.kind === 'checking', authority: 'airkctl', version: 'version' in state ? state.version : '',
        connected, health, resources: observation('unavailable'), model: observation('unavailable'), sources: observation('unavailable'),
        bootstrap: observation('unavailable'), events: connected ? [...events] : [], historyOmitted: connected && eventsOmitted, selected: new Set(), pending: [], includePaths: false,
        ...(page ? { page } : {}),
        ...(state.kind !== 'ready' && state.kind !== 'checking' ? { message: describe(state) } : {}),
    };
}
/** One line for the status bar and the Explorer notice. */
export function describe(state: AirkctlState): string {
    switch (state.kind) {
        case 'gated': return state.reason === 'workspace_untrusted' ? 'AIRK runs only in a trusted workspace.' : 'AIRK native execution is turned off (airk.runtime.nativeExecution).';
        case 'checking': return 'Checking for AIRK Service…';
        case 'updating': return 'AIRK Service is being updated. This window released AIRK for the installer and reconnects when setup finishes.';
        case 'not_installed': return state.predecessor
            ? 'AIRK Service is not installed. An older AIRK is still present; this extension does not use or change it, and the AIRK Service installer (https://airk.ioka.io/index.html) will remove it.'
            : 'AIRK Service is not installed. Download its installer from https://airk.ioka.io/index.html (Download AIRK Service), run it, then choose Check again.';
        case 'unverified': return `AIRK Service could not be verified (${state.code}): ${state.detail} Reinstall it with the AIRK Service installer.`;
        case 'incompatible': return `AIRK Service ${state.airkctlVersion} (I2 ${state.airkctlContracts.join(', ') || '?'}) is not compatible with this extension ${state.extensionVersion} (I2 ${state.extensionContracts.join(', ')}): ${state.reason}${state.missing ? ` (${state.missing.join(', ')})` : ''}. Install a matching AIRK Service or extension.`;
        case 'stopped': return state.explicitlyStopped ? 'AIRK Service was stopped. Start it to continue.' : 'AIRK Service is installed but not running.';
        case 'refused': return `AIRK Service refused the request (${state.error.code}${state.error.retryable ? ', retryable' : ''}): ${state.error.message}`;
        case 'ready': return `AIRK Service ${state.version} is ready.`;
    }
}

export class AdminOnly extends Error {
    readonly code = 'admin_only';
    constructor(action: string) { super(`"${action}" is unavailable here. Open its task under Indexes or Management in AIRK Explorer.`); }
}

export class AirkctlExplorerHost implements ExplorerHost, vscode.Disposable {
    private rows: ProjectRow[] = [];
    private revision = 0;
    private refreshSequence = 0;
    private observedInstallId?: string;
    private readonly specsChanged = new vscode.EventEmitter<void>();
    private readonly stateChanged = new Set<(state: ServiceConsoleState) => void>();
    private current: ServiceConsoleState;
    private readonly subscriptions: vscode.Disposable[] = [];
    readonly onDidChangeSpecs = this.specsChanged.event;
    readonly suggestions: SuggestionStore;
    readonly control: ControlSource;
    readonly extensionUri: vscode.Uri;
    readonly version: string;
    readonly workspaceState: Pick<vscode.Memento, 'get' | 'update'>;
    /** This window's search scope (U77, W4). */
    readonly windowScope: WindowScope;
    readonly assistance: WindowAssistance;
    /** Management › Agents (U104). */
    readonly agents: WindowAgents;
    /** Live Progress/Watch reads and session status/job events (U103). */
    readonly live: LiveStatus;
    private readonly publisher: WindowHandoffs;
    private workbench?: WindowScopeWorkbench;
    /** The project the Explorer selected; its index is read under the automatic scope. */
    private followed?: string;
    private pilotSession: object = {};
    private adminSession: object = {};
    private sharedManagement?: AdminUiHost;
    private pilotView: () => PilotViewContext = () => ({ epoch: 0, available: false });
    private sharedPilot?: (input: unknown) => Promise<unknown>;

    constructor(context: vscode.ExtensionContext, private readonly airkctl: Airkctl, private readonly output: vscode.OutputChannel,
        private readonly status: vscode.StatusBarItem, private readonly admin?: AdminOpener) {
        this.extensionUri = context.extensionUri;
        this.version = String(context.extension?.packageJSON?.version ?? '0.0.0');
        this.workspaceState = context.workspaceState;
        this.current = consoleState(airkctl.state, [], this.trusted(), 0);
        this.suggestions = new SuggestionStore({
            binding: () => this.suggestionsBinding(),
            revisions: () => ({}), publication: () => undefined,
            ttlMs: () => Math.max(1, vscode.workspace.getConfiguration('airk').get<number>('explorer.suggestions.ttlHours', 24)) * 3_600_000,
        });
        const capabilities = () => airkctl.state.kind === 'ready' ? airkctl.state.capabilities : undefined;
        this.windowScope = new WindowScope(airkctl.session, capabilities, context.workspaceState, () => {
            const installation = airkctl.installation, first = this.specs()[0];
            return installation && first ? { command: installation.airkctl, installDir: installation.record.locations.program, root: first.root } : undefined;
        }, line => output.appendLine(line), libraryCommands(airkctl.session), () => this.installationIdentity());
        this.agents = new WindowAgents(airkctl, () => (vscode.workspace.workspaceFolders ?? []).filter(folder => folder.uri.scheme === 'file').map(folder => folder.uri.fsPath),
            () => this.requireReadyState(), line => output.appendLine(line), { scope: this.windowScope });
        this.assistance = new WindowAssistance(airkctl.session, capabilities, this.suggestions, line => output.appendLine(line));
        this.publisher = new WindowHandoffs(airkctl.session, () => this.suggestionsBinding());
        this.live = new LiveStatus(airkctl.session, () => this.publishLive(), undefined, undefined, line => output.appendLine(line));
        const host = this;
        this.control = {
            // The observation identity names the project registry read only: live progress
            // updates the rows without discarding the published status of the selected index.
            get controller() { return { state: host.current, observationIdentity: String(host.revision) }; },
            run: async action => {
                if (action === 'refresh' || action === 'reconnect' || action === 'connect') { await host.refresh(true); return; }
                throw new AdminOnly(action);
            },
            // A visible Explorer keeps progress polling while work runs (stopped when hidden or idle).
            retain: () => host.live.retain(),
            onDidChangeState: listener => { host.stateChanged.add(listener); return { dispose: () => { host.stateChanged.delete(listener); } }; },
        };
        this.subscriptions.push(airkctl.onDidChangeState(() => { this.pilotSession = {}; void this.refresh(false); }), airkctl.session.onEvent(event => {
            if (event.kind === 'session_lost' || event.kind === 'resync' && event.reason === 'service_restarted') {
                this.pilotSession = {}; this.adminSession = {};
            }
            void this.assistance.event(event);
            this.live.event(event);
            // The window and its scope grant are gone; the remembered choice is applied again on the next refresh.
            if (event.kind === 'session_lost') { this.windowScope.lost(); this.reacquire(); }
            if (event.kind === 'resync' && event.reason === 'service_restarted') {
                this.windowScope.lost();
                void this.windowScope.restore().then(() => this.windowScope.ensureDefault(this.workspaceBinding()));
            }
        }), { dispose: () => this.live.dispose() },
        // U110: every applied or automatically granted scope becomes the workspace default of this window's folders.
        this.windowScope.onDidChangeAgentScope(change => { void this.agents.followScope(change.scope, change.user); }));
    }
    installationIdentity(): string | undefined { return this.airkctl.installation?.pointer.install_id; }
    private suggestionsBinding(): string { return JSON.stringify([this.installationIdentity(), ...(vscode.workspace.workspaceFolders ?? []).map(folder => folder.uri.toString())]); }

    /** Handoffs through the service (W8), only with `handoff/1`. */
    get handoffs(): HandoffPublisher | undefined {
        return this.airkctl.state.kind === 'ready' && this.airkctl.state.capabilities.includes(HANDOFF_CAPABILITY) ? this.publisher : undefined;
    }
    /** The Workbench registers its prefill target once it exists. */
    bindWorkbench(workbench: WindowScopeWorkbench | undefined): void { this.workbench = workbench; }
    /** Workbench entry for the granted window scope (read with no selection). */
    windowScopeSpec(): LaunchSpec | undefined { return this.windowScope.spec(); }
    /** (U105) Workbench entry reading explicitly named indexes and index sets through the session
     * (`tools call --index … --set …`); undefined until the AIRK Service is ready in this window. */
    openSelectionSpec(selection: { readonly indexes: readonly string[]; readonly sets: readonly string[] }, label: string): LaunchSpec | undefined {
        const installation = this.airkctl.installation, root = this.specs()[0]?.root ?? vscode.workspace.workspaceFolders?.[0]?.uri.fsPath;
        if (this.airkctl.state.kind !== 'ready' || !installation || !root) { return undefined; }
        return openSelectionSpec({ command: installation.airkctl, installDir: installation.record.locations.program, root }, selection, label);
    }
    /** Recommendations "Use this query scope": select it as the window scope, then prefill Workbench. */
    prefillRecommendedSearch(search: SearchDraft): Promise<void> { return this.prefillUnderScope(search); }
    /** Suggestions "Apply" of an agent search draft naming index sets: the same path. */
    prefillCombinedSearch(search: SearchDraft): Promise<void> { return this.prefillUnderScope(search); }
    private async prefillUnderScope(search: SearchDraft): Promise<void> {
        if (!this.workbench) { throw Object.assign(new Error('The AIRK Workbench is not available in this window.'), { code: 'workbench_unavailable' }); }
        await this.windowScope.selectIds(search.project_ids, search.index_ids);
        await this.workbench.prefillWindowSearch(search);
    }

    trusted(): boolean { return vscode.workspace.isTrusted; }
    workspaceTrusted(): boolean { return vscode.workspace.isTrusted; }
    nativeExecutionEnabled(): boolean { return this.airkctl.state.kind !== 'gated' || this.airkctl.state.reason !== 'native_execution_disabled'; }
    specs(): readonly LaunchSpec[] {
        const installation = this.airkctl.installation;
        if (!installation || this.airkctl.state.kind !== 'ready') { return []; }
        return specsFor(this.rows, (vscode.workspace.workspaceFolders ?? []).map(folder => folder.uri.fsPath), installation.airkctl, installation.record.locations.program);
    }
    activeProject(): string | undefined {
        const file = vscode.window.activeTextEditor?.document.uri;
        const specs = this.specs();
        const match = file?.scheme === 'file' ? specs.find(spec => within(file.fsPath, spec.root)) : undefined;
        return (match ?? specs[0])?.service?.project;
    }
    /** Explorer's agent-entry health is the native `airkctl agents list` report
     * (findings are `AgentConfigFinding` field for field, plan §6.4). */
    async agentConfigHealth(root: string, check: () => void): Promise<AgentConfigHealth> {
        const state = this.airkctl.state;
        if (state.kind !== 'ready') { throw new Error(describe(state)); }
        const report = await this.airkctl.session.json(['agents', 'list', '--project', root, '--no-user']) as Record<string, unknown>;
        check();
        const list = <T>(value: unknown): T[] => Array.isArray(value) ? value as T[] : [];
        return { checked: list<string>(report.checked), findings: list(report.findings), entries: list(report.entries) };
    }
    /** Read-only index library (U97): one native catalog read through the session's I1 metadata relay. */
    async catalogControl(method: Record<string, unknown>): Promise<Record<string, unknown>> {
        const state = this.airkctl.state;
        if (state.kind !== 'ready') { throw new AirkctlUnavailable(state.kind); }
        return this.airkctl.session.control(method);
    }
    /** Launch standalone Admin in the default browser. */
    async openAdmin(target: AdminTarget): Promise<void> {
        if (!this.admin) { throw new AdminOnly('Open AIRK Admin'); }
        await this.admin.open(target);
    }
    log(line: string): void { this.output.appendLine(line); }
    setStatusBar(text: string, tooltip: string): void { this.status.text = text; this.status.tooltip = tooltip; }

    /** The project whose index the window reads without a chosen scope: the Explorer's selection,
     * else the active editor's project among this window's folders. */
    private workspaceBinding(): string | undefined {
        const specs = this.specs(), folders = (vscode.workspace.workspaceFolders ?? []).map(folder => folder.uri.fsPath);
        const related = specs.filter(spec => folders.some(folder => within(spec.root, folder) || within(folder, spec.root)));
        if (this.followed && specs.some(spec => spec.service?.project === this.followed)) { return this.followed; }
        const active = this.activeProject();
        return related.find(spec => spec.service?.project === active)?.service?.project ?? related[0]?.service?.project;
    }
    private reacquiredAt = 0;
    /** After the session child ended, subscribe again and re-apply the remembered or automatic
     * scope once the session is used again (at most every 5 s; the child restarts with backoff). */
    private reacquire(): void {
        const now = Date.now();
        if (this.airkctl.state.kind !== 'ready' || now - this.reacquiredAt < 5000) { return; }
        this.reacquiredAt = now;
        void Promise.all([this.assistance.start(), this.windowScope.restore()])
            .then(() => this.windowScope.ensureDefault(this.workspaceBinding()))
            .catch(error => this.output.appendLine(`AIRK: the window scope was not re-applied: ${error instanceof Error ? error.message : String(error)}`));
    }
    /** The Explorer selected `binding`: read its index under the automatic scope (U103). */
    followProject(binding: string | undefined): void {
        this.followed = binding;
        if (this.airkctl.state.kind === 'ready') {
            this.live.track(this.specs().flatMap(spec => spec.service ? [spec.service.project] : []), binding);
            this.publishLive();
            void this.live.read();
            void this.windowScope.ensureDefault(this.workspaceBinding());
        }
    }
    /** How the selected index is read without a chosen scope (scope, binding or not readable). */
    readRoute(): ReadRouteView | undefined { return this.windowScope.readRoute(); }

    private publishLive(): void {
        this.current = consoleState(this.airkctl.state, this.rows, this.trusted(), this.revision, binding => this.live.observation(binding), this.live.events, this.live.eventsOmitted);
        if (this.current.page) {
            const subset = this.live.subset;
            this.current.page.projects = this.current.page.projects.map(row => {
                const project = row.project as { registration?: { binding?: string } } | undefined;
                const binding = project?.registration?.binding;
                return { ...row, live_monitoring: { ...this.live.monitoring(binding ?? ''), ...subset } };
            });
            if (subset.omitted.length) {
                this.current = { ...this.current, message: `Live progress monitors ${subset.tracked.length} of ${subset.tracked.length + subset.omitted.length} indexes. The selected index has priority; other indexes outside this subset are not monitored.` };
            }
        }
        for (const listener of [...this.stateChanged]) { try { listener(this.current); } catch { /* Listener failures stay local. */ } }
    }

    /** Re-read projects through the session when ready; publish the console state. */
    async refresh(recheck: boolean): Promise<void> {
        if (recheck) { await this.airkctl.check(); }
        const sequence = ++this.refreshSequence;
        const installId = this.installationIdentity();
        const current = () => sequence === this.refreshSequence && installId === this.installationIdentity();
        if (installId !== this.observedInstallId) {
            this.observedInstallId = installId;
            this.rows = [];
            this.followed = undefined;
            this.adminSession = {};
            this.windowScope.lost();
            this.specsChanged.fire();
        }
        const before = JSON.stringify(this.rows);
        let rows: ProjectRow[] = [];
        if (this.airkctl.state.kind === 'ready') {
            try { rows = projectRows(await this.airkctl.session.json(['projects'])); }
            catch (error) {
                if (current()) { this.output.appendLine(`AIRK: projects could not be read: ${error instanceof Error ? error.message : String(error)}`); }
            }
        }
        if (!current()) { return; }
        this.rows = rows;
        this.revision++;
        const ready = this.airkctl.state.kind === 'ready';
        if (ready) { this.live.track(this.specs().flatMap(spec => spec.service ? [spec.service.project] : []), this.followed); } else { this.live.clear(); }
        this.publishLive();
        if (JSON.stringify(this.rows) !== before) { this.specsChanged.fire(); }
        if (ready) {
            // Each starts nothing without its capability; the scope is re-applied only after a fresh catalog read.
            await Promise.all([this.assistance.start(), this.windowScope.restore(), this.live.read()]);
            if (current()) { await this.windowScope.ensureDefault(this.workspaceBinding()); }
        } else { this.windowScope.lost(); }
    }

    private requireReadyState(): void {
        const state = this.airkctl.state;
        if (state.kind !== 'ready') { throw new AirkctlUnavailable(state.kind); }
    }
    /** One everyday action on an index (U103): the `airkctl` command's complete outcome, then a fresh live read. */
    async workAction(action: WorkAction, binding: string, job?: string): Promise<CommandOutcome> {
        this.requireReadyState();
        if (!this.specs().some(spec => spec.service?.project === binding)) { throw Object.assign(new Error('Choose an index of this window.'), { code: 'NO_PROJECT' }); }
        const argv = workActionArgv(action, binding, job);
        const outcome = commandOutcome(argv, await this.airkctl.session.invoke(argv, { deadlineMs: 60_000 }));
        this.output.appendLine(`AIRK: ${argv.slice(0, argv.indexOf('--service-project')).join(' ')} → ${outcome.class}`);
        await this.live.read();
        return outcome;
    }
    /** The shared read pilot uses the verified session and this exact host/view lifetime. */
    pilotIdentity(): object { return this.pilotSession; }
    adminManagementIdentity(): object { return this.adminSession; }
    revokeAdminManagement(): Promise<void> { return this.sharedManagement?.close() ?? Promise.resolve(); }
    catalogExport(capture: Record<string, unknown>): Promise<string> {
        if (this.airkctl.state.kind !== 'ready' || !this.workspaceTrusted() || !this.nativeExecutionEnabled())
            throw new Error('Native catalog export requires a trusted, connected window.');
        if (capture.schema !== 'airk.workbench.export-request/1' || capture.kind !== 'catalog')
            throw new Error('Expected a retained catalog export.');
        // The native decoder validates the complete request before projecting the supplied pages.
        return nativeExportDocument(this.airkctl, capture as unknown as WorkbenchExportRequest);
    }
    adminManagement(input: unknown, view: () => Pick<AdminUiContext, 'epoch' | 'ready'>, onStatus?: (status: number) => void): Promise<unknown> {
        this.sharedManagement ??= new AdminUiHost(this.airkctl.session);
        return this.sharedManagement.request(input, () => ({ ...view(), ready: view().ready && this.airkctl.state.kind === 'ready',
            trusted: this.workspaceTrusted(), nativeEnabled: this.nativeExecutionEnabled(), management: true }), onStatus);
    }
    async pilotRead(input: unknown, view: () => PilotViewContext): Promise<unknown> {
        this.pilotView = view;
        this.sharedPilot ??= createUiPilotReader({
            context: () => {
                const current = this.pilotView();
                const binding = current.binding && this.specs().some(spec => spec.service?.project === current.binding) ? current.binding : undefined;
                return { host: 'vscode', epoch: current.epoch, ready: current.available && this.airkctl.state.kind === 'ready',
                    trusted: this.workspaceTrusted(), nativeEnabled: this.nativeExecutionEnabled(), ...(binding ? { usageBinding: binding } : {}) };
            },
            session: () => this.airkctl.state.kind === 'ready' ? this.pilotSession : null,
            invoke: async (argv, options) => {
                const outcome = await this.airkctl.session.invoke(argv, options);
                return { status: 'invoked', class: outcome.class, exit_code: outcome.exitCode, stdout: outcome.stdout,
                    stderr: outcome.stderr, ...(outcome.error ? { error: outcome.error } : {}) };
            },
        });
        return this.sharedPilot(input);
    }

    /** `airkctl usage report` for one index of this window (complete native document). */
    async usage(binding: string, days: number): Promise<CommandOutcome> {
        this.requireReadyState();
        if (!this.specs().some(spec => spec.service?.project === binding)) { throw Object.assign(new Error('Choose an index of this window.'), { code: 'NO_PROJECT' }); }
        const argv = usageArgv(binding, days);
        return commandOutcome(argv, await this.airkctl.session.invoke(argv, { deadlineMs: 60_000 }));
    }
    /** Read the trail roster for the single whole index selected in this window. */
    async agentSessions(): Promise<CommandOutcome> {
        this.requireReadyState();
        const scope = await this.windowScope.readSearchScope();
        if (scope.selectedIndexIds.length !== 1 || scope.selectedProjectIds.length)
            throw new Error('Choose one whole index or open AIRK Management (v2) to read trail sessions.');
        const argv = [...SESSIONS_ARGV, '--index', scope.selectedIndexIds[0]];
        return commandOutcome(argv, await this.airkctl.oneShot(argv, { timeoutMs: 30_000 }));
    }
    /** Recent activity: this window's session status/job events and the service's recent log records. */
    async activity(): Promise<{ events: RecordValue[]; eventsOmitted: boolean; logs: CommandOutcome }> {
        this.requireReadyState();
        const logs = commandOutcome(LOGS_ARGV, await this.airkctl.session.invoke(LOGS_ARGV, { deadlineMs: 30_000 }));
        return { events: [...this.live.events].reverse(), eventsOmitted: this.live.eventsOmitted, logs };
    }

    dispose(): void { for (const item of this.subscriptions.splice(0)) { item.dispose(); } this.workbench = undefined; this.specsChanged.dispose(); this.stateChanged.clear(); }
}
