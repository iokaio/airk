// SPDX-License-Identifier: Apache-2.0
//! Composition root of the split extension (plan §8, §10.3). The extension
//! reaches the AIRK Service only through the verified `airk` (I2) found by
//! the install pointer (I4). It ships no native runtime. An explicit user choice may acquire and run
//! the verified official installer; management lives in the admin
//! pages (`airk open`).
import * as vscode from 'vscode';
import * as path from 'node:path';
import * as os from 'node:os';
import { randomUUID } from 'node:crypto';
import { retireLegacyShim } from './legacyShim';
import { BootstrapAdmissionChanged, bootstrapPrerequisites, InstallerBootstrap, nativeCompletionMatches, type BootstrapAdmission, type BootstrapChoice, type BootstrapOutcome, type BootstrapPrerequisite, type SetupFailure } from './airkctl/bootstrap/controller';
import { SystemInstaller } from './airkctl/bootstrap/system';
import { targetOf } from './airkctl/bootstrap/release';
// Name index modules explicitly: the isolated update loader resolves only `x`, `x.js` and
// `x.json` (extensionUpdateLoader.ts), and the packager applies the same rule.
import { Airkctl, AirkctlCommandError, DOWNLOAD_URL, errorOf, type AirkctlState } from './airkctl/index';
import { systemVerifyHost } from './airkctl/verify';
import { AirkctlExplorerHost, projectRows } from './airkctl/features/explorerHost';
import { AdminOpener, desktopFallback, type AdminTarget } from './airkctl/features/adminOpener';
import { firstUnmet, setupReadiness, type SetupFacts, type SetupRow } from './setupReadiness';
import type { ManagementSetupView } from './management/pageState';
import { observeSetupAgent, observeSetupFolder, observeSetupIndex, setupProjectName, SetupObservationReader } from './setupObservation';
import { RecentSetupProjects, type RecentSetupProject } from './recentSetupProjects';
import { ADMIN_PAGES, type AdminPage } from './explorerContracts';
import { ACTION_LABELS, guidance } from './airkctl/status/guidance';
import {
    agentEndpoint, connectAgent, connectionUrl, listAgents, repairAgents,
    agentEntries, agentActionErrors, sameAgentEntry, removeAgentEntries, requireEntryRemoval,
    retiredStdioWithoutIndex, sweepWithoutService, defaultFor, workspaceDefaults, workspaceDefaultEntries,
    type Client, type RemovedEntry,
} from './airkctl/agents/index';
import { refusalOf } from './airkctl/features/windowAgents';
import { agentConnectHookOutcome, agentConnectRefusalGuidance, agentConnectReview } from './managementStatus';
import { nativeExecutionAllowed, nativeExecutionFromInspection, setNativeExecutionGate } from './nativeGate';
import { registerWorkbenchVscode } from './workbench/index';
import type { WindowStep } from './workbench/contracts';
import { STEP_COMMANDS, windowStep } from './workbenchSetupStep';
import { registerManagementVscode } from './management/index';
import type { CopilotRegistration } from './management/contracts';
import { HostResultPanel } from './management/impact/resultPanel';
import type { ResultSummary } from './management/impact/resultData';
import { presentError } from './errorCatalog';
import { AGENT_CATALOG } from './agentCatalog';
import { textIndexCounts } from './indexProgress';

/** User scope only: a workspace cannot turn native execution back on. */
function nativeExecutionSetting(): boolean {
    return nativeExecutionFromInspection(vscode.workspace.getConfiguration('airk').inspect<boolean>('runtime.nativeExecution'));
}
const REMOVED_ENTRIES_KEY = 'airk.agents.removedWithoutService';
const INSTALL_PENDING_KEY = 'airk.installation.pending';
/** (U110) Whether this workspace asked the extension to provide AIRK to VS Code (opt-in, as the earlier per-connection choice was). */
const VSCODE_PROVIDE_KEY = 'airk.vscodeMcp.provide';
const guidanceLabels = { ...ACTION_LABELS, 'airk.management2.agents': 'Open Agents', 'airk.management2.workspace': 'Open Projects',
    'airk.reviewSetupAttempt': 'Review setup attempt', 'airk.showSetup': 'Show Setup' } as const;
type HostAction = keyof typeof guidanceLabels;
const serviceActions = ['airk.management2.service', 'airk.checkAgain'] as const;
const agentActions = ['airk.management2.agents'] as const;
const scopeActions = ['airk.management2.workspace'] as const;
const setupRecovery = ['airk.reviewSetupAttempt', 'airk.installationInstructions'] as const;
type SetupAttemptMarker = { id: string; failure?: SetupFailure; installerExited: boolean };
function setupAttemptMarker(value: unknown): SetupAttemptMarker | undefined {
    if (!value || typeof value !== 'object' || Array.isArray(value)) return undefined;
    const marker = value as Partial<SetupAttemptMarker>;
    return typeof marker.id === 'string' && marker.id.length > 0 && typeof marker.installerExited === 'boolean'
        && (marker.failure === undefined || Object.hasOwn(setupFailureMessage, marker.failure))
        ? marker as SetupAttemptMarker : undefined;
}
function sameSetupAttemptMarker(left: SetupAttemptMarker, right: unknown): boolean {
    const marker = setupAttemptMarker(right);
    return marker?.id === left.id && marker.failure === left.failure && marker.installerExited === left.installerExited;
}
function observesInstallation(state: AirkctlState): boolean {
    return state.kind === 'not_installed' || state.kind === 'ready' || state.kind === 'stopped' || state.kind === 'incompatible' || state.kind === 'refused';
}
type SetupAttemptCopy = { readonly summary: string; readonly heading: string; readonly explanation: string };
const setupFailureMessage: Readonly<Record<SetupFailure, SetupAttemptCopy>> = {
    'installer-stopped': {
        summary: 'AIRK Service installation stopped before completion.',
        heading: 'Installer stopped',
        explanation: 'The installer stopped before it could confirm completion. Check again or install manually.',
    },
    'completion-unconfirmed': {
        summary: 'AIRK Service installation could not be confirmed.',
        heading: 'Setup completion is unconfirmed',
        explanation: 'The installer exited, but AIRK could not verify that this installation completed.',
    },
    'health-unconfirmed': {
        summary: 'AIRK Service was not confirmed ready after installation.',
        heading: 'Service health is unconfirmed',
        explanation: 'The installer finished. AIRK could not confirm that the installed service was verified and running.',
    },
    interrupted: {
        summary: 'AIRK Service installation was interrupted.',
        heading: 'Setup was interrupted',
        explanation: 'AIRK could not confirm the installation outcome. Check again or install manually.',
    },
};
const unknownSetupAttempt: SetupAttemptCopy = {
    summary: 'AIRK could not confirm how the setup attempt ended.',
    heading: 'Setup outcome unknown',
    explanation: 'AIRK cannot confirm that this installer exited. Check again or install manually. The setup attempt stays recorded.',
};
function escapeSetupHtml(value: string): string {
    return value.replace(/[&<>"']/g, character => ({
        '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;',
    })[character]!);
}
const setupPanelStyles = [
    'body{font:var(--vscode-font-size,13px)/1.45 var(--vscode-font-family,system-ui);margin:0;color:var(--vscode-editor-foreground);background:var(--vscode-editor-background)}',
    'main{max-width:680px;padding:24px}h1{font-size:1.65em;line-height:1.25;margin:0 0 10px}h2{font-size:1em;margin:0 0 4px}p{margin:0 0 10px}',
    '.outlined{border:1px solid var(--vscode-widget-border,var(--vscode-contrastBorder,var(--vscode-editorWidget-border)));border-radius:4px;margin:12px 0;padding:12px}',
    '.row{display:flex;align-items:flex-start;gap:9px}.row + .row{margin-top:10px;padding-top:10px;border-top:1px solid var(--vscode-widget-border,var(--vscode-editorWidget-border))}.row p{margin:0}.warning{color:var(--vscode-editorWarning-foreground);flex:none}.warning svg{width:16px;height:16px;display:block}',
    '.actions{display:flex;gap:8px;flex-wrap:wrap;margin-top:12px}.row button{margin-top:6px}button{font:inherit;min-height:28px;padding:3px 10px;color:var(--vscode-button-secondaryForeground);background:var(--vscode-button-secondaryBackground);border:1px solid var(--vscode-button-border,transparent);border-radius:2px}',
    'button.primary:enabled{color:var(--vscode-button-foreground);background:var(--vscode-button-background)}button:hover:enabled{background:var(--vscode-button-secondaryHoverBackground)}button.primary:hover:enabled{background:var(--vscode-button-hoverBackground)}',
    'button:focus-visible{outline:1px solid var(--vscode-focusBorder);outline-offset:2px}button:disabled{color:var(--vscode-disabledForeground)}.reason{color:var(--vscode-descriptionForeground);margin-top:10px}',
].join('\n');
const warningIcon = '<span class="warning" aria-hidden="true"><svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-linejoin="round"><path d="M8 2 15 14H1L8 2Z M8 6v4 M8 11.5v1"/></svg></span>';

function setupPage(title: string, content: string, nonce: string, script: string): string {
    return '<!doctype html><html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">'
        + '<meta http-equiv="Content-Security-Policy" content="default-src \'none\'; style-src \'unsafe-inline\'; script-src \'nonce-' + nonce + '\'">'
        + '<style>' + setupPanelStyles + '</style></head><body><main><h1>' + title + '</h1>' + content
        + '</main><script nonce="' + nonce + '">const vscode=acquireVsCodeApi();' + script + '</script></body></html>';
}
function setupAttemptHtml(copy: SetupAttemptCopy | undefined, clearEnabled: boolean, reason: string, nonce: string): string {
    const summary = copy?.summary ?? 'The setup attempt was cleared. Check again before trying installation.';
    const card = copy ? '<section class="outlined row">' + warningIcon + '<div><h2>' + escapeSetupHtml(copy.heading)
        + '</h2><p>' + escapeSetupHtml(copy.explanation) + '</p></div></section>' : '';
    return setupPage('Review Setup Attempt', '<p>' + escapeSetupHtml(summary) + '</p>' + card
        + '<div class="actions"><button class="primary" id="check-again">Check again</button>'
        + '<button id="install-manually">Install manually</button><button id="clear-attempt"'
        + (clearEnabled ? '' : ' disabled') + '>Clear this attempt</button></div>'
        + (reason ? '<p class="reason" role="status">' + escapeSetupHtml(reason) + '</p>' : ''), nonce,
        'for(const [id,type] of [["check-again","setup.check-again"],["install-manually","setup.install-manually"],["clear-attempt","setup.clear-attempt"]])document.getElementById(id).addEventListener("click",()=>vscode.postMessage({type}));');
}
type PrerequisiteAction = { readonly label: string; readonly command?: HostAction };
type PrerequisiteRow = BootstrapPrerequisite & { readonly action: PrerequisiteAction };
const prerequisiteAction: Readonly<Record<BootstrapPrerequisite['id'], PrerequisiteAction>> = {
    trusted: { label: 'Manage Workspace Trust', command: 'airk.manageWorkspaceTrust' },
    native_allowed: { label: 'Enable Native Execution', command: 'airk.enableNativeExecution' },
    supported: { label: 'Install manually', command: 'airk.installationInstructions' },
    setup_inactive: { label: 'Review Setup Attempt', command: 'airk.reviewSetupAttempt' },
    absence: { label: 'Check again' },
};

