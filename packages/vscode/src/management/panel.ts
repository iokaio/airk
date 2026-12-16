// SPDX-License-Identifier: Apache-2.0
import * as vscode from 'vscode';
import { agentConnectionsNeedCheck, focusedIndexIsPaused } from '../managementStatus';
import { bindAppearance, currentAppearance } from '../appearance';
import { randomBytes } from 'node:crypto';
import { isDeepStrictEqual } from 'node:util';
import { errorOf, type Airkctl } from '../airkctl/index';
import { SERVICE_LIFECYCLE, type ServiceLifecycleAction } from '../serviceLifecycle';
import { readyServiceInstance } from '../airkctl/states';
import { ADMIN_UI_BODY_BYTES, parseAdminUiRequest, type AdminUiObservation, type AdminUiRequest } from '../adminUiContract';
import type { AirkctlExplorerHost } from '../airkctl/features/explorerHost';
import {
    MANAGEMENT_VIEW_ID, MAX_MANAGEMENT_COPY_BYTES, exportManagement, retainedUsageDocument,
    lifecycleReply, parseManagementMessage, reviewedScoringStatus, type ScoringChange, type ManagementExportFormat,
    type AgentConnectionWrite, type ManagementMessage, type IndexFocus, type ManagementScreen, type ManagementState, type NativeObservation,
} from './contracts';
import { agentManagementConfirmation, isAgentManagementMessage } from '../airkctl/agents/management';
import { ManagementNative } from './native';
import { chooseWorkbenchExport, nativeExportDocument } from '../workbench/export';
import type { CatalogExportRequest, ManagementOverviewChecks, ManagementSetupView } from './pageState';
import type { WorkbenchClientCapability } from '../generated/i2';
import { nativeScoringStatus } from '../scoringPresentation';
import type { SetupFacts } from '../setupReadiness';
import { manageWorkbenchRecipes, RecipeHandoffError } from '../workbenchRecipes';
import type { CopilotRegistration } from './contracts';
import type { AgentConnectionReviewScope } from './pageState';
import { managementHtml } from './webview';
import { saveReviewedFolderDefault } from '../airkctl/agents/index';
import type { WindowScope } from '../airkctl/features/windowScope';
import { indexIdPattern } from '../setupObservation';

export interface ManagementSetupSource {
    read(): ManagementSetupView<SetupFacts>;
    changed: vscode.Event<void>;
    refresh(explicit?: boolean): void;
    visible(visible: boolean): void;
}

function checkedAgents(observation: NativeObservation): NonNullable<ManagementOverviewChecks['agents']> {
    const report = observation.ok ? observation.output as {
        schema?: string; clients?: WorkbenchClientCapability[];
    } | undefined : undefined;
    if (report?.schema !== 'airk.workbench.clients/1' || !Array.isArray(report.clients)) return [];
    return report.clients.flatMap(client => {
        if (typeof client?.adapter_id !== 'string') return [];
        const label = typeof client.status_label === 'string' ? client.status_label : '';
        const state = client.executable === null ? 'not_installed'
            : label.startsWith('Not signed in.') ? 'not_signed_in'
                : typeof client.executable === 'string' && client.executable && client.available === true
                    && label && !label.startsWith('Sign-in unverified') ? 'ready' : 'unconfirmed';
        return [{ id: client.adapter_id, state }];
    });
}

type Surface = vscode.WebviewPanel;
export class ManagementController implements vscode.Disposable {
    private readonly native: ManagementNative;
    private readonly workspaceSubscription: vscode.Disposable;
    private readonly serviceSubscription: vscode.Disposable;
    private readonly setupSubscription?: vscode.Disposable;
    private indexSetupSequence = 0;
    private folderDefaultSequence = 0;
    private workspaceApplying = false;
    private agentDefaultReview?: {
        receipt: string; folder: string; install?: string;
        selection: NonNullable<ReturnType<WindowScope['managementSelection']>>;
    };
    private readonly surfaces = new Map<vscode.Webview, vscode.Disposable>();
    private readonly actionObservations = new Map<ManagementScreen, NativeObservation[]>();
    private editor?: vscode.WebviewPanel;
    private focused?: IndexFocus;
    private focusExpired=false;
    private disposed = false;
    private generation = 0;
    private lifecycleBusy = false;
    private serviceRefreshPending = false;
    private lifecycleStatus?: vscode.Disposable;
    private scoringChangeInProgress = false;
    private overviewScoring?: ManagementOverviewChecks['scoring'];
    private lastAgentCheck?: ManagementOverviewChecks['agents'];
    private agentCheckSequence = 0;
    private recipesInProgress = false;
    private diagnostics?: vscode.OutputChannel;
    private state: ManagementState = {
        screen: 'overview', ready: { trusted: vscode.workspace.isTrusted, nativeEnabled: false, service: 'not_observed' }, busy: false,
        observations: [], workspaceChoices: [], workspaceFolders: [],
    };
    constructor(private readonly context: vscode.ExtensionContext, private readonly host: AirkctlExplorerHost, private readonly airkctl: Airkctl,
        private readonly openFeedback: () => Promise<void>,
        private readonly copilot?: { registration(): Promise<CopilotRegistration>; manage(): Promise<void> },
        private readonly setup?: ManagementSetupSource) {
        this.native = new ManagementNative({ host, airkctl });
        this.state = { ...this.state, ready: this.native.readiness(), workspaceFolders: (vscode.workspace.workspaceFolders ?? [])
            .filter(folder => folder.uri.scheme === 'file').map(folder => folder.uri.fsPath) };
        this.setupSubscription = setup?.changed(() => {
            if (this.state.screen === 'overview') this.sendAll();
        });
        let service = airkctl.state.kind, instance = readyServiceInstance(airkctl.state);
        this.serviceSubscription = airkctl.onDidChangeState(next => {
            const currentInstance = readyServiceInstance(next);
            const changed = next.kind !== service || (currentInstance !== undefined && currentInstance !== instance);
            if (next.kind === 'stopped' || (currentInstance !== undefined && instance !== undefined && currentInstance !== instance)) {
                this.native.forgetAdminSession();
            }
            if (changed) this.state = { ...this.state, serviceAdmin: undefined };
            service = next.kind;
            if (currentInstance !== undefined || next.kind === 'stopped') instance = currentInstance;
            if (changed && this.surfaces.size) {
                if (this.lifecycleBusy) this.serviceRefreshPending = true;
                else void this.read();
            }
        });
        this.workspaceSubscription = this.native.onWorkspaceChange(() => {
            if (this.focused && !this.native.focusedRegistration(this.focused)) {
                this.generation++;this.focusExpired=true;
                this.state={...this.state,focusedIndex:'Unavailable',observations:[],busy:false,error:'The window scope changed. Select the index again in the Workbench.'};
                this.sendAll();
            } else if (this.state.screen === 'workspace' && this.reconcileWorkspace()) this.sendAll();
            else if (this.state.screen === 'records' || this.state.screen === 'agents') this.sendAll();
        });
    }

