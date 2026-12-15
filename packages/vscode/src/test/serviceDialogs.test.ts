// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import Module from 'node:module';
import test from 'node:test';

const workspace = [{
    name: 'Northwind', uri: { scheme: 'file', fsPath: 'C:/fictional/northwind' },
}, {
    name: 'Coastal Atlas', uri: { scheme: 'file', fsPath: 'C:/fictional/coastal-atlas' },
}];
const folder = workspace[1].uri.fsPath;
const file = folder + '/.codex/config.toml';
const config = { agent: 'codex', scope: 'project', file, containerPath: ['mcp_servers'] };
const live = { ...config, transport: 'https', serverKey: 'airk-project', status: 'https_endpoint_mismatch',
    url: 'http://127.0.0.1:9/mcp', connectionId: 'ab'.repeat(16) };
const old = { ...config, transport: 'stdio', serverKey: 'airk-retired', status: 'stdio_retired', command: 'fictional-old' };
const other = { ...old, serverKey: 'airk-legacy' };

import { AirkctlCommandError } from '../airkctl/session';

function fixture(picks: string[], confirmations: boolean[] = [], stale = false, legacyFailure = false) {
    let connectFailure: AirkctlCommandError | undefined;
    let warningChoice: string | undefined;
    const warningActions: string[][] = [];
    const clipboard: string[] = [];
    const nativeCalls: string[][] = [];
    const quickPickLabels: string[][] = [];
    const openAgentsDescriptions: (string | undefined)[] = [];
    const modals: { message: string; detail: string; action: string }[] = [];
    const states: unknown[] = [];
    const notices: string[] = [];
    const information: string[][] = [];
    const warnings: [string, string][] = [];
    const commands: string[] = [];
    let informationChoice: string | (() => string | undefined) | undefined;
    let afterReview: (() => void) | undefined;
    const workspaceState = new Map<string, unknown>();
    const readyState = { kind: 'ready', capabilities: ['agents-entry-remove/1'], version: '1.9.1', disabled: [], signature: 'signed' };
    let serviceState: { kind: string } = readyState;
    let installId = 'verified-fictional-installation';
    let registrationEnabled = true;
    let endpointReply: () => unknown = () => ({ endpoint: { url: 'http://127.0.0.1:9821/mcp' } });
    let repaired = false;
    let definitions = 0;
    let setupHtml = '';
    const reviewTabs: string[] = [];
    let reveals = 0;
    const window = {
        showInformationMessage: async (...args: string[]) => {
            information.push(args);
            return typeof informationChoice === 'function' ? informationChoice() : informationChoice;
        },
        createWebviewPanel: (_type: string, title: string) => {
            reviewTabs.push(title);
            return {
            reveal() { reveals++; },
            dispose() {},
            onDidDispose: () => ({ dispose() {} }),
            webview: {
                set html(value: string) { setupHtml = value; },
                onDidReceiveMessage: () => ({ dispose() {} }),
            },
            };
        },
        showQuickPick: async (items: { label: string; description?: string }[]) => {
            quickPickLabels.push(items.map(item => item.label));
            for (const item of items) if (item.label === 'Open Agents') openAgentsDescriptions.push(item.description);
            const choice = picks.shift();
            return items.find(item => item.label === choice);
        },
        showWarningMessage: async (message: string, options: { modal: boolean; detail: string } | string, action: string | { title: string },
            dismiss?: { title: string; isCloseAffordance: boolean }) => {
            if (typeof options === 'string') {
                warnings.push([message, options]);
                warningActions.push([options, ...(typeof action === 'string' ? [action] : [])]);
                return warningChoice ?? options;
            }
            assert.equal(options.modal, true);
            modals.push({ message, detail: options.detail, action: typeof action === 'string' ? action : action.title });
            if (dismiss) assert.deepEqual(dismiss, { title: 'Keep entries', isCloseAffordance: true });
            afterReview?.();
            return confirmations.shift() ? action : dismiss;
        },
    };
    const setupDialogs: string[][] = [];
    Object.assign(window, {
        showErrorMessage: async (...args: string[]) => {
            setupDialogs.push(args);
            return 'Review setup attempt';
        },
    });
    const setupPanel: unknown[] = [];
    const editor = { window, ViewColumn: { Active: -1 }, workspace: { workspaceFolders: workspace, isTrusted: true,
        getConfiguration: () => ({ get: (key: string, fallback: unknown) => key === 'mcp.registrationEnabled' ? registrationEnabled : fallback }) },
        env: { clipboard: { writeText: async (value: string) => { clipboard.push(value); } } },
        commands: { executeCommand: async (command: string) => { commands.push(command); } },
        Uri: { parse: (value: string) => value },
        McpHttpServerDefinition: class {
            constructor(readonly label: string, readonly uri: string, readonly headers: unknown, readonly version: string) {}
        },
    };
    const loader = Module as unknown as { _load(name: string, ...args: unknown[]): unknown };
    const original = loader._load;
    loader._load = (name, ...args) => name === 'vscode' ? editor
        : name === './management/impact/resultPanel' ? { HostResultPanel: class {
            constructor(title: string, _pending: string, _current: unknown, page: unknown) { setupPanel.push({ title, page }); }
            show(state: unknown) { setupPanel.push(state); }
        } }
        : name === './legacyShim' && legacyFailure ? { retireLegacyShim: async () => { throw Error('fictional native failure'); } }
        : (name === './workbench/index' || name === './management/index') ? {} : original.call(loader, name, ...args);
    let ctor: typeof import('../serviceExtension').SplitExtension;
    try {
        delete require.cache[require.resolve('../serviceExtension')];
        ({ SplitExtension: ctor } = require('../serviceExtension'));
    } finally { loader._load = original; }

    const extension = Object.assign(Object.create(ctor.prototype), {
        host: { windowScope: { managementSelection: () => undefined } },
        airkctl: {
            get state() { return serviceState; },
            checkForCommand: async () => serviceState,
            check: async () => serviceState,
            get installation() { return { pointer: { install_id: installId } }; },
            session: { json: async (argv: string[]) => {
                nativeCalls.push(argv);
                switch (argv[1]) {
                    case 'list': {
                        const entries = repaired ? [{ ...live, status: 'ok' }, old,
                            stale ? { ...other, command: 'changed since review' } : other] : [live, old, other];
                        return { entries, blockers: [], findings: entries.filter(entry => entry.status !== 'ok') };
                    }
                    case 'repair':
                        repaired = true;
                        return { schema: 1, blockers: [], actions: [] };
                    case 'remove':
                        return { schema: 1, blockers: [], actions: [{ file, serverKey: old.serverKey, changed: true, error: null }] };
                    case 'connect':
                        if (connectFailure) throw connectFailure;
                        return { schema: 1, changed: true, hooks: { skipped: 'The hook file is unavailable.' },
                            recovery: { message: 'The recovery copy holds your earlier settings.', path: file + '.before' } };
                    case 'endpoint':
                        return endpointReply();
                    case 'defaults':
                        return { schema: 1, entries: [] };
                    default:
                        assert.fail('Unexpected native operation ' + argv[1]);
                }
            } },
        },
        context: { globalStorageUri: { fsPath: 'C:/fictional/extension' }, workspaceState: {
            get: (key: string) => workspaceState.get(key),
            update: async (key: string, value: unknown) => { workspaceState.set(key, value); states.push(value); },
        } },
        definitions: { fire: () => { definitions++; } },
        setupChanged: { fire() {} },
        agentReport: (_severity: string, _title: string, summary: { status: string }) => notices.push(summary.status),
        ...(!legacyFailure ? { notify: (_severity: string, message: string) => notices.push(message) } : {}),
    }) as import('../serviceExtension').SplitExtension;
    return { extension, nativeCalls, quickPickLabels, openAgentsDescriptions, modals, states, notices, information, warnings, commands,
        setupDialogs, setupPanel, setupHtml: () => setupHtml, reviewTabs, reveals: () => reveals, definitions: () => definitions,
        warningActions, clipboard,
        refuseConnect: (failure: AirkctlCommandError, choice: string) => { connectFailure = failure; warningChoice = choice; },
        afterReview: (run: () => void) => { afterReview = run; },
        setInformationChoice: (choice: string | (() => string | undefined)) => { informationChoice = choice; },
        setServiceState: (state: { kind: string }) => { serviceState = state; },
        copilot: { setTrust: (value: boolean) => { editor.workspace.isTrusted = value; },
            setRegistration: (value: boolean) => { registrationEnabled = value; },
            setRunning: (value: boolean) => { serviceState = value ? readyState : { kind: 'stopped' }; },
            setInstallation: (value: string) => { installId = value; },
            setOptIn: (value: string) => workspaceState.set('airk.vscodeMcp.provide', value),
            setEndpoint: (reply: () => unknown) => { endpointReply = reply; } },
    };
}

