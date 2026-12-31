// SPDX-License-Identifier: Apache-2.0
//! AIRK in one VS Code window. It finds and verifies the installed `airk`, shows
//! the folder list, Admin and the Workbench, and offers the setup that this
//! package contains. The service does the work. Nothing here starts it, installs
//! it or changes an agent without a choice of the user.
import * as fs from 'node:fs';
import * as path from 'node:path';
import * as vscode from 'vscode';
import type { AdminUiObservation } from './adminUiContract';
import { CALLS } from './adminCalls';
import { AdminUiHost } from './adminUiHost';
import { AgentSetupHost } from './agentSetupHost';
import { currentAppearance, saveAppearance } from './appearance';
// The update loader resolves only `x`, `x.js` and `x.json`, so an index module is named.
import { Airkctl, errorOf, type AirkctlState } from './airkctl/index';
import { executablePath } from './airkctl/install';
import { describe, readyServiceInstance } from './airkctl/states';
import { systemVerifyHost } from './airkctl/verify';
import { relayRead, type RelayReply } from './evidence';
import { retireLegacyShim } from './legacyShim';
import { configureMcpRouting, McpProvider } from './mcpProvider';
import { nativeExecutionAllowed, nativeExecutionFromInspection, setNativeExecutionGate } from './nativeGate';
import { readBundle } from './setup/bundle';
import { needsSetup, offerFor, SetupController } from './setup/controller';
import { BundledInstaller } from './setup/installer';
import { DOWNLOADS, type SetupView } from './setup/view';
import { openOriginal, type Opened } from './original';
import { activeFile, sourceSelection } from './source';
import { record } from './views/allowed';
import type { PageHost } from './views/page';
import { SETUP_PATH, withdraws, type Action, type ActiveFile, type Ask, type OriginalAsk, type ServiceView, type ViewName, type ViewState } from './views/protocol';
import { openViewsOf, Surfaces } from './views/surfaces';

/** The Workbench choices of VS Code. The browser keeps its own. */
const PREFERENCES = 'airk.workbench.preferences';
/** The setup offer that the user put off, so another window does not ask again. */
const LATER = 'airk.setup.later';
export const FOLDERS = '/admin/manage/folders', ADD_FOLDER = `${FOLDERS}#add`, AGENTS = '/admin/manage/agents', HELP = '/admin/help';
/** Admin calls after which the other views read their lists again. */
const CHANGES: ReadonlySet<string> = new Set(['catalog.apply', 'catalog.index_setup_apply', 'jobs.enqueue', 'jobs.cancel', 'indexes.pause', 'indexes.watch', 'recovery.plan_execute', 'storage.purge']);
/** One epoch per window: a new service process is a new Admin session. */
const EPOCH = 1;

/** User settings only: a workspace cannot turn native execution back on. */
const nativeExecutionSetting = (): boolean => nativeExecutionFromInspection(vscode.workspace.getConfiguration('airk').inspect<boolean>('runtime.nativeExecution'));

/** What the status bar and one notification say about a state, and the step that they offer.
 * Nothing promises a setup that this package cannot do here, or that it did not find yet. */