    async openFocused(screen:'indexes'|'jobs',target:IndexFocus): Promise<void> {
        if (!this.native.focusedRegistration(target)) throw Error('Select an index in the current Workbench scope.');
        await this.open(screen,target);
    }

    async openIndexSetup(folder: string): Promise<void> {
        await this.open('indexes', undefined, { folder, sequence: ++this.indexSetupSequence });
    }

    async openFolderDefault(folder: string): Promise<void> {
        await this.open('workspace', undefined, undefined, { folder, sequence: ++this.folderDefaultSequence });
    }

    private updateSetupVisibility(): void {
        this.setup?.visible(this.state.screen === 'overview' && this.editor?.visible === true);
    }

    async open(screen: ManagementScreen = 'overview', target?: IndexFocus, indexSetup?: ManagementState['indexSetup'],
        folderDefault?: ManagementState['folderDefault']): Promise<void> {
        if (this.disposed) throw new Error('AIRK Management is closed.');
        this.focused=target;this.focusExpired=false;
        this.state={...this.state,screen,indexSetup,folderDefault,focusedIndex:target?this.native.focusedRegistration(target)?.name:undefined,
            observations:[],workspaceChoices:[],workspaceFolders:[],workspaceRevision:undefined,busy:false,error:undefined};
        if (!this.editor) {
            const panel = vscode.window.createWebviewPanel(MANAGEMENT_VIEW_ID, 'AIRK Management', vscode.ViewColumn.Active, {
                enableScripts: true, enableCommandUris: false, retainContextWhenHidden: true, localResourceRoots: [],
            });
            panel.iconPath = vscode.Uri.joinPath(this.context.extensionUri, 'images', 'airk.svg');
            this.editor = panel;
            this.attach(panel);
            panel.onDidDispose(() => {
                if (this.editor !== panel) return;
                this.editor = undefined;
                this.updateSetupVisibility();
            }, undefined, this.context.subscriptions);
        } else this.editor.reveal(vscode.ViewColumn.Active, false);
        await this.select(screen);
    }

    private attach(surface: Surface): void {
        const webview = surface.webview;
        webview.options = { enableScripts: true, enableCommandUris: false };
        webview.html = managementHtml(this.nonce(), currentAppearance());
        const appearance = bindAppearance(webview);
        const refreshVisible = () => {
            if (surface.visible) appearance.refresh();
            this.updateSetupVisibility();
        };
        const visibility = surface.onDidChangeViewState(refreshVisible);
        const messages = webview.onDidReceiveMessage((input: unknown) => {
            if (appearance.receive(input)) return;
            if (input && typeof input === 'object' && 'type' in input && input.type === 'management.index-status') {
                void this.indexStatus(webview, input);
                return;
            }
            if (input && typeof input === 'object' && 'type' in input && input.type === 'management.catalog-export') {
                void this.exportRetainedCatalog(webview, input);
                return;
            }
            let limit: string | undefined;
            const admin = parseAdminUiRequest(input, () => { limit = 'This request exceeds the ' + ADMIN_UI_BODY_BYTES / 1024 + ' KiB request limit.'; });
            if (admin) { void this.sharedAdmin(webview, admin); return; }
            const message = parseManagementMessage(input, guidance => { limit = guidance; });
            if (!message) {
                this.reportDiagnostic('Management request', limit ? 'Size limit exceeded' : 'Invalid request');
                void this.recoverEditor((limit ?? 'AIRK couldn’t use that Management request.')
                    + ' Reopen Management and try the action again.', 'Reopen Management', this.state.screen, this.focused);
                return;
            }
            void this.receive(message);
        });
        const disposed = surface.onDidDispose(() => {
            this.surfaces.get(webview)?.dispose();
            this.surfaces.delete(webview);
        });
        this.surfaces.set(webview, vscode.Disposable.from(appearance, visibility, messages, disposed));
        this.send(webview);
    }

    private async indexStatus(webview: vscode.Webview, input: object): Promise<void> {
        const value = input as { requestId?: unknown; indexId?: unknown };
        if (typeof value.requestId !== 'string' || !/^management-ui-[0-9]{1,16}$/.test(value.requestId)
            || typeof value.indexId !== 'string' || !/^idx_[0-9a-f]{32}$/.test(value.indexId)
            || Object.keys(value).length !== 3 || this.state.screen !== 'indexes' || this.focused) return;
        const generation = this.generation;
        const ready = this.native.readiness();
        if (!ready.trusted || !ready.nativeEnabled || ready.service !== 'ready') return;
        const result = await this.native.indexStatus(value.indexId);
        if (!this.disposed && this.surfaces.has(webview)) {
            if (generation === this.generation) this.recordObservation(result);
            await webview.postMessage({ type: 'management.admin-result',
                requestId: value.requestId, ...(generation === this.generation ? { result } : {}) });
            if (generation === this.generation) this.send(webview);
        }
    }