test('the old terminal command failure warns and opens local recovery without interrupting service refresh',
    { skip: process.platform !== 'win32' }, async () => {
        const f = fixture([], [], false, true);
        const logs: string[] = [];
        let refreshed = false;
        Object.assign(f.extension, { output: { appendLine: (line: string) => logs.push(line) },
            host: { refresh: async () => { refreshed = true; } } });
        await f.extension.start();
        await new Promise(resolve => setImmediate(resolve));
        assert.ok(refreshed);
        assert.deepEqual(f.warnings, [[
            'AIRK: VS Code could not remove the old AIRK terminal command. Integrated terminals may still use it. '
            + 'Review the current installation in Service and recovery before using AIRK in a terminal.', 'Review Service',
        ]]);
        assert.deepEqual(f.commands, ['airk.management2.service']);
        assert.match(logs[0], /fictional native failure/);
    });

test('a recorded setup failure offers direct plain review in Service and recovery', async () => {
    const f = fixture([], [], false, true);
    const setup = f.extension as unknown as {
        setupResult(value: import('../airkctl/bootstrap/controller').BootstrapOutcome): Promise<void>;
    };
    let marker: unknown = { id: 'fictional-attempt', installerExited: false };
    Object.assign(f.extension, { output: { appendLine() {} }, setupAttemptId: 'fictional-attempt',
        context: { globalState: {
            get: () => marker,
            update: async (_key: string, value: unknown) => { marker = value; },
        } },
    });
    await setup.setupResult({ kind: 'failed', failure: 'health-unconfirmed', detail: 'private native diagnostic', receipt: 'private path', installerExited: true });
    await new Promise(resolve => setImmediate(resolve));
    assert.deepEqual(f.setupDialogs, [[
        'AIRK: AIRK Service installation could not be confirmed. Review the last setup attempt.',
        'Review setup attempt', 'Installation instructions',
    ]]);
    assert.deepEqual(f.commands, ['airk.reviewSetupAttempt']);
    await f.extension.reviewSetupAttempt();
    assert.match(f.setupHtml(), /AIRK Service was not confirmed ready after installation[.]/);
    assert.match(f.setupHtml(), /Check again/);
    assert.match(f.setupHtml(), /Install manually/);
});

