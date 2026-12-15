// SPDX-License-Identifier: Apache-2.0
import * as vscode from 'vscode';
import type { WorkReadClass, WorkbenchExportPage } from '../generated/i3';
import { errorOf, type Airkctl, type AirkctlState } from '../airkctl/index';
import type { AirkctlExplorerHost } from '../airkctl/features/explorerHost';
import { WorkbenchSearchPanel, type WorkbenchSearchDependencies } from './panel';
import { chooseWorkbenchExport } from './export';
import { AirkctlToolSession, ToolCallError } from '../airkctl/tools';
import { evidencePayload, normalizeSelection } from './evidenceReads';
import { presentError } from '../errorCatalog';
import { ACTION_LABELS, guidance } from '../airkctl/status/guidance';
import { projectIdPattern } from '../recentSetupProjects';
import { setupProjectName } from '../setupObservation';
import { WindowScopeError } from '../airkctl/features/windowScope';
import { resultWorkbenchDestinations } from '../management/impact/resultData';

export interface WorkbenchVscodeRegistration extends vscode.Disposable {
    isOpen(): boolean;
    open(query?: string): Promise<void>;
    openFeedback(): Promise<void>;
    addScreenEvidence(origin: import('../generated/i2').ScreenContextOrigin, text: string, label: string): Promise<void>;
}

const recordClasses = [
    { label: 'Decisions', key: 'decision' }, { label: 'Briefs', key: 'brief' },
    { label: 'Review notes', key: 'review_note' }, { label: 'Selected evidence', key: 'selected_evidence' },
    { label: 'Change reports', key: 'change_report' }, { label: 'Activity', key: 'activity' },
    { label: 'Saved searches', key: 'saved_query' }, { label: 'Workflow guides', key: 'reusable_read_plan' },
] as const satisfies readonly { label: string; key: WorkReadClass }[];

function reportRecordsRefusal(code: string, retryable: boolean, retryAfterMs?: number | null): void {
    const scopeChanged = ['scoped_read_unavailable', 'window_scope_not_granted', 'catalog_revision_changed'].includes(code);
    const presentation = presentError({ code, retryable, retry_after_ms: retryAfterMs },
        { action: 'reading the selected records', dispatch: 'read' });
    const delay = presentation.retryAfterSeconds === undefined ? ''
        : ' Try again after ' + presentation.retryAfterSeconds + ' seconds.';
    const action = scopeChanged ? 'Choose folders' : 'Open Records';
    void Promise.resolve(vscode.window.showErrorMessage(presentation.message + ' ' + presentation.nextStep + delay, action)).then(choice => {
        if (choice === action) return vscode.commands.executeCommand(scopeChanged ? 'airk.management2.workspace' : 'airk.management2.records');
    });
}