    private async sharedAdmin(webview: vscode.Webview, request: AdminUiRequest): Promise<void> {
        const screen = this.state.screen, generation = this.generation;
        const current = () => !this.disposed && !this.focused && this.surfaces.has(webview)
            && (request.type !== 'admin.call' || screen === this.state.screen && generation === this.generation);
        if (!current()) return;
        try {
            const result = await this.native.requestSharedAdmin(screen, request, current);
            const observed = request.type === 'admin.call' && result && typeof result === 'object' && 'reply' in result
                ? this.native.observeSharedAdmin(screen, request, result as AdminUiObservation) : undefined;
            if (observed) this.recordObservation(observed);
            if (this.surfaces.has(webview)) {
                if (observed) this.send(webview);
                await webview.postMessage({ type: 'management.admin-result', requestId: request.requestId, result });
            }
            if (current() && observed?.ok && (observed.operation === 'catalog.index_setup_apply'
                || observed.operation === 'catalog.index_setup_receipt')) {
                const result = (observed.output as { result?: { index_id?: unknown;
                    receipt?: { index_id?: unknown; stage?: unknown } } } | null)?.result;
                const index = result?.index_id ?? result?.receipt?.index_id;
                if (result?.receipt?.stage === 'ready' && typeof index === 'string' && indexIdPattern.test(index))
                    this.setup?.refresh(true);
            }
            if (observed && (observed.operation === 'service.stop' || observed.operation === 'service.restart')) {
                const action = observed.operation === 'service.stop' ? 'stop' : 'restart';
                const instance = readyServiceInstance(this.airkctl.state);
                if (instance && lifecycleReply(observed, action, instance).kind === 'accepted') this.followLifecycleStatus(instance);
            }
        } catch (failure) {
            const observed = request.type === 'admin.call' ? this.native.sharedAdminRefusal(screen, request, failure) : undefined;
            if (observed) this.recordObservation(observed);
            if (current() && screen === 'service' && observed?.error === 'admin_ui_context_changed') {
                this.serviceReconnectRequired(observed.error);
            }
            if (this.surfaces.has(webview)) {
                if (observed) this.send(webview);
                await webview.postMessage({ type: 'management.admin-result', requestId: request.requestId,
                    result: observed && { refusal: observed.error } });
            }
        }
    }

    private nonce(): string { return randomBytes(24).toString('base64url'); }