test('Review Setup Attempt with no pending marker explains how to show setup', async () => {
    const f = fixture([]);
    const presentations: [string, string, readonly string[]][] = [];
    Object.assign(f.extension, {
        context: { globalState: { get: () => undefined } },
        notify: (severity: string, message: string, actions: readonly string[]) => presentations.push([severity, message, actions]),
    });

    await f.extension.reviewSetupAttempt();

    assert.equal(f.setupHtml(), '');
    assert.deepEqual(presentations, [[
        'info',
        'There is no setup attempt to review in this window.',
        ['airk.showSetup'],
    ]]);
});
test('a failed setup attempt retains exact exit evidence across reload', async t => {
    const key = 'airk.installation.pending';
    for (const installerExited of [true, false]) {
        await t.test(installerExited ? 'proven exit' : 'unknown exit', async () => {
            const id = 'fictional-admitted-attempt';
            const stored = new Map<string, unknown>([[key, { id, installerExited: false }]]);
            const globalState = {
                get: (name: string, fallback?: unknown) => stored.get(name) ?? fallback,
                update: async (name: string, value: unknown) => {
                    if (value === undefined) stored.delete(name);
                    else stored.set(name, value);
                },
            };
            const first = fixture([]);
            Object.assign(first.extension, {
                context: { globalState },
                setupAttemptId: id,
                output: { appendLine() {} },
            });
            const setup = first.extension as unknown as {
                setupResult(value: import('../airkctl/bootstrap/controller').BootstrapOutcome): Promise<void>;
            };
            await setup.setupResult({ kind: 'failed', failure: 'health-unconfirmed',
                detail: 'private native diagnostic', receipt: 'private path', installerExited });
            await new Promise(resolve => setImmediate(resolve));

            const marker = stored.get(key) as { id?: unknown; failure?: unknown; installerExited?: unknown } | undefined;
            assert.equal(marker?.id, id);
            assert.equal(marker?.failure, 'health-unconfirmed');
            assert.equal(marker?.installerExited, installerExited);

            const reloaded = fixture([]);
            Object.assign(reloaded.extension, {
                context: { globalState },
                output: { appendLine() {} },
            });
            Object.assign(reloaded.extension.airkctl, {
                check: async () => ({ kind: 'not_installed', predecessor: false }),
            });
            await reloaded.extension.reviewSetupAttempt();
            assert.match(reloaded.setupHtml(), installerExited ? /AIRK Service was not confirmed ready after installation[.]/ : /The setup attempt stays recorded[.]/);
            assert.match(reloaded.setupHtml(), /Check again/);
        });
    }
});
test('a late installer result cannot replace another setup marker', async () => {
    const f = fixture([]);
    const marker = { id: 'different-attempt', installerExited: false };
    Object.assign(f.extension, {
        setupAttemptId: 'old-attempt',
        context: { globalState: {
            get: () => marker,
            update: async () => assert.fail('A late result must leave the new attempt alone.'),
        } },
        output: { appendLine() {} },
    });
    await (f.extension as unknown as {
        setupResult(value: import('../airkctl/bootstrap/controller').BootstrapOutcome): Promise<void>;
    }).setupResult({ kind: 'failed', failure: 'health-unconfirmed', detail: 'fictional failure',
        receipt: 'fictional receipt', installerExited: true });
    assert.deepEqual(marker, { id: 'different-attempt', installerExited: false });
});

