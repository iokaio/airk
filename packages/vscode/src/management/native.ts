// SPDX-License-Identifier: Apache-2.0
import * as vscode from 'vscode';
import { isDeepStrictEqual } from 'node:util';
import type { Airkctl } from '../airkctl';
import { readyServiceInstance } from '../airkctl/states';
import { readCatalogOverview } from './catalog';
import type { AirkctlExplorerHost } from '../airkctl/features/explorerHost';
import { AgentManagementHost } from '../airkctl/agents/managementHost';
import type { AgentManagementMessage } from './contracts';
import { AirkctlToolSession, ToolCallError } from '../airkctl/tools';
import { AdminUiHost } from '../adminUiHost';
import { WindowScopeError, type SearchScopeChoices } from '../airkctl/features/windowScope';
import type { AdminUiContext, AdminUiObservation, AdminUiRequest, Operation } from '../adminUiContract';
import type { ErrorLine } from '../generated/i2';
import {
    MANAGEMENT_OPERATIONS, type ManagementReadiness, type ManagementScreen, type NativeObservation,
    type ReviewedWorkspace, type WorkspaceChoice, resultSignals, retryObservation, SCORING_KEYS, type ScoringChange,
} from './contracts';

export interface ManagementNativeDependencies {
    readonly airkctl: Airkctl;
    readonly host: AirkctlExplorerHost;
}

export interface ManagementRead {
    readonly observations: readonly NativeObservation[];
    readonly workspaceChoices: readonly WorkspaceChoice[];
    readonly workspaceRevision?: ReviewedWorkspace;
    readonly workspaceFolders: readonly string[];
}

const record = (value: unknown): Record<string, unknown> | undefined => value !== null && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : undefined;
const RECORDED_CLIENTS: Readonly<Record<string, string>> = {
    claude_code: 'Claude Code', codex: 'Codex', copilot: 'GitHub Copilot', grok: 'Grok', antigravity: 'Google Antigravity',
};

function recordingFolderLabel(selected: WorkspaceChoice, folders: readonly WorkspaceChoice[]): string {
    const parts = (folder: WorkspaceChoice) => folder.folder?.split(/[\\/]+/).filter(Boolean) ?? [];
    const path = parts(selected);
    const peers = folders.filter(folder => folder.id !== selected.id && folder.name === selected.name && folder.folder);
    if (!path.length || !peers.length) return selected.name;
    for (let depth = 1; depth <= path.length; depth++) {
        const tail = path.slice(-depth);
        if (peers.some(folder => isDeepStrictEqual(parts(folder).slice(-depth), tail))) continue;
        const parent = tail.at(-1) === selected.name ? tail.slice(0, -1) : tail;
        return parent.length ? selected.name + ' (' + parent.join(' / ') + ')' : selected.name;
    }
    return selected.name;
}

const CLI_CLASSES: Record<string, string> = {
    activity: 'activity', conversation: 'conversation', brief: 'brief', decision: 'decision', selectedEvidence: 'selected-evidence',
    changeReport: 'change-report', reviewNote: 'review-note', savedQuery: 'saved-query', reusableReadPlan: 'reusable-read-plan',
};

/** IDE-native owner of one native Admin lifetime and exact read/action receipts. */
export class ManagementNative implements vscode.Disposable {
    private readonly admin: AdminUiHost;
    private readonly epoch = 1;
    private serial = 0;
    private readonly agents: AgentManagementHost;
    constructor(private readonly deps: ManagementNativeDependencies) {
        this.admin = new AdminUiHost(deps.airkctl.session);
        this.agents = new AgentManagementHost(deps.airkctl, () => this.folders(), () => this.readiness(),
            (...args) => this.observation('agents', ...args));
    }

    readiness(): ManagementReadiness {
        return {
            trusted: vscode.workspace.isTrusted,
            nativeEnabled: vscode.workspace.getConfiguration('airk').inspect<boolean>('runtime.nativeExecution')?.globalValue !== false,
            service: this.deps.airkctl.state.kind,
        };
    }

    forgetAdminSession(): void { this.admin.forgetSession(); }

    reconnectAdmin(): void {
        const context = this.context();
        if (context.ready && context.trusted && context.nativeEnabled)
            this.admin.alignService(context.serviceInstance, true);
    }