    private async receive(message: ManagementMessage): Promise<void> {
        if (message.type === 'ready') { this.sendAll(); return; }
        if (message.type === 'open-guides') { await vscode.commands.executeCommand('airk.management2.help'); return; }
        if (message.type === 'agent-connect' || message.type === 'agent-repair' || message.type === 'agent-disconnect') {
            await this.changeAgentConnections(message);
            return;
        }
        if (this.focused) {
            const target=this.focused, registration=this.native.focusedRegistration(target);
            if (message.type==='focus.return') { await vscode.commands.executeCommand('airk.workbench2.open'); return; }
            if (this.focusExpired || !registration) return;
            if (message.type==='screen' && (message.screen==='indexes'||message.screen==='jobs')) await this.select(message.screen);
            if (message.type==='refresh') await this.read();
            if ((message.type==='focus.resume'||message.type==='focus.reindex') && this.state.screen==='indexes' && !this.state.busy) {
                if (message.type === 'focus.resume' && !focusedIndexIsPaused(this.state.observations)) return;
                const operation=message.type==='focus.resume'?'indexes.pause':'jobs.enqueue';
                const input=message.type==='focus.resume'?{pause:{project:registration.binding,paused:false}}:{enqueue:{project:registration.binding,kind:'index'}};
                const generation=++this.generation;
                this.state={...this.state,busy:true};this.sendAll();
                try {
                    const observation=await this.native.call('indexes',operation,input);
                    if(!this.disposed && generation===this.generation && this.focused===target && this.native.focusedRegistration(target))
                        this.state={...this.state,observations:[...this.state.observations,observation]};
                } finally {if(!this.disposed && generation===this.generation){this.state={...this.state,busy:false};this.sendAll();}}
            }
            return;
        }
        if (message.type === 'open-folder') {
            if (this.state.screen !== 'agents' && this.state.screen !== 'workspace') return;
            const folders = await vscode.window.showOpenDialog({ canSelectFiles: false, canSelectFolders: true,
                canSelectMany: false, openLabel: 'Open folder' });
            const folder = folders?.[0];
            if (folder?.scheme === 'file' && !this.disposed)
                await vscode.commands.executeCommand('vscode.openFolder', folder, { forceNewWindow: true });
            return;
        }
        if (message.type === 'open-workbench') {
            await vscode.commands.executeCommand('airk.workbench2.open', ...(message.projectId ? [message.projectId] : []));
            return;
        }
        if (message.type === 'screen') {
            this.state = { ...this.state, indexSetup: undefined, folderDefault: undefined };
            await this.select(message.screen);
            return;
        }
        if (message.type === 'refresh') {
            if (this.state.screen === 'overview' && this.setup) {
                const generation = this.generation;
                await vscode.commands.executeCommand('airk.checkAgain');
                if (this.disposed || this.generation !== generation) return;
            }
            await this.read();
            return;
        }
        if (message.type === 'copy') { await this.copy(message.selected, message.format); return; }
        if (message.type === 'save') { await this.save(message.selected, message.format); return; }
        if (message.type === 'usage-document') {
            const current = () => !this.disposed && this.state.screen === 'jobs' && this.state.observations.find(item => item.id === message.id);
            const observation = current();
            const report = retainedUsageDocument(observation || undefined);
            if (!report) return;
            if (message.delivery === 'copy') {
                if (Buffer.byteLength(report.text, 'utf8') > MAX_MANAGEMENT_COPY_BYTES)
                    await vscode.window.showWarningMessage('The report exceeds 1 MiB. Save the usage report to a file.');
                else await vscode.env.clipboard.writeText(report.text);
            } else {
                const target = await vscode.window.showSaveDialog({ title: 'Save usage report', filters: { 'Usage report': [report.extension] } });
                if (target && current() === observation) await vscode.workspace.fs.writeFile(target, Buffer.from(report.text, 'utf8'));
            }
            return;
        }
        if (message.type === 'export-catalog') { await this.exportCatalog(message.selected); return; }
        if (message.type === 'setup-action') {
            if (this.state.screen === 'service') return;
            const ready = this.native.readiness();
            if (message.action === 'trust-workspace' && !ready.trusted) {
                await vscode.commands.executeCommand('workbench.trust.manage');
            } else if (message.action === 'enable-native-execution' && ready.trusted && !ready.nativeEnabled) {
                await vscode.commands.executeCommand('airk.enableNativeExecution');
            } else if (ready.trusted && ready.nativeEnabled) {
                if (message.action === 'install-service' && ['not_installed', 'unverified', 'incompatible'].includes(ready.service)) {
                    await vscode.commands.executeCommand('airk.downloadService');
                } else if (message.action === 'start-service' && ready.service === 'stopped') {
                    await this.startService();
                } else if (ready.service === 'ready') {
                    if (message.action === 'add-folder' && (this.state.screen === 'overview'
                        || this.state.screen === 'workspace' && !this.state.busy
                            && this.state.workspaceRevision && this.state.workspaceChoices.length === 0))
                        await vscode.commands.executeCommand('airk.setupAddFolder');
                    if (message.action === 'view-progress' && this.state.screen === 'overview')
                        await vscode.commands.executeCommand('airk.setupViewProgress');
                }
            }
            return;
        }
        if (message.type === 'service-command') {
            if (this.state.screen === 'service') await this.startService();
            return;
        }
        if (message.type === 'agent-default') { await this.saveAgentDefault(message.receipt); return; }
        if (message.type === 'copilot-status') {
            if (!this.state.copilotRegistrationPending) await this.readCopilotRegistration();
            return;
        }
        if (message.type === 'copilot-manage') {
            if (!this.copilot || this.state.screen !== 'agents' || this.state.copilotRegistrationPending) return;
            const observed = this.state.copilotRegistration?.state;
            if (observed === undefined || ['untrusted', 'registration_disabled', 'service_not_ready'].includes(observed)) return;
            const generation = this.generation;
            this.state = { ...this.state, copilotRegistrationPending: true };
            this.sendAll();
            try {
                await this.copilot.manage();
                if (this.generation === generation) await this.readCopilotRegistration();
            } finally {
                if (!this.disposed && this.generation === generation) {
                    this.state = { ...this.state, copilotRegistrationPending: false };
                    this.sendAll();
                }
            }
            return;
        }
        if (message.type === 'copilot-settings') {
            if (this.state.screen === 'agents' && this.state.copilotRegistration?.state === 'registration_disabled')
                await vscode.commands.executeCommand('workbench.action.openSettings', '@id:airk.mcp.registrationEnabled');
            return;
        }
        if (message.type === 'service-reconnect') { await this.reconnectService(); return; }
        if (message.type === 'feedback') { await this.openFeedback(); return; }
        if (message.type === 'recipes') { await this.recipes(); return; }
        if (message.type === 'catalog-watch-status' && this.state.screen === 'indexes') {
            await this.append(this.native.watchStatus(message.project)); return;
        }
        if (message.type === 'workspace') {
            const ready = this.native.readiness();
            if (this.state.screen !== 'workspace' || this.state.busy || this.workspaceApplying || !ready.trusted || !ready.nativeEnabled || ready.service !== 'ready') return;
            this.workspaceApplying = true;
            try {
                const observation = await this.native.applyWorkspace(message.indexIds, message.projectIds, message.reviewed);
                if (this.disposed) return;
                if (this.state.screen === 'workspace' && observation.ok) this.reconcileWorkspace();
                this.recordObservation(observation);
                this.sendAll();
            } finally { this.workspaceApplying = false; }
            return;
        }
        if (isAgentManagementMessage(message)) {
            if (message.type === 'agent-sessions' && (this.state.screen === 'records' || this.state.screen === 'agents')) {
                const screen = this.state.screen;
                await this.readRecordActivity(async () => {
                    if (message.session || message.review) {
                        return screen === 'agents' ? [await this.native.reviewRecordSession(message, this.state.observations)] : [];
                    }
                    const page = await this.native.listRecordSessions(message);
                    const value = page.output as { sessions?: unknown } | undefined;
                    const sessions = page.ok && Array.isArray(value?.sessions) ? value.sessions.slice(0, 8) : [];
                    const summaries = await Promise.all(sessions.flatMap(session => typeof session === 'string' && /^[0-9a-f]{32}$/.test(session)
                        ? [this.native.runActivity(session, undefined, message.index, true)] : []));
                    return [page, ...summaries].map(row => ({ ...row, screen }));
                });
                return;
            }
            if (this.state.screen !== 'agents') return;
            if (this.state.agentConnectionPending) return;
            const confirmation = agentManagementConfirmation(message);
            if (confirmation && await vscode.window.showWarningMessage(confirmation, { modal: true }, 'Run reviewed action') !== 'Run reviewed action') return;
            if (this.disposed || this.state.screen !== 'agents' || this.state.agentConnectionPending) return;
            if (message.type === 'agent-clients') {
                if (this.state.busy || this.state.agentCheckPending) return;
                const generation = this.generation;
                const check = ++this.agentCheckSequence;
                const current = () => !this.disposed && this.generation === generation && this.state.screen === 'agents';
                this.state = { ...this.state, agentCheckPending: true, error: undefined };
                this.sendAll();
                try {
                    const observation = await this.native.agent(message);
                    if (!this.disposed && check === this.agentCheckSequence) this.lastAgentCheck = checkedAgents(observation);
                    if (current()) this.recordObservation(observation);
                } catch (error) {
                    if (!this.disposed && check === this.agentCheckSequence) this.lastAgentCheck = [];
                    if (current()) this.state = { ...this.state, error: error instanceof Error ? error.message : String(error) };
                } finally {
                    if (current()) {
                        this.state = { ...this.state, agentCheckPending: false };
                        this.sendAll();
                    } else if (!this.disposed && check === this.agentCheckSequence && this.state.screen === 'overview') {
                        this.sendAll();
                    }
                }
            } else if (!this.state.busy) await this.append(this.native.agent(message));
            return;
        }
        if (message.type === 'run-activity') {
            if (this.state.screen === 'records' || this.state.screen === 'agents') {
                const screen = this.state.screen;
                await this.readRecordActivity(async () =>
                    [{ ...await this.native.runActivity(message.session, message.cursor, message.index), screen }]);
            }

            return;
        }
        if (message.type === 'record-settings' || message.type === 'record-disclosure') {
            const current = this.native.readiness();
            if (this.state.screen !== 'records' || this.state.busy || !current.trusted || !current.nativeEnabled || current.service !== 'ready') return;
            this.state = { ...this.state, busy: true };
            this.sendAll();
            await this.append(message.type === 'record-settings'
                ? this.native.applyRecordSettings(message.recordClass, message.expectedRevision, message.capture, message.retention)
                : this.native.recordDisclosure(message.enabled));
            if (!this.disposed && this.state.screen === 'records') await this.read();
            return;
        }
        if (message.type === 'scoring-setting') { await this.changeScoring(message); return; }
    }

    private agentFolders(): string[] {
        return (vscode.workspace.workspaceFolders ?? []).filter(row => row.uri.scheme === 'file').map(row => row.uri.fsPath);
    }