test('Clear this attempt explains why it is disabled and removes the waiting note once enabled', async t => {
    for (const installerExited of [false, true]) {
        await t.test(installerExited ? 'clearing available' : 'exit unconfirmed', async () => {
            const f = fixture([]);
            Object.assign(f.extension, { context: { globalState: {
                get: () => ({ id: 'fictional-attempt', failure: 'health-unconfirmed', installerExited }),
            } } });
            let reads = 0;
            Object.assign(f.extension.airkctl, { check: async () => {
                reads++;
                return { kind: 'not_installed', predecessor: false };
            } });

            await f.extension.reviewSetupAttempt();
            const html = f.setupHtml();
            assert.match(html, /Check again/);
            assert.match(html, /Install manually/);
            const clear = /<button( [^>]*)?> *Clear this attempt *<[/]button>/.exec(html);
            assert.ok(clear, 'Show the clear action in both review states.');
            const waiting = /confirm[s]?( that)? (the )?(AIRK )?(installer|setup) has exited/i;
            if (installerExited) {
                assert.equal(reads, 1);
                assert.doesNotMatch(clear[1] ?? '', /(^| )disabled( |$)/);
                assert.doesNotMatch(html, waiting);
            } else {
                assert.match(clear[1] ?? '', /(^| )disabled( |$)/);
                assert.doesNotMatch(html, waiting);
                assert.match(html, /The setup attempt stays recorded[.]/);
            }
        });
    }
});

test('Clear this attempt requires a confirmed installer exit and fresh discovery', async t => {
    const key = 'airk.installation.pending';
    const settled = { id: 'fictional-attempt', failure: 'health-unconfirmed', installerExited: true };
    for (const item of [
        { label: 'old marker', stored: true, observed: { kind: 'not_installed', predecessor: false }, clears: false },
        { label: 'uncertain installer exit', stored: { ...settled, installerExited: false }, observed: { kind: 'not_installed', predecessor: false }, clears: false },
        { label: 'fresh check could not read installation', stored: settled, observed: { kind: 'gated', reason: 'workspace_untrusted' }, clears: false },
        { label: 'installation is unreadable', stored: settled, observed: { kind: 'unverified', code: 'installation_unreadable', detail: 'fictional' }, clears: false },
        { label: 'confirmed exit and fresh check', stored: settled, observed: { kind: 'not_installed', predecessor: false }, clears: true },
    ]) {
        await t.test(item.label, async () => {
            const f = fixture([]);
            const stored = new Map<string, unknown>([[key, item.stored]]);
            let discoveryReads = 0;
            let starts = 0;
            Object.assign(f.extension.airkctl, {
                check: async () => { discoveryReads++; return item.observed; },
                start: async () => { starts++; assert.fail('Clearing cannot start the service.'); },
            });
            Object.assign(f.extension, {
                context: { globalState: {
                    get: (name: string, fallback?: unknown) => stored.get(name) ?? fallback,
                    update: async (name: string, value: unknown) => {
                        if (value === undefined) stored.delete(name);
                        else stored.set(name, value);
                    },
                } },
                bootstrap: { choose: async () => { starts++; assert.fail('Clearing cannot install AIRK.'); } },
                output: { appendLine() {} },
            });

            const clear = Reflect.get(f.extension, 'clearSetupAttempt');
            assert.equal(typeof clear, 'function', 'An explicit guarded clear action must be available.');
            await clear.call(f.extension);

            assert.equal(starts, 0);
            if (item.clears) {
                assert.equal(discoveryReads, 1, 'The clear action must request a fresh observation.');
                assert.equal(stored.has(key), false);
            } else {
                assert.equal(stored.get(key), item.stored, 'Keep an old or uncertain mark intact.');
            }
        });
    }
});

