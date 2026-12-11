// SPDX-License-Identifier: Apache-2.0
const assert = require('node:assert/strict');
const { realpathSync } = require('node:fs');
const { join } = require('node:path');
const vscode = require('vscode');

const index = 'idx_' + '11'.repeat(16);
const project = 'prj_' + '33'.repeat(16);
const selection = { scope_identity: '66'.repeat(32), window_scope_selection: {
    namespace: '55'.repeat(16), expected_catalog_revision: 7, index_ids: [index], project_ids: [project],
} };

function agents(root) {
    const base = { agent: 'codex', scope: 'project', file: join(root, '.codex', 'config.toml'), containerPath: ['mcp_servers'] };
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
    const runtime = realpathSync(join(__dirname, '../../../packages/vscode/out'));
    const { registerImpactManagement, IMPACT_COMMAND } = require(join(runtime, 'management/impact/impact'));
    const { manageWorkbenchRecipes } = require(join(runtime, 'workbenchRecipes'));
    const { SplitExtension } = require(join(runtime, 'serviceExtension'));
    let expired = false, entries = agents(root);
    const session = {
        hello: { serviceInstance: 'fictional' },
        async control({ catalog_page: { request } }) {
            assert.equal(request.kind, 'memberships');
            assert.equal(request.index_id, index);
            assert.equal(request.project_id, project);
            return { status: 'catalog_page', page: { namespace: selection.window_scope_selection.namespace,
                revision: selection.window_scope_selection.expected_catalog_revision, continuation: null, items: [
                    { kind: 'membership', value: { index_id: index, project_id: project,
                        scope: [{ kind: 'subtree', path: '', source_root_id: 'src_' + '77'.repeat(16) }] } },
                ] } };
        },
        async invoke(argv) {
            if (argv[2] === 'read_work') {
                const entries = [
                    ['saved_query', 'Settlement exceptions'],
                    ['reusable_read_plan', 'Trace payout changes'],
                ];
                const result = { project_id: project, index_id: index, next_cursor: null,
                    records: entries.map(([type, title], i) => ({
                        ref: { id: String(i + 1).repeat(32), class: type },
                        record: { title, full_text: { saved_at_ms: 1796860800000 } },
                    })) };
                const body = { schema: 'airk.workbench.read-work-list/1', result };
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
        installation: { pointer: { install_id: 'fixture' } } };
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
    register('Reconnect', () => { entries = agents(root); return service.reconnectAgents(); });
    register('Connect', () => service.connectAgent());
    register('CopilotConnection', () => service.manageVscodeMcp());
    register('Recipes', () => manageWorkbenchRecipes(native, host, () => true));
    register('ClearNotifications', () => vscode.commands.executeCommand('notifications.clearAll'));
    const ready = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Right, 5);
    ready.text = 'Host review fixture ready';
    ready.show();
    context.subscriptions.push(ready);
};