    private context(): AdminUiContext {
        const ready = this.readiness();
        return { epoch: this.epoch, ready: ready.service === 'ready', trusted: ready.trusted, nativeEnabled: ready.nativeEnabled,
            management: true, serviceInstance: readyServiceInstance(this.deps.airkctl.state) };
    }

    private observation(screen: ManagementScreen, operation: string, input: unknown, output: unknown, status: number | null, ok: boolean, error?: string, nativeError?: ErrorLine): NativeObservation {
        const id = `${screen}-${++this.serial}`;
        return { id, screen, operation, input, output, httpStatus: status, ok,
            ...(ok ? { retryable: false } : retryObservation(nativeError ?? record(output)?.error)), capturedAt: new Date().toISOString(),
            signals: resultSignals(output), ...(error ? { error } : {}), ...(nativeError ? { nativeError } : {}) };
    }

    private async open(): Promise<void> {
        const context = this.context();
        if (context.ready && context.trusted && context.nativeEnabled && context.serviceInstance)
            this.admin.alignService(context.serviceInstance);
        const request: AdminUiRequest = { v: 1, type: 'admin.session', requestId: `management-${++this.serial}`, epoch: this.epoch };
        await this.admin.request(request, () => this.context());
    }

    /** Open the existing private Admin owner for the shared Management renderer. */
    async requestSharedAdmin(screen: ManagementScreen, request: AdminUiRequest, current: () => boolean): Promise<unknown> {
        const context = () => {
            const observed = this.context();
            return { ...observed, management: current() };
        };
        if (request.type === 'admin.session') {
            const observed = context();
            if (observed.management && observed.ready && observed.trusted && observed.nativeEnabled && observed.serviceInstance)
                this.admin.alignService(observed.serviceInstance);
            return this.admin.request(request, context);
        }
        // A renderer close invalidates its own view. The panel retains the host
        // owner and unresolved preparations until its verified session ends.
        if (request.type === 'admin.close') return { epoch: this.epoch, closed: true };
        if (!(MANAGEMENT_OPERATIONS[screen] as readonly Operation[]).includes(request.operation)) throw Error('admin_ui_unsupported');
        if (request.operation === 'agents.settings_apply') {
            const live = context();
            if (request.epoch !== this.epoch || !live.management || !live.ready || !live.trusted || !live.nativeEnabled || !live.serviceInstance)
                throw Error('admin_ui_unavailable');
            const receipt = await this.agents.applySettings(request.payload.body);
            const httpStatus = receipt.ok ? 200 : receipt.nativeError ? 409 : 503;
            const envelope = receipt.ok
                ? { schema: 'airk-admin/1', ok: true, operation: request.operation, result: { document: receipt.output } }
                : { schema: 'airk-admin/1', ok: false, operation: request.operation, error: {
                    class: receipt.nativeError?.class ?? 'unavailable',
                    code: receipt.nativeError?.code ?? 'service_request_outcome_unknown',
                    retryable: receipt.nativeError?.retryable ?? false,
                    native: receipt.output,
                } };
            return { epoch: this.epoch, current: current(), reply: { httpStatus, body: JSON.stringify(envelope) } } satisfies AdminUiObservation;
        }
        if (request.operation === 'logs.project_recent') {
            const observation = await this.call(screen, request.operation, request.payload.body);
            return { epoch: this.epoch, current: current(), reply: observation.httpStatus === null
                ? { transport: true, httpStatus: null, message: observation.error ?? 'The scoped log read was unavailable.' }
                : { httpStatus: observation.httpStatus, body: JSON.stringify(observation.output) } } satisfies AdminUiObservation;
        }
        return this.admin.request(request, context);
    }

    sharedAdminRefusal(screen: ManagementScreen, request: Extract<AdminUiRequest, { type: 'admin.call' }>, failure: unknown): NativeObservation {
        const code = failure instanceof Error ? failure.message : 'admin_ui_unsupported';
        const safeCode = /^admin_ui_[a-z_]+$/.test(code) ? code : 'admin_ui_unsupported';
        return this.observation(screen, request.operation, request.payload.body, null, null, false, safeCode);
    }