test('setup review stays actionable while a fresh installation read is pending', async () => {
    const f = fixture([]);
    Object.assign(f.extension, { context: { globalState: {
        get: () => ({ id: 'fictional-attempt', failure: 'health-unconfirmed', installerExited: true }),
    } } });
    let entered!: () => void;
    let release!: () => void;
    const enteredPromise = new Promise<void>(resolve => { entered = resolve; });
    const releasePromise = new Promise<void>(resolve => { release = resolve; });
    Object.assign(f.extension.airkctl, { check: async () => {
        entered();
        await releasePromise;
        return { kind: 'not_installed', predecessor: false };
    } });

    const review = f.extension.reviewSetupAttempt();
    await enteredPromise;
    const pending = f.setupHtml();
    assert.match(pending, /Checking the current AIRK installation/);
    assert.match(pending, /Install manually/);
    assert.match(/<button( [^>]*)?> *Clear this attempt *<[/]button>/.exec(pending)?.[1] ?? '', /(^| )disabled( |$)/);

    release();
    await review;
    const settled = f.setupHtml();
    assert.doesNotMatch(settled, /Checking the current AIRK installation/);
    assert.doesNotMatch(/<button( [^>]*)?> *Clear this attempt *<[/]button>/.exec(settled)?.[1] ?? '', /(^| )disabled( |$)/);
});
test('a stale setup review cannot clear a newer attempt', async () => {
    const f = fixture([]);
    const latest = { id: 'fictional-new-attempt', failure: 'health-unconfirmed' as const, installerExited: true };
    Object.assign(f.extension, { context: { globalState: {
        get: () => latest,
        update: async () => assert.fail('Keep the newer review marker.'),
    } } });
    Object.assign(f.extension.airkctl, { check: async () => assert.fail('Do not recheck a different attempt.') });
    assert.equal(await f.extension.clearSetupAttempt({ ...latest, id: 'fictional-old-attempt' }), false);
});

test('an older setup mark stays visible with the reason it cannot be cleared', async () => {
    const f = fixture([]);
    Object.assign(f.extension, { context: { globalState: { get: () => true } } });
    await f.extension.reviewSetupAttempt();
    assert.match(f.setupHtml(), /Setup outcome unknown/);
    assert.match(f.setupHtml(), /<button [^>]*disabled>Clear this attempt/);
    assert.match(f.setupHtml(), /The setup attempt stays recorded[.]/);
    assert.doesNotMatch(f.setupHtml(), /becomes available/);
    assert.match(f.setupHtml(), /Install manually/);
});

test('the setup review reuses one tab and distinguishes a running installer from an unknown exit', async () => {
    const f = fixture([]);
    const id = 'fictional-attempt';
    const live = { id, installerExited: false };
    Object.assign(f.extension, { setupAttemptId: id, context: { globalState: { get: () => live } } });
    await f.extension.reviewSetupAttempt();
    assert.match(f.setupHtml(), /An AIRK installer is still running[.] Wait for it to finish, then check again[.]/);
    assert.match(f.setupHtml(), /<button class="primary" id="check-again">Check again/);

    Object.assign(f.extension, { setupAttemptId: undefined });
    await f.extension.reviewSetupAttempt();
    assert.deepEqual(f.reviewTabs, ['Review Setup Attempt']);
    assert.equal(f.reveals(), 1);
    assert.match(f.setupHtml(), /The setup attempt stays recorded[.]/);
    assert.doesNotMatch(f.setupHtml(), /still running|becomes available/);
});