export function registerWorkbenchVscode(context: vscode.ExtensionContext, host: AirkctlExplorerHost, airkctl: Airkctl, output: vscode.OutputChannel,
    focusIndex?: WorkbenchSearchDependencies['focusIndex'], setup?: WorkbenchSearchDependencies['setup'],
    openIndexing?: WorkbenchSearchDependencies['openIndexing']): WorkbenchVscodeRegistration {
    const panel = new WorkbenchSearchPanel(context, { host, session: airkctl.session, output, focusIndex, setup, openIndexing,
        exportEvidence: (pages, current) => chooseWorkbenchExport(airkctl, 'evidence', pages, current) });
    let opening = 0;
    const open = (value?: unknown) => {
        const request = ++opening;
        if (typeof value === 'string' && value.startsWith('prj_')) return openProject(value, () => request === opening);
        const destination = resultWorkbenchDestinations.find(page => page === value);
        if (!destination) return panel.open();
        const routed = panel as WorkbenchSearchPanel & {
            openDestination?(page: typeof destination): Promise<void>;
        };
        return routed.openDestination ? routed.openDestination(destination) : panel.open();
    };
    const serviceReady = async (): Promise<boolean> => {
        let state: AirkctlState;
        try {
            state = await airkctl.checkForCommand();
        } catch (error) {
            const presentation = presentError(errorOf(error), { action: 'check AIRK Service', dispatch: 'read' });
            if (await vscode.window.showErrorMessage('AIRK: ' + presentation.message + ' ' + presentation.nextStep, 'Check again') === 'Check again') {
                await vscode.commands.executeCommand('airk.checkAgain');
            }
            return false;
        }
        if (state.kind === 'ready') return true;
        const advice = guidance(state);
        const action = advice.actions.at(0);
        const label = action ? ACTION_LABELS[action] : 'Show Setup';
        if (await vscode.window.showInformationMessage('AIRK: ' + advice.message, label) === label) {
            await vscode.commands.executeCommand(action ?? 'airk.showSetup');
        }
        return false;
    };
    /** Opens one project of the catalog, and answers whether the Workbench shows it. A later open wins. */
    const openProject = async (id: string, latest: () => boolean): Promise<boolean> => {
        if (!await serviceReady() || !latest()) return false;
        const scope = host.windowScope, chooseFolders = 'Choose folders for this window…';
        const refuse = async (message: string, action: string): Promise<boolean> =>
            latest() && await vscode.window.showErrorMessage('AIRK: ' + message, action) === action && latest();
        let name: string | undefined;
        try {
            name = projectIdPattern.test(id) ? await setupProjectName(airkctl.session, id) : undefined;
            if (name) await host.ensureWorkspaceScope();
        } catch (error) {
            const presentation = presentError(errorOf(error), { action: 'opening this project', dispatch: 'read' });
            return await refuse(presentation.message + ' ' + presentation.nextStep, 'Try again') ? openProject(id, latest) : false;
        }
        if (!latest()) return false;
        if (!name) {
            void vscode.window.showWarningMessage('AIRK: This project is no longer in AIRK. Choose another project for this window.');
            await vscode.commands.executeCommand('airk.management2.workspace');
            return false;
        }
        if (!scope.managementSelection()?.project_ids.includes(id)) {
            const searched = scope.searchScopeSummary().label;
            const agree = 'Search ' + name;
            const answer = await vscode.window.showWarningMessage('Search ' + name + ' in this window?', { modal: true,
                detail: searched ? 'This window searches ' + searched + ' now. It will search the folders of ' + name + ' instead.'
                    : 'This window will search the folders of ' + name + '.' }, agree);
            if (answer !== agree || !latest()) return false;
            try {
                await scope.selectProject(id);
            } catch (error) {
                output.appendLine('AIRK Workbench could not search a project: ' + errorOf(error).code);
                // The reply can be lost after the window changed, so only AIRK's own refusal says that nothing did.
                const message = error instanceof WindowScopeError ? 'This window does not search ' + name + '. ' + error.message
                    : 'It is not confirmed that this window searches ' + name + '. Check the folders of this window.';
                if (await refuse(message, chooseFolders)) await vscode.commands.executeCommand('airk.management2.workspace');
                return false;
            }
            if (!latest()) return false;
        }
        return panel.openProject(id);
    };
    const searchSelection = async () => {
        if (!await serviceReady()) return;
        const editor = vscode.window.activeTextEditor;
        if (!editor) {
            const action = 'Open Workbench';
            const choice = await vscode.window.showInformationMessage('Open a file to search from its selection.', action);
            if (choice === action) await vscode.commands.executeCommand('airk.workbench2.open');
            return;
        }
        const selected = editor.document.getText(editor.selection);
        let query = normalizeSelection(selected);
        if (selected.trim() && !query) {
            await vscode.window.showWarningMessage('Select a search query of up to 4,096 UTF-8 bytes.');
            return;
        }
        if (!query) {
            const word = editor.document.getWordRangeAtPosition(editor.selection.active);
            const value = word ? editor.document.getText(word) : undefined;
            const entered = await vscode.window.showInputBox({
                prompt: 'Search AIRK for…',
                value,
                validateInput: input => input.trim() && !normalizeSelection(input) ? 'Use up to 4,096 UTF-8 bytes.' : undefined,
            });
            query = entered === undefined ? undefined : normalizeSelection(entered);
            if (!query || !await serviceReady()) return;
        }
        await panel.open(query, editor.document.uri);
    };
    const openRecords = () => vscode.commands.executeCommand('airk.management2.records');
    const exportRecords = async () => {
        const window = host.windowScope;
        const identity = window.identity();
        const scope = window.searchScopeSummary();
        const current = () => !!identity && host.trusted() && window.identity() === identity;
        if (!current() || scope.projectIds?.length !== 1) {
            if (await vscode.window.showWarningMessage('In AIRK Management, open Projects and choose one project to export its records.',
                'Choose folders') === 'Choose folders') {
                await vscode.commands.executeCommand('airk.management2.workspace');
            }
            return;
        }
        const project = scope.projectIds[0];
        const requested = await vscode.window.showQuickPick([...recordClasses], {
            canPickMany: true, title: 'Choose the types of records to export',
        });
        if (!requested?.length || !current()) return;
        let scopeRefusal: string | undefined;
        const transport = new AirkctlToolSession(airkctl.session, { window: true }, {
            windowReadScope: () => current() ? window.retryScope() : undefined,
            windowReadFailed: code => { scopeRefusal = code; },
        });
        const pages: WorkbenchExportPage[] = [];
        const arguments_ = {
            view: 'project_list', project_id: project, classes: requested.map(item => item.key), limit: 32,
        };
        let cursor: string | undefined;
        try {
            do {
                const request = { name: 'read_work', arguments: { ...arguments_, ...(cursor ? { cursor } : {}) } };
                const response = await transport.request('tools/call', request, 90_000);
                if (!current()) return;
                const body = evidencePayload(response);
                const failure = evidencePayload(body?.error);
                if (typeof failure?.code === 'string') {
                    reportRecordsRefusal(failure.code, failure.retryable === true,
                        typeof failure.retry_after_ms === 'number' ? failure.retry_after_ms : undefined);
                    return;
                }
                const result = evidencePayload(body?.result);
                if (typeof result?.reason === 'string') {
                    reportRecordsRefusal(result.reason, false);
                    return;
                }
                if (body?.schema !== 'airk.workbench.read-work-list/2' || result?.project_id !== project
                    || !Array.isArray(result.records) || (result.next_cursor !== null && typeof result.next_cursor !== 'string')) {
                    reportRecordsRefusal('unexpected_reply', false);
                    return;
                }
                pages.push({ request, response });
                if (!result.next_cursor) break;
                const count = result.records.length;
                const action = await vscode.window.showQuickPick(['Load next page', 'Export loaded pages'],
                    { title: count + ' records on this page. More records are available.' });
                if (!action || !current()) return;
                if (action !== 'Load next page') break;
                cursor = result.next_cursor;
            } while (current());
            if (current()) await chooseWorkbenchExport(airkctl, 'records', pages, current);
        } catch (error) {
            const refusal = error instanceof ToolCallError ? error.result?.error ?? error : undefined;
            reportRecordsRefusal(current() ? refusal?.code ?? 'record_export_failed' : 'window_scope_not_granted',
                refusal?.retryable === true, error instanceof ToolCallError ? error.result?.error?.retry_after_ms : undefined);
        } finally {
            transport.close();
            if (scopeRefusal && current()) window.refused(scopeRefusal);
        }
    };
    const disposable = vscode.Disposable.from(panel,
        vscode.commands.registerCommand('airk.workbench2.exportRecords', exportRecords),
        vscode.commands.registerCommand('airk.workbench2.runRecordRequest', openRecords),
        vscode.commands.registerCommand('airk.workbench2.open', open),
        vscode.commands.registerCommand('airk.workbench2.searchSelection', searchSelection),
        vscode.commands.registerCommand('airk.feedback', () => panel.openFeedback()));
    return Object.assign(disposable, {
        isOpen: () => panel.isOpen(),
        open: (query?: string) => panel.open(query),
        openFeedback: () => panel.openFeedback(),
        addScreenEvidence: panel.addScreenEvidence.bind(panel),
    });
}