export function advice(state: AirkctlState, starting: boolean, { bundle, unavailable }: Pick<SetupView, 'bundle' | 'unavailable'>): { icon: string; text: string; command: string; step?: string; notify?: 'info' | 'warning' } {
    if (offerFor(state) === 'standalone') { return { icon: 'warning', text: 'AIRK: old version', command: 'airk.setup', step: 'View instructions', notify: 'warning' }; }
    if (needsSetup(state) && unavailable === undefined && bundle !== 'present') { return { icon: 'sync~spin', text: 'AIRK', command: 'airk.showOutput' }; }
    if (unavailable !== undefined && needsSetup(state)) {
        return { icon: 'warning', text: state.kind === 'not_installed' ? 'AIRK: not installed' : state.kind === 'unverified' ? 'AIRK: damaged' : 'AIRK: old version', command: 'airk.openHelp', step: 'Help', notify: 'warning' };
    }
    switch (state.kind) {
        case 'ready': return { icon: 'search', text: 'AIRK', command: 'airk.openWorkbench' };
        case 'checking': return { icon: 'sync~spin', text: 'AIRK', command: 'airk.showOutput' };
        case 'updating': return { icon: 'sync~spin', text: 'AIRK: updating', command: 'airk.showOutput' };
        case 'stopped': return starting ? { icon: 'sync~spin', text: 'AIRK: starting', command: 'airk.showOutput' }
            : { icon: 'debug-start', text: 'AIRK: stopped', command: 'airk.startService' };
        case 'gated': return { icon: 'circle-slash', text: 'AIRK: off', command: state.reason === 'workspace_untrusted' ? 'airk.manageWorkspaceTrust' : 'airk.enableNativeExecution' };
        case 'not_installed': return { icon: 'cloud-download', text: 'AIRK: set up', command: 'airk.setup', step: 'Set up AIRK', notify: 'info' };
        case 'unverified': case 'incompatible': return offerFor(state) === 'update_extension' ? { icon: 'warning', text: 'AIRK: update extension', command: 'airk.updateExtension', step: 'Update extension', notify: 'warning' }
            : state.kind === 'unverified' ? { icon: 'warning', text: 'AIRK: repair', command: 'airk.setup', step: 'Review repair', notify: 'warning' }
            : { icon: 'warning', text: 'AIRK: upgrade', command: 'airk.setup', step: 'Review upgrade', notify: 'warning' };
        case 'refused': return { icon: 'warning', text: 'AIRK: check', command: 'airk.checkAgain', step: 'Check again', notify: 'warning' };
    }
}

export function serviceView(state: AirkctlState, starting: boolean): ServiceView {
    const instance = readyServiceInstance(state);
    return { kind: state.kind, sentence: starting ? 'The AIRK service is starting.' : describe(state), starting,
        ...(state.kind === 'gated' ? { gate: state.reason } : {}), ...(instance === undefined ? {} : { instance }) };
}

/** The icon of the Admin tab. VS Code draws a tab icon as an image, which has no colour of its own to follow. */
function tabIcon(file: string): { light: vscode.Uri; dark: vscode.Uri } {
    const drawing = fs.readFileSync(file, 'utf8'), inked = (ink: string) => vscode.Uri.parse(`data:image/svg+xml;base64,${Buffer.from(drawing.replaceAll('currentColor', ink)).toString('base64')}`);
    return { light: inked('#3b3b3b'), dark: inked('#cccccc') };
}