test('status bar command and tooltip match every base service state', () => {
    const f = fixture([]);
    const status = { text: '', tooltip: '', command: 'airk.workbench2.open' as string | undefined };
    Object.assign(f.extension, {
        status,
        context: { globalState: { get: () => undefined } },
        notify: () => {},
        sweep: async () => {},
        retireStdioEntries: async () => {},
    });
    const change = Reflect.get(f.extension, 'stateChanged') as (state: import('../airkctl/states').AirkctlState) => void;
    const cases: readonly [import('../airkctl/states').AirkctlState, string | undefined, string][] = [
        [{ kind: 'not_installed', predecessor: false }, 'airk.downloadService', 'Click to install AIRK Service.'],
        [{ kind: 'stopped', version: '1.9.0', explicitlyStopped: false }, 'airk.serviceStart', 'Click to start AIRK Service.'],
        [{ kind: 'gated', reason: 'workspace_untrusted' }, 'airk.manageWorkspaceTrust', 'Click to manage workspace trust.'],
        [{ kind: 'gated', reason: 'native_execution_disabled' }, 'airk.enableNativeExecution', 'Click to enable native execution.'],
        [{ kind: 'unverified', code: 'install_record_digest', detail: 'fictional' }, 'airk.management2.service', 'Click to open Service and recovery.'],
        [{ kind: 'incompatible', reason: 'pair_mismatch', extensionVersion: '1.9.0', extensionContracts: [1],
            airkctlVersion: '1.9.0', airkctlContracts: [1] }, 'airk.management2.service', 'Click to open Service and recovery.'],
        [{ kind: 'refused', version: '1.9.0', error: { code: 'service_busy', message: 'fictional', retryable: true } },
            'airk.management2.service', 'Click to open Service and recovery.'],
        [{ kind: 'checking' }, undefined, 'Wait for the check to finish.'],
        [{ kind: 'updating', program: 'C:/fictional/AIRK' }, undefined, 'Wait for installation to finish.'],
        [{ kind: 'ready', version: '1.9.0', capabilities: [], disabled: [], signature: 'signed' },
            'airk.workbench2.open', 'Click to open AIRK Workbench.'],
    ];
    for (const [state, command, ending] of cases) {
        change.call(f.extension, state);
        assert.equal(status.command, command, state.kind);
        assert.ok(String(status.tooltip).endsWith(ending), `${state.kind}: ${String(status.tooltip)}`);
    }
});
test('Not now suppresses the install offer only in the current window', { skip: process.platform !== 'win32' && process.platform !== 'darwin' && process.platform !== 'linux' }, async () => {
    const absent = { kind: 'not_installed' as const, predecessor: false };
    // Old versions stored this preference permanently in the extension's shared memento.
    const storage = new Map<string, unknown>([['airk.installation.deferred', true]]);
    const globalState = {
        get: (key: string, fallback?: unknown) => storage.get(key) ?? fallback,
        update: async (key: string, value: unknown) => { storage.set(key, value); },
    };
    const open = () => {
        const f = fixture([]);
        const status = { text: '', tooltip: '', command: undefined };
        Object.assign(f.extension, {
            context: { globalState },
            status,
            sweep: async () => {},
            bootstrap: { choose: async (choice: unknown) => assert.equal(choice, 'defer') },
        });
        f.setServiceState(absent);
        const changed = Reflect.get(f.extension, 'stateChanged');
        return { ...f, status, reportAbsence: () => changed.call(f.extension, absent) };
    };

    const first = open();
    await first.extension.installService('defer');
    first.reportAbsence();
    assert.deepEqual(first.information, []);
    assert.equal(first.status.command, 'airk.downloadService');

    const reloaded = open();
    reloaded.reportAbsence();
    assert.deepEqual(reloaded.information, [[
        'AIRK Service is not installed. Choose how to install it.',
        'Download and install automatically', 'Install manually', 'Not now',
    ]]);
});

test('dismissing the Connect review after picking a client writes nothing', async () => {
    const f = fixture(['Coastal Atlas', 'Codex']);
    await f.extension.connectAgent(async () => { assert.fail('Cancellation does not open Folder defaults.'); });
    assert.deepEqual(f.nativeCalls, []);
    assert.deepEqual(f.modals, [{
        message: 'Connect Codex?',
        detail: 'Workspace folder: C:/fictional/coastal-atlas\nAdd the AIRK entry to the Codex configuration.\nAIRK also tries to install user-level activity recording hooks.',
        action: 'Connect',
    }]);
});