const prerequisiteCopy: Readonly<Record<BootstrapPrerequisite['id'], readonly [heading: string, note: string]>> = {
    trusted: ['Trust this workspace', 'AIRK is paused until you trust this workspace.'],
    native_allowed: ['Enable native execution', 'Native execution is off in your user settings.'],
    supported: ['Use manual installation on this host', 'Automatic installation is unavailable on this host.'],
    setup_inactive: ['Review the current setup attempt', 'Another AIRK setup operation is active.'],
    absence: ['Check for AIRK Service', 'AIRK has not checked for an existing installation on this host.'],
};
function installPrerequisitesHtml(rows: readonly PrerequisiteRow[], checking: boolean, failed: boolean, nonce: string): string {
    const content = rows.map(row => {
        const [heading, note] = prerequisiteCopy[row.id];
        const found = row.id === 'absence' && Boolean(row.action.command);
        const disabled = checking && row.action.command !== 'airk.installationInstructions' ? ' disabled' : '';
        return '<div class="row">' + warningIcon + '<div><h2>' + escapeSetupHtml(found ? 'AIRK Service is installed' : heading)
            + '</h2><p>' + escapeSetupHtml(found ? row.message : note) + '</p><button data-prerequisite="' + row.id + '"' + disabled + '>'
            + escapeSetupHtml(row.action.label) + '</button></div></div>';
    }).join('');
    const status = checking ? 'Checking the current AIRK installation…'
        : failed ? 'AIRK could not check the current installation. Check again to continue.'
        : rows.length ? 'Automatic installation needs these changes before it can continue.'
        : 'Automatic installation is available.';
    const checkAgain = ((failed || rows.some(row => row.id !== 'supported')) && !rows.some(row => !row.action.command))
        ? '<button id="recheck"' + (checking ? ' disabled' : '') + '>Check again</button>' : '';
    return setupPage('Install AIRK Service', '<p role="status">' + status + '</p>'
        + (content ? '<section class="outlined">' + content + '</section>' : '')
        + '<div class="actions">' + checkAgain + '<button class="primary" id="automatic"'
        + (checking || failed || rows.length ? ' disabled' : '') + '>Download and install automatically</button></div>', nonce,
        'document.querySelectorAll("[data-prerequisite]").forEach(button=>button.addEventListener("click",()=>vscode.postMessage({type:"setup.prerequisite",id:button.dataset.prerequisite})));'
        + 'document.getElementById("recheck")?.addEventListener("click",()=>vscode.postMessage({type:"setup.recheck"}));'
        + 'document.getElementById("automatic").addEventListener("click",()=>vscode.postMessage({type:"setup.automatic"}));');
}
const agentLabels: Readonly<Record<string, string>> = {
    claude: 'Claude Code', codex: 'Codex', copilot: 'Copilot', gemini: 'Gemini CLI',
    antigravity: 'Antigravity', cursor: 'Cursor', roo: 'Roo Code', junie: 'Junie',
};

function stateMessage(state: AirkctlState): string {
    switch (state.kind) {
        case 'unverified': return 'AIRK Service could not be verified. Review the installation.';
        case 'incompatible': return `AIRK Service ${state.airkctlVersion} and extension ${state.extensionVersion} are incompatible. Review the installed versions.`;
        case 'refused': return presentError(state.error, { action: 'check AIRK Service', dispatch: 'read' }).message;
        case 'not_installed': return 'AIRK Service is not installed.';

        default: return guidance(state).message;
    }
}

interface SetupStatus {
    readonly state: AirkctlState;
    readonly starting: boolean;
    readonly action: string | undefined;
    readonly message: string;
    readonly rows?: readonly SetupRow[];
    readonly folderOpen?: boolean;
    readonly nextAction?: { title: string; command: string };
    readonly complete?: boolean;
    readonly expanded?: boolean;
    readonly checking?: boolean;
    readonly indexing?: boolean;
    readonly outdated?: boolean;
    readonly recent?: readonly RecentSetupProject[];
    readonly recentUnavailable?: boolean;
}

function setupSidebarItem(label: string, command?: string, icon?: string, args?: string[]): vscode.TreeItem {
    return {
        label,
        ...(icon ? { iconPath: new vscode.ThemeIcon(icon) } : {}),
        ...(command ? { command: { title: label, command, ...(args && { arguments: args }) } } : {}),
    } as vscode.TreeItem;
}

type SetupSidebarRow = vscode.TreeItem & { readonly children?: readonly SetupSidebarRow[] };

function registerSetupSidebar(current: () => SetupStatus, onDidChange: vscode.Event<void>,
    visibility: (visible: boolean) => void): vscode.Disposable {
    const group = (label: string, children: readonly SetupSidebarRow[]): SetupSidebarRow =>
        ({ label, id: label, collapsibleState: vscode.TreeItemCollapsibleState.Expanded, children });
    const provider: vscode.TreeDataProvider<SetupSidebarRow> = {
        onDidChangeTreeData: onDidChange,
        getTreeItem: item => item,
        getChildren: item => {
            if (item) return [...(item.children ?? [])];
            const snapshot = current();
            const { state, starting, action, message } = snapshot;
            const service = starting ? 'AIRK Service is starting'
                : state.kind === 'stopped' ? 'AIRK Service is not running'
                : state.kind === 'ready' ? 'AIRK Service is running' : message.replace(/[.]$/, '');
            const trusted = vscode.workspace.isTrusted;
            const execution = nativeExecutionAllowed();
            const status = setupSidebarItem(service, starting || state.kind === 'ready' ? undefined : action,
                starting ? 'sync~spin' : state.kind === 'ready' ? 'check' : 'circle-outline');
            const baseRows = [
                ...(state.kind === 'stopped' ? [setupSidebarItem('AIRK Service is installed', undefined, 'check')] : []),
                status,
                setupSidebarItem(trusted ? 'Workspace is trusted' : 'Workspace trust needed',
                    undefined, trusted ? 'check' : 'shield'),
                setupSidebarItem(execution ? 'Native execution is on' : 'Native execution is off',
                    undefined, execution ? 'check' : 'shield'),
            ];
            const rows = (snapshot.rows ?? []).map(row => {
                const label = row.id === 'R5' && row.state === 'next' ? (snapshot.folderOpen ? 'No folder indexed' : 'No folder is open.')
                    : row.id === 'R6' && row.state === 'waiting' ? snapshot.outdated ? 'Indexing progress' : 'Text indexing is in progress'
                    : row.id === 'R8' && row.state === 'done' ? 'Project available'
                    : (row.state === 'done' ? row.label : row.sentence).replace(/[.]$/, '');
                return setupSidebarItem(label, undefined, row.state === 'done' ? 'check' : 'circle-outline');
            });
            const setup = state.kind === 'ready' ? [
                setupSidebarItem(message, undefined, snapshot.outdated ? 'warning'
                    : snapshot.complete ? 'check' : snapshot.checking || snapshot.indexing ? 'sync~spin' : 'info'),
                ...(snapshot.outdated && !snapshot.indexing
                    ? [setupSidebarItem('Setup information may be out of date.', undefined, 'warning')] : []),
                ...(snapshot.complete ? [setupSidebarItem(snapshot.expanded ? 'Hide setup' : 'Show setup',
                    'airk.toggleSetupDetails', snapshot.expanded ? 'chevron-down' : 'chevron-right')] : []),
                ...(snapshot.nextAction ? [setupSidebarItem(snapshot.nextAction.title, snapshot.nextAction.command)] : []),
                ...(!snapshot.complete || snapshot.expanded ? [...baseRows, ...rows] : []),
            ] : baseRows;
            return [
                group('Setup', setup),
                group('Open', [
                    setupSidebarItem('Open Workbench', 'airk.workbench2.open', 'search'),
                    setupSidebarItem('Open Management', 'airk.management2.open', 'settings-gear'),
                    setupSidebarItem('Help', 'airk.management2.help', 'question'),
                ]),
                group('Recent projects', [
                    ...(snapshot.recent?.map(row => setupSidebarItem(row.name, 'airk.workbench2.open', 'folder', [row.id])) ?? []),
                    ...(snapshot.recentUnavailable || state.kind !== 'ready'
                        ? [setupSidebarItem('Recent projects appear when AIRK Service is running.')]
                        : !snapshot.recent ? [setupSidebarItem('Checking recent projects…')]
                        : !snapshot.recent.length ? [setupSidebarItem('No recent projects.')] : []),
                ]),
            ];
        },
    };
    const view = vscode.window.createTreeView('airk.workbenchLauncher', { treeDataProvider: provider });
    visibility(view.visible);
    return vscode.Disposable.from(view, view.onDidChangeVisibility(event => visibility(event.visible)));
}
function statusAction(state: AirkctlState): readonly [command: string | undefined, instruction: string] {
    switch (state.kind) {
        case 'ready': return ['airk.workbench2.open', 'Click to open AIRK Workbench.'];
        case 'not_installed': return ['airk.downloadService', 'Click to install AIRK Service.'];
        case 'stopped': return ['airk.serviceStart', 'Click to start AIRK Service.'];
        case 'gated': return state.reason === 'workspace_untrusted'
            ? ['airk.manageWorkspaceTrust', 'Click to manage workspace trust.']
            : ['airk.enableNativeExecution', 'Click to enable native execution.'];
        case 'unverified':
        case 'incompatible':
        case 'refused': return ['airk.management2.service', 'Click to open Service and recovery.'];
        case 'checking': return [undefined, 'Wait for the check to finish.'];
        case 'updating': return [undefined, 'Wait for installation to finish.'];
    }
}

function automaticInstallLocations(target: string): { program: string; indexes: string; state: string; cache: string; logs: string } {
    const home = os.userInfo().homedir;
    if (target.endsWith('windows-msvc')) {
        const root = path.win32.join(process.env.LOCALAPPDATA || path.win32.join(home, 'AppData', 'Local'), 'AIRK Service');
        return {
            program: path.win32.join(root, 'program'),
            indexes: path.win32.join(root, 'data', 'indexes'),
            state: path.win32.join(root, 'state', 'service'),
            cache: path.win32.join(root, 'cache', 'service'),
            logs: path.win32.join(root, 'logs', 'service'),
        };
    }
    if (target.endsWith('apple-darwin')) {
        const support = path.posix.join(home, 'Library/Application Support/AIRK');
        return {
            program: path.posix.join(support, 'program'),
            indexes: path.posix.join(support, 'data/indexes'),
            state: path.posix.join(support, 'state/service'),
            cache: path.posix.join(home, 'Library/Caches/AIRK/service'),
            logs: path.posix.join(home, 'Library/Logs/AIRK/service'),
        };
    }
    const xdg = (configured: string | undefined, fallback: string) =>
        configured && path.posix.isAbsolute(configured) ? configured : path.posix.join(home, fallback);
    return {
        program: path.posix.join(home, '.local/lib/airk-service'),
        indexes: path.posix.join(xdg(process.env.XDG_DATA_HOME, '.local/share'), 'airk/indexes'),
        state: path.posix.join(xdg(process.env.XDG_STATE_HOME, '.local/state'), 'airk/service'),
        cache: path.posix.join(xdg(process.env.XDG_CACHE_HOME, '.cache'), 'airk/service'),
        logs: path.posix.join(xdg(process.env.XDG_STATE_HOME, '.local/state'), 'airk/service-logs'),
    };
}