    observeSharedAdmin(screen: ManagementScreen, request: Extract<AdminUiRequest, { type: 'admin.call' }>, response: AdminUiObservation): NativeObservation {
        const reply = response.reply;
        if ('transport' in reply) return this.observation(screen, request.operation, request.payload.body, reply, reply.httpStatus, false, reply.message);
        let output: unknown = reply.body;
        try { output = JSON.parse(reply.body); } catch { /* Preserve the exact non-JSON body. */ }
        const envelope = record(output);
        const ok = reply.httpStatus >= 200 && reply.httpStatus < 300 && envelope?.ok === true;
        const code = record(envelope?.error)?.code;
        return this.observation(screen, request.operation, request.payload.body, output, reply.httpStatus, ok, typeof code === 'string' ? code : undefined);
    }

    private async adminCall(screen: ManagementScreen, operation: Operation, input: unknown, scopeSetup = false): Promise<NativeObservation> {
        if (!(MANAGEMENT_OPERATIONS[screen] as readonly string[]).includes(operation)
            && !(scopeSetup && operation === 'search.select_scope')) throw new Error(`Operation ${operation} is not available on ${screen}.`);
        try {
            await this.open();
            const request: AdminUiRequest = { v: 1, type: 'admin.call', requestId: `management-${++this.serial}`, epoch: this.epoch,
                operation, payload: { body: input } };
            const raw = await this.admin.request(request, () => this.context()) as AdminUiObservation;
            if ('transport' in raw.reply) return this.observation(screen, operation, input, raw.reply, raw.reply.httpStatus, false,
                raw.reply.message);
            let output: unknown = raw.reply.body;
            try { output = JSON.parse(raw.reply.body); } catch { /* Preserve the exact non-JSON body below. */ }
            const envelope = record(output);
            const ok = raw.reply.httpStatus >= 200 && raw.reply.httpStatus < 300 && envelope?.ok !== false;
            const errorBody = record(envelope?.error);
            const error = ok ? undefined : typeof errorBody?.code === 'string' ? errorBody.code : `Native management returned HTTP ${raw.reply.httpStatus}.`;
            return this.observation(screen, operation, input, output, raw.reply.httpStatus, ok, error);
        } catch (error) {
            return this.observation(screen, operation, input, null, null, false, error instanceof Error ? error.message : String(error));
        }
    }

    private async command(screen: ManagementScreen, operation: string, argv: readonly string[], owner?: { input?: string }): Promise<NativeObservation> {
        const input = { argv: [...argv, '--output', 'json'], ...(owner?.input === undefined ? {} : { stdin: owner.input }) };
        try {
            const output = owner ? await this.deps.airkctl.oneShotJson(argv, owner) : await this.deps.airkctl.session.json(argv);
            return this.observation(screen, operation, input, output, null, true);
        } catch (error) {
            const commandError = error as { code?: string; result?: { stdout?: string; stderr?: string; error?: ErrorLine }; message?: string };
            const output = { code: commandError.code, stdout: commandError.result?.stdout, stderr: commandError.result?.stderr,
                error: commandError.result?.error };
            return this.observation(screen, operation, input, output, null, false, commandError.message ?? String(error), commandError.result?.error);
        }
    }

    focusedRegistration(target: import('./contracts').IndexFocus) {
        const owner=this.deps.host.windowScope, selection=owner.managementSelection(), summary=owner.searchScopeSummary();
        const choices=owner.searchScopeChoices();
        if (!this.deps.host.trusted() || !selection || !summary.active || summary.outOfDate || choices?.outOfDate ||
            (summary.scopeIdentity===target.identity ? selection.expected_catalog_revision!==target.revision : !owner.sameFolders?.(target.identity)) || choices?.revision!==selection.expected_catalog_revision || choices.namespace!==selection.namespace || !selection.index_ids.includes(target.index) || !selection.project_ids.includes(target.project)) return;
        const index=choices.indexes.find(row=>row.id===target.index), binding=record(index?.backing)?.binding;
        if (typeof binding==='string' && /^[0-9a-f]{64}$/.test(binding)) return {binding,name:String(index?.name ?? target.index),selection};
    }