test('Connect shows named workspaces and clients and writes only the selected pair', async () => {
    const f = fixture(['Coastal Atlas', 'Codex'], [true]);
    f.setInformationChoice('Copy recovery path');
    await f.extension.connectAgent(async () => { assert.fail('The person did not request the Folder defaults form.'); });
    assert.deepEqual(f.clipboard, [file + '.before']);
    assert.deepEqual(f.quickPickLabels, [['Northwind', 'Coastal Atlas'],
        ['Claude Code', 'GitHub Copilot', 'Codex', 'Open Agents']]);
    assert.deepEqual(f.nativeCalls, [['agents', 'connect', '--client', 'codex', '--project-folder', folder], ['scope', 'defaults']]);
    assert.deepEqual(f.information, [['The recovery copy holds your earlier settings.', 'Copy recovery path'], [
        'AIRK saved the Codex connection for C:/fictional/coastal-atlas. Restart the agent to connect. '
            + 'AIRK could not install the recording hooks. Check Activity recording for this client.',
        'Set folder default', 'Not now',
    ]]);
    const agents = fixture(['Coastal Atlas', 'Open Agents']);
    await agents.extension.connectAgent(async () => { assert.fail('Open Agents does not open Folder defaults.'); });
    assert.deepEqual(agents.openAgentsDescriptions, [
        'Other agents and manual setup',
    ]);
    assert.deepEqual(agents.commands, ['airk.management2.agents']);
    assert.deepEqual(agents.nativeCalls, []);
    const canceled = fixture(['Coastal Atlas']);
    await canceled.extension.connectAgent(async () => { assert.fail('Cancellation does not open Folder defaults.'); });
    assert.deepEqual(canceled.nativeCalls, []);
});

test('Connect offers the typed recovery refusal and can copy the exact native manual entry', async () => {
    const file = folder + '/.codex/config.toml';
    const text = '[mcp_servers.airk]\nurl = "http://127.0.0.1:9810/mcp"\n';
    const detail = 'AIRK cannot keep a copy in this settings folder.';
    const error = new AirkctlCommandError(['agents', 'connect'], {
        exitCode: 1, class: 'refused', stdout: '', stderr: '',
        error: { airkctl_error: 1, class: 'refused', code: 'agent_config_edit_refused', retryable: false,
            message: 'AIRK refused the edit.', native: { reason: 'recovery_copy_unavailable', file, detail,
                manual: { client: 'codex', scope: 'project', file, format: 'toml', text } } },
    });
    for (const choice of ['Copy entry', 'Open Agents']) {
        const f = fixture(['Coastal Atlas', 'Codex'], [true]);
        f.refuseConnect(error, choice);
        await f.extension.connectAgent(async () => { assert.fail('The person did not request the Folder defaults form.'); });
        assert.deepEqual(f.warnings, [[
            'Could not save a recovery copy. AIRK cannot keep a copy in this settings folder. '
                + 'Save a copy of the configuration before editing it manually.', 'Copy entry',
        ]]);
        assert.deepEqual(f.warningActions, [['Copy entry', 'Open Agents']]);
        assert.deepEqual(f.clipboard, choice === 'Copy entry' ? [text] : []);
        assert.deepEqual(f.commands, choice === 'Open Agents' ? ['airk.management2.agents'] : []);
        assert.deepEqual(f.nativeCalls, [['agents', 'connect', '--client', 'codex', '--project-folder', folder]]);
    }
});

test('Connect refuses a confirmed review after the installation or trust changes', async () => {
    for (const changed of ['installation', 'trust']) {
        const f = fixture(['Coastal Atlas', 'Codex'], [true]);
        f.afterReview(() => {
            if (changed === 'installation') f.copilot.setInstallation('replacement-installation');
            else f.copilot.setTrust(false);
        });
        await f.extension.connectAgent(async () => { assert.fail('The review is stale.'); });
        assert.deepEqual(f.nativeCalls, []);
        assert.match(f.notices.at(-1) ?? '', /installation changed/);
    }
});

test('Connect cannot open a folder default under a replacement installation', async () => {
    const f = fixture(['Coastal Atlas', 'Codex'], [true]);
    f.setInformationChoice(() => {
        f.copilot.setInstallation('replacement-installation');
        return 'Set folder default';
    });
    await f.extension.connectAgent(async () => { assert.fail('The installation changed while the offer was visible.'); });
    assert.deepEqual(f.nativeCalls, [['agents', 'connect', '--client', 'codex', '--project-folder', folder], ['scope', 'defaults']]);
    assert.match(f.notices.at(-1) ?? '', /AIRK readiness changed/);
});