    private agentConnectionBlock(reviewed: AgentConnectionReviewScope): string | undefined {
        if (this.disposed) return 'The VS Code window is closing.';
        if (!isDeepStrictEqual(reviewed.folders, this.agentFolders())) return 'The open workspace folders changed.';
        if (reviewed.installation !== this.airkctl.installation?.pointer.install_id) return 'The AIRK installation changed.';
        const ready = this.native.readiness();
        if (!ready.trusted) return 'Trust this workspace before changing agent connections.';
        if (!ready.nativeEnabled) return 'Enable native execution before changing agent connections.';
        if (ready.service !== 'ready') return 'AIRK Service must be ready before changing connections.';
        if (this.state.agentCheckPending) return 'Wait for the check to finish.';
        if (this.state.agentDefaultOffer?.state === 'saving') return 'Wait for AIRK to save the folder default.';
        const observations = this.state.screen === 'agents' ? this.state.observations : this.actionObservations.get('agents') ?? [];
        if (this.state.agentConnectionNotice?.kind === 'unknown' || agentConnectionsNeedCheck(observations))
            return 'AIRK could not confirm the previous change. Check connections again first.';
    }

    private async changeAgentConnections(request: AgentConnectionWrite): Promise<void> {
        if (this.disposed || this.state.agentConnectionPending) return;
        const panel = this.editor;
        const client = request.type === 'agent-connect' ? request.client : undefined;
        const folder = request.type === 'agent-connect' ? request.project : undefined;
        const selection = folder ? this.host.windowScope.managementSelection() : undefined;
        const reviewed = request.reviewed;
        const currentScope = () => isDeepStrictEqual(reviewed.folders, this.agentFolders())
            && reviewed.installation === this.airkctl.installation?.pointer.install_id;
        let refusal: string | undefined;
        const current = () => {
            refusal = this.agentConnectionBlock(reviewed);
            return refusal === undefined;
        };
        let dispatched = false;
        const notifyIfClosed = (message: string, warning: boolean) => {
            if (!this.disposed && panel && this.editor !== panel) {
                const response = warning ? vscode.window.showWarningMessage(message, 'Open Agents')
                    : vscode.window.showInformationMessage(message, 'Open Agents');
                void response.then(action => {
                    if (action === 'Open Agents' && !this.disposed)
                        void this.open('agents').catch(error => this.reportDiagnostic('Open Agents', String(error)));
                }, () => undefined);
            }
        };
        const unchanged = (reason: string) => {
            if (this.disposed) return;
            const message = reason + ' Review the action again.';
            if (this.state.agentConnectionNotice?.kind !== 'unknown')
                this.state = { ...this.state, agentConnectionNotice: { client, kind: 'unchanged', message } };
            notifyIfClosed('No connections changed. ' + message, true);
        };
        this.state = { ...this.state, agentConnectionPending: true };
        this.sendAll();
        try {
            if (!current()) return unchanged(refusal!);
            const confirmation = agentManagementConfirmation(request);
            if (confirmation && await vscode.window.showWarningMessage(confirmation, { modal: true }, 'Run reviewed action') !== 'Run reviewed action') return;
            if (!current()) return unchanged(refusal!);
            if (client === 'vscode') {
                const registration = await this.copilot?.registration().catch((): CopilotRegistration => ({ state: 'endpoint_unavailable' }));
                if (!current()) return unchanged(refusal!);
                this.state = { ...this.state, copilotRegistration: registration };
                if (registration?.state !== 'ready') return unchanged('Make AIRK available to Copilot in this window first.');
            }
            this.agentDefaultReview = undefined;
            this.state = { ...this.state, agentDefaultOffer: undefined, agentConnectionNotice: undefined };
            dispatched = true;
            const outcome = await this.native.agent(request, current);
            if (this.disposed) return;
            this.recordObservation(outcome);
            if (outcome.operation === 'agents.list') return unchanged('The disconnection was canceled.');
            const unknown = agentConnectionsNeedCheck([outcome]);
            if (currentScope()) {
                if (outcome.ok && folder && selection && (selection.index_ids.length || selection.project_ids.length)) {
                    this.agentDefaultReview = { receipt: outcome.id, folder, install: reviewed.installation, selection };
                    this.state = { ...this.state, agentDefaultOffer: { receipt: outcome.id, state: 'available' } };
                }
                if (!unknown) await this.append(this.native.listAgentConnections());
            }
            notifyIfClosed(unknown ? 'AIRK could not confirm the change. Check connections again before trying again.'
                : outcome.ok ? 'The reviewed agent connection action finished. Open Agents for the result.'
                : 'The reviewed agent connection action needs attention. Open Agents for the result.', !outcome.ok || unknown);
        } catch {
            if (refusal || !dispatched) return unchanged(refusal ?? 'AIRK could not complete the review.');
            if (!this.disposed) {
                const message = 'Check connections again before trying again.';
                this.state = { ...this.state, agentConnectionNotice: { client, kind: 'unknown', message } };
                notifyIfClosed('AIRK could not confirm the change. ' + message, true);
            }
        } finally {
            if (!this.disposed) {
                this.state = { ...this.state, agentConnectionPending: false };
                this.sendAll();
            }
        }
    }

    private agentWritesAvailable(): boolean {
        const ready = this.native.readiness();
        return ready.trusted && ready.nativeEnabled && ready.service === 'ready'
            && !this.state.busy && !this.state.agentCheckPending && !this.state.agentConnectionPending && this.state.agentDefaultOffer?.state !== 'saving'
            && this.state.agentConnectionNotice?.kind !== 'unknown'
            && !agentConnectionsNeedCheck(this.state.observations);
    }

    private async saveAgentDefault(receipt: string): Promise<void> {
        const review = this.agentDefaultReview;
        // Only these IDs are saved. A change to another project gives the same choice a newer catalog revision.
        const chosen = ({ namespace, index_ids, project_ids }: Partial<NonNullable<ReturnType<WindowScope['managementSelection']>>> = {}) => ({ namespace, index_ids, project_ids });
        if (this.disposed || this.state.screen !== 'agents' || !review || review.receipt !== receipt
            || this.state.agentDefaultOffer?.state !== 'available') return;
        if (!this.agentWritesAvailable() || !this.agentFolders().includes(review.folder)
            || review.install !== this.airkctl.installation?.pointer.install_id
            || !isDeepStrictEqual(chosen(review.selection), chosen(this.host.windowScope.managementSelection()))) {
            this.state = { ...this.state, agentDefaultOffer: { receipt, state: 'changed' } };
            this.sendAll();
            return;
        }
        this.state = { ...this.state, agentDefaultOffer: { receipt, state: 'saving' } };
        this.sendAll();
        const saved = await saveReviewedFolderDefault(this.airkctl, review.folder, review.selection).catch(() => false);
        if (!this.disposed && this.agentDefaultReview === review) {
            this.state = { ...this.state, agentDefaultOffer: { receipt, state: saved ? 'saved' : 'unconfirmed' } };
            this.sendAll();
        }
    }

