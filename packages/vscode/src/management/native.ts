// SPDX-License-Identifier: Apache-2.0
import * as vscode from 'vscode';
import type { Airkctl } from '../airkctl';
import type { AirkctlExplorerHost } from '../airkctl/features/explorerHost';
import { agentEntries, connectAgent, listAgents, removeAgentEntries, repairAgents } from '../airkctl/agents/index';
import { AirkctlToolSession } from '../airkctl/tools';
import { AdminUiHost } from '../adminUiHost';
import { WindowScopeError, type SearchScopeChoices } from '../airkctl/features/windowScope';
import type { AdminUiObservation, AdminUiRequest, Operation } from '../adminUiContract';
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
const CLI_CLASSES: Record<string, string> = {
    activity: 'activity', conversation: 'conversation', brief: 'brief', decision: 'decision', selectedEvidence: 'selected-evidence',
    changeReport: 'change-report', reviewNote: 'review-note',
};

/** IDE-native owner of one native Admin lifetime and exact read/action receipts. */
export class ManagementNative implements vscode.Disposable {
    private readonly admin: AdminUiHost;
    private readonly epoch = 1;
    private serial = 0;
    constructor(private readonly deps: ManagementNativeDependencies) { this.admin = new AdminUiHost(deps.airkctl.session); }

    readiness(): ManagementReadiness {
        return {
            trusted: vscode.workspace.isTrusted,
            nativeEnabled: vscode.workspace.getConfiguration('airk').inspect<boolean>('runtime.nativeExecution')?.globalValue !== false,
            service: this.deps.airkctl.state.kind,
        };
    }

    private context(): { epoch: number; ready: boolean; trusted: boolean; nativeEnabled: boolean; management: true } {
        const ready = this.readiness();
        return { epoch: this.epoch, ready: ready.service === 'ready', trusted: ready.trusted, nativeEnabled: ready.nativeEnabled, management: true };
    }

    private observation(screen: ManagementScreen, operation: string, input: unknown, output: unknown, status: number | null, ok: boolean, error?: string, nativeError?: ErrorLine): NativeObservation {
        const id = `${screen}-${++this.serial}`;
        return { id, screen, operation, input, output, httpStatus: status, ok,
            ...(ok ? { retryable: false } : retryObservation(nativeError ?? record(output)?.error)), capturedAt: new Date().toISOString(),
            signals: resultSignals(output), ...(error ? { error } : {}), ...(nativeError ? { nativeError } : {}) };
    }

    private async open(): Promise<void> {
        const request: AdminUiRequest = { v: 1, type: 'admin.session', requestId: `management-${++this.serial}`, epoch: this.epoch };
        await this.admin.request(request, () => this.context());
    }

