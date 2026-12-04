// SPDX-License-Identifier: Apache-2.0
import * as vscode from 'vscode';
import { randomBytes } from 'node:crypto';
import { isAbsolute } from 'node:path';
import { isDeepStrictEqual } from 'node:util';
import type { Airkctl } from '../airkctl';
import type { AirkctlExplorerHost } from '../airkctl/features/explorerHost';
import {
    MANAGEMENT_VIEW_ID, MANAGEMENT_OPERATIONS, MAX_MANAGEMENT_COPY_BYTES, MUTATING_OPERATIONS, exportManagement,
    parseManagementMessage, reviewedScoringStatus, type ScoringChange, type ManagementExportFormat,
    type ManagementMessage, type IndexFocus, type ManagementScreen, type ManagementState, type NativeObservation,
} from './contracts';
import { agentManagementConfirmation, isAgentManagementMessage } from '../airkctl/agents/management';
import { ManagementNative } from './native';
import { chooseWorkbenchExport } from '../workbench/export';
import { manageWorkbenchRecipes } from '../workbenchRecipes';
import { managementHtml } from './webview';

interface Surface { readonly webview: vscode.Webview }

export class ManagementController implements vscode.WebviewViewProvider, vscode.Disposable {
    private readonly native: ManagementNative;
    private readonly workspaceSubscription: vscode.Disposable;
    private workspaceApplying = false;
    private readonly surfaces = new Set<vscode.Webview>();
    private readonly actionObservations = new Map<ManagementScreen, NativeObservation[]>();
    private editor?: vscode.WebviewPanel;
    private focused?: IndexFocus;
    private focusExpired=false;
    private disposed = false;
    private generation = 0;
    private scoringChangeInProgress = false;
    private recipesInProgress = false;
    private state: ManagementState = {
        screen: 'indexes', ready: { trusted: vscode.workspace.isTrusted, nativeEnabled: false, service: 'not_observed' }, busy: false,
        observations: [], workspaceChoices: [], workspaceFolders: [],
    };
    constructor(private readonly context: vscode.ExtensionContext, private readonly host: AirkctlExplorerHost, private readonly airkctl: Airkctl,
        private readonly openFeedback: () => Promise<void>) {
        this.native = new ManagementNative({ host, airkctl });
        this.state = { ...this.state, ready: this.native.readiness(), workspaceFolders: (vscode.workspace.workspaceFolders ?? [])
            .filter(folder => folder.uri.scheme === 'file').map(folder => folder.uri.fsPath) };
        this.workspaceSubscription = this.native.onWorkspaceChange(() => {
            if (this.focused && !this.native.focusedRegistration(this.focused)) {
                this.generation++;this.focusExpired=true;
                this.state={...this.state,focusedIndex:'Unavailable',observations:[],busy:false,error:'The window scope changed. Select the index again in the Workbench.'};
                this.sendAll();
            } else if (this.state.screen === 'workspace' && this.reconcileWorkspace()) this.sendAll();
        });
    }

    resolveWebviewView(view: vscode.WebviewView): void {
        this.attach(view);
    }

    async openFocused(screen:'indexes'|'jobs',target:IndexFocus): Promise<void> {
        if (!this.native.focusedRegistration(target)) throw Error('Select an index in the current Workbench scope.');
        await this.open(screen,target);
    }