    async readFocused(screen: 'indexes'|'jobs', target: import('./contracts').IndexFocus): Promise<NativeObservation[]> {
        const registration=this.focusedRegistration(target);
        if (!registration) throw Error('The selected index is no longer in this window scope.');
        if (screen==='jobs') return [await this.call(screen,'logs.project_recent',{scoped_logs:{request:{project:registration.binding,limit:32}}})];
        const owner=this.deps.host.windowScope;
        const session=new AirkctlToolSession(this.deps.airkctl.session,{window:true,requireWindowScope:registration.selection},{
            windowReadScope:()=>owner.retryScope(),windowReadFailed:code=>owner.refused(code)});
        const request={name:'airk_status',arguments:{index_ids:[target.index],project_ids:[target.project],
            member_availability:'report',response_mode:'full',max_bytes:32768}};
        try {
            const status = session.request('tools/call',request,30000).then(
                response => this.observation(screen,request.name,request,response,null,record(response)?.isError!==true),
                error => this.observation(screen,request.name,request,error instanceof ToolCallError ? error.result : null,null,false,
                    error instanceof Error?error.message:String(error)),
            );
            const [observed, progress] = await Promise.all([
                status,
                this.adminCall(screen, 'indexes.progress', { progress: { project: registration.binding } }),
            ]);
            if (!this.focusedRegistration(target)) throw Error('The selected index changed during the status read.');
            return [observed, progress];
        } catch(error) {
            if (!this.focusedRegistration(target)) throw Error('The selected index changed during the status read.');
            return [this.observation(screen,request.name,request,error instanceof ToolCallError ? error.result : null,null,false,
                error instanceof Error?error.message:String(error))];
        } finally { session.close(); }
    }

    async runActivity(session: string, cursor?: string, index?: string, summary = false): Promise<NativeObservation> {
        const request = { name: 'trail_query', arguments: { session, capture: 'outline',
            ...(index ? { recording_index: index } : {}), ...(cursor ? { cursor } : {}), ...(summary ? { limit: 1 } : {}) } };
        const screen = 'records';
        const scope = this.deps.host.windowScope;
        const selection = scope.identity();
        const current = () => !!selection && scope.identity() === selection && this.deps.host.trusted() && this.context().nativeEnabled;
        const input = { request, selection: scope.retryScope() ?? null };
        const transport = new AirkctlToolSession(this.deps.airkctl.session, { window: true }, {
            windowReadScope: () => scope.retryScope(),
            windowReadFailed: code => scope.refused(code),
        });
        try {
            if (!current() || index && !scope.managementSelection()?.index_ids.includes(index))
                throw Error('Choose folders for this window before reading run activity.');
            const response = await transport.request('tools/call', request, 90_000);
            if (!current()) throw Error('The Workbench scope changed while reading run activity.');
            const result = record(record(record(response)?.structuredContent)?.result);
            const code = typeof result?.reason === 'string' ? result.reason : undefined;
            const ok = record(response)?.isError === false && !code;
            return this.observation(screen, request.name, input, response, null, ok, code);
        } catch (error) {
            const result = error instanceof ToolCallError && current() ? error.result : undefined;
            return this.observation(screen, request.name, input, result ?? null, null, false,
                error instanceof Error ? error.message : String(error), result?.error);
        } finally {
            transport.close();
        }
    }

    async listRecordSessions(message: Extract<AgentManagementMessage, { type: 'agent-sessions' }>): Promise<NativeObservation> {
        const scope = this.deps.host.windowScope;
        const active = scope.identity();
        if (!active || !scope.managementSelection()?.index_ids.includes(message.index) || message.session || message.review)
            return this.observation('records', 'agents.sessions', { index: message.index }, null, null, false, 'scope_required');
        const input = { index: message.index, after: message.after, selection: scope.retryScope() };
        try {
            const observed = await this.agents.agent(message);
            if (scope.identity() !== active)
                return this.observation('records', 'agents.sessions', input, null, null, false, 'scoped_read_unavailable');
            return { ...observed, screen: 'records', input: { ...input, original: observed.input } };
        } catch (error) {
            return this.observation('records', 'agents.sessions', input, null, null, false,
                error instanceof Error ? error.message : String(error));
        }
    }