export class AirkWindow implements vscode.Disposable, PageHost {
    readonly output = vscode.window.createOutputChannel('AIRK');
    readonly airkctl: Airkctl;
    readonly mcp: McpProvider;
    readonly surfaces: Surfaces;
    private readonly status = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Left, 50);
    private readonly admins: AdminUiHost;
    private readonly agentSetup = new AgentSetupHost();
    private readonly setup: SetupController;
    private readonly subscriptions: vscode.Disposable[] = [];
    private starting = false;
    private lastFile = 'null';
    private notified?: string;
    /** The process that answered last. A page's access to it ends with it, and with the consent of the user. */
    private instance?: string;
    private access = new AbortController();
    private disposed = false;

    constructor(private readonly context: vscode.ExtensionContext) {
        const version = String(context.extension.packageJSON?.version ?? '0.0.0');
        const verifyHost = systemVerifyHost(context.extensionMode !== vscode.ExtensionMode.Production);
        // A test host names the home folder of a fixture installation. Production ignores it.
        const fixtureHome = context.extensionMode === vscode.ExtensionMode.Test ? process.env.AIRK_TEST_INSTALL_HOME : undefined;
        this.airkctl = new Airkctl({
            clientVersion: version,
            verifyHost: fixtureHome && path.isAbsolute(fixtureHome) ? { ...verifyHost, home: fixtureHome } : verifyHost,
            gate: () => !vscode.workspace.isTrusted ? 'workspace_untrusted' : !nativeExecutionAllowed() ? 'native_execution_disabled' : undefined,
            session: { label: (vscode.workspace.name ?? 'VS Code window').slice(0, 128) },
            log: line => this.log(line),
        });
        this.admins = new AdminUiHost(this.airkctl.session);
        this.setup = new SetupController({
            platform: process.platform === 'win32' ? 'Windows' : process.platform === 'darwin' ? 'macOS' : 'Linux',
            state: () => this.airkctl.state,
            installed: () => {
                const record = this.airkctl.installation?.record, at = (which: 'airk' | 'airkctl') => executablePath(record!, which, verifyHost.platform);
                // The record names the service `airk` and the command line `airkctl`.
                return record && { version: record.version, program: record.locations.program, service: at('airk'), cli: at('airkctl') };
            },
            refusal: () => vscode.env.remoteName ? 'This window works on another computer. Open a local VS Code window to set up AIRK here.'
                : !vscode.workspace.isTrusted ? 'Trust this workspace first. AIRK setup runs a program.'
                : !nativeExecutionAllowed() ? 'The setting AIRK: Runtime: Native Execution is off, so AIRK setup cannot run.' : undefined,
            bundle: () => readBundle(context.extensionPath, version),
            installer: bundle => new BundledInstaller(bundle, line => this.log(line)),
            check: () => this.airkctl.check(),
            receipt: async () => {
                const installed = this.airkctl.installation?.record;
                return installed && { observation: await this.airkctl.setupReceipt(), operationId: installed.installed_by.operation_id, installId: installed.install_id };
            },
            start: () => this.startInstalled(),
            changed: () => this.changed(),
        });
        this.mcp = new McpProvider(this.airkctl, context.workspaceState, line => this.log(line));
        this.surfaces = new Surfaces(this, openViewsOf(context), tabIcon(vscode.Uri.joinPath(context.extensionUri, 'images', 'airk.svg').fsPath));
        this.subscriptions.push(this.output, this.status, this.mcp, this.surfaces, this.airkctl.onDidChangeState(state => this.stateChanged(state)),
            this.airkctl.session.onEvent(event => { if (event.kind === 'resync' && event.reason === 'service_restarted') { this.restarted(); } }));
        this.updateStatus();
        this.status.show();
    }

    // ---- What the pages see ----
    state(): ViewState { return { appearance: currentAppearance(), service: serviceView(this.airkctl.state, this.starting), setup: this.setup.view() }; }
    preferences(): unknown { return this.context.globalState.get<unknown>(PREFERENCES) ?? null; }
    activeFile(): ActiveFile | null { return activeFile(vscode.window.activeTextEditor); }
    /** Tells the Workbench which file the editor shows, when that changed. */
    editorChanged(): void {
        const file = this.activeFile(), key = JSON.stringify(file);
        if (key === this.lastFile) { return; }
        this.lastFile = key;
        this.surfaces.postTo('workbench', { type: 'active', file });
    }
    log(line: string): void { if (!this.disposed) { this.output.appendLine(line); } }
    /** The state, the setup step or a setting changed. */
    changed(): void {
        if (this.disposed) { return; }
        this.updateStatus();
        this.surfaces.post({ type: 'state', state: this.state() });
    }

    private readonly adminContext = () => ({ epoch: EPOCH, ready: this.airkctl.state.kind === 'ready', trusted: vscode.workspace.isTrusted, nativeEnabled: nativeExecutionAllowed(),
        serviceInstance: readyServiceInstance(this.airkctl.state) });
    /** A refusal of the current session ends it. The next check of the service opens another one. */
    private readonly adminStatus = (status: number): void => { if (status === 401) { this.airkctl.noteReadInterruption(); } };
    async admin(request: unknown, from: ViewName): Promise<unknown> {
        const reply = await this.admins.request(request, this.adminContext, this.adminStatus);
        const operation = String((request as { operation?: unknown }).operation);
        if (CHANGES.has(operation)) { this.surfaces.post({ type: 'changed' }, from); }
        // A stop, a restart or a lost reply changes the service state sooner than the next check would see.
        if (operation === 'service.stop' || operation === 'service.restart' || (reply as { reply?: { transport?: unknown } }).reply?.transport === true) { this.airkctl.noteReadInterruption(); }
        return reply;
    }
    async ask(ask: Ask, signal: AbortSignal): Promise<unknown> {
        switch (ask.kind) {
            case 'evidence': case 'tree': case 'expression': return this.read(ask.kind, ask.request, signal);
            case 'open-original': return this.original(ask, signal);
            case 'agent-setup': case 'open-agent-file': {
                const access = this.access, ended = AbortSignal.any([signal, access.signal]);
                const current = () => !ended.aborted && this.access === access && !this.disposed && this.airkctl.state.kind === 'ready'
                    && vscode.workspace.isTrusted && nativeExecutionAllowed();
                const call = (operation: string, body: unknown) => this.agentSetup.call(operation, body,
                    (argv, timeout, read) => this.airkctl.command(argv, timeout, read), current, ended);
                if (ask.kind === 'agent-setup') { return call(ask.operation, ask.body); }
                const reply = await call(CALLS.agentsConfig, { client: ask.client, default: null });
                const config = reply.kind === 'ok' && record(reply.envelope.result);
                if (!current() || !config || config.client !== ask.client || typeof config.file !== 'string' || !path.isAbsolute(config.file)) { return null; }
                try {
                    if (!(await fs.promises.stat(config.file)).isFile() || !current()) { return null; }
                    const document = await vscode.workspace.openTextDocument(vscode.Uri.file(config.file));
                    if (!current()) { return null; }
                    await vscode.window.showTextDocument(document, { preview: false });
                    return 'opened';
                } catch (error) {
                    const code = record(error)?.code;
                    return code === 'ENOENT' || code === 'FileNotFound' ? 'missing' : null;
                }
            }
            // Only folders on this computer, and only in a window that the user trusts.
            case 'workspace-folders': return vscode.workspace.isTrusted
                ? (vscode.workspace.workspaceFolders ?? []).filter(folder => folder.uri.scheme === 'file').slice(0, 16).map(folder => folder.uri.fsPath) : [];
            case 'copy': if (signal.aborted) { return false; } await vscode.env.clipboard.writeText(String(ask.text)); return true;
            case 'save': {
                const folder = vscode.workspace.workspaceFolders?.[0]?.uri, name = path.basename(String(ask.name));
                const target = await vscode.window.showSaveDialog(folder ? { defaultUri: vscode.Uri.joinPath(folder, name) } : { title: name });
                if (!target) { return false; }
                await vscode.workspace.fs.writeFile(target, Buffer.from(String(ask.text), 'utf8'));
                return true;
            }
            default: return null;
        }
    }
    private async read(kind: 'evidence' | 'tree' | 'expression', request: unknown, page: AbortSignal): Promise<RelayReply> {
        const { access } = this, signal = AbortSignal.any([page, access.signal]);
        const reply = await relayRead(this.airkctl.session, kind, request, signal, kind === 'expression' ? undefined : code => this.log(`AIRK ${kind}: ${code}`));
        // Another reply ended the access while this read waited.
        if (reply.kind === 'cancelled' && !page.aborted && access.signal.aborted) { return { kind: 'signed_out' }; }
        if (reply.kind === 'restarted') { this.restarted(access); }
        if (withdraws(reply)) { this.withdrawn(access); }
        if (reply.kind === 'cut_off' || reply.kind === 'unreachable') { this.airkctl.noteReadInterruption(); }
        return reply;
    }
    private async original(ask: OriginalAsk, page: AbortSignal): Promise<Opened> {
        const { access } = this, opened = await openOriginal(ask, AbortSignal.any([page, access.signal]), {
            read: request => this.read('evidence', request, page),
            catalog: async request => {
                try {
                    const { current, reply } = await this.admins.request({ v: 1, type: 'admin.call', requestId: 'window', epoch: EPOCH, operation: 'catalog.page', payload: { body: { catalog_page: { request } } } }, this.adminContext, this.adminStatus) as AdminUiObservation;
                    const envelope = current && 'body' in reply ? record(JSON.parse(reply.body)) : null;
                    return envelope?.ok === true ? record(record(envelope.result)?.page) : null;
                } catch (error) { this.log(`AIRK folder list: ${errorOf(error).message}`); return null; }
            },
        });
        // Its folder left the list, which only this side has read.
        if (!opened.opened && opened.access === 'withdrawn') { this.withdrawn(access); }
        return opened;
    }
    /** The service took the access back. What waits here ends before the page hears of it. */
    private withdrawn(from: AbortController): void { if (from === this.access) { this.endAccess(); } }
    /** Another process answers now. The Workbench ends its evidence before discovery finds the process. */
    private restarted(from = this.access): void {
        // A late reply. This window already knows the process that followed.
        if (from !== this.access) { return; }
        this.endAccess();
        this.surfaces.postTo('workbench', { type: 'restarted' });
        // The page opens again with the state that follows, whether it changed or not.
        void this.airkctl.check().catch(error => this.log(`AIRK discovery: ${errorOf(error).code}`)).then(() => this.changed());
    }
    private endAccess(): void { this.agentSetup.endAccess(); this.access.abort(); this.access = new AbortController(); }
    async act(action: Action): Promise<void> {
        switch (action.kind) {
            case 'appearance': await saveAppearance(action.value); return;
            case 'preferences': await this.context.globalState.update(PREFERENCES, action.value); return;
            case 'admin': this.surfaces.openAdmin(String(action.path)); return;
            case 'workbench': await this.surfaces.openWorkbench(action.opening === null ? undefined : { kind: 'opening', opening: action.opening }); return;
            case 'check': await this.setup.check(); return;
            case 'start': await this.setup.start(); return;
            case 'trust': await vscode.commands.executeCommand('workbench.trust.manage'); return;
            case 'enable-native': await this.enableNativeExecution(); return;
            case 'update-extension': await vscode.commands.executeCommand('airk.updateExtension'); return;
            case 'setup-later': await this.later(); this.surfaces.closeAdmin(); return;
            case 'setup-open': await this.setup.open(); return;
            case 'setup-review': await this.setup.review(); return;
            case 'setup-approve': await this.setup.approve(action.review, action.action, { acknowledged: action.acknowledged, ...(action.shortcut ? { shortcut: action.shortcut } : {}) }); return;
            case 'setup-guide': {
                const guide = await this.setup.guide();
                if (guide) { await vscode.commands.executeCommand('markdown.showPreview', vscode.Uri.file(guide)); } else { this.surfaces.openAdmin(HELP + '/getting-started'); }
                return;
            }
            case 'setup-log': this.output.show(false); return;
        }
    }

    // ---- The service ----
    /** Find the installation and read its state. It never starts the service. */
    async start(): Promise<void> {
        await this.airkctl.check();
        await this.retireShim();
    }
    private async startInstalled(): Promise<{ message: string } | undefined> {
        if (this.starting) { return undefined; }
        this.starting = true;
        this.changed();
        try {
            const state = await this.airkctl.check();
            if (state.kind === 'ready') { return undefined; }
            if (state.kind !== 'stopped') { return { message: describe(state) }; }
            const result = await this.airkctl.start();
            if (result.startupAdvisory) { void vscode.window.showWarningMessage(result.startupAdvisory); }
            return result.error ? { message: result.error.message } : undefined;
        } catch (error) { return { message: errorOf(error).message }; }
        finally { this.starting = false; this.changed(); }
    }
    async startService(): Promise<void> {
        const problem = await this.startInstalled();
        if (problem) { this.say('warning', `The AIRK service did not start. ${problem.message}`, { label: 'Open setup', command: 'airk.setup' }); }
    }
    async enableNativeExecution(): Promise<void> {
        await vscode.workspace.getConfiguration('airk').update('runtime.nativeExecution', true, vscode.ConfigurationTarget.Global);
        await this.start();
    }
    /** The PATH entry of an extension before 1.4, removed once an installed command takes its place. */
    private async retireShim(): Promise<void> {
        if (process.platform !== 'win32' || vscode.env.remoteName || !vscode.workspace.isTrusted || !nativeExecutionAllowed() || !this.airkctl.installation) { return; }
        const storage = this.context.globalStorageUri.fsPath;
        try {
            if (!await retireLegacyShim(storage)) { return; }
            const variables = this.context.environmentVariableCollection, entry = variables.get('PATH');
            const own = path.join(storage, 'service-cli', 'bin') + ';';
            if (entry?.type === vscode.EnvironmentVariableMutatorType.Prepend && entry.value.toLowerCase() === own.toLowerCase()) { variables.delete('PATH'); }
        } catch (error) { this.log(`AIRK terminal command of an earlier extension: ${String(error)}`); }
    }
    private stateChanged(state: AirkctlState): void {
        const instance = readyServiceInstance(state);
        if (state.kind === 'gated' || instance !== undefined && this.instance !== undefined && instance !== this.instance) { this.endAccess(); }
        this.instance = instance ?? this.instance;
        if (state.kind === 'ready') { this.admins.alignService(instance, true); }
        void vscode.commands.executeCommand('setContext', 'airk.serviceState', state.kind);
        this.mcp.refresh();
        // The controller reports the change to the pages.
        this.setup.stateChanged();
        if (!needsSetup(state)) { this.notify(state); return; }
        // Whether this package can help is known before anything offers its setup.
        void this.setup.open().then(() => { if (!this.disposed && this.airkctl.state === state) { this.notify(state); } }, error => this.log(`AIRK setup package: ${errorOf(error).message}`));
    }
    private updateStatus(): void {
        const { icon, text, command } = advice(this.airkctl.state, this.starting, this.setup.view());
        this.status.text = `$(${icon}) ${text}`;
        this.status.tooltip = serviceView(this.airkctl.state, this.starting).sentence;
        this.status.command = command;
    }

    /** Which offer the user can put off. A new extension version asks once more. */
    private offerKey(state = this.airkctl.state): string { return `${String(this.context.extension.packageJSON?.version)}:${offerFor(state)}`; }
    private async later(): Promise<void> {
        await this.setup.later();
        if (this.airkctl.state.kind !== 'ready') { await this.context.globalState.update(LATER, this.offerKey()); }
    }
    /** Once for each state of a window. The user's own steps report their result themselves. */
    private notify(state: AirkctlState): void {
        const setup = this.setup.view(), { unavailable } = setup, { notify, step, command } = advice(state, this.starting, setup), key = this.offerKey(state) + state.kind;
        if (!notify || !step || this.starting || setup.step.kind !== 'idle' || key === this.notified) { return; }
        this.notified = key;
        if (state.kind !== 'refused' && this.context.globalState.get(LATER) === this.offerKey(state)) { return; }
        if (setup.offer === 'standalone') {
            const download = 'Download AIRK 1.10';
            void vscode.window.showWarningMessage(describe(state), download, step, 'Not now').then(choice => {
                if (choice === download) { void vscode.env.openExternal(vscode.Uri.parse(DOWNLOADS)); }
                if (choice === step) { void vscode.commands.executeCommand(command); }
                if (choice === 'Not now') { void this.context.globalState.update(LATER, this.offerKey(state)); }
            });
            return;
        }
        this.say(notify, unavailable !== undefined && needsSetup(state) ? `${describe(state)} ${unavailable}` : describe(state), { label: step, command }, state.kind === 'refused' ? undefined
            : () => this.context.globalState.update(LATER, this.offerKey(state)));
    }
    private say(kind: 'info' | 'warning', sentence: string, step: { label: string; command: string }, later?: () => Thenable<void>): void {
        const show = kind === 'info' ? vscode.window.showInformationMessage : vscode.window.showWarningMessage;
        void Promise.resolve(show(sentence, step.label, ...(later ? ['Not now'] : [])))
            .then(choice => choice === step.label ? vscode.commands.executeCommand(step.command) : choice === 'Not now' ? later?.() : undefined)
            .then(undefined, error => this.log(`AIRK notification: ${String(error)}`));
    }

    // ---- Commands ----
    /** Map change for the symbol or line of the active editor. */
    async mapChange(): Promise<void> {
        const editor = vscode.window.activeTextEditor, source = editor && sourceSelection(editor);
        if (!source) { void vscode.window.showInformationMessage('Open a saved file first. Map change starts from a symbol or a line in it.'); return; }
        await this.surfaces.openWorkbench({ kind: 'source', source });
    }
    /** The same Admin in the default browser. */
    async openInBrowser(): Promise<void> {
        const result = await this.airkctl.command(['open', 'admin']);
        if (result.error) { this.say('warning', result.error.message, { label: 'Open Admin here', command: 'airk.openAdmin' }); }
    }

    dispose(): void {
        if (this.disposed) { return; }
        this.disposed = true;
        this.setup.dispose();
        void this.admins.close().catch(() => undefined);
        for (const item of this.subscriptions.splice(0).reverse()) { item.dispose(); }
        this.airkctl.dispose();
    }
}