    private async recipes(): Promise<void> {
        const generation = this.generation;
        const current = () => !this.disposed && this.state.screen === 'records' && this.generation === generation;
        const active = () => {
            const ready = this.native.readiness();
            return current() && ready.trusted && ready.nativeEnabled && ready.service === 'ready';
        };
        if (!active() || this.recipesInProgress) return;
        this.recipesInProgress = true;
        try {
            await manageWorkbenchRecipes(this.airkctl, this.host, active);
        } catch (error) {
            if (current()) {
                const handoff = error instanceof RecipeHandoffError ? error : undefined;
                this.reportDiagnostic('Saved searches and workflow guides', errorOf(handoff?.cause ?? error));
                if (handoff?.destination === 'workspace') {
                    void this.recoverEditor(handoff.message, 'Open Projects', 'workspace');
                } else if (handoff?.destination === 'service') {
                    void this.recoverEditor(handoff.message, 'Open Service and recovery', 'service');
                } else {
                    void this.recoverEditor('AIRK couldn’t open saved searches and workflow guides. Return to Record settings and try again.',
                        'Open Record settings', 'records');
                }
            }
        } finally {
            this.recipesInProgress = false;
        }
    }

    private reportDiagnostic(action: string, value: string | { code: string; message: string }): void {
        this.diagnostics ??= vscode.window.createOutputChannel('AIRK Management');
        this.diagnostics.appendLine(action + ': ' + (typeof value === 'string' ? value : value.code + ' · ' + value.message));
    }

    private async recoverEditor(message: string, action: string, screen: ManagementScreen, target?: IndexFocus): Promise<void> {
        const generation = this.generation;
        if (await vscode.window.showErrorMessage(message, action) !== action || this.disposed || generation !== this.generation) return;
        try { await this.open(screen, target); }
        catch (error) {
            this.reportDiagnostic('Open Management', errorOf(error));
            void vscode.window.showErrorMessage('AIRK couldn’t reopen Management. Open AIRK Management from the Command Palette.');
        }
    }

    async readScoringStatus() {
        const state = this.native.readiness();
        if (!state.trusted || !state.nativeEnabled || state.service !== 'ready') return;
        return reviewedScoringStatus([await this.native.scoringStatus()]);
    }

    private async changeScoring(message: ScoringChange): Promise<void> {
        const generation = this.generation;
        const admitted = () => {
            const current = this.native.readiness();
            const status = reviewedScoringStatus(this.state.observations);
            return !this.disposed && generation === this.generation && this.state.screen === 'scoring'
                && current.trusted && current.nativeEnabled && current.service === 'ready'
                && status?.configuration_revision === message.expectedRevision;
        };
        if (this.scoringChangeInProgress || this.state.busy || !admitted()) {
            void vscode.window.showWarningMessage('Refresh local scoring status before making another change.');
            return;
        }
        this.scoringChangeInProgress = true;
        this.state = { ...this.state, scoringApplying: true, scoringChange: undefined };
        this.sendAll();
        try {
            const receipt = await this.native.changeScoring(message);
            const status = await this.native.scoringStatus();
            if (!this.disposed) {
                // A screen switch must never replay the mutation. Keep its
                // receipt alongside the fresh status if the scoring screen is still open.
                if (this.state.screen === 'scoring') {
                    this.state = { ...this.state, observations: [...this.state.observations, status],
                        scoringChange: { message, receipt } };
                }
            }
        } finally {
            this.scoringChangeInProgress = false;
            this.state = { ...this.state, scoringApplying: false };
            if (!this.disposed) this.sendAll();
        }
    }

    private finishLifecycle(): void {
        this.lifecycleBusy = false;
        if (this.serviceRefreshPending && !this.disposed && this.state.screen === 'service') void this.read();
    }

    private serviceReconnectRequired(detail?: string): void {
        this.state = { ...this.state, serviceAdmin: { kind: 'reconnect', detail: detail ?? 'The native Admin health read did not succeed.' } };
    }

    private async reconnectService(): Promise<void> {
        if (this.state.screen !== 'service' || this.state.serviceAdmin?.kind !== 'reconnect'
            || this.state.busy || this.lifecycleBusy) return;
        this.lifecycleBusy = true;
        this.state = { ...this.state, serviceAdmin: undefined, busy: true };
        this.sendAll();
        try {
            await this.airkctl.check();
            if (this.disposed || this.state.screen !== 'service') return;
            this.native.reconnectAdmin();
            await this.read();
        } catch (error) {
            if (this.disposed || this.state.screen !== 'service') return;
            this.state = { ...this.state, busy: false };
            this.serviceReconnectRequired(errorOf(error).message);
            this.sendAll();
        } finally {
            this.finishLifecycle();
        }
    }

    private lifecycleNotice(action: ServiceLifecycleAction, outcome: string, failed: boolean, diagnostic?: ReturnType<typeof errorOf>): void {
        this.state = { ...this.state, lifecycle: { phase: 'done', action, failed, outcome, diagnostic }, ready: this.native.readiness() };
        this.sendAll();
    }

    private followLifecycleStatus(instance: string): void {
        this.lifecycleStatus?.dispose();
        this.lifecycleStatus = undefined;
        if (this.disposed || this.airkctl.state.kind !== 'ready') return;
        // Match the verified CLI's existing 90-second exit observation window.
        const deadline = Date.now() + 90_000;
        const observe = (state: Airkctl['state']) => {
            if (state.kind === 'ready' && (readyServiceInstance(state) ?? instance) === instance && Date.now() < deadline) {
                this.airkctl.noteReadInterruption();
                return;
            }
            this.lifecycleStatus?.dispose();
            this.lifecycleStatus = undefined;
        };
        this.lifecycleStatus = this.airkctl.onDidChangeState(observe);
        observe(this.airkctl.state);
    }