    async open(screen: ManagementScreen = 'indexes', target?:IndexFocus): Promise<void> {
        if (this.disposed) throw new Error('AIRK Management (v2) is closed.');
        this.focused=target;this.focusExpired=false;
        this.state={...this.state,screen,focusedIndex:target?this.native.focusedRegistration(target)?.name:undefined,
            observations:[],workspaceChoices:[],workspaceFolders:[],workspaceRevision:undefined,busy:false,error:undefined};
        if (!this.editor) {
            const panel = vscode.window.createWebviewPanel(MANAGEMENT_VIEW_ID, 'AIRK Management (v2)', vscode.ViewColumn.Active, {
                enableScripts: true, enableCommandUris: false, retainContextWhenHidden: true, localResourceRoots: [],
            });
            panel.iconPath = vscode.Uri.joinPath(this.context.extensionUri, 'images', 'airk.svg');
            this.editor = panel;
            this.attach(panel);
            panel.onDidDispose(() => { if (this.editor === panel) this.editor = undefined; }, undefined, this.context.subscriptions);
        } else this.editor.reveal(vscode.ViewColumn.Active, false);
        await this.select(screen);
    }

    private attach(surface: Surface): void {
        const webview = surface.webview;
        webview.options = { enableScripts: true, enableCommandUris: false };
        webview.html = managementHtml(this.nonce());
        this.surfaces.add(webview);
        webview.onDidReceiveMessage((input: unknown) => {
            const message = parseManagementMessage(input);
            if (!message) { void vscode.window.showErrorMessage('AIRK Management (v2) rejected an invalid or oversized request.'); return; }
            void this.receive(message);
        }, undefined, this.context.subscriptions);
        if ('onDidDispose' in surface && typeof surface.onDidDispose === 'function') {
            surface.onDidDispose(() => this.surfaces.delete(webview), undefined, this.context.subscriptions);
        }
        this.send(webview);
    }

    private nonce(): string { return randomBytes(24).toString('base64url'); }