export class SplitExtension implements vscode.Disposable {
    readonly output = vscode.window.createOutputChannel('AIRK');
    readonly status = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Left, 50);
    readonly airkctl: Airkctl;
    readonly host: AirkctlExplorerHost;
    readonly admin: AdminOpener;
    readonly bootstrap: InstallerBootstrap;
    readonly definitions = new vscode.EventEmitter<void>();
    readonly setupChanged = new vscode.EventEmitter<void>();
    private starting = false;
    private readonly setupReader: SetupObservationReader;
    private readonly recentProjects: RecentSetupProjects;
    private recentSetupRows?: readonly RecentSetupProject[];
    private recentSetupRead?: Promise<void>;
    private recentSetupKey?: string;
    private recentSetupUnavailable = false;
    private recentSetupReadAt = -Infinity;
    private setupExpanded = false;
    private setupScopeIndex?: string;
    private setupTreeVisible = false;
    /** Editor pages that show setup now: Management and the Workbench each say so for themselves. */
    private readonly setupEditors = new Set<'management' | 'workbench'>();
    private setupContexts?: string;
    private lastNotified?: string;
    private installDeferred = false;
    private installCommandActive = false;
    private installReview?: { panel: vscode.WebviewPanel; update(admission: BootstrapAdmission): void };
    private attemptReview?: { panel: vscode.WebviewPanel; refresh(): Promise<void> };
    private setupAttemptId?: string;
    private disposed = false;
    private bootstrapProgress?: vscode.Progress<{message?:string}>;
    private readonly subscriptions: vscode.Disposable[] = [];

    constructor(private readonly context: vscode.ExtensionContext) {
        const version = String(context.extension?.packageJSON?.version ?? '0.0.0');
        const development = context.extensionMode !== vscode.ExtensionMode.Production;
        const verifyHost = systemVerifyHost(development);
        // Test seam (plan §8.2): a test host injects a fixture installation by
        // naming its home folder. Honored only in Test mode, never in production.
        const fixtureHome = context.extensionMode === vscode.ExtensionMode.Test ? process.env.AIRK_TEST_INSTALL_HOME : undefined;
        this.airkctl = new Airkctl({
            clientVersion: version,
            verifyHost: fixtureHome && path.isAbsolute(fixtureHome) ? { ...verifyHost, home: fixtureHome } : verifyHost,
            gate: () => !vscode.workspace.isTrusted ? 'workspace_untrusted' : !nativeExecutionAllowed() ? 'native_execution_disabled' : undefined,
            session: { label: (vscode.workspace.name ?? 'VS Code window').slice(0, 128) },
            log: line => this.output.appendLine(line),
            beforeCheck: () => this.observePendingSetup(),
        });
        const target = targetOf(process.platform,process.arch);
        const installer = new SystemInstaller(version,target ?? 'unsupported',line => {if(!this.disposed){this.output.appendLine(line);}},message=>this.bootstrapProgress?.report({message}));
        this.bootstrap = new InstallerBootstrap({
            admission: async () => this.bootstrapAdmission(await this.airkctl.check()),
            manual: async () => { await vscode.env.openExternal(vscode.Uri.parse(DOWNLOAD_URL)); },
            discover: signal => installer.discover(signal),
            review: async offer => {
                const mac = offer.target.endsWith('apple-darwin');
                const osLabel = offer.target.endsWith('windows-msvc') ? 'Windows' : mac ? 'macOS' : 'Linux';
                const architecture = offer.target.startsWith('aarch64-') ? 'Arm64' : 'x64';
                const size = (offer.bytes / (1024 * 1024)).toFixed(1);
                const folders = automaticInstallLocations(offer.target);
                this.output.appendLine('AIRK setup offer from the official iokaio/airk release with verified build provenance.');
                this.output.appendLine(offer.signature === 'unsigned_digest' ? 'Linux installer integrity uses the release digest.'
                    : 'The platform publisher signature will be verified before the installer runs.');
                for (const [name, folder] of Object.entries(folders)) this.output.appendLine('AIRK setup ' + name + ' folder: ' + folder);
                this.output.appendLine('Automatic setup adds no certificate trust. If an older installation requires reset acknowledgement, setup stops.');
                const detail = [
                    'Installs AIRK Service ' + offer.version + ' for this account on ' + osLabel + ' (' + architecture + '), ' + size + ' MiB, verified official release.',
                    'Folders: ' + folders.program + '. Choose manual installation to pick other folders.',
                    mac ? 'Starts once. macOS login startup is skipped.' : 'Starts at sign-in.',
                ].join('\n');
                return await vscode.window.showWarningMessage('Install AIRK Service ' + offer.version + '?',
                    { modal: true, detail }, 'Download and install') === 'Download and install';
            },
            downloadAndVerify: (offer,signal) => installer.downloadAndVerify(offer,signal),
            execute: (image,signal) => installer.execute(image,signal, () => this.admitInstallerLaunch(signal)),
            confirmNativeSuccess: async (installer,_signal) => {
                if(this.disposed){return false;}
                await this.airkctl.check();
                const installed=this.airkctl.installation?.record;
                if (!installed || installed.version!==installer.offer.version || installed.target!==installer.offer.target ||
                    installed.executables.airk.sha256!==installer.images.serviceSha256 || installed.executables.airkctl.sha256!==installer.images.cliSha256) {return false;}
                const observation=await this.airkctl.oneShotJson(['service','setup-receipt']);
                return nativeCompletionMatches(observation,{operationId:installed.installed_by.operation_id,installId:installed.install_id});
            },
            rediscoverAndHealth: async () => {
                if(this.disposed){return false;}
                await this.airkctl.check(); await this.host.refresh(false);
                return this.airkctl.state.kind === 'ready';
            },
            stage:message=>this.bootstrapProgress?.report({message}),
            result: outcome => this.setupResult(outcome),
        });
        this.admin = new AdminOpener({
            open: args => this.airkctl.openAdmin(args),
            // Never receives the sign-in URL: the opener logs page and outcome only.
            log: line => this.output.appendLine(line),
        });
        this.host = new AirkctlExplorerHost(context, this.airkctl, this.output);
        this.recentProjects = new RecentSetupProjects(context.globalState);
        this.setupReader = new SetupObservationReader({
            folder: folder => observeSetupFolder(this.airkctl.session, folder),
            index: id => observeSetupIndex(this.airkctl.session, id),
            agent: folder => observeSetupAgent(this.airkctl.session, folder),
            changed: () => this.updateSetup(),
        });
        const scope = this.host.windowScope?.onDidChange(() => {
            this.updateSetup();
            const indexId = this.host.windowScope.readRoute?.()?.indexId;
            if (!indexId || indexId === this.setupScopeIndex) return;
            this.setupScopeIndex = indexId;
            if (indexId !== this.setupReader.observation.indexId) this.refreshSetup(true);
        });
        if (scope) this.subscriptions.push(scope);
        this.updateStatus(this.airkctl.state);
        this.status.show();
        this.subscriptions.push(this.output, this.status, this.definitions, this.setupChanged, this.host,
            this.airkctl.onDidChangeState(state => this.stateChanged(state)));
    }

    private hasPendingSetup(): boolean {
        const value = this.context.globalState.get<unknown>(INSTALL_PENDING_KEY);
        return value !== undefined && value !== false;
    }

    private bootstrapAdmission(state: AirkctlState): BootstrapAdmission {
        return {
            discovery: state.kind === 'not_installed' ? 'absent' : state.kind === 'ready' || state.kind === 'stopped' ? 'installed' : 'unknown',
            supported: Boolean(targetOf(process.platform, process.arch)) && !vscode.env.remoteName,
            trusted: vscode.workspace.isTrusted,
            nativeAllowed: nativeExecutionAllowed(),
            setupActive: state.kind === 'updating' || this.hasPendingSetup(),
        };
    }

    private async admitInstallerLaunch(signal: AbortSignal): Promise<void> {
        const admission = this.bootstrapAdmission(await this.airkctl.check());
        if (bootstrapPrerequisites(admission).length) throw new BootstrapAdmissionChanged(admission);
        signal.throwIfAborted();
        const marker: SetupAttemptMarker = { id: randomUUID(), installerExited: false };
        const storage = this.context.globalState;
        await storage.update(INSTALL_PENDING_KEY, marker);
        if (!sameSetupAttemptMarker(marker, storage.get(INSTALL_PENDING_KEY))) {
            throw new BootstrapAdmissionChanged({ ...admission, setupActive: true });
        }
        // The storage write yielded. Check the live gates again before starting the process.
        const trusted = vscode.workspace.isTrusted;
        const nativeAllowed = nativeExecutionAllowed();
        if (!trusted || !nativeAllowed || signal.aborted) {
            await storage.update(INSTALL_PENDING_KEY, undefined);
            signal.throwIfAborted();
            throw new BootstrapAdmissionChanged({ ...admission, trusted, nativeAllowed });
        }
        this.setupAttemptId = marker.id;
    }

    private observePendingSetup(): ((state: AirkctlState) => Promise<void>) | undefined {
        if (this.disposed || this.bootstrapProgress || this.setupAttemptId) return;
        const storage = this.context.globalState;
        const value = storage.get<unknown>(INSTALL_PENDING_KEY);
        const marker = setupAttemptMarker(value);
        if (value !== true && !marker) return;
        return async state => {
            if (state.kind !== 'ready' || this.disposed || this.bootstrapProgress || this.setupAttemptId) return;
            const current = storage.get<unknown>(INSTALL_PENDING_KEY);
            if (marker ? !sameSetupAttemptMarker(marker, current) : current !== true) return;
            try {
                await storage.update(INSTALL_PENDING_KEY, undefined);
                this.refreshAttemptReview();
            } catch (error) {
                this.output.appendLine('AIRK setup attempt could not be cleared: ' + errorOf(error).code);
            }
        };
    }

    private refreshAttemptReview(): void {
        void this.attemptReview?.refresh().catch(error => {
            this.output.appendLine('AIRK setup review: ' + errorOf(error).code);
        });
    }

    private async setupResult(outcome: BootstrapOutcome): Promise<void> {
        const id = this.setupAttemptId;
        this.setupAttemptId = undefined;
        const marker = setupAttemptMarker(this.context.globalState.get<unknown>(INSTALL_PENDING_KEY));
        if (marker && marker.id === id) {
            if (outcome.kind === 'failed') {
                await this.context.globalState.update(INSTALL_PENDING_KEY,
                    { id, failure: outcome.failure, installerExited: outcome.installerExited });
            } else if (outcome.kind === 'ready') {
                await this.context.globalState.update(INSTALL_PENDING_KEY, undefined);
            }
        }
        if (this.disposed) return;
        if (id) this.refreshAttemptReview();
        if (outcome.kind === 'refused' && outcome.admission) {
            this.output.appendLine('AIRK installation: ' + outcome.detail);
            this.reviewInstallPrerequisites(outcome.admission);
            return;
        }
        if (outcome.kind === 'failed' || outcome.kind === 'refused') {
            this.output.appendLine('AIRK installation: ' + outcome.detail);
            if (outcome.kind === 'failed' && this.hasPendingSetup()) {
                this.notify('error', 'AIRK Service installation could not be confirmed. Review the last setup attempt.', setupRecovery);
            } else {
                this.notify('error', 'AIRK Service installation could not start. Review your installation options.',
                    ['airk.management2.service', 'airk.installationInstructions']);
            }
        } else if (outcome.kind === 'ready') {
            const location = this.airkctl.installation?.pointer.program;
            this.notify('info', location ? 'AIRK Service is ready in ' + location + '.' : 'AIRK Service is installed and ready.',
                ['airk.management2.service']);
        }
    }

    async clearSetupAttempt(selected?: SetupAttemptMarker): Promise<boolean> {
        if (this.disposed) return false;
        const observed = setupAttemptMarker(this.context.globalState.get<unknown>(INSTALL_PENDING_KEY));
        if (!observed?.installerExited || !observed.failure || (selected && !sameSetupAttemptMarker(selected, observed))) return false;
        const state = await this.airkctl.check();
        if (this.disposed || !observesInstallation(state) || !sameSetupAttemptMarker(observed,
            this.context.globalState.get<unknown>(INSTALL_PENDING_KEY))) return false;
        await this.context.globalState.update(INSTALL_PENDING_KEY, undefined);
        return true;
    }
    private reviewInstallPrerequisites(initial: BootstrapAdmission): void {
        if (this.disposed) return;
        if (this.installReview) {
            this.installReview.panel.reveal();
            this.installReview.update(initial);
            return;
        }
        const panel = vscode.window.createWebviewPanel('airk.installPrerequisites', 'Install AIRK Service',
            vscode.ViewColumn.Active, { enableScripts: true, localResourceRoots: [] });
        const nonce = Buffer.from(randomUUID()).toString('base64');
        let panelOpen = true;
        let admission = initial;
        let checking = false;
        let failed = false;
        const rows = (): PrerequisiteRow[] => bootstrapPrerequisites(admission).map(problem => {
            if (problem.id === 'setup_inactive' && !this.hasPendingSetup()) {
                return { ...problem, action: { label: 'Check again' } };
            }
            if (problem.id === 'absence' && admission.discovery === 'installed') {
                const stopped = this.airkctl.state.kind === 'stopped';
                return { ...problem, action: stopped ? { label: 'Start AIRK Service', command: 'airk.serviceStart' }
                    : { label: 'Review Service', command: 'airk.management2.service' } };
            }
            return { ...problem, action: prerequisiteAction[problem.id] };
        });
        const render = () => {
            if (panelOpen && !this.disposed) panel.webview.html = installPrerequisitesHtml(rows(), checking, failed, nonce);
        };
        const recheck = async () => {
            if (checking) return;
            checking = true;
            failed = false;
            render();
            try { admission = this.bootstrapAdmission(await this.airkctl.check()); }
            catch (error) {
                failed = true;
                this.output.appendLine('AIRK setup admission: ' + errorOf(error).code);
            } finally {
                checking = false;
                render();
            }
        };
        const listener = panel.webview.onDidReceiveMessage(async message => {
            if (!panelOpen || this.disposed || !message || typeof message !== 'object') return;
            switch (message.type) {
                case 'setup.prerequisite': {
                    const row = rows().find(item => item.id === message.id);
                    if (!row) return;
                    const command = row.action.command;
                    if (checking && command !== 'airk.installationInstructions') return;
                    if (command) await vscode.commands.executeCommand(command);
                    else await recheck();
                    break;
                }
                case 'setup.recheck': await recheck(); break;
                case 'setup.automatic':
                    if (checking || failed || bootstrapPrerequisites(admission).length) return;
                    panel.dispose();
                    await this.installService('automatic');
                    break;
            }
        });
        this.installReview = { panel, update: next => {
            if (checking) return;
            admission = next;
            failed = false;
            render();
        } };
        panel.onDidDispose(() => {
            panelOpen = false;
            if (this.installReview?.panel === panel) this.installReview = undefined;
            listener.dispose();
        });
        render();
    }

    async reviewSetupAttempt(): Promise<void> {
        if (this.disposed) return;
        if (this.attemptReview) {
            this.attemptReview.panel.reveal();
            await this.attemptReview.refresh();
            return;
        }
        if (!this.hasPendingSetup()) {
            this.notify('info', 'There is no setup attempt to review in this window.', ['airk.showSetup']);
            return;
        }
        const panel = vscode.window.createWebviewPanel('airk.setupAttempt', 'Review Setup Attempt', vscode.ViewColumn.Active,
            { enableScripts: true, localResourceRoots: [] });
        const nonce = Buffer.from(randomUUID()).toString('base64');
        let panelOpen = true;
        let checking = false;
        let eligible: SetupAttemptMarker | undefined;
        const present = (copy: SetupAttemptCopy | undefined, reason = '') => {
            if (panelOpen && !this.disposed) panel.webview.html = setupAttemptHtml(copy, Boolean(eligible), reason, nonce);
        };
        const refresh = async (explicit = false): Promise<void> => {
            if (checking || !panelOpen || this.disposed) return;
            eligible = undefined;
            const readAttempt = () => {
                const value = this.context.globalState.get<unknown>(INSTALL_PENDING_KEY);
                const marker = setupAttemptMarker(value);
                const pending = value !== undefined && value !== false;
                const running = marker !== undefined && marker.id === this.setupAttemptId && !marker.installerExited;
                const failure = marker?.installerExited ? marker.failure : undefined;
                const copy = !pending ? undefined : running ? {
                    ...setupFailureMessage['health-unconfirmed'],
                    explanation: 'AIRK is waiting for the installer to finish before it can check the service.',
                } : failure ? setupFailureMessage[failure] : unknownSetupAttempt;
                return { marker, running, failure, copy };
            };
            const { marker, failure, copy } = readAttempt();
            const provedExit = marker && failure;
            let failed = false;
            if (explicit || provedExit) {
                checking = true;
                present(copy, 'Checking the current AIRK installation…');
                try {
                    if (observesInstallation(await this.airkctl.check()) && provedExit && sameSetupAttemptMarker(marker,
                        this.context.globalState.get<unknown>(INSTALL_PENDING_KEY))) eligible = marker;
                } catch (error) {
                    failed = true;
                    this.output.appendLine('AIRK setup review: ' + errorOf(error).code);
                } finally { checking = false; }
            }
            const current = readAttempt();
            const reason = eligible ? '' : current.running
                ? 'An AIRK installer is still running. Wait for it to finish, then check again.'
                : failed && current.copy ? 'AIRK could not check the current installation. Check again or install manually.'
                : current.failure ? 'AIRK could not confirm the current installation state. Check again before clearing this attempt.' : '';
            present(current.copy, reason);
        };
        const listener = panel.webview.onDidReceiveMessage(async message => {
            if (!panelOpen || this.disposed || !message || typeof message !== 'object') return;
            switch (message.type) {
                case 'setup.check-again': await refresh(true); break;
                case 'setup.install-manually': await vscode.commands.executeCommand('airk.installationInstructions'); break;
                case 'setup.clear-attempt': {
                    if (!eligible || checking) return;
                    const selected = eligible;
                    checking = true;
                    eligible = undefined;
                    let cleared = false;
                    try {
                        cleared = await this.clearSetupAttempt(selected);
                    } catch (error) {
                        this.output.appendLine('AIRK setup review: ' + errorOf(error).code);
                    } finally { checking = false; }
                    if (cleared) present(undefined);
                    else await refresh();
                    break;
                }
            }
        });
        this.attemptReview = { panel, refresh };
        panel.onDidDispose(() => {
            panelOpen = false;
            if (this.attemptReview?.panel === panel) this.attemptReview = undefined;
            listener.dispose();
        });
        await refresh();
    }

    get startingService(): boolean {
        return this.starting && this.airkctl.state.kind === 'stopped';
    }

    private setupFolder(): string | undefined {
        return vscode.workspace.workspaceFolders?.find(folder => folder.uri.scheme === 'file')?.uri.fsPath;
    }

    managementSetup(): ManagementSetupView<SetupFacts> {
        const folderOpen = Boolean(this.setupFolder());
        const starting = this.startingService;
        if (this.airkctl.state.kind !== 'ready' || !vscode.workspace.isTrusted || !nativeExecutionAllowed()) {
            return { folderOpen, starting, checking: false, outdated: false, facts: {} };
        }
        const observed = this.setupReader.observation;
        const scope = this.host?.windowScope;
        const selection = scope?.managementSelection();
        const route = scope?.readRoute?.();
        const scopeChecked = selection || (route && route.state !== 'checking');
        const windowScopeReady = observed.indexId && scopeChecked
            ? Boolean(selection?.index_ids.includes(observed.indexId)
                && selection.project_ids.some(id => observed.projectIds?.includes(id))) : undefined;
        const projectId = windowScopeReady && selection?.project_ids.find(id => observed.projectIds?.includes(id));
        const projectName = projectId && scope?.searchScopeChoices?.()?.projects.find(row => row.id === projectId)?.name;
        return {
            folderOpen, starting, checking: observed.checking, outdated: observed.outdated,
            ...(typeof projectName === 'string' ? { projectName } : {}),
            meaningSearch: observed.meaningSearch, connectedAgent: observed.connectedAgent,
            facts: { indexCount: folderOpen ? observed.indexCount : 0,
                textReady: observed.textReady, textFilesDone: observed.textFilesDone, textFilesTotal: observed.textFilesTotal,
                vectorsReady: observed.vectorsReady, projectHasIndex: observed.projectHasIndex, windowScopeReady,
                agentConnected: observed.agentConnected },
        };
    }

    /** What the Workbench of this window still needs, from the same reads as the Setup view. */
    workbenchStep(): WindowStep | undefined {
        const scope = this.host?.windowScope, folder = this.setupFolder();
        return windowStep(this.airkctl.state, this.managementSetup(), { trusted: vscode.workspace.isTrusted,
            searchable: Boolean(scope?.managementSelection()) || scope?.readRoute?.()?.state === 'workspace',
            ...(folder ? { folder: path.basename(folder) } : {}) });
    }

    sidebarStatus(state = this.airkctl.state): SetupStatus {
        const base = { state, starting: this.startingService, action: statusAction(state)[0], message: stateMessage(state) };
        if (state.kind !== 'ready' || !this.setupReader) return base;
        const { folderOpen, checking, outdated, facts } = this.managementSetup();
        const observed = { ...facts, checking, outdated };
        const rows = setupReadiness({ ...facts, host: 'vscode', installed: true, serviceRunning: true,
            workspaceTrusted: vscode.workspace.isTrusted, nativeExecution: nativeExecutionAllowed() });
        const first = firstUnmet(rows);
        const commands: Partial<Record<SetupRow['id'], string>> = {
            R3: 'airk.manageWorkspaceTrust', R4: 'airk.enableNativeExecution', R5: 'airk.setupAddFolder',
            R6: 'airk.setupViewProgress', R8: 'airk.management2.workspace',
        };
        const command = first && commands[first.id];
        const title = first?.id === 'R5' && !folderOpen ? 'Add a folder' : first?.action?.label;
        const nextAction = command && title ? { title, command }
            : observed.outdated ? { title: 'Check again', command: 'airk.checkAgain' } : undefined;
        const indexing = first?.id === 'R6' && observed.textReady === 'building';
        const counts = textIndexCounts(observed.textFilesDone, observed.textFilesTotal);
        const count = counts === undefined ? undefined : counts + ' files.';
        const indexingMessage = observed.outdated
            ? 'Indexing progress may be out of date.' + (count ? ' Last reported: ' + count : '')
            : 'AIRK is reading this folder.' + (count ? ' ' + count : '');
        const message = !first ? 'AIRK is set up.' : indexing ? indexingMessage
            : first.id === 'R5' && !folderOpen ? 'AIRK Service is running. Add a folder to begin.'
            : first.id === 'R8' && observed.projectHasIndex === false ? 'Text search is ready, but no project covers this folder.'
            : first.state === 'not_known' && observed.checking ? 'Checking AIRK Service and setup.' : first.sentence;
        return { ...base, message, folderOpen, rows: rows.filter(row => row.id === 'R5' || row.id === 'R6' || row.id === 'R8'),
            action: !first ? 'airk.workbench2.open' : indexing ? 'airk.setupViewProgress' : 'airk.showSetup',
            complete: !first, expanded: this.setupExpanded, nextAction, checking: observed.checking, indexing,
            outdated: observed.outdated, recent: this.recentSetupRows, recentUnavailable: this.recentSetupUnavailable };
    }

    setSetupVisible(visible: boolean): void {
        this.setupTreeVisible = visible;
        this.setupReader.setVisible(this.setupTreeVisible || this.setupEditors.size > 0);
        if (visible && this.setupReader.observation.textReady !== 'building') this.refreshSetup();
    }

    setEditorSetupVisible(visible: boolean, editor: 'management' | 'workbench' = 'management'): void {
        if (this.setupEditors.has(editor) === visible) return;
        if (visible) this.setupEditors.add(editor); else this.setupEditors.delete(editor);
        this.setupReader.setVisible(this.setupTreeVisible || this.setupEditors.size > 0);
        if (visible && this.setupReader.observation.textReady !== 'building') this.refreshSetup();
    }

    toggleSetupDetails(): void {
        if (!this.sidebarStatus().complete) return;
        this.setupExpanded = !this.setupExpanded;
        this.setupChanged.fire();
    }

    async setupAddFolder(open: (folder: string) => Promise<void>): Promise<void> {
        await this.requireReady();
        const current = this.setupFolder();
        const chosen = current ? undefined : (await vscode.window.showOpenDialog({
            canSelectFiles: false, canSelectFolders: true, canSelectMany: false, openLabel: 'Choose folder',
        }))?.[0];
        const folder = current ?? (chosen?.scheme === 'file' ? chosen.fsPath : undefined);
        if (!folder) return;
        if (chosen) await this.requireReady('folder-picked');
        await open(folder);
    }

    setupWindowFocusChanged(focused: boolean): void {
        this.setupReader.setFocused(focused);
        if (!focused) return;
        if (this.setupReader.observation.textReady !== 'building') this.refreshSetup();
    }

    async setupIndexFocus() {
        const index = this.setupReader.observation.indexId;
        const owner = this.host.windowScope;
        const selection = owner?.managementSelection();
        const identity = owner?.searchScopeSummary().scopeIdentity;
        const project = selection?.project_ids.find(id => this.setupReader.observation.projectIds?.includes(id));
        if (!index || !project || !selection?.index_ids.includes(index) || !identity) return;
        if (!owner.searchScopeChoices()) await owner.loadChoices();
        const choices = owner.searchScopeChoices();
        if (index !== this.setupReader.observation.indexId || identity !== owner.searchScopeSummary().scopeIdentity
            || choices?.revision !== selection.expected_catalog_revision || !choices.indexes.some(row => row.id === index)) return;
        return { index, project, revision: selection.expected_catalog_revision, identity };
    }

    async rememberWorkbenchProject(id: string, name: string): Promise<void> {
        await this.recentProjects.rememberOpened(id, name);
        this.refreshSetup(true);
    }

    refreshSetup(explicit = false): void {
        if (!this.setupReader || this.disposed) return;
        const ready = this.airkctl.state.kind === 'ready' && vscode.workspace.isTrusted && nativeExecutionAllowed();
        const key = ready ? (this.airkctl.installation?.identity ?? 'ready') : undefined;
        const folder = this.setupFolder();
        void this.setupReader.refresh(key && JSON.stringify([key, folder]), folder, explicit);
        if (key !== this.recentSetupKey) {
            this.recentSetupKey = key;
            this.recentSetupReadAt = -Infinity;
            this.recentSetupRead = undefined;
            this.recentSetupRows = undefined;
            this.recentSetupUnavailable = false;
        }
        if (!key || this.recentSetupRead || (!explicit && Date.now() - this.recentSetupReadAt < 30_000)) return;
        if (!this.recentProjects.hasProjects()) {
            if (!this.recentSetupRows || this.recentSetupRows.length || this.recentSetupUnavailable) {
                this.recentSetupRows = [];
                this.recentSetupUnavailable = false;
                this.updateSetup();
            }
            return;
        }
        this.recentSetupReadAt = Date.now();
        const current = () => !this.disposed && this.recentSetupKey === key && this.recentSetupRead === read;
        const read: Promise<void> = this.recentProjects.validate(id => setupProjectName(this.airkctl.session, id), current)
            .then(rows => {
                if (!current()) return;
                this.recentSetupRows = rows;
                this.recentSetupUnavailable = false;
            })
            .catch(() => { if (current()) this.recentSetupUnavailable = true; })
            .finally(() => {
                if (!current()) return;
                this.recentSetupRead = undefined;
                this.updateSetup();
            });
        this.recentSetupRead = read;
    }

    private updateSetup(state = this.airkctl.state): void {
        if (this.disposed) return;
        this.updateStatus(state);
        this.setupChanged.fire();
        const observed = this.setupReader?.observation;
        const indexed = state.kind === 'ready' && observed?.textReady === 'ready';
        const connected = state.kind === 'ready' && observed?.agentConnected === true;
        const contexts = JSON.stringify([indexed, connected]);
        if (this.setupContexts === contexts) return;
        this.setupContexts = contexts;
        void vscode.commands.executeCommand('setContext', 'airk.setup.indexed', indexed);
        void vscode.commands.executeCommand('setContext', 'airk.setup.agentConnected', connected);
    }

    private updateStatus(state: AirkctlState): void {
        if (this.starting && state.kind === 'stopped') {
            this.status.text = '$(sync~spin) AIRK Service starting';
            this.status.tooltip = 'AIRK is starting the installed service. Wait for the service check to finish.';
            this.status.command = undefined;
            return;
        }
        const advice = guidance(state);
        if (state.kind === 'ready' && this.setupReader) {
            const setup = this.sidebarStatus(state);
            this.status.text = setup.complete ? '$(search) AIRK' : setup.indexing
                ? (setup.outdated ? '$(warning)' : '$(sync~spin)') + ' AIRK: indexing' : '$(search) AIRK: set up';
            const click = setup.complete ? 'Click to open AIRK Workbench.' : setup.indexing
                ? 'Click to view indexing progress.' : 'Click to show AIRK setup.';
            this.status.tooltip = [setup.message, setup.outdated && !setup.indexing ? 'Setup information may be out of date.' : undefined, click]
                .filter(Boolean).join(' ');
            this.status.command = setup.action;
            return;
        }
        const [command, action] = statusAction(state);
        this.status.text = advice.status;
        this.status.tooltip = stateMessage(state) + ' ' + action;
        this.status.command = command;
    }

    private stateChanged(state: AirkctlState): void {
        const advice = guidance(state);
        const setupPending = this.hasPendingSetup();
        this.refreshSetup();
        this.updateSetup(state);
        void vscode.commands.executeCommand('setContext', 'airk.nativeCommandsAvailable', state.kind === 'ready');
        void vscode.commands.executeCommand('setContext', 'airk.serviceState', state.kind);
        void vscode.commands.executeCommand('setContext', 'airk.freshSetupAvailable', state.kind === 'not_installed' && !setupPending);
        this.definitions.fire();
        if (state.kind === 'not_installed') { void this.sweep(); }
        if (state.kind === 'ready') { void this.retireStdioEntries(); }
        // Notify once per distinct state; the site opens only on a user action.
        const key = JSON.stringify([state.kind, 'code' in state ? state.code : undefined, 'reason' in state ? state.reason : undefined]);
        // The waiting command presents its own outcome after this fresh check.
        if (this.starting || this.airkctl.checkingForCommand || advice.severity === 'none' || key === this.lastNotified) { return; }
        this.lastNotified = key;
        if (state.kind === 'not_installed' && setupPending) {
            this.notify('warning', 'Review the previous AIRK setup attempt before trying again.', setupRecovery);
        } else if (state.kind === 'not_installed' && this.installDeferred) { return; }
        else if (state.kind === 'not_installed' && targetOf(process.platform, process.arch) && !vscode.env.remoteName) {
            void vscode.window.showInformationMessage('AIRK Service is not installed. Choose how to install it.',
                'Download and install automatically','Install manually','Not now').then(choice => {
                if (choice) { return this.installService(choice === 'Download and install automatically' ? 'automatic' : choice === 'Install manually' ? 'manual' : 'defer'); }
            }).then(undefined,error=>this.output.appendLine(String(error)));
        } else { this.notify(advice.severity, stateMessage(state), advice.actions.filter(action => action !== 'airk.showExtensionOutput')); }
    }
    notify(severity: 'info' | 'warning' | 'error', message: string, actions: readonly HostAction[]): void {
        const show = severity === 'error' ? vscode.window.showErrorMessage : severity === 'warning' ? vscode.window.showWarningMessage : vscode.window.showInformationMessage;
        void Promise.resolve(show(`AIRK: ${message}`, ...actions.map(action => guidanceLabels[action]))).then(choice => {
            const action = actions.find(item => guidanceLabels[item] === choice);
            if (action) { return vscode.commands.executeCommand(action); }
        }).then(undefined, error => this.output.appendLine(String(error)));
    }

    async installService(selected?: BootstrapChoice): Promise<void> {
        if (selected === 'defer') {
            this.installDeferred = true;
            await this.bootstrap.choose('defer');
            return;
        }
        if (selected === 'manual') {
            await this.bootstrap.choose('manual');
            return;
        }
        if (this.installCommandActive) {
            this.notify('info', 'Automatic AIRK setup is already running.', []);
            return;
        }
        this.installCommandActive = true;
        try {
            await this.offerInstall(selected);
        } finally {
            this.installCommandActive = false;
        }
    }

    private async offerInstall(selected?: 'automatic'): Promise<void> {
        const admission = this.bootstrapAdmission(await this.airkctl.check());
        if (bootstrapPrerequisites(admission).length) {
            this.reviewInstallPrerequisites(admission);
            return;
        }
        const choice = selected ? { value: selected } : await vscode.window.showQuickPick([
            { label: 'Download and install automatically', value: 'automatic' as const },
            { label: 'Install manually', value: 'manual' as const },
            { label: 'Not now', value: 'defer' as const },
        ], { title: 'Install AIRK Service', placeHolder: 'Nothing downloads until you review and confirm automatic installation.' });
        if (choice?.value==='defer') {this.installDeferred=true; await this.bootstrap.choose('defer');}
        if (choice?.value === 'automatic') {
            this.installDeferred=false;
            await vscode.window.withProgress({location:vscode.ProgressLocation.Notification,title:'AIRK: Installing service',cancellable:true},async (_progress,token) => {
                this.bootstrapProgress=_progress;
                const subscription=token.onCancellationRequested(()=>{this.bootstrap.cancel();this.bootstrapProgress?.report({message:'Cancellation requested. Setup already running may continue; check status before retrying.'});});
                try { await this.bootstrap.choose('automatic'); } finally { subscription.dispose();this.bootstrapProgress=undefined; }
            });
        } else if (choice) { await this.bootstrap.choose(choice.value); }
    }

    async start(explicit = false): Promise<void> {
        await this.airkctl.check();
        if (process.platform === 'win32' && !vscode.env.remoteName && vscode.workspace.isTrusted
            && nativeExecutionAllowed() && this.airkctl.installation) {
            const storage = this.context.globalStorageUri.fsPath;
            try {
                if (await retireLegacyShim(storage)) {
                    const collection = this.context.environmentVariableCollection;
                    const entry = collection.get('PATH');
                    const bin = path.join(storage, 'service-cli', 'bin');
                    if (entry?.type === vscode.EnvironmentVariableMutatorType.Prepend && entry.value.toLowerCase() === (bin + ';').toLowerCase()) {
                        collection.delete('PATH');
                    }
                }
            } catch (error) {
                this.output.appendLine('AIRK terminal command: ' + String(error));
                this.notify('warning', 'VS Code could not remove the old AIRK terminal command. Integrated terminals may still use it. '
                    + 'Review the current installation in Service and recovery before using AIRK in a terminal.', ['airk.management2.service']);
            }
        }
        await this.host.refresh(false);
        this.refreshSetup(explicit);
    }
    folders(): string[] {
        return (vscode.workspace.workspaceFolders ?? []).filter(folder => folder.uri.scheme === 'file').map(folder => folder.uri.fsPath);
    }

    private agentReport(severity: 'info' | 'warning', title: string, summary: ResultSummary, result: unknown): void {
        const show = severity === 'info' ? vscode.window.showInformationMessage : vscode.window.showWarningMessage;
        const snapshot = this.folders().join('\0');
        const current = () => !this.disposed && vscode.workspace.isTrusted && this.folders().join('\0') === snapshot;
        void Promise.resolve(show('AIRK: ' + summary.status, 'Open Agents', 'Review details')).then(choice => {
            if (choice === 'Open Agents') return vscode.commands.executeCommand('airk.management2.agents');
            if (choice === 'Review details' && current()) {
                const pending = 'Opening the connection report…';
                const panel = new HostResultPanel(title, pending, current, { surface: 'management', page: 'agents' });
                panel.show({ phase: 'success', title, pending, summary, technical: { value: result, filename: 'airk-agents.json' } });
            }
        }).then(undefined, error => this.output.appendLine(String(error)));
    }

    private sweptAgentEntries(removed: RemovedEntry[], skipped: { file: string; reason: string }[]): void {
        if (!removed.length && !skipped.length) return;
        const total = removed.length;
        const status = [
            total ? `Removed ${total} retired AIRK agent ${total === 1 ? 'connection' : 'connections'}.` : '',
            skipped.length ? `Could not check ${skipped.length} agent configuration ${skipped.length === 1 ? 'file' : 'files'}.` : '',
        ].filter(Boolean).join(' ');
        this.agentReport(skipped.length ? 'warning' : 'info', 'Agent configuration check', {
            status,
            tables: [{ label: 'Affected configuration files', columns: ['Client', 'File', 'Outcome'], rows: [
                ...removed.map(entry => [agentLabels[entry.agent] ?? 'Agent', entry.file, 'Retired connection removed']),
                ...skipped.map(entry => ['Agent unavailable', entry.file, 'Could not check file']),
            ] }],
        }, { removed, skipped });
    }

    /** U12 / §8.4 "Service not found": remove recognized AIRK entries and record them. */
    private sweeping?: Promise<void>;
    sweep(): Promise<void> {
        if (!vscode.workspace.isTrusted || !vscode.workspace.getConfiguration('airk').get<boolean>('mcp.registrationEnabled', true)) { return Promise.resolve(); }
        this.sweeping ??= (async () => {
            const { removed, skipped } = await sweepWithoutService(this.folders());
            if (removed.length) {
                const previous = this.context.workspaceState.get<RemovedEntry[]>(REMOVED_ENTRIES_KEY, []);
                await this.context.workspaceState.update(REMOVED_ENTRIES_KEY, [...previous, ...removed].slice(-256));
            }
            this.sweptAgentEntries(removed, skipped);
        })().finally(() => { this.sweeping = undefined; });
        return this.sweeping;
    }

    /** §8.4 "Service found", U28: once per window, remove this window's
     * pre-split stdio AIRK entries (for example `airk-launcher.exe … mcp`)
     * whose folder has no index in the service, and record them. They can never
     * be served: the service is HTTP only. HTTP entries are left to
     * `airk agents`. */
    private stdioRetired?: Promise<void>;
    retireStdioEntries(): Promise<void> {
        if (!vscode.workspace.isTrusted || !vscode.workspace.getConfiguration('airk').get<boolean>('mcp.registrationEnabled', true)) { return Promise.resolve(); }
        this.stdioRetired ??= (async () => {
            const roots = projectRows(await this.airkctl.session.json(['projects'])).map(row => row.root);
            const { removed, skipped } = await sweepWithoutService(this.folders(), undefined, undefined, retiredStdioWithoutIndex(roots));
            if (removed.length) {
                const previous = this.context.workspaceState.get<RemovedEntry[]>(REMOVED_ENTRIES_KEY, []);
                await this.context.workspaceState.update(REMOVED_ENTRIES_KEY, [...previous, ...removed].slice(-256));
            }
            this.sweptAgentEntries(removed, skipped);
        })().catch(error => {
            // A failed attempt (service not answering yet) may run again on the next ready state.
            this.stdioRetired = undefined;
            this.notify('warning', 'AIRK could not check older agent connections.', agentActions);
            this.output.appendLine(`AIRK: retired agent entries were not checked: ${error instanceof Error ? error.message : String(error)}`);
        });
        return this.stdioRetired;
    }

    /** "Reconnect Coding Agents…" (U28): confirm repairs and retirement of stale entries separately. */
    async reconnectAgents(): Promise<void> {
        await this.requireReady();
        const projects = this.folders();
        const report = await listAgents(this.airkctl, projects, false) as Record<string, unknown>;

        let before;
        try { before = agentEntries(report); }
        catch (error) {
            this.agentReport('warning', 'Agent configuration check', {
                status: 'AIRK could not read the agent configuration inventory.',
            }, report);
            throw Object.assign(error instanceof Error ? error : new Error(String(error)), { alreadyNotified: true });
        }
        const retired = (entry: typeof before[number]) => entry.status === 'stdio_retired' || entry.status === 'stdio_missing_command';
        const reviewed = before.filter(retired);
        const findings = Array.isArray(report.findings) ? report.findings as Record<string, unknown>[] : [];
        if (!findings.length && !before.some(entry => entry.status === null) && !(report.blockers as unknown[]).length) {
            void vscode.window.showInformationMessage('AIRK: every recognized agent entry is current.'); return;
        }
        const affected = before.filter(entry => entry.status && entry.status !== 'ok');
        const repairable = affected.filter(entry => ['claude', 'codex', 'copilot'].includes(entry.agent)
            && ['https_endpoint_mismatch', 'https_unknown_connection', 'https_helper_missing'].some(status => status === entry.status));
        const describe = (entry: typeof before[number]) => `${agentLabels[entry.agent] ?? 'Agent'} · ${entry.serverKey} · ${entry.file}`;
        let repaired: unknown;
        if (repairable.length) {
            const choice = await vscode.window.showWarningMessage(
                'Repair agent connections?',
                { modal: true, detail: [`Connections to repair: ${repairable.length}`, ...repairable.map(describe),
                    ...(before.some(entry => entry.agent === 'codex' && entry.status === 'ok')
                        ? ['AIRK also updates short Codex timeouts in this workspace.'] : [])].join('\n') },
                'Repair connections',
            );
            if (choice !== 'Repair connections') return;
            repaired = await repairAgents(this.airkctl, projects);
        }

        const followups: string[][] = [];
        const recoveryCopies: string[][] = [];
        const nextStep = 'Open Agents to review this configuration, then reconnect if needed.';
        const followup = (target: string, file: string, outcome: string, guidance = nextStep) => {
            const row = [target, file, outcome, guidance];
            if (!followups.some(existing => existing.every((value, index) => value === row[index]))) followups.push(row);
        };
        const actionErrors = (receipt: unknown, operation: 'Repair' | 'Removal') => {
            const failures = agentActionErrors(receipt);
            const result = receipt as { actions: { file: string; serverKey: string; changed: boolean | null; error: string | null;
                recovery?: { message?: unknown; path?: unknown } | null }[]; blockers: { file?: string }[] };
            for (const action of result.actions) {
                if (action.error !== null) followup(action.serverKey, action.file, operation + ' could not be completed');
                const { recovery, file } = action;
                if (action.changed === true && action.error === null && typeof recovery?.message === 'string' && typeof recovery.path === 'string'
                    && !recoveryCopies.some(row => row[0] === operation && row[1] === file && row[3] === recovery.path)) {
                    recoveryCopies.push([operation, file, recovery.message, recovery.path]);
                }
            }
            for (const blocker of result.blockers) {
                followup('Agent configuration', blocker?.file ?? 'File unavailable', operation + ' was blocked');
            }
            return failures;
        };
        const errors = repaired === undefined ? [] : actionErrors(repaired, 'Repair');
        const after = repaired === undefined ? report : await listAgents(this.airkctl, projects, false) as Record<string, unknown>;

        let remaining;
        try { remaining = agentEntries(after); }
        catch (error) {
            this.agentReport('warning', 'Agent connection repair', {
                status: 'AIRK could not verify the repaired connections. Review the Agents list before trying again.',
            }, { before: report, repaired, after });
            throw Object.assign(error instanceof Error ? error : new Error(String(error)), { alreadyNotified: true });
        }
        if ((after.blockers as unknown[]).length || remaining.some(entry => entry.status === null)) {
            errors.push('AIRK could not check all agent configuration files.');
            for (const blocker of after.blockers as { file?: string }[]) {
                followup('Agent configuration', blocker?.file ?? 'File unavailable', 'File check could not be completed');
            }
            for (const entry of remaining.filter(entry => entry.status === null)) {
                followup(entry.serverKey, entry.file, 'Connection status could not be confirmed');
            }
        }
        const selected = reviewed.filter(entry => remaining.some(current => retired(current) && sameAgentEntry(entry, current)));
        for (const entry of reviewed.filter(entry => !selected.includes(entry))) {
            errors.push('A reviewed removal target changed or disappeared.');
            followup(entry.serverKey, entry.file, 'Entry changed or disappeared during review');
        }
        for (const entry of remaining.filter(entry => entry.status !== null && entry.status !== 'ok'
            && !selected.some(selectedEntry => sameAgentEntry(entry, selectedEntry)))) {
            errors.push(`${entry.file} / ${entry.serverKey} remains ${entry.status}; review it again.`);
            followup(entry.serverKey, entry.file, 'Connection still needs attention');
        }
        let removed: unknown, removalCheck: unknown, removalError = '';
        const kept = { title: 'Keep entries', isCloseAffordance: true };
        const remove = { title: 'Remove entries' };
        if (selected.length) {
            const choice = await vscode.window.showWarningMessage(
                'Remove retired agent connections?',
                { modal: true, detail: [`Connections to remove if unchanged: ${selected.length}`, ...selected.map(describe)].join('\n') },
                remove, kept,
            );
            if (choice === remove) {
                try {
                    requireEntryRemoval(this.airkctl);
                } catch {
                    removalError = 'Update AIRK Service to remove reviewed connections.';
                    errors.push(removalError);
                    for (const entry of selected) followup(entry.serverKey, entry.file, 'Removal is unavailable', removalError);
                }
                if (!removalError) {
                    try {
                        removalCheck = await listAgents(this.airkctl, projects, false);
                        const fresh = agentEntries(removalCheck);
                        const stable = selected.filter(entry => fresh.some(current => retired(current) && sameAgentEntry(entry, current)));
                        for (const entry of selected.filter(entry => !stable.includes(entry))) {
                            errors.push('A removal target changed while awaiting confirmation.');
                            followup(entry.serverKey, entry.file, 'Entry changed before removal');
                        }
                        if (stable.length) {
                            removed = await removeAgentEntries(this.airkctl, projects, stable);
                            errors.push(...actionErrors(removed, 'Removal'));
                        }
                    } catch (error) {
                        errors.push(error instanceof Error ? error.message : String(error));
                        removalError = 'AIRK could not confirm removal. Review the current agent connections.';
                        for (const entry of selected) followup(entry.serverKey, entry.file, 'Removal could not be confirmed');
                    }
                }
            } else if (repaired === undefined && !errors.length) {
                return;
            }
        }
        const nowCurrent = (entry: typeof before[number]) => remaining.some(row => row.agent === entry.agent
            && row.file === entry.file && row.serverKey === entry.serverKey && row.status === 'ok'
            && row.containerPath.join('\0') === entry.containerPath.join('\0'));
        const repairedRows = repairable.filter(nowCurrent);
        const clients = [...new Set(repairedRows.map(entry => agentLabels[entry.agent] ?? 'Agent'))].join(', ');
        const removedActions = removed && typeof removed === 'object' && 'actions' in removed && Array.isArray(removed.actions)
            ? removed.actions.filter(action => action?.changed === true && action.error === null) : [];
        const isRemoved = (entry: typeof before[number]) => removedActions.some(action => action.file === entry.file && action.serverKey === entry.serverKey);
        const status = [
            repairedRows.length ? `Repaired ${repairedRows.length} agent ${repairedRows.length === 1 ? 'connection' : 'connections'} (${clients}).` : '',
            removedActions.length ? `Removed ${removedActions.length} retired ${removedActions.length === 1 ? 'connection' : 'connections'}.` : '',
            selected.length && removedActions.length < selected.length ? 'Some retired connections are still in place.' : '',
            repairedRows.length ? 'Restart running agents to reconnect.' : '',
            removalError || (!findings.length && errors.length ? 'AIRK could not check all agent configuration files.'
                : errors.length ? 'Agent connection review is incomplete. Review the remaining connections.' : ''),
        ].filter(Boolean).join(' ') || 'No agent connections changed.';
        this.agentReport(errors.length ? 'warning' : 'info', 'Agent connection repair', {
            status,
            facts: [{ label: 'Unresolved checks', value: followups.length }],
            tables: [{ label: 'Reviewed connections', columns: ['Client', 'Connection', 'Configuration file', 'Observation'],
                rows: affected.map(entry => [agentLabels[entry.agent] ?? 'Agent', entry.serverKey, entry.file,
                    isRemoved(entry) ? 'Retired connection removed' : nowCurrent(entry) ? 'Connection current'
                        : selected.includes(entry) ? 'Retired connection still in place' : 'Review needed']) },
            ...(recoveryCopies.length ? [{ label: 'Recovery copies', columns: ['Action', 'Configuration file', 'Message', 'Recovery path'],
                rows: recoveryCopies }] : []),
            ...(followups.length ? [{ label: 'Follow-up checks', columns: ['Connection', 'Configuration file', 'Outcome', 'Next step'],
                rows: followups }] : [])],
        }, { before: report, repaired, after, removalCheck, removed, unresolved: errors });
        if (errors.length) throw Object.assign(new Error(status), { alreadyNotified: true });
    }

    /** "Connect Coding Agent…" (U110): write the agent's entry for this folder with the endpoint URL and the
     * response-mode header only; agents choose their scope per call or use the workspace default. */
    async connectAgent(openFolderDefault: (folder: string) => Promise<void>): Promise<void> {
        await this.requireReady('connect');
        const folders = vscode.workspace.workspaceFolders?.filter(folder => folder.uri.scheme === 'file') ?? [];
        if (!folders.length) {
            this.notify('warning', 'Open a local folder to connect an agent to it.', agentActions);
            return;
        }
        const picked = folders.length === 1 ? { folder: folders[0] } : await vscode.window.showQuickPick(
            folders.map(folder => ({ label: folder.name, description: folder.uri.fsPath, folder })),
            { title: 'Choose a folder for the agent connection', matchOnDescription: true },
        );
        if (!picked) return;
        const folder = picked.folder.uri.fsPath;
        const installation = this.airkctl.installation?.pointer.install_id;
        const platform = process.platform === 'win32' ? 'windows' : process.platform === 'darwin' ? 'macos' : 'linux';
        const catalog = AGENT_CATALOG[platform];
        const choices = catalog.flatMap(({ display_name, connect_client }) => connect_client
            ? [{ label: display_name, client: connect_client }] : []);
        const client = await vscode.window.showQuickPick<{ label: string; client?: Client; description?: string }>([
            ...choices,
            { label: 'Open Agents', description: 'Other agents and manual setup' },
        ], { title: `Connect an agent to ${picked.folder.name}` });
        if (!client) return;
        if (!client.client) {
            await vscode.commands.executeCommand('airk.management2.agents');
            return;
        }
        const current = () => !this.disposed && vscode.workspace.isTrusted && nativeExecutionAllowed()
            && this.folders().includes(folder) && this.airkctl.state.kind === 'ready'
            && installation !== undefined && this.airkctl.installation?.pointer.install_id === installation;
        const verify = () => {
            if (current()) return true;
            this.notify('warning', 'The selected folder, workspace trust or AIRK installation changed. Choose the folder again.', agentActions);
            return false;
        };
        if (!verify()) return;
        const review = agentConnectReview(client.label);
        const choice = await vscode.window.showWarningMessage(review.title + '?', {
            modal: true,
            detail: [`Workspace folder: ${folder}`, review.entry, review.hooks].join('\n'),
        }, 'Connect');
        if (choice !== 'Connect' || !verify()) return;
        const checked = await this.airkctl.checkForCommand(true);
        if (checked.kind !== 'ready') {
            this.notifyUnavailable(checked);
            return;
        }
        if (!verify()) return;

        let result;
        try {
            result = await connectAgent(this.airkctl, client.client, folder) as {
                changed?: boolean;
                hooks?: { changed?: boolean; skipped?: string; reason?: string; detail?: string; recovery?: { message: string; path: string } };
                recovery?: { message: string; path: string };
            };
        } catch (error) {
            const refusal = refusalOf(error);
            const guidance = agentConnectRefusalGuidance(refusal?.reason);
            if (refusal && guidance) {
                const manual = refusal.reason === 'automatic_policy' || refusal.reason === 'recovery_copy_unavailable' ? refusal.manual : null;
                const choice = await vscode.window.showWarningMessage(
                    [guidance.title + '.', refusal.detail, guidance.nextStep].join(' '),
                    ...(manual ? ['Copy entry', 'Open Agents'] : ['Open Agents']));
                if (choice === 'Copy entry' && manual) await vscode.env.clipboard.writeText(manual.text);
                if (choice === 'Open Agents') await vscode.commands.executeCommand('airk.management2.agents');
                return;
            }
            if (errorOf(error).code !== 'scope_required') throw error;
            this.notify('warning', 'Choose what the folder can search in Projects, then try connecting again.', scopeActions);
            return;
        }
        this.refreshSetup(true);

        const connected = [
            result.changed === true ? `AIRK saved the ${client.label} connection for ${folder}. Restart the agent to connect.`
                : `The ${client.label} connection for ${folder} was already configured.`,
            result.hooks && agentConnectHookOutcome(result.hooks),
        ].filter(Boolean).join(' ');
        for (const copy of [result.recovery, result.hooks?.recovery]) {
            if (!copy?.message || !copy.path) continue;
            void Promise.resolve(vscode.window.showInformationMessage(copy.message, 'Copy recovery path')).then(choice =>
                choice === 'Copy recovery path' ? vscode.env.clipboard.writeText(copy.path) : undefined,
            ).catch(error => this.output.appendLine(String(error)));
        }
        try {
            const entries = workspaceDefaultEntries(await workspaceDefaults(this.airkctl));
            if (defaultFor(entries, folder)) {
                this.notify('info', connected, agentActions);
                return;
            }
        } catch (error) {
            this.output.appendLine('AIRK folder default: ' + errorOf(error).code);
            this.notify('info', connected + ' Check the folder default in Projects.', scopeActions);
            return;
        }
        const changed = (message = '') => this.notify('warning',
            message + 'The folder or AIRK readiness changed. Review the folder default in Projects.', scopeActions);
        if (!current()) { changed(connected + ' '); return; }
        const accept = 'Set folder default';
        if (await vscode.window.showInformationMessage(connected, accept, 'Not now') !== accept) return;
        if (!current()) { changed(); return; }
        await openFolderDefault(folder);
    }

    private copilotBlocker(requireOptIn = true): CopilotRegistration | undefined {
        if (!vscode.workspace.isTrusted) return { state: 'untrusted' };
        if (!vscode.workspace.getConfiguration('airk').get<boolean>('mcp.registrationEnabled', true))
            return { state: 'registration_disabled' };
        const installId = this.airkctl.installation?.pointer.install_id;
        if (this.disposed || !installId || this.airkctl.state.kind !== 'ready') return { state: 'service_not_ready' };
        if (!requireOptIn) return;
        const enabledFor = this.context.workspaceState.get<string>(VSCODE_PROVIDE_KEY);
        if (enabledFor === undefined) return { state: 'not_enabled' };
        if (enabledFor !== installId) return { state: 'installation_changed' };
    }

    /** VS Code MCP provider (§8.1, U110): the service's endpoint URL with the response-mode header; no credential. */
    async provideDefinitions(): Promise<vscode.McpHttpServerDefinition[]> {
        if (this.copilotBlocker()) return [];
        const installId = this.airkctl.installation?.pointer.install_id;
        let url: string | undefined;
        try { url = connectionUrl(await agentEndpoint(this.airkctl)); }
        catch (error) {
            this.output.appendLine(`AIRK MCP endpoint: ${errorOf(error).code}`);
            this.notify('warning', 'Copilot could not connect to AIRK Service.', agentActions);
            return [];
        }
        const state = this.airkctl.state;
        if (!url || state.kind !== 'ready' || this.copilotBlocker() || this.airkctl.installation?.pointer.install_id !== installId) return [];
        const mode = vscode.workspace.getConfiguration('airk').get<string>('mcp.responseMode', 'terse') === 'full' ? 'full' : 'terse';
        return [new vscode.McpHttpServerDefinition('AIRK', vscode.Uri.parse(url), { 'X-AIRK-Response-Mode': mode }, `${installId}:${state.version}:${url}:${mode}`)];
    }
    async copilotRegistration(): Promise<CopilotRegistration> {
        const blocker = this.copilotBlocker();
        if (blocker) return blocker;
        const definitions = await this.provideDefinitions();
        return this.copilotBlocker() ?? { state: definitions.length ? 'ready' : 'endpoint_unavailable' };
    }
    async manageVscodeMcp(): Promise<void> {
        await this.requireReady();
        const installId = this.airkctl.installation?.pointer.install_id;
        if (installId === undefined) { this.notify('warning', 'AIRK could not verify the installation for this window.', serviceActions); return; }
        if (this.copilotBlocker(false)) return;
        const current = this.context.workspaceState.get<string>(VSCODE_PROVIDE_KEY) === installId;
        const picked = await vscode.window.showQuickPick([
            { label: 'Make AIRK available to Copilot', description: current ? 'Current setting' : undefined, provide: true },
            { label: 'Disable the AIRK connection for Copilot', description: current ? undefined : 'Current setting', provide: false },
        ], { title: 'AIRK connection for Copilot in this window' });
        if (!picked || this.copilotBlocker(false) || this.airkctl.installation?.pointer.install_id !== installId) return;
        await this.context.workspaceState.update(VSCODE_PROVIDE_KEY, picked.provide ? installId : undefined);
        this.definitions.fire();
    }

    private notifyUnavailable(state: AirkctlState): void {
        const advice = guidance(state);
        this.notify(advice.severity === 'none' ? 'info' : advice.severity, stateMessage(state),
            advice.actions.length ? advice.actions : ['airk.showSetup']);
    }
    async requireReady(action?: 'connect' | 'folder-picked'): Promise<void> {
        const state = await this.airkctl.checkForCommand(action === 'folder-picked');
        if (state.kind === 'ready') return;
        const stoppedConnect = action === 'connect' && state.kind === 'stopped';
        const message = stoppedConnect ? 'AIRK Service is stopped. Start it before connecting a coding agent.' : stateMessage(state);
        if (stoppedConnect) {
            this.notify('info', message, ['airk.serviceStart']);
        } else {
            this.notifyUnavailable(state);
        }
        throw Object.assign(new Error(message), { alreadyNotified: true });
    }
    /** Open standalone AIRK Management in the default browser. */
    async openAdmin(target: AdminTarget = { page: 'overview' }): Promise<void> {
        const state = await this.airkctl.checkForCommand();
        if (state.kind !== 'ready' && state.kind !== 'stopped') {
            this.notifyUnavailable(state);
            return;
        }
        try {
            await this.admin.open(target);
        } catch (error) {
            const fallback = desktopFallback(errorOf(error));
            if (!fallback) throw error;
            void vscode.window.showErrorMessage(fallback);
        }
    }
    async startService(): Promise<boolean> {
        if (this.starting) {
            this.notify('info', 'AIRK Service is already starting.', []);
            return false;
        }
        this.starting = true;
        this.updateStatus(this.airkctl.state);
        this.setupChanged.fire();
        try {
            const state = await this.airkctl.check();
            if (state.kind !== 'stopped') {
                if (state.kind === 'ready') this.notify('info', 'AIRK Service is already running.', []);
                else this.notifyUnavailable(state);
                return false;
            }
            const result = await this.airkctl.start();
            if (result.class !== 'success') { throw new AirkctlCommandError(['service', 'start'], result); }
            await this.host.refresh(false);
            return true;
        } finally {
            this.starting = false;
            if (!this.disposed) {
                this.updateStatus(this.airkctl.state);
                this.setupChanged.fire();
            }
        }
    }

    dispose(): void {
        if (this.disposed) { return; }
        this.disposed = true;
        this.setupReader?.dispose();
        this.bootstrap.cancel();
        this.installReview?.panel.dispose();
        this.attemptReview?.panel.dispose();
        this.airkctl.dispose();
        for (const item of this.subscriptions.splice(0)) { item.dispose(); }
    }
}