function launcherRecovery(error: unknown, state: AirkctlState) {
    const diagnostic = errorOf(error);
    const service = (message: string) => ({ message, label: 'Open Service and recovery', command: 'airk.management2.service' });
    if (['window_scope_not_granted', 'scoped_read_unavailable', 'catalog_revision_changed'].includes(diagnostic.code)) {
        return { message: 'Workbench could not open the selected folders. Choose a current workspace scope.',
            label: 'Choose folders', command: 'airk.management2.workspace' };
    }
    if (diagnostic.code === 'workspace_untrusted' || (state.kind === 'gated' && state.reason === 'workspace_untrusted')) {
        return { message: 'Workbench needs a trusted workspace to use AIRK Service. Review the trust settings for this workspace.',
            label: 'Manage Workspace Trust', command: 'airk.manageWorkspaceTrust' };
    }
    switch (state.kind) {
        case 'gated':
            return { message: 'Native execution is turned off. Review the AIRK native execution setting before opening Workbench again.',
                label: 'Open AIRK Settings', command: 'workbench.action.openSettings', args: ['@id:airk.runtime.nativeExecution'] };
        case 'not_installed':
            return { message: 'AIRK Service is missing. Review its setup instructions before opening Workbench again.',
                label: 'Open setup instructions', command: 'airk.installationInstructions' };
        case 'checking':
            return service('AIRK is still checking the service. Open Service and recovery to see when it is ready.');
        case 'updating':
            return service('AIRK Service setup is in progress. Wait for setup to finish, then open Workbench again.');
        case 'stopped':
            return service('AIRK Service is stopped. Open Service and recovery to start it.');
        case 'unverified':
            return service('AIRK Service could not be verified. Open Service and recovery to review the installation.');
        case 'incompatible':
            return service('The installed AIRK Service and this extension are incompatible. Review both versions in Service and recovery.');
        case 'refused': {
            const guidance = presentError(state.error, { action: 'opening Workbench', dispatch: 'read' });
            const delay = guidance.retryAfterSeconds === undefined ? '' : ' Try again after ' + guidance.retryAfterSeconds + ' seconds.';
            return service(guidance.message + ' ' + guidance.nextStep + delay);
        }
        case 'ready':
            return { message: 'VS Code could not open the AIRK Workbench editor. Reload this window and open Workbench again.',
                label: 'Reload Window', command: 'workbench.action.reloadWindow' };
    }
}