    private async receive(message: ManagementMessage): Promise<void> {
        if (message.type === 'ready') { this.sendAll(); return; }
        if (this.focused) {
            const target=this.focused, registration=this.native.focusedRegistration(target);
            if (message.type==='focus.return') { await vscode.commands.executeCommand('airk.workbench2.open'); return; }
            if (this.focusExpired || !registration) return;
            if (message.type==='screen' && (message.screen==='indexes'||message.screen==='jobs')) await this.select(message.screen);
            if (message.type==='refresh') await this.read();
            if ((message.type==='focus.resume'||message.type==='focus.reindex') && this.state.screen==='indexes' && !this.state.busy) {
                const operation=message.type==='focus.resume'?'indexes.pause':'jobs.enqueue';
                const input=message.type==='focus.resume'?{pause:{project:registration.binding,paused:false}}:{enqueue:{project:registration.binding,kind:'index'}};
                const generation=++this.generation;
                this.state={...this.state,busy:true};this.sendAll();
                try {
                    const answer=await vscode.window.showWarningMessage('Run '+operation+' for '+registration.name+'?',{modal:true,detail:JSON.stringify(input)},'Run exact request');
                    if(answer!=='Run exact request'||this.disposed||generation!==this.generation||this.focused!==target||!this.native.focusedRegistration(target)) return;
                    const observation=await this.native.call('indexes',operation,input);
                    if(!this.disposed && generation===this.generation && this.focused===target && this.native.focusedRegistration(target))
                        this.state={...this.state,observations:[...this.state.observations,observation]};
                } finally {if(!this.disposed && generation===this.generation){this.state={...this.state,busy:false};this.sendAll();}}
            }
            return;
        }
        if (message.type === 'screen') { await this.select(message.screen); return; }
        if (message.type === 'refresh') { await this.read(); return; }
        if (message.type === 'copy') { await this.copy(message.selected, message.format); return; }
        if (message.type === 'save') { await this.save(message.selected, message.format); return; }
        if (message.type === 'export-catalog') { await this.exportCatalog(message.selected); return; }
        if (message.type === 'service-command') { await vscode.commands.executeCommand('airk.serviceStart'); return; }
        if (message.type === 'feedback') { await this.openFeedback(); return; }
        if (message.type === 'recipes') { await this.recipes(); return; }
        if (message.type === 'catalog-watch-status' && this.state.screen === 'indexes') {
            await this.append(this.native.watchStatus(message.project)); return;
        }
        if (message.type === 'native') {
            const screen = this.state.screen;
            if (!(MANAGEMENT_OPERATIONS[screen] as readonly string[]).includes(message.operation)) {
                void vscode.window.showErrorMessage(`AIRK Management (v2): ${message.operation} is not available on this screen.`); return;
            }
            if (MUTATING_OPERATIONS.has(message.operation)) {
                const answer = await vscode.window.showWarningMessage(`Run ${message.operation} with the exact displayed JSON request? Its original outcome will be retained; uncertain mutations are never replayed automatically.`, { modal: true }, 'Run exact request');
                if (answer !== 'Run exact request' || this.disposed || screen !== this.state.screen) {
                    this.sendAll();
                    return;
                }
            }
            if (message.operation === 'agents.settings_apply' && screen !== 'agents') return;
            await this.append(this.native.call(screen, message.operation, message.body)); return;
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
            if (this.state.screen !== 'agents') return;
            const review = agentManagementConfirmation(message);
            if (review && await vscode.window.showWarningMessage(review, { modal: true }, 'Run reviewed action') !== 'Run reviewed action') return;
            if (!this.disposed && this.state.screen === 'agents') await this.append(this.native.agent(message));
            return;
        }
        if (message.type === 'run-activity') {
            if (this.state.screen === 'records') await this.append(this.native.runActivity(message.session, message.cursor));
            return;
        }
        if (message.type === 'record-settings') {
            const answer = await vscode.window.showWarningMessage(`Apply the reviewed ${message.recordClass} record policy at revision ${message.expectedRevision}? A stale revision will be refused.`, { modal: true }, 'Apply exact revision');
            if (answer === 'Apply exact revision') await this.append(this.native.applyRecordSettings(message.recordClass, message.expectedRevision, message.capture, message.retention));
        }
        if (message.type === 'record-disclosure') {
            const answer = await vscode.window.showWarningMessage(message.enabled
                ? 'Allow local programs running as this user to read full saved record text? This is an owner-channel policy change.'
                : 'Restrict saved record full text to the owner channels?', { modal: true }, message.enabled ? 'Allow full text locally' : 'Restrict full text');
            if (answer) await this.append(this.native.recordDisclosure(message.enabled));
        }
        if (message.type === 'scoring-setting' || message.type === 'scoring-acquisition') { await this.changeScoring(message); return; }
        if (message.type === 'open-guides') {
            await vscode.commands.executeCommand('airk.explorer.open', 'help?focus=workbench-open-help');
            return;
        }
        if (message.type === 'help') await this.append(this.native.help(message.topic));
    }

    private async recipes(): Promise<void> {
        const generation = this.generation;
        const active = () => {
            const ready = this.native.readiness();
            return !this.disposed && this.state.screen === 'records' && this.generation === generation
                && ready.trusted && ready.nativeEnabled && ready.service === 'ready';
        };
        if (!active() || this.recipesInProgress) return;
        this.recipesInProgress = true;
        try {
            await manageWorkbenchRecipes(this.airkctl, this.host, active);
        } catch (error) {
            if (active()) void vscode.window.showErrorMessage(error instanceof Error ? error.message : String(error));
        } finally {
            this.recipesInProgress = false;
        }
    }

    async readScoringStatus() {
        const state = this.native.readiness();
        if (!state.trusted || !state.nativeEnabled || state.service !== 'ready') return;
        return reviewedScoringStatus([await this.native.scoringStatus()]);
    }

    async reviewSearchScoring(): Promise<void> {
        await this.open('scoring');
        const status = reviewedScoringStatus(this.state.observations);
        if (!status || status.search_enabled) return;
        await this.changeScoring({ type: 'scoring-setting', setting: 'search',
            expectedRevision: status.configuration_revision, enabled: true });
    }