    async reviewRecordSession(message: Extract<AgentManagementMessage, { type: 'agent-sessions' }>,
        activity: readonly NativeObservation[]): Promise<NativeObservation> {
        const scope = this.deps.host.windowScope;
        const active = scope.identity();
        const input = { index: message.index, session: message.session, selection: scope.retryScope() };
        const operation = message.review ? 'agents.sessions.apply' : 'agents.sessions.preview';
        if (!active || !scope.managementSelection()?.index_ids.includes(message.index) || !message.session)
            return this.observation('agents', operation, input, null, null, false, 'scope_required');
        try {
            const target = message.review ? undefined : this.activityRemovalTarget(message.index, message.session, input.selection, activity);
            if (!message.review && !target)
                return this.observation('agents', operation, input, null, null, false, 'scope_required');
            const receipt = await this.agents.agent(message, () => scope.identity() === active, target);
            return { ...receipt, input: { ...input, original: receipt.input } };
        } catch (error) {
            return this.observation('agents', operation, input, null, null, false,
                error instanceof Error ? error.message : String(error));
        }
    }

    private activityRemovalTarget(index: string, session: string, selection: unknown, activity: readonly NativeObservation[]) {
        const folders = this.recordActivityFolders();
        const folder = folders.find(row => row.id === index);
        if (!folder || !selection) return;
        const scoped = activity.filter(row => row.ok && isDeepStrictEqual(record(row.input)?.selection, selection));
        const roster = new Set<string>();
        for (const row of scoped) {
            const input = record(row.input), result = record(row.output);
            if (row.operation !== 'agents.sessions' || input?.index !== index
                || result?.schema !== 'airk.workbench.trail-sessions/1' || result.index_id !== index || !Array.isArray(result.sessions)) continue;
            if (!input.after) roster.clear();
            for (const id of result.sessions) if (typeof id === 'string') roster.add(id);
        }
        const position = [...roster].indexOf(session);
        if (position === -1) return;
        const summary = scoped.reverse().find(row => {
            const args = record(record(record(row.input)?.request)?.arguments);
            return row.operation === 'trail_query' && args?.session === session && args.recording_index === index && !args.cursor;
        });
        const packet = record(record(summary?.output)?.structuredContent);
        const trail = record(packet?.result);
        const event = packet?.schema === 'airk.workbench.trail-query/1' && trail?.session_id === session && trail.index_id === index
            && Array.isArray(trail.events) ? record(record(trail.events[0])?.row) : undefined;
        const witness = record(event?.witness)?.client;
        const client = typeof witness === 'string' && Object.hasOwn(RECORDED_CLIENTS, witness) ? RECORDED_CLIENTS[witness] : undefined;
        const at = typeof event?.observed_at_ms === 'number' ? new Date(event.observed_at_ms) : undefined;
        const date = at && Number.isFinite(at.getTime()) ? at.toLocaleString() : undefined;
        return {
            folderLabel: recordingFolderLabel(folder, folders),
            sessionLabel: [client ?? 'Saved session ' + (position + 1), date ?? (client ? 'Date unavailable' : undefined)].filter(Boolean).join(' · '),
        };
    }

    private folders(): string[] {
        return (vscode.workspace.workspaceFolders ?? []).filter(folder => folder.uri.scheme === 'file').map(folder => folder.uri.fsPath);
    }

    workspaceSnapshot(loaded: SearchScopeChoices | undefined = this.deps.host.windowScope.searchScopeChoices()): {
        choices: WorkspaceChoice[]; reviewed?: ReviewedWorkspace;
    } {
        if (!loaded) return { choices: [] };
        const selectedIndexes = new Set(loaded.selectedIndexIds), selectedProjects = new Set(loaded.selectedProjectIds);
        const indexes = loaded.indexes.map(item => {
            const id = String(item.id), root = record(item.backing)?.root;
            return { kind: 'index' as const, id, name: typeof item.name === 'string' ? item.name : 'Unnamed index',
                folder: typeof root === 'string' ? root : undefined, selected: selectedIndexes.has(id) };
        });
        const sets = loaded.projects.map(item => {
            const id = String(item.id);
            return { kind: 'set' as const, id, name: typeof item.name === 'string' ? item.name : 'Unnamed project',
                memberNames: loaded.indexSetsComplete ? indexes.filter(index => loaded.indexSets?.[index.id]?.includes(id)).map(index => index.folder ?? index.name) : undefined,
                selected: selectedProjects.has(id) };
        });
        const choices: WorkspaceChoice[] = [...indexes, ...sets];
        const reviewed = !loaded.outOfDate && loaded.namespace !== undefined && loaded.revision !== undefined
            ? { namespace: loaded.namespace, revision: loaded.revision } : undefined;
        return { choices, reviewed };
    }