/** VS Code requires a view for an Activity Bar container. Its only action opens the editor. */
export function registerWorkbenchLauncher(open: () => Promise<void>, output: vscode.OutputChannel,
    serviceState: () => AirkctlState): vscode.Disposable {
    const launcher = vscode.window.createTreeView<vscode.TreeItem>('airk.workbenchLauncher', {
        treeDataProvider: { getChildren: () => [], getTreeItem: item => item },
    });
    const launch = async () => {
        if (!launcher.visible) return;
        try {
            await open();
        } catch (error) {
            output.appendLine('AIRK Workbench could not open: ' + (error instanceof Error ? error.message : String(error)));
            const recovery = launcherRecovery(error, serviceState());
            if (await vscode.window.showErrorMessage('AIRK: ' + recovery.message, recovery.label) === recovery.label) {
                await vscode.commands.executeCommand(recovery.command, ...('args' in recovery ? recovery.args ?? [] : []));
            }
            return;
        }
        if (launcher.visible) {
            try { await vscode.commands.executeCommand('workbench.action.closeSidebar'); }
            catch (error) { output.appendLine('AIRK Workbench sidebar could not close: ' + String(error)); }
        }
    };
    const subscription = launcher.onDidChangeVisibility(event => { if (event.visible) void launch(); });
    if (launcher.visible) void launch();
    return vscode.Disposable.from(subscription, launcher);
}