    private async adminCall(screen: ManagementScreen, operation: Operation, input: unknown): Promise<NativeObservation> {
        if (!(MANAGEMENT_OPERATIONS[screen] as readonly string[]).includes(operation)) throw new Error(`Operation ${operation} is not available on ${screen}.`);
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

    private folders(): string[] {
        return (vscode.workspace.workspaceFolders ?? []).filter(folder => folder.uri.scheme === 'file').map(folder => folder.uri.fsPath);
    }

    workspaceSnapshot(loaded: SearchScopeChoices | undefined = this.deps.host.windowScope.searchScopeChoices()): {
        choices: WorkspaceChoice[]; reviewed?: ReviewedWorkspace;
    } {
        if (!loaded) return { choices: [] };
        const selectedIndexes = new Set(loaded.selectedIndexIds), selectedProjects = new Set(loaded.selectedProjectIds);
        const choices: WorkspaceChoice[] = [
            ...loaded.indexes.map(item => ({ kind: 'index' as const, id: String(item.id), name: String(item.name ?? item.id), selected: selectedIndexes.has(String(item.id)) })),
            ...loaded.projects.map(item => ({ kind: 'set' as const, id: String(item.id), name: String(item.name ?? item.id), selected: selectedProjects.has(String(item.id)) })),
        ];
        const reviewed = loaded.namespace !== undefined && loaded.revision !== undefined
            ? { namespace: loaded.namespace, revision: loaded.revision } : undefined;
        return { choices, reviewed };
    }

    onWorkspaceChange(listener: () => void): vscode.Disposable {
        return this.deps.host.windowScope.onDidChange(listener);
    }

    private async workspace(): Promise<{ observation: NativeObservation; choices: WorkspaceChoice[]; reviewed?: ReviewedWorkspace }> {
        try {
            const loaded = await this.deps.host.windowScope.readSearchScope();
            return { ...this.workspaceSnapshot(loaded),
                observation: this.observation('workspace', 'window.scope', { folders: this.folders() }, loaded, null, true) };
        } catch (error) {
            return { observation: this.observation('workspace', 'window.scope', { folders: this.folders() }, null, null, false,
                error instanceof Error ? error.message : String(error)), choices: [] };
        }
    }

    async read(screen: ManagementScreen): Promise<ManagementRead> {
        const folders = this.folders();
        const calls: Array<() => Promise<NativeObservation>> = [];
        if (screen === 'indexes') calls.push(
            () => this.adminCall(screen, 'service.health', 'health'),
            () => this.adminCall(screen, 'indexes.list', { projects: { after: null, revision: null, limit: 32 } }),
            () => this.adminCall(screen, 'catalog.page', { catalog_page: { request: { kind: 'indexes', index_id: null, project_id: null,
                after: null, expected_catalog_revision: null, limit: 32, max_bytes: 48 * 1024 } } }));
        if (screen === 'jobs') calls.push(
            () => this.adminCall(screen, 'events.page', { events: { project: null, cursor: null, limit: 32 } }),
            () => this.adminCall(screen, 'requests.list', { client_request_list: {} }),
            () => this.adminCall(screen, 'logs.recent', { logs: { limit: 32 } }),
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
            () => this.command(screen, 'agents.list', ['agents', 'list', ...folders.flatMap(folder => ['--project', folder])]),
            () => this.adminCall(screen, 'agents.settings', { agent_settings: { section: '' } }));
        if (screen === 'records') calls.push(() => this.command(screen, 'workbench.records.settings', ['workbench', 'records', 'settings', 'show']));
        if (screen === 'scoring') calls.push(() => this.scoringStatus());
        if (screen === 'help') {
            const local = { title: 'AIRK Workbench Help', screens: ['Indexes and sources', 'Jobs and logs', 'Service and recovery',
                'Workspace switching', 'Agent connect and repair', 'Record settings', 'Local scoring status'], note: 'This bundled screen guide is available before AIRK Service setup. Native tool and command topics remain available from the exact airk_help response when the service is ready.' };
            const observations = [this.observation(screen, 'management.help.offline', {}, local, null, true)];
            if (this.readiness().service === 'ready') observations.push(await this.help(''));
            return { observations, workspaceChoices: [], workspaceFolders: folders };
        }
        if (screen === 'workspace') {
            const [scope, defaults] = await Promise.all([this.workspace(), this.command(screen, 'scope.defaults', ['scope', 'defaults'])]);
            return { observations: [scope.observation, defaults], workspaceChoices: scope.choices, workspaceRevision: scope.reviewed, workspaceFolders: folders };
        }
        return { observations: await Promise.all(calls.map(call => call())), workspaceChoices: [], workspaceFolders: folders };
    }

    call(screen: ManagementScreen, operation: Operation, body: unknown): Promise<NativeObservation> { return this.adminCall(screen, operation, body); }

    scoringStatus(): Promise<NativeObservation> {
        return this.command('scoring', 'workbench.scoring_status', ['workbench', 'scoring', 'status'], {});
    }

    changeScoring(message: ScoringChange, directory?: string): Promise<NativeObservation> {
        if (message.type === 'scoring-setting') {
            const input = JSON.stringify({
                expected_revision: message.expectedRevision,
                changes: [{ key: SCORING_KEYS[message.setting], value: message.enabled }],
            });
            return this.command('scoring', 'agents.settings_apply', ['agents', 'settings-apply'], { input });
        }
        return this.command('scoring', 'workbench.scoring.' + message.action, ['workbench', 'scoring', message.action,
            '--expected-revision', message.expectedRevision, '--profile-sha256', message.profileSha256,
            ...(directory ? [directory] : [])], {});
    }

    async applyWorkspace(indexIds: readonly string[], projectIds: readonly string[], reviewed: ReviewedWorkspace): Promise<NativeObservation> {
        const selection = { index_ids: [...indexIds], project_ids: [...projectIds] };
        const input = { ...selection, namespace: reviewed.namespace, expected_catalog_revision: reviewed.revision };
        try {
            const grant = await this.deps.host.windowScope.applySearchScope(selection, reviewed);
            const binding = this.deps.host.windowScope.retryScope();
            return this.observation('workspace', 'window.scope.apply', input, { grant, binding }, null, true);
        } catch (error) {
            const response = error instanceof WindowScopeError ? error.nativeResponse ?? { code: error.code } : null;
            return this.observation('workspace', 'window.scope.apply', input, response, null, false,
                error instanceof Error ? error.message : String(error));
        }
    }

    async connectAgent(client: 'claude' | 'codex' | 'vscode', project: string): Promise<NativeObservation> {
        if (!this.folders().includes(project)) throw new Error('Choose an open workspace folder before connecting an agent.');
        try { return this.observation('agents', 'agents.connect', { client, project }, await connectAgent(this.deps.airkctl, client, project), null, true); }
        catch (error) { return this.observation('agents', 'agents.connect', { client, project }, null, null, false, error instanceof Error ? error.message : String(error)); }
    }

    async repairAgents(): Promise<NativeObservation> {
        try { return this.observation('agents', 'agents.repair', { projects: this.folders() }, await repairAgents(this.deps.airkctl, this.folders()), null, true); }
        catch (error) { return this.observation('agents', 'agents.repair', { projects: this.folders() }, null, null, false, error instanceof Error ? error.message : String(error)); }
    }
    async disconnectAgents(): Promise<NativeObservation> {
        const folders = this.folders();
        const input = { projects: folders };
        try {
            const report = await listAgents(this.deps.airkctl, folders, false), entries = agentEntries(report);
            if (!entries.length) return this.observation('agents', 'agents.remove', input, { report, selected: [], no_entries: true }, null, true);
            const items = entries.map((entry, index) => ({ label: `${entry.agent} · ${entry.serverKey}`, description: entry.file,
                detail: `${entry.scope} · ${entry.transport} · ${entry.status ?? 'status unavailable'}`, index }));
            const selected = await vscode.window.showQuickPick(items, { title: 'Disconnect AIRK agent entries', placeHolder: 'Select exact entries to remove; nothing is removed until confirmation.', canPickMany: true });
            if (!selected?.length) return this.observation('agents', 'agents.remove', input, { report, selected: [], cancelled: true }, null, true);
            const chosen = selected.map(item => entries[item.index]);
            const answer = await vscode.window.showWarningMessage(`Remove ${chosen.length} selected AIRK agent entr${chosen.length === 1 ? 'y' : 'ies'}? The original native list and edit receipt will be retained.`, { modal: true }, 'Remove exact entries');
            if (answer !== 'Remove exact entries') return this.observation('agents', 'agents.remove', { ...input, selected: chosen }, { report, cancelled: true }, null, true);
            const action = await removeAgentEntries(this.deps.airkctl, folders, chosen);
            return this.observation('agents', 'agents.remove', { ...input, selected: chosen }, { report, action }, null, true);
        } catch (error) {
            return this.observation('agents', 'agents.remove', input, null, null, false, error instanceof Error ? error.message : String(error));
        }
    }


    applyRecordSettings(recordClass: string, expectedRevision: string, capture?: string, retention?: string): Promise<NativeObservation> {
        const cliClass = CLI_CLASSES[recordClass];
        if (!cliClass) return Promise.reject(new Error('Unknown record class.'));
        return this.command('records', 'workbench.records.settings.set', ['workbench', 'records', 'settings', 'set', cliClass,
            '--expected-revision', expectedRevision, ...(capture ? ['--capture', capture] : []), ...(retention ? ['--retention', retention] : [])]);
    }

    async help(topic: string): Promise<NativeObservation> {
        const session = new AirkctlToolSession(this.deps.airkctl.session, {});
        try {
            const output = await session.request('tools/call', { name: 'airk_help', arguments: topic ? { topic } : {} }, 60_000);
            return this.observation('help', 'airk_help', { topic }, output, null, true);
        } catch (error) {
            return this.observation('help', 'airk_help', { topic }, null, null, false, error instanceof Error ? error.message : String(error));
        } finally { session.close(); }
    }

    recordDisclosure(enabled: boolean): Promise<NativeObservation> {
        return this.command('records', 'workbench.records.settings.disclosure', ['workbench', 'records', 'settings', 'disclosure', '--full-text', String(enabled)]);
    }

    dispose(): void { void this.admin.close().catch(error => console.error('AIRK management close failed', error)); }
}