    private async startService(): Promise<void> {
        if (this.lifecycleBusy) { this.sendAll(); return; }
        this.lifecycleBusy = true;
        this.state = { ...this.state, lifecycle: { phase: 'pending', action: 'start' } };
        this.sendAll();
        try {
            try {
                const started = await vscode.commands.executeCommand<boolean>('airk.serviceStart');
                if (!this.disposed) {
                    if (started === true) this.lifecycleNotice('start', 'Start AIRK Service accepted.', false);
                    else this.state = { ...this.state, lifecycle: undefined };
                }
            } catch (error) {
                if (!this.disposed) this.lifecycleNotice('start', 'AIRK could not start the service. Check the service status before trying again.', true, errorOf(error));
            }
            if (!this.disposed) await this.read();
        } finally {
            this.finishLifecycle();
        }
    }

    private async select(screen: ManagementScreen): Promise<void> {
        this.generation++;
        this.state = { ...this.state, screen, indexSetup: screen === 'indexes' ? this.state.indexSetup : undefined,
            folderDefault: screen === 'workspace' ? this.state.folderDefault : undefined,
            error: undefined, observations: this.focused ? [] : this.actionObservations.get(screen) ?? [],
            busy: false, agentCheckPending: false, copilotRegistrationPending: false };
        this.updateSetupVisibility();
        if (screen === 'overview') {
            this.overviewScoring = undefined;
            this.setup?.refresh();
        }
        this.sendAll(); await this.read();
    }

    private async read(): Promise<void> {
        if (this.state.screen === 'service') this.serviceRefreshPending = false;
        const generation = ++this.generation;
        const ready = this.native.readiness();
        const readable = ready.service === 'ready'
            || this.state.screen === 'service' && (ready.service === 'stopped' || ready.service === 'refused');
        this.state = { ...this.state, ready, serviceAdmin: undefined, busy: ready.trusted && ready.nativeEnabled && readable,
            agentCheckPending: false, error: undefined };
        const checkScoring = this.state.screen === 'overview' && this.state.busy;
        this.overviewScoring = checkScoring ? 'checking' : undefined;
        this.sendAll();
        if (checkScoring) void this.readOverviewScoring(generation);
        if (this.state.screen === 'agents') void this.readCopilotRegistration();
        if (!ready.trusted || !ready.nativeEnabled || !readable) {
            return;
        }

        try {
            if (this.focused) {
                const target=this.focused,screen=this.state.screen;
                if(screen!=='indexes' && screen!=='jobs') throw Error('Choose Indexes or Jobs for this index.');
                const observations=await this.native.readFocused(screen,target);
                if(generation!==this.generation || this.disposed || this.focused!==target || !this.native.focusedRegistration(target)) return;
                this.state={...this.state,busy:false,observations};this.sendAll();return;
            }
            if (this.state.screen === 'indexes' || this.state.screen === 'jobs') {
                this.state = { ...this.state, busy: false };
                this.sendAll();
                return;
            }
            const notice = this.state.agentConnectionNotice;
            const result = await this.native.read(this.state.screen);
            if (generation !== this.generation || this.disposed) return;
            const checked = notice?.kind === 'unknown' && notice === this.state.agentConnectionNotice
                && result.observations.some(row => row.operation === 'agents.list' && row.ok);
            this.state = { ...this.state, busy: false, ...(checked ? { agentConnectionNotice: undefined } : {}),
                observations: [...result.observations, ...(this.actionObservations.get(this.state.screen) ?? [])], workspaceChoices: result.workspaceChoices,
                workspaceFolders: result.workspaceFolders, workspaceRevision: result.workspaceRevision, ready: this.native.readiness() };
            if (this.state.screen === 'workspace' && result.workspaceRevision) this.reconcileWorkspace();
            if (this.state.screen === 'service' && this.state.ready.service === 'ready') {
                const health = result.observations.find(row => row.operation === 'service.health');
                if (health?.ok) {
                    this.state = { ...this.state, serviceAdmin: { kind: 'connected' } };
                } else {
                    const closed = result.observations.find(row => row.error === 'admin_close_unconfirmed');
                    this.serviceReconnectRequired(closed?.error ?? health?.error);
                }
            }
        } catch (error) {
            if (generation !== this.generation || this.disposed) return;
            this.state = { ...this.state, busy: false, error: error instanceof Error ? error.message : String(error) };
        }
        this.sendAll();
    }

    private async readOverviewScoring(generation: number): Promise<void> {
        const observation = await this.native.scoringStatus().catch(() => undefined);
        if (this.disposed || generation !== this.generation || this.state.screen !== 'overview') return;
        const status = observation?.ok ? nativeScoringStatus(observation.output) : undefined;
        this.overviewScoring = !status ? undefined
            : (!status.search_enabled && !status.screen_context_enabled) || status.verification === 'missing' ? 'not_set_up'
                : status.verification === 'verified' ? 'verified' : 'not_verified';
        this.sendAll();
    }

    private async readCopilotRegistration(): Promise<void> {
        if (!this.copilot || this.disposed || this.state.screen !== 'agents') return;
        const generation = this.generation;
        this.state = { ...this.state, copilotRegistrationPending: true };
        this.sendAll();
        try {
            const registration = await this.copilot.registration().catch((): CopilotRegistration => ({ state: 'endpoint_unavailable' }));
            if (this.disposed || this.generation !== generation || this.state.screen !== 'agents') return;
            this.state = { ...this.state, copilotRegistration: registration };
        } finally {
            if (!this.disposed && this.generation === generation && this.state.screen === 'agents') {
                this.state = { ...this.state, copilotRegistrationPending: false };
                this.sendAll();
            }
        }
    }

    private reconcileWorkspace(): boolean {
        const { choices, reviewed } = this.native.workspaceSnapshot();
        if (isDeepStrictEqual(choices, this.state.workspaceChoices) && isDeepStrictEqual(reviewed, this.state.workspaceRevision)) return false;
        this.state = { ...this.state, workspaceChoices: choices, workspaceRevision: reviewed };
        return true;
    }