    private async changeScoring(message: ScoringChange): Promise<void> {
        const generation = this.generation;
        const admitted = () => {
            const current = this.native.readiness();
            const status = reviewedScoringStatus(this.state.observations);
            return !this.disposed && generation === this.generation && this.state.screen === 'scoring'
                && current.trusted && current.nativeEnabled && current.service === 'ready'
                && status?.configuration_revision === message.expectedRevision
                && (message.type === 'scoring-setting' || status.offer === message.profileSha256);
        };
        if (this.scoringChangeInProgress || this.state.busy || !admitted()) {
            void vscode.window.showWarningMessage('Refresh local scoring status before making another change.');
            return;
        }
        this.scoringChangeInProgress = true;
        try {
            let directory: string | undefined;
            if (message.type === 'scoring-acquisition' && message.action === 'import') {
                const [folder] = await vscode.window.showOpenDialog({
                    title: 'Choose the local scoring profile directory',
                    canSelectFiles: false, canSelectFolders: true, canSelectMany: false,
                }) ?? [];
                if (!folder || folder.scheme !== 'file' || !isAbsolute(folder.fsPath)) return;
                directory = folder.fsPath;
            }
            const reviewed = reviewedScoringStatus(this.state.observations);
            const downloading = message.type === 'scoring-setting' ? message.enabled : message.action === 'provision';
            const offer = reviewed?.download;
            if (downloading && (!reviewed?.offer || !offer)) {
                void vscode.window.showWarningMessage('No local scoring download is offered for this service.');
                return;
            }
            const action = message.type === 'scoring-setting'
                ? 'Disable ' + (message.setting === 'search' ? 'search reranking' : 'screen-context selection')
                : message.action + ' scoring model ' + message.profileSha256 + (directory ? ' from ' + directory : '');
            const accept = downloading ? 'Download' : 'Apply reviewed change';
            const question = downloading && offer
                ? 'Download ' + offer.model + ' (' + offer.bytes.toLocaleString() + ' bytes)? Optional local scoring may use your GPU. Selected adapter: ' + offer.adapter + '. Reranking results may vary with the query, indexed content, and scoring model.'
                : action + '? This changes the local AIRK Service.';
            const answer = await vscode.window.showWarningMessage(question, { modal: true }, accept);
            if (answer !== accept || !admitted()
                || downloading && reviewedScoringStatus(this.state.observations)?.offer !== reviewed?.offer) return;
            const receipt = await this.native.changeScoring(message, directory, downloading ? reviewed?.offer ?? undefined : undefined);
            let status = await this.native.scoringStatus();
            const cached = reviewedScoringStatus([status]);
            if (receipt.ok && !this.disposed && generation === this.generation
                && this.state.screen === 'scoring' && message.type === 'scoring-setting' && !message.enabled
                && cached?.offer && !cached.search_enabled && !cached.screen_context_enabled
                && cached.acquisition?.phase === 'ready') {
                const remove = await vscode.window.showWarningMessage(
                    'Remove the cached local scoring model?', { modal: true }, 'Remove model');
                const current = this.native.readiness();
                if (remove === 'Remove model' && !this.disposed && generation === this.generation
                    && this.state.screen === 'scoring' && current.trusted && current.nativeEnabled && current.service === 'ready') {
                    const removed = await this.native.changeScoring({ type: 'scoring-acquisition', action: 'remove',
                        expectedRevision: cached.configuration_revision, profileSha256: cached.offer });
                    if (!removed.ok) void vscode.window.showErrorMessage(removed.error ?? 'The model removal was not confirmed.');
                    status = await this.native.scoringStatus();
                }
            }
            if (!this.disposed) {
                // A screen switch must never replay the mutation. Keep its
                // receipt alongside the fresh status if the scoring screen is still open.
                if (this.state.screen === 'scoring') {
                    this.state = { ...this.state, observations: [...this.state.observations, status] };
                    this.sendAll();
                }
                if (!receipt.ok) void vscode.window.showErrorMessage(receipt.error ?? 'The scoring change was not confirmed.');
                else if (this.state.screen !== 'scoring') void vscode.window.showInformationMessage('AIRK Service confirmed the scoring change.');
            }
        } finally {
            this.scoringChangeInProgress = false;
        }
    }