    recordActivityFolders(): WorkspaceChoice[] {
        const selected = this.deps.host.windowScope.managementSelection()?.index_ids ?? [];
        return this.workspaceSnapshot().choices.filter(choice => choice.kind === 'index' && selected.includes(choice.id));
    }

    onWorkspaceChange(listener: () => void): vscode.Disposable {
        return this.deps.host.windowScope.onDidChange(listener);
    }

    private async workspace(): Promise<{ observation: NativeObservation; choices: WorkspaceChoice[]; reviewed?: ReviewedWorkspace }> {
        try {
            const owner = this.deps.host.windowScope;
            const loaded = await owner.readSearchScope();
            await owner.readIndexSets();
            const scope = owner.searchScopeChoices() ?? loaded;
            return { ...this.workspaceSnapshot(scope),
                observation: this.observation('workspace', 'window.scope', { folders: this.folders() }, scope, null, true) };
        } catch (error) {
            return { observation: this.observation('workspace', 'window.scope', { folders: this.folders() }, null, null, false,
                error instanceof Error ? error.message : String(error)), choices: [] };
        }
    }

    async read(screen: ManagementScreen): Promise<ManagementRead> {
        const folders = this.folders();
        const calls: Array<() => Promise<NativeObservation>> = [];
        if (screen === 'overview') calls.push(() => this.adminCall(screen, 'service.health', 'health'));
        if (screen === 'indexes') return {
            observations: await readCatalogOverview((operation, body) => this.adminCall(screen, operation, body)),
            workspaceFolders: folders, workspaceChoices: [],
        };
        if (screen === 'jobs') calls.push(
            () => this.adminCall(screen, 'events.page', { events: { project: null, cursor: null, limit: 32 } }),
            () => this.adminCall(screen, 'requests.list', { client_request_list: {} }),
            () => this.adminCall(screen, 'catalog.page', { catalog_page: { request: { kind: 'indexes', index_id: null, project_id: null,
                after: null, expected_catalog_revision: null, limit: 32, max_bytes: 48 * 1024 } } }));
        if (screen === 'service') calls.push(() => this.command(screen, 'service.status', ['service', 'status'], {}));
        if (screen === 'service' && this.readiness().service === 'ready') calls.push(
            () => this.adminCall(screen, 'service.health', 'health'),
            () => this.adminCall(screen, 'service.resources', 'resources'),
            () => this.adminCall(screen, 'storage.inventory', { storage_inventory: {} }),
            () => this.adminCall(screen, 'service.login_startup_status', { login_startup: { action: 'status' } }));
        if (screen === 'agents') calls.push(
            () => this.adminCall(screen, 'agents.endpoint', { agent_endpoint: {} }),
            () => this.adminCall(screen, 'agents.settings', { agent_settings: { section: '' } }));
        if (screen === 'agents' && folders.length) calls.push(() => this.agents.list(folders));
        if (screen === 'records') calls.push(
            () => this.command(screen, 'workbench.records.settings', ['settings', 'show']),
            () => this.command(screen, 'workbench.records.settings.disclosure', ['records', 'settings', 'disclosure'], {}),
        );
        if (screen === 'scoring') calls.push(() => this.scoringStatus());
        if (screen === 'workspace') {
            const [scope, defaults] = await Promise.all([this.workspace(), this.command(screen, 'scope.defaults', ['scope', 'defaults'])]);
            return { observations: [scope.observation, defaults], workspaceChoices: scope.choices, workspaceRevision: scope.reviewed, workspaceFolders: folders };
        }
        const scope = this.deps.host.windowScope;
        if (screen === 'agents' || screen === 'records') {
            const [observations] = await Promise.all([Promise.all(calls.map(call => call())), scope.loadChoices()]);
            const choices = screen === 'records' ? this.recordActivityFolders()
                : this.workspaceSnapshot().choices.filter(choice => choice.kind === 'index');
            return { observations, workspaceChoices: choices, workspaceFolders: folders };
        }
        return { observations: await Promise.all(calls.map(call => call())), workspaceChoices: [], workspaceFolders: folders };
    }

