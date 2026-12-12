// SPDX-License-Identifier: Apache-2.0
const assert = require('node:assert/strict');
const { realpathSync } = require('node:fs');
const { join } = require('node:path');
const vscode = require('vscode');

const index = 'idx_' + '11'.repeat(16);
const project = 'prj_' + '33'.repeat(16);
const source = 'src_' + '77'.repeat(16);
const recording = '11'.repeat(16);
const selection = { scope_identity: '66'.repeat(32), window_scope_selection: {
    namespace: '55'.repeat(16), expected_catalog_revision: 7, index_ids: [index], project_ids: [project],
} };

function agents() {
    // Public screenshots use a fictional path. The mock CLI never opens it.
    const file = 'C:\\Projects\\Coastal Atlas\\.codex\\config.toml';
    const base = { agent: 'codex', scope: 'project', file, containerPath: ['mcp_servers'] };
    return [
        { ...base, serverKey: 'airk-project', transport: 'https', status: 'https_endpoint_mismatch',
            connectionId: '11'.repeat(16), url: 'http://127.0.0.1:9/mcp' },
        { ...base, serverKey: 'airk-old', transport: 'stdio', status: 'stdio_retired', command: 'fixture-only' },
        { ...base, serverKey: 'airk-retired', transport: 'stdio', status: 'stdio_retired', command: 'fixture-only' },
    ];
}