test('Copilot changes only the chosen window setting and cancel emits no update', async () => {
    const f = fixture(['Make AIRK available to Copilot', 'Disable the AIRK connection for Copilot']);
    await f.extension.manageVscodeMcp();
    await f.extension.manageVscodeMcp();
    await f.extension.manageVscodeMcp();
    assert.deepEqual(f.states, ['verified-fictional-installation', undefined]);
    assert.equal(f.definitions(), 2);
    assert.deepEqual(f.nativeCalls, []);
});

test('Copilot status uses the provider gates and discards a delayed endpoint after installation changes', { timeout: 10000 }, async () => {
    const f = fixture([]);
    const extension = f.extension as typeof f.extension & { copilotRegistration(): Promise<{ state: string }> };
    assert.deepEqual(await extension.copilotRegistration(), { state: 'not_enabled' });
    f.copilot.setTrust(false);
    assert.deepEqual(await extension.copilotRegistration(), { state: 'untrusted' });
    assert.deepEqual(await extension.provideDefinitions(), []);
    f.copilot.setTrust(true);
    f.copilot.setRegistration(false);
    assert.deepEqual(await extension.copilotRegistration(), { state: 'registration_disabled' });
    assert.deepEqual(await extension.provideDefinitions(), []);
    f.copilot.setRegistration(true);
    f.copilot.setRunning(false);
    assert.deepEqual(await extension.copilotRegistration(), { state: 'service_not_ready' });
    assert.deepEqual(await extension.provideDefinitions(), []);
    assert.deepEqual(f.nativeCalls, []);
    f.copilot.setRunning(true);
    f.copilot.setOptIn('verified-fictional-installation');
    let enter!: () => void, deliver!: (reply: unknown) => void;
    const entered = new Promise<void>(resolve => { enter = resolve; });
    const endpoint = new Promise<unknown>(resolve => { deliver = resolve; });
    f.copilot.setEndpoint(() => { enter(); return endpoint; });
    const reading = extension.copilotRegistration();
    await Promise.race([entered, reading.then(() => assert.fail('Registration settled before it checked the endpoint'))]);
    f.copilot.setInstallation('replacement-fixture-installation');
    deliver({ endpoint: { url: 'http://127.0.0.1:9821/mcp' } });
    assert.deepEqual(await reading, { state: 'installation_changed' });
    assert.deepEqual(await extension.copilotRegistration(), { state: 'installation_changed' });
    assert.deepEqual(await extension.provideDefinitions(), []);
    f.copilot.setOptIn('replacement-fixture-installation');
    assert.deepEqual(await extension.copilotRegistration(), { state: 'ready' });
    const [definition] = await extension.provideDefinitions();
    assert.equal(definition.label, 'AIRK');
    assert.deepEqual(definition.headers, { 'X-AIRK-Response-Mode': 'terse' });
    assert.deepEqual(f.nativeCalls, [['agents', 'endpoint'], ['agents', 'endpoint'], ['agents', 'endpoint']]);
});

test('reconnect requires separate repair and removal consent', async () => {
    const refusedRepair = fixture([], [false]);
    await refusedRepair.extension.reconnectAgents();
    assert.deepEqual(refusedRepair.nativeCalls.map(argv => argv[1]), ['list']);
    assert.deepEqual(refusedRepair.modals.map(dialog => dialog.action), ['Repair connections']);
    assert.match(refusedRepair.modals[0].detail, /airk-project/);
    assert.doesNotMatch(refusedRepair.modals[0].detail, /airk-retired/);

    const refusedRemoval = fixture([], [true, false]);
    await refusedRemoval.extension.reconnectAgents();
    assert.deepEqual(refusedRemoval.nativeCalls.map(argv => argv[1]), ['list', 'repair', 'list']);
    assert.deepEqual(refusedRemoval.modals.map(dialog => dialog.action), ['Repair connections', 'Remove entries']);
    assert.match(refusedRemoval.modals[1].detail, /airk-retired/);
    assert.match(refusedRemoval.notices[0], /Repaired 1 agent connection \(Codex\).*retired connections are still in place/i);

    const approved = fixture([], [true, true], true);
    await assert.rejects(approved.extension.reconnectAgents(), /Agent connection review is incomplete/);
    assert.deepEqual(approved.nativeCalls.map(argv => argv[1]), ['list', 'repair', 'list', 'list', 'remove']);
    const remove = approved.nativeCalls.at(-1)!;
    assert.deepEqual(remove.slice(remove.indexOf('--entry')), ['--entry', JSON.stringify(old)]);
    assert.match(approved.modals[1].detail, /airk-retired/);
    assert.doesNotMatch(approved.modals[1].detail, /airk-legacy/);
});