    async call(screen: ManagementScreen, operation: Operation, body: unknown): Promise<NativeObservation> {
        if (screen === 'agents' && operation === 'agents.settings_apply') {
            return this.agents.applySettings(body);
        }
        if (operation === 'logs.project_recent') {
            const owner = this.deps.host.windowScope;
            const selected = owner.managementSelection();
            if (!selected) return this.observation(screen, operation, body, null, null, false, 'Choose a workspace scope first.');
            const original = JSON.stringify(selected);
            let changed = false;
            const current = () => !changed && JSON.stringify(owner.managementSelection()) === original;
            const watcher = owner.onDidChange(() => { changed = !current(); });
            const refused = () => this.observation(screen, operation, body, null, null, false,
                'The workspace scope changed before the log result was delivered.');
            try {
                const grant = await this.adminCall(screen, 'search.select_scope', { admin_scope_grant: { selection: selected } }, true);
                if (!current()) return refused();
                if (!grant.ok) return grant;
                const result = await this.adminCall(screen, operation, body);
                return current() ? result : refused();
            } finally {
                watcher.dispose();
            }
        }
        return this.adminCall(screen, operation, body);
    }

    indexStatus(indexId: string): Promise<NativeObservation> {
        return this.command('indexes', 'indexes.status', ['index', 'status', '--index', indexId], {});
    }

    async watchStatus(project: string): Promise<NativeObservation> {
        const input = { watch: { project } };
        try {
            const state = this.readiness();
            if (!state.trusted || !state.nativeEnabled || state.service !== 'ready') throw Error('A trusted, ready native session is required.');
            const output = await this.deps.airkctl.session.control(input);
            const ok = output.status === 'watch';
            return this.observation('indexes', 'indexes.watch_state', input, output, null, ok,
                ok ? undefined : String(output.code ?? output.status));
        } catch (error) {
            return this.observation('indexes', 'indexes.watch_state', input, null, null, false, error instanceof Error ? error.message : String(error));
        }
    }

    scoringStatus(): Promise<NativeObservation> {
        return this.command('scoring', 'workbench.scoring_status', ['scoring', 'status'], {});
    }

    changeScoring(message: ScoringChange): Promise<NativeObservation> {
        const input = JSON.stringify({
            expected_revision: message.expectedRevision,
            changes: [{ key: SCORING_KEYS[message.setting], value: message.enabled }],
        });
        return this.command('scoring', 'agents.settings_apply', ['settings', 'apply'], { input });
    }

    async applyWorkspace(indexIds: readonly string[], projectIds: readonly string[], reviewed: ReviewedWorkspace): Promise<NativeObservation> {
        const selection = { index_ids: [...indexIds], project_ids: [...projectIds] };
        const input = { ...selection, namespace: reviewed.namespace, expected_catalog_revision: reviewed.revision };
        try {
            const grant = await this.deps.host.windowScope.applyManagementSelection(selection, reviewed);
            const binding = this.deps.host.windowScope.retryScope();
            return this.observation('workspace', 'window.scope.apply', input, { grant, binding }, null, true);
        } catch (error) {
            const response = error instanceof WindowScopeError ? error.nativeResponse ?? { code: error.code } : null;
            return this.observation('workspace', 'window.scope.apply', input, response, null, false,
                error instanceof Error ? error.message : String(error));
        }
    }

    agent(message: AgentManagementMessage, active?: () => boolean): Promise<NativeObservation> {
        return this.agents.agent(message, active);
    }

    listAgentConnections(): Promise<NativeObservation> { return this.agents.list(this.folders()); }

    applyRecordSettings(recordClass: string, expectedRevision: string, capture?: string, retention?: string): Promise<NativeObservation> {
        const cliClass = CLI_CLASSES[recordClass];
        if (!cliClass) return Promise.reject(new Error('Unknown record class.'));
        return this.command('records', 'workbench.records.settings.set', ['records', 'settings', 'set', cliClass,
            '--expected-revision', expectedRevision, ...(capture ? ['--capture', capture] : []), ...(retention ? ['--retention', retention] : [])], {});
    }

    recordDisclosure(enabled: boolean): Promise<NativeObservation> {
        return this.command('records', 'workbench.records.settings.disclosure.apply', ['records', 'settings', 'disclosure', '--full-text', String(enabled)], {});
    }

    dispose(): void { void this.admin.close().catch(error => console.error('AIRK management close failed', error)); }
}