exports.activate = context => {
    assert.equal(context.extensionMode, vscode.ExtensionMode.Development);
    const root = realpathSync(process.env.AIRK_HOST_REVIEW_WORKSPACE);
    assert.ok(root.toLowerCase().includes('host-visible'));
    assert.ok(vscode.workspace.workspaceFolders?.some(folder => folder.uri.scheme === 'file'
        && realpathSync(folder.uri.fsPath).toLowerCase() === root.toLowerCase()), 'Open the fictional workspace before activating the fixture.');
    const runtime = realpathSync(join(__dirname, 'out'));
    if (process.env.AIRK_HOST_REVIEW_WORKBENCH_FULL_ACCESS === 'true') {
        require('./workbench-full-access.cjs').activate(context, runtime);
        return;
    }
    const { registerImpactManagement, IMPACT_COMMAND } = require(join(runtime, 'management/impact/impact'));
    const { manageWorkbenchRecipes } = require(join(runtime, 'workbenchRecipes'));
    const { SplitExtension } = require(join(runtime, 'serviceExtension'));
    let expired = false, entries = agents();
    const session = {
        hello: { serviceInstance: 'fictional' },
        async control({ catalog_page: { request } }) {
            assert.equal(request.index_id, index);
            assert.equal(request.project_id, request.kind === 'memberships' ? project : null);
            assert.ok(['memberships', 'sources'].includes(request.kind));
            return { status: 'catalog_page', page: { namespace: selection.window_scope_selection.namespace,
                revision: selection.window_scope_selection.expected_catalog_revision, continuation: null,
                items: request.kind === 'memberships'
                    ? [{ kind: 'membership', value: { index_id: index, project_id: project,
                        scope: [{ kind: 'subtree', path: '', source_root_id: source }] } }]
                    : [{ kind: 'source', value: { index_id: index, enabled: true, id: source } }] } };
        },
        async invoke(argv) {
            if (argv[2] === 'read_work') {
                const entries = [
                    ['saved_query', 'Settlement exceptions'],
                    ['reusable_read_plan', 'Trace payout changes'],
                ];
                const result = { project_id: project, index_id: index, disclosure: 'full_text', next_cursor: null,
                    records: entries.map(([type, title], i) => ({
                        ref: { id: String(i + 1).repeat(32), class: type },
                        record: { title, full_text: { saved_at_ms: 1796860800000 } },
                    })) };
                const body = { schema: 'airk.workbench.read-work-list/1', result };
                return { class: 'success', stdout: JSON.stringify({ isError: false, structuredContent: body }) };
            }
            const scope = { schema: 1, qualifier: 'selected_subset', fingerprint: '88'.repeat(32),
                selection: { owner: 'window', scope_identity: selection.scope_identity,
                    catalog_revision: selection.window_scope_selection.expected_catalog_revision },
                members: [{ index_id: index, memberships: [{ project_id: project }], source_root_ids: [source] }] };
            if (argv[2] === 'airk_parse') {
                const args = JSON.parse(argv[4]);
                assert.equal(args.mode, 'prepare');
                const plan = { digest: 'de'.repeat(32), path_prefix: '',
                    steps: [{ tool: 'outline', args: { path: 'src/payout.rs' } }] };
                const body = { status: 'prepared', executed: false, scope_observation: scope, plan };
                return { class: 'success', stdout: JSON.stringify({ isError: false, structuredContent: body }) };
            }
            if (argv[2] === 'workbench_trail_sessions' || argv[2] === 'trail_query') {
                const body = argv[2] === 'workbench_trail_sessions'
                    ? { schema: 'airk.workbench.trail-sessions/1', index_id: index, sessions: [recording], next_after: null }
                    : { result: { index_id: index, session_id: recording, events: [{ row: {
                        session_id: recording, observed_at_ms: 1796860800000, witness: { client: 'codex' },
                    } }] } };
                return { class: 'success', stdout: JSON.stringify({ isError: false, structuredContent: body }) };
            }
            const body = argv[2] === 'airk_session_map' ? {
                schema: 'airk.agent.map/1', focus: 'components', files: 2,
                text: 'The payout service places settlement events on the queue.',
            } : { status: 'complete', files: [] };
            return { class: 'success', stdout: JSON.stringify({ isError: false, structuredContent: body }) };
        },
        async json(argv) {
            assert.equal(argv[0], 'agents');
            if (argv[1] === 'list') return { checked: entries.map(row => row.file), blockers: [], entries,
                findings: entries.filter(row => row.status !== 'ok').map(row => ({ ...row, problem: row.status })) };
            if (argv[1] === 'repair') {
                entries = entries.map(row => row.status === 'https_endpoint_mismatch' ? { ...row, status: 'ok' } : row);
                return { schema: 1, blockers: [], actions: [] };
            }
            if (argv[1] === 'remove') {
                const keys = new Set(argv.flatMap((value, i) => value === '--entry' ? [JSON.parse(argv[i + 1]).serverKey] : []));
                const actions = entries.filter(row => keys.has(row.serverKey)).map(row => ({
                    file: row.file, serverKey: row.serverKey, changed: true, error: null,
                }));
                entries = entries.filter(row => !keys.has(row.serverKey));
                return { schema: 1, blockers: [], actions };
            }
            if (argv[1] === 'connect') return { schema: 1, blockers: [], actions: [] };
            throw Error('Unexpected fixture agent operation: ' + argv[1]);
        },
    };
    const windowScope = { active: true, retryScope: () => expired ? undefined : selection,
        searchScopeSummary: () => ({ label: 'Coastal Atlas', automatic: false }), refused: () => {} };
    const host = { windowScope, trusted: () => vscode.workspace.isTrusted };
    const native = { session, state: { kind: 'ready', capabilities: ['agents/1', 'agents-entry-remove/1'] },
        installation: { pointer: { install_id: 'fixture' } },
        async oneShotJson(argv, options) {
            assert.deepEqual(argv, ['records', 'owner']);
            const args = JSON.parse(options.input);
            assert.equal(args.action, 'recipe');
            assert.deepEqual(args.scope, { index_id: index, roots: [source] });
            assert.equal(args.request.operation, 'preview_removal');
            return { status: 'previewed', preview: { snapshot: '99'.repeat(32) } };
        } };
    const service = Object.assign(Object.create(SplitExtension.prototype), {
        airkctl: native, context, disposed: false, output: { appendLine() {} }, definitions: { fire() {} },
    });
    const register = (name, run) => context.subscriptions.push(vscode.commands.registerCommand('airk.hostReview.' + name, run));
    context.subscriptions.push(registerImpactManagement(host, native, async () => {}));
    register('Impact', () => vscode.commands.executeCommand(IMPACT_COMMAND));
    register('WorkbenchImpact', () => vscode.commands.executeCommand(IMPACT_COMMAND, 'workbench'));
    register('ExpiredScope', async () => {
        expired = true;
        try { await vscode.commands.executeCommand(IMPACT_COMMAND); }
        finally { expired = false; }
    });
    register('Reconnect', () => { entries = agents(); return service.reconnectAgents(); });
    register('Connect', () => service.connectAgent());
    register('CopilotConnection', () => service.manageVscodeMcp());
    if (process.env.AIRK_HOST_REVIEW_MANAGEMENT_AUDIT === 'true') {
        const { ManagementController } = require(join(runtime, 'management/panel'));
        const fixtureHost = { ...host, windowScope: { ...windowScope,
            identity: () => selection.scope_identity, managementSelection: () => selection.window_scope_selection,
            onDidChange: () => ({ dispose() {} }),
            searchScopeChoices: () => ({ selectedIndexIds: [index], selectedProjectIds: [project],
                indexes: [{ id: index, name: 'Coastal Atlas', backing: { root } }], projects: [] }),
        } };
        const fixtureNative = { ...native, onDidChangeState: () => ({ dispose() {} }),
            state: { ...native.state, serviceInstance: 'fictional' },
            async oneShotJson(argv) {
                const [group, action, indexFlag, selectedIndex] = argv;
                assert.deepEqual([group, action, indexFlag, selectedIndex], ['agents', 'sessions', '--index', index]);
                assert.ok(!argv.includes('--review'), 'The capture must leave fictional activity unchanged.');
                if (argv.includes('--clear')) {
                    assert.deepEqual(argv.slice(4), ['--clear', '--session', recording]);
                    return { index_id: index, plan: { session_id: recording, event_count: 3 }, review: '91'.repeat(16) };
                }
                return { schema: 'airk.workbench.trail-sessions/1', index_id: index, sessions: [recording], next_after: null };
            },
            async openAdmin() { throw Error('Fictional browser handoff unavailable'); },
        };
        const controller = new ManagementController(context, fixtureHost, fixtureNative, async () => {});
        context.subscriptions.push(controller);
        controller.native.read = async () => ({ observations: [], workspaceChoices: [], workspaceFolders: [root] });
        controller.native.runActivity = async () => ({
            id: 'fixture-activity', screen: 'records', operation: 'trail_query',
            input: { selection, request: { arguments: { session: recording, recording_index: index, limit: 1 } } },
            output: { structuredContent: { schema: 'airk.workbench.trail-query/1', result: {
                index_id: index, session_id: recording, status: 'found', gaps: [],
                events: [{ row: { observed_at_ms: 1796860800000, witness: { client: 'codex' } } }],
            } } }, ok: true, retryable: false, httpStatus: null, capturedAt: '',
            signals: { readiness: [], coverage: [], continuation: [], truncated: false },
        });
        let receive;
        const attach = controller.attach.bind(controller);
        controller.attach = panel => {
            const webview = new Proxy(panel.webview, {
                get(target, key) {
                    if (key === 'onDidReceiveMessage') return callback => {
                        receive = callback;
                        return target.onDidReceiveMessage(callback);
                    };
                    const value = Reflect.get(target, key);
                    return typeof value === 'function' ? value.bind(target) : value;
                },
                set: (target, key, value) => Reflect.set(target, key, value),
            });
            attach(new Proxy(panel, {
                get(target, key) {
                    if (key === 'webview') return webview;
                    const value = Reflect.get(target, key);
                    return typeof value === 'function' ? value.bind(target) : value;
                },
            }));
        };
        register('ActivityRemoval', () => controller.open('agents'));
        register('InvalidManagementRequest', async () => {
            await controller.open('records');
            receive({ type: 'save', selected: Array(257).fill('fixture-row') });
        });
        register('RecipeHandoffFailure', async () => {
            await controller.open('records');
            receive({ type: 'recipes' });
        });
    }
    if (process.env.AIRK_HOST_REVIEW_AUDIT === 'true') {
        const { registerWorkbenchLauncher } = require(join(runtime, 'workbench/index'));
        const { HostResultPanel } = require(join(runtime, 'management/impact/resultPanel'));
        const recoveryPage = () => {
            const title = 'Service and recovery';
            const pending = 'Opening service status…';
            const panel = new HostResultPanel(title, pending, () => true, { surface: 'management', page: 'service' });
            panel.show({ phase: 'success', title, pending, summary: { status: 'AIRK Service is stopped.' } });
        };
        context.subscriptions.push(vscode.commands.registerCommand('airk.management2.service', recoveryPage));
        context.subscriptions.push(vscode.commands.registerCommand('airk.reviewSetupAttempt', () => service.reviewSetupAttempt()));
        context.subscriptions.push(registerWorkbenchLauncher(async () => { throw Error('Private fixture service is stopped'); },
            service.output, () => ({ kind: 'stopped' })));
        register('LauncherRecovery', async () => {
            recoveryPage();
            await vscode.commands.executeCommand('airk.workbenchLauncher.focus');
        });
        register('TerminalRecovery', async () => {
            const storage = context.globalStorageUri.fsPath;
            assert.ok(storage.toLowerCase().includes('host-visible'), 'The fixture must use private storage.');
            const shim = require(join(runtime, 'legacyShim'));
            const original = shim.retireLegacyShim;
            shim.retireLegacyShim = async checked => {
                assert.equal(checked, storage);
                throw Error('Simulated private fixture migration failure');
            };
            native.check = async () => {};
            service.host = { refresh: async () => {} };
            try { await service.start(); } finally { shim.retireLegacyShim = original; }
        });
        register('SetupRecovery', () => service.setupResult({
            kind: 'failed', failure: 'completion-unconfirmed', receipt: 'fixture', detail: 'Private test diagnostic',
        }));
    }
    const saveOnly = process.env.AIRK_HOST_REVIEW_SAVE_ONLY === 'true';
    register('Recipes', async () => {
        if (saveOnly) {
            await vscode.commands.executeCommand('workbench.action.closeSidebar');
            await vscode.commands.executeCommand('workbench.action.closeAuxiliaryBar');
        }
        return manageWorkbenchRecipes(native, host, () => true);
    });
    register('ClearNotifications', () => vscode.commands.executeCommand('notifications.clearAll'));
    const ready = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Right, 5);
    ready.text = 'Host review fixture ready';
    if (saveOnly) ready.command = 'airk.hostReview.Recipes';
    ready.show();
    context.subscriptions.push(ready);
};