export interface ExtensionApi {
    getServerDefinitions(): Promise<vscode.McpServerDefinition[]>;
    whenReady(): Promise<void>;
    prepareForUpdate(): Promise<void>;
}
let active: AirkWindow | undefined;
export function deactivate(): void { active?.dispose(); active = undefined; }

export async function activate(context: vscode.ExtensionContext): Promise<ExtensionApi> {
    setNativeExecutionGate(nativeExecutionSetting);
    const window = new AirkWindow(context);
    active = window;
    context.subscriptions.push(window);
    const commands: Record<string, () => unknown> = {
        openWorkbench: () => window.surfaces.openWorkbench(),
        openAdmin: () => window.surfaces.openAdmin(FOLDERS),
        openAdminInBrowser: () => window.openInBrowser(),
        addFolder: () => window.surfaces.openAdmin(ADD_FOLDER),
        openAgentSetup: () => window.surfaces.openAdmin(AGENTS),
        openHelp: () => window.surfaces.openAdmin(HELP),
        reportAProblem: () => window.surfaces.openAdmin(HELP + '/report-a-problem'),
        joinTheCommunity: () => window.surfaces.openAdmin(HELP + '/join-the-community'),
        mapChange: () => window.mapChange(),
        setup: () => window.surfaces.openAdmin(SETUP_PATH),
        startService: () => window.startService(),
        checkAgain: () => window.start(),
        updateExtension: () => vscode.commands.executeCommand('workbench.extensions.action.showExtensionsWithIds', [context.extension.id]),
        enableNativeExecution: () => window.enableNativeExecution(),
        manageWorkspaceTrust: () => vscode.commands.executeCommand('workbench.trust.manage'),
        manageVscodeMcp: () => window.mcp.manage(),
        showOutput: () => window.output.show(false),
        'folders.appearance': () => window.surfaces.postTo('folders', { type: 'appearance-menu' }),
        // An open window still uses the 1.10.0 title menu until VS Code reloads its manifest.
        'workbench.appearance': () => window.surfaces.postTo('workbench', { type: 'appearance-menu' }),
    };
    for (const [name, action] of Object.entries(commands)) {
        context.subscriptions.push(vscode.commands.registerCommand(`airk.${name}`, async () => {
            try { await action(); }
            catch (error) {
                const failure = errorOf(error);
                window.log(`AIRK ${name}: ${failure.code}`);
                void vscode.window.showErrorMessage(failure.message);
            }
        }));
    }
    context.subscriptions.push(
        vscode.window.onDidChangeWindowState(state => { if (state.focused) { window.surfaces.postTo('folders', { type: 'changed' }); window.surfaces.postTo('admin', { type: 'changed' }); } }),
        vscode.window.onDidChangeActiveTextEditor(() => window.editorChanged()),
        vscode.workspace.onDidChangeTextDocument(() => window.editorChanged()),
        vscode.workspace.onDidSaveTextDocument(() => window.editorChanged()),
        vscode.workspace.onDidGrantWorkspaceTrust(() => { void window.start(); }),
        vscode.workspace.onDidChangeConfiguration(event => {
            if (event.affectsConfiguration('airk.runtime.nativeExecution')) { void window.start(); }
            if (event.affectsConfiguration('airk.mcp')) { window.mcp.refresh(); }
            if (event.affectsConfiguration('airk.appearance')) { window.changed(); }
        }));
    void configureMcpRouting(line => window.log(line));
    const ready = window.start().catch(error => { window.log(`AIRK discovery: ${errorOf(error).code}`); });
    return {
        getServerDefinitions: async () => { await ready; return window.mcp.definitions(); },
        whenReady: () => ready,
        prepareForUpdate: async () => window.dispose(),
    };
}