    private async readRecordActivity(work: () => Promise<NativeObservation[]>): Promise<void> {
        if (this.state.busy || this.state.recordActivityPending) return;
        const generation = this.generation;
        const scope = this.host.windowScope.identity();
        this.state = { ...this.state, recordActivityPending: true };
        this.sendAll();
        try {
            const observations = await work();
            if (generation !== this.generation || this.disposed || scope !== this.host.windowScope.identity()) return;
            for (const observation of observations) this.recordObservation(observation);
        } finally {
            this.state = { ...this.state, recordActivityPending: false };
            this.sendAll();
        }
    }

    private async append(work: Promise<NativeObservation>): Promise<NativeObservation | undefined> {
        try {
            const observation = await work;
            this.recordObservation(observation);
            return observation;
        } catch (error) {
            this.state = { ...this.state, error: error instanceof Error ? error.message : String(error) };
        } finally { this.sendAll(); }
    }

    private recordObservation(observation: NativeObservation): void {
        if (this.disposed) return;
        const held = this.actionObservations.get(observation.screen) ?? [];
        this.actionObservations.set(observation.screen, [...held, observation]);
        if (!this.focused && observation.screen === this.state.screen) {
            this.state = { ...this.state, observations: [...this.state.observations, observation], ready: this.native.readiness() };
        }
    }

    private async exportRetainedCatalog(webview: vscode.Webview, input: object): Promise<void> {
        const { capture, requestId } = input as Partial<CatalogExportRequest>;
        if (typeof requestId !== 'string' || !/^management-ui-[0-9]{1,16}$/.test(requestId)) return;
        const generation = this.generation, instance = readyServiceInstance(this.airkctl.state);
        const current = () => {
            const ready = this.native.readiness();
            return !this.disposed && !this.focused && this.surfaces.has(webview) && this.state.screen === 'indexes'
                && this.generation === generation && !!instance && readyServiceInstance(this.airkctl.state) === instance
                && ready.trusted && ready.nativeEnabled;
        };
        let result: string | undefined;
        try {
            if (current() && capture?.kind === 'catalog' && capture.schema === 'airk.workbench.export-request/1'
                && Array.isArray(capture.pages) && capture.pages.length > 0 && capture.pages.length <= 128
                && Buffer.byteLength(JSON.stringify(capture), 'utf8') <= 8 * 1024 * 1024
                && capture.pages.every(page => this.state.observations.some(row => row.operation === 'catalog.page'
                    && isDeepStrictEqual(row.input, page?.request) && row.httpStatus !== null
                    && isDeepStrictEqual({ kind: row.ok ? 'ok' : 'failed', status: row.httpStatus, envelope: row.output }, page.response)))) {
                result = await nativeExportDocument(this.airkctl, capture);
            }
        } catch {
            // Keep transport and native diagnostics out of copy or download status.
        }
        if (!this.disposed && this.surfaces.has(webview))
            await webview.postMessage({ type: 'management.admin-result', requestId, result: current() ? result : undefined });
    }

    private async exportCatalog(selected: readonly string[]): Promise<void> {
        const snapshot = this.state, ids = new Set(selected), generation = this.generation;
        const current = () => !this.disposed && this.generation === generation
            && this.state.screen === 'indexes' && vscode.workspace.isTrusted;
        if (!current()) return;
        const pages = snapshot.observations.filter(row => row.operation === 'catalog.page' && (!ids.size || ids.has(row.id)))
            .flatMap(row => {
                const output = row.output;
                if (!output || typeof output !== 'object') return [];
                const response = row.ok && 'result' in output ? output.result : output;
                return [{ request: row.input, response }];
            });
        try {
            if (!pages.length) throw Error('Select retained catalog pages to export.');
            await chooseWorkbenchExport(this.airkctl, 'catalog', pages, current);
        } catch (error) {
            if (current()) void vscode.window.showErrorMessage(error instanceof Error ? error.message : String(error));
        }
    }

    private async copy(selected: readonly string[], format: ManagementExportFormat = 'json'): Promise<void> {
        const text = exportManagement(this.state, selected, format);
        if (Buffer.byteLength(text, 'utf8') > MAX_MANAGEMENT_COPY_BYTES) {
            await vscode.window.showWarningMessage('This management export exceeds 1 MiB. Save the export as a file.'); return;
        }
        await vscode.env.clipboard.writeText(text);
        void vscode.window.showInformationMessage(selected.length ? 'Selected AIRK management results copied.' : 'Complete AIRK management results copied.');
    }
    private async save(selected: readonly string[], format: ManagementExportFormat = 'json'): Promise<void> {
        const text = exportManagement(this.state, selected, format);
        const filters: Record<string, string[]> = format === 'markdown' ? { Markdown: ['md'] } : { JSON: ['json'] };
        const target = await vscode.window.showSaveDialog({ title: 'Save AIRK management results', saveLabel: 'Save export', filters });
        if (!target) return;
        await vscode.workspace.fs.writeFile(target, Buffer.from(text, 'utf8'));
        void vscode.window.showInformationMessage(selected.length ? 'Selected AIRK management results saved.' : 'Complete AIRK management results saved.');
    }
    private send(webview: vscode.Webview): void {
        void webview.postMessage({ type: 'state', state: { ...structuredClone(this.state),
            serviceInstance: readyServiceInstance(this.airkctl.state),
            ...(this.state.screen === 'overview' ? {
                setup: this.setup?.read(), overview: { scoring: this.overviewScoring, agents: this.lastAgentCheck },
            } : {}),
            ...(this.state.screen === 'records' || this.state.screen === 'agents' ? {
                workspaceChoices: this.native.recordActivityFolders(),
                recordActivityScope: this.host.windowScope.managementSelection() ? this.host.windowScope.retryScope() : undefined,
                workspaceFolders: this.agentFolders(),
                ...(this.state.screen === 'agents' ? { agentInstallation: this.airkctl.installation?.pointer.install_id } : {}),
            } : {}),
        } });
    }
    private sendAll(): void { for (const webview of this.surfaces.keys()) this.send(webview); }
    dispose(): void {
        if (this.disposed) return;
        this.disposed = true; this.generation++; for (const surface of this.surfaces.values()) surface.dispose();
        this.lifecycleStatus?.dispose(); this.lifecycleStatus = undefined;
        this.diagnostics?.dispose();
        this.surfaces.clear(); this.actionObservations.clear(); this.editor?.dispose(); this.editor = undefined;
        this.setupSubscription?.dispose();
        this.updateSetupVisibility();
        this.workspaceSubscription.dispose(); this.serviceSubscription.dispose(); this.native.dispose();
    }
}