let active: SplitExtension | undefined;
let settleWorkbench: (() => Promise<void>) | undefined;
export async function deactivate(): Promise<void> {
    const extension = active, settle = settleWorkbench;
    active = undefined;
    settleWorkbench = undefined;
    try { await settle?.(); } finally { extension?.dispose(); }
}

export async function activate(context: vscode.ExtensionContext): Promise<{ getServerDefinitions(): Promise<vscode.McpServerDefinition[]>; whenReady(): Promise<void>; workbenchOpen(): boolean; prepareForUpdate(): Promise<void> }> {
    setNativeExecutionGate(nativeExecutionSetting);
    const extension = new SplitExtension(context); active = extension;
    context.subscriptions.push(extension);
    const management = registerManagementVscode(context, extension.host, extension.airkctl,
        () => workbenchVscode.openFeedback(), (origin,text,label) => workbenchVscode.addScreenEvidence(origin,text,label), {
            registration: () => extension.copilotRegistration(),
            manage: () => extension.manageVscodeMcp(),
        }, {
            read: () => extension.managementSetup(),
            changed: extension.setupChanged.event,
            refresh: explicit => extension.refreshSetup(explicit),
            visible: visible => extension.setEditorSetupVisible(visible),
        });
    const workbenchVscode = registerWorkbenchVscode(context, extension.host, extension.airkctl, extension.output, management.focusIndex, {
        step: () => extension.workbenchStep(),
        changed: extension.setupChanged.event,
        visible: visible => extension.setEditorSetupVisible(visible, 'workbench'),
        next: async step => { const command = STEP_COMMANDS[step]; if (command) await vscode.commands.executeCommand(command); },
    }, root => management.openIndexSetup(root), (id, name) => extension.rememberWorkbenchProject(id, name));
    context.subscriptions.push(workbenchVscode,management);
    let settling: Promise<void> | undefined;
    const settle = () => settling ??= workbenchVscode.prepareForReload();
    settleWorkbench = settle;
    extension.setupWindowFocusChanged(vscode.window.state?.focused ?? false);
    context.subscriptions.push(registerSetupSidebar(() => extension.sidebarStatus(),
        extension.setupChanged.event, visible => extension.setSetupVisible(visible)));
    const safe = (name: string, action: (...args: unknown[]) => unknown) => async (...args: unknown[]) => {
        try { return await action(...args); }
        catch (error) {
            if ((error as { alreadyNotified?: unknown })?.alreadyNotified === true) {
                if (name === 'setupAgent' || name === 'reconnectAgents' || name === 'manageVscodeMcp' || name === 'setupAddFolder') return;
                if (name === 'serviceStart') return false;
                throw error;
            }
            const detail = errorOf(error);
            extension.output.appendLine(`AIRK ${name}: ${detail.code}`);
            if (name === 'serviceStart') {
                const presentation = presentError(detail, { action: 'start AIRK Service' });
                const reason = detail.code === 'service_start_failed' ? detail.message.trim() : '';
                const message = reason ? reason[0].toUpperCase() + reason.slice(1) : presentation.message;
                extension.notify('error', message + (/[.!?]$/.test(message) ? ' ' : '. ') + presentation.nextStep, serviceActions);
                return false;
            }
            if (name === 'setupAgent' || name === 'reconnectAgents' || name === 'manageVscodeMcp') {
                const actionName = name === 'setupAgent' ? 'connect the selected agent'
                    : name === 'reconnectAgents' ? 'repair the agent connections' : 'change the Copilot connection';
                const presentation = presentError(detail, { action: actionName });
                extension.notify('error', presentation.message + ' ' + presentation.nextStep, agentActions);
                if (name === 'reconnectAgents') return;
            } else {
                const presentation = presentError(detail, { action: 'complete the service action' });
                extension.notify('error', presentation.message + ' ' + presentation.nextStep, serviceActions);
            }
            throw error;
        }
    };
    const commands: Record<string, (...args: unknown[]) => unknown> = {
        // Status and explicit installation choices (§8.1 and §8.5).
        openAdmin: page => extension.openAdmin({ page: typeof page === 'string' && (ADMIN_PAGES as readonly string[]).includes(page) ? page as AdminPage : 'overview' }),
        serviceStart: () => extension.startService(),
        downloadService: () => extension.installService(),
        installationInstructions: () => vscode.env.openExternal(vscode.Uri.parse(DOWNLOAD_URL)),
        reviewSetupAttempt: () => extension.reviewSetupAttempt(),
        showSetup: () => vscode.commands.executeCommand('airk.workbenchLauncher.focus'),
        toggleSetupDetails: () => extension.toggleSetupDetails(),
        setupAddFolder: () => extension.setupAddFolder(management.openIndexSetup),
        setupViewProgress: async () => {
            try {
                const target = await extension.setupIndexFocus();
                if (target && management.focusIndex) {
                    await management.focusIndex('jobs', target);
                    return;
                }
            } catch (error) {
                extension.output.appendLine('AIRK index progress: ' + errorOf(error).code);
            }
            await vscode.commands.executeCommand('airk.management2.jobs');
        },
        checkAgain: () => extension.start(true),
        serviceConnect: () => extension.start(),
        enableNativeExecution: async () => { await vscode.workspace.getConfiguration('airk').update('runtime.nativeExecution', true, vscode.ConfigurationTarget.Global); await extension.start(); },
        manageWorkspaceTrust: () => vscode.commands.executeCommand('workbench.trust.manage'),
        showExtensionOutput: () => extension.output.show(false),
        // Agent connections through `airk agents …`.
        setupAgent: () => extension.connectAgent(management.openFolderDefault),
        reconnectAgents: () => extension.reconnectAgents(),
        manageVscodeMcp: () => extension.manageVscodeMcp(),
    };
    for (const [name, action] of Object.entries(commands)) { context.subscriptions.push(vscode.commands.registerCommand(`airk.${name}`, safe(name, action))); }
    if (vscode.lm?.registerMcpServerDefinitionProvider) {
        context.subscriptions.push(vscode.lm.registerMcpServerDefinitionProvider('airk.collections', {
            onDidChangeMcpServerDefinitions: extension.definitions.event,
            provideMcpServerDefinitions: () => extension.provideDefinitions(),
        }));
    }
    context.subscriptions.push(
        vscode.workspace.onDidChangeWorkspaceFolders(() => { void extension.start(); }),
        // U97: the read-only index library and "Create an index for this folder"
        // follow changes made in AIRK Admin when the window regains focus.
        vscode.window.onDidChangeWindowState(state => {
            extension.setupWindowFocusChanged(state.focused);
            if (state.focused && extension.airkctl.state.kind === 'ready') void extension.host.refresh(false);
        }),
        vscode.workspace.onDidGrantWorkspaceTrust(() => { void extension.start(); }),
        vscode.workspace.onDidChangeConfiguration(event => {
            if (event.affectsConfiguration('airk.runtime.nativeExecution')) { void extension.start(); }
            else if (event.affectsConfiguration('airk.mcp')) { extension.definitions.fire(); }
        }));
    const ready = extension.start().catch(error => {
            const detail = errorOf(error);
            const presentation = presentError(detail, { action: 'check AIRK Service', dispatch: 'read' });
            extension.output.appendLine(`AIRK service discovery: ${detail.code}`);
            extension.notify('error', presentation.message + ' ' + presentation.nextStep,
                ['airk.checkAgain', 'airk.showExtensionOutput']);
    });
    return {
        getServerDefinitions: async () => { await ready; return extension.provideDefinitions(); },
        whenReady: () => ready,
        workbenchOpen: () => workbenchVscode.isOpen(),
        prepareForUpdate: async () => { try { await settle(); } finally { extension.dispose(); } },
    };
}