    private async select(screen: ManagementScreen): Promise<void> {
        this.generation++;
        this.state = { ...this.state, screen, error: undefined, observations: this.focused ? [] : this.actionObservations.get(screen) ?? [], busy: false };
        this.sendAll(); await this.read();
    }

    private async read(): Promise<void> {
        const generation = ++this.generation;
        const ready = this.native.readiness();
        const readable = ready.service === 'ready' || this.state.screen === 'help'
            || this.state.screen === 'service' && (ready.service === 'stopped' || ready.service === 'refused');
        this.state = { ...this.state, ready, busy: ready.trusted && ready.nativeEnabled && readable, error: undefined };
        this.sendAll();
        if (!ready.trusted || !ready.nativeEnabled || !readable) {
            this.state = { ...this.state, busy: false, error: 'Native management requires a trusted workspace, enabled native execution and a ready AIRK Service. Existing results are retained; use the lifecycle command or Refresh after recovery.' };
            this.sendAll(); return;
        }
        try {
            if (this.focused) {
                const target=this.focused,screen=this.state.screen;
                if(screen!=='indexes' && screen!=='jobs') throw Error('Choose Indexes or Jobs for this index.');
                const observation=await this.native.readFocused(screen,target);
                if(generation!==this.generation || this.disposed || this.focused!==target || !this.native.focusedRegistration(target)) return;
                this.state={...this.state,busy:false,observations:[observation]};this.sendAll();return;
            }
            const result = await this.native.read(this.state.screen);
            if (generation !== this.generation || this.disposed) return;
            this.state = { ...this.state, busy: false, observations: [...result.observations, ...(this.actionObservations.get(this.state.screen) ?? [])], workspaceChoices: result.workspaceChoices,
                workspaceFolders: result.workspaceFolders, workspaceRevision: result.workspaceRevision, ready: this.native.readiness() };
            if (this.state.screen === 'workspace' && result.workspaceRevision) this.reconcileWorkspace();
        } catch (error) {
            if (generation !== this.generation || this.disposed) return;
            this.state = { ...this.state, busy: false, error: error instanceof Error ? error.message : String(error) };
        }
        this.sendAll();
    }

    private reconcileWorkspace(): boolean {
        const { choices, reviewed } = this.native.workspaceSnapshot();
        if (isDeepStrictEqual(choices, this.state.workspaceChoices) && isDeepStrictEqual(reviewed, this.state.workspaceRevision)) return false;
        this.state = { ...this.state, workspaceChoices: choices, workspaceRevision: reviewed };
        return true;
    }

    private async append(work: Promise<NativeObservation>): Promise<void> {
        try {
            const observation = await work;
            this.recordObservation(observation);
        } catch (error) { this.state = { ...this.state, error: error instanceof Error ? error.message : String(error) }; }
        this.sendAll();
    }

    private recordObservation(observation: NativeObservation): void {
        if (this.disposed) return;
        const held = this.actionObservations.get(observation.screen) ?? [];
        this.actionObservations.set(observation.screen, [...held, observation]);
        if (!this.focused && observation.screen === this.state.screen) {
            this.state = { ...this.state, observations: [...this.state.observations, observation], ready: this.native.readiness() };
        }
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
    private send(webview: vscode.Webview): void { void webview.postMessage({ type: 'state', state: structuredClone(this.state) }); }
    private sendAll(): void { for (const webview of this.surfaces) this.send(webview); }
    dispose(): void {
        if (this.disposed) return;
        this.disposed = true; this.generation++; this.surfaces.clear(); this.actionObservations.clear(); this.editor?.dispose(); this.editor = undefined; this.workspaceSubscription.dispose(); this.native.dispose();
    }
}
