// SPDX-License-Identifier: Apache-2.0
const { join } = require('node:path');
const vscode = require('vscode');

exports.activate = (context, runtime) => {
    const { WorkbenchSearchPanel } = require(join(runtime, 'workbench/panel'));
    const root = 'C:\\Projects\\Coastal Atlas';
    const project = 'prj_' + '33'.repeat(16), index = 'idx_' + '11'.repeat(16), rootId = 'src_' + '44'.repeat(16);
    const binding = '66'.repeat(32), namespace = '55'.repeat(16);
    const folder = 'Survey guides';
    const selection = { scope_identity: binding, window_scope_selection: {
        namespace, expected_catalog_revision: 7, index_ids: [index], project_ids: [project],
    } };
    const windowScope = { active: true, retryScope: () => selection,
        searchScopeSummary: () => ({ label: 'Coastal Atlas', automatic: false }),
        managementSelection: () => selection.window_scope_selection, identity: () => binding };
    const noMutation = () => { throw Error('The public capture must cancel before any permission change.'); };
    const panel = new WorkbenchSearchPanel(context, {
        host: { windowScope, trusted: () => vscode.workspace.isTrusted }, session: {},
        native: { close() {}, permission: noMutation, updatePermission: noMutation },
        output: { appendLine() {} },
    });
    panel.tree.forDisplay = () => ({ label: 'Coastal Atlas', binding,
        nodes: [{ id: 'survey-folder', kind: 'index', label: folder, path: root }] });
    panel.tree.reviewProjects = () => [{ id: project, name: 'Coastal Atlas', binding, namespace, revision: 7,
        members: [{ id: index, name: folder, roots: [{ id: rootId, path: root, missing: false }] }] }];
    const client = { id: 'codex', version: '1.0', destination: 'Codex', workingDirectory: root,
        billingMode: 'Local', capabilitiesVerified: true, permissionRelay: true, editModes: ['ask_before_editing'] };
    const permission = { policy: { agent: 'codex', full_access_acknowledged: false },
        requested: { level: 'full_access', source: 'draft' }, effective: 'ask_before_editing', acknowledgement_required: true };
    panel.state = { ...panel.state, initialized: true, query: 'high tide',
        results: [{ id: 'survey-guide', indexId: index, indexName: folder, root, relative: 'survey.md',
            origin: { index_id: index, source_root_id: rootId, source_relative_path: 'survey.md', project_ids: [project],
                publication: { collection: 'atlas', token: 'airk-r1:' + '78'.repeat(16) + ':1:' + 'a2'.repeat(32) } },
            path: 'survey.md', role: 'Passage', name: 'High tide reading', startLine: 12, endLine: 12,
            text: 'Record the highest water level after the tide turns.' }],
        coverage: [{ indexId: index, name: folder, coverage: 'complete', reasons: [] }],
        composer: { ...panel.state.composer, permission, clients: [client], selectedClient: client.id },
    };
    const ready = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Right, 5);
    ready.text = 'Host review fixture ready';
    ready.show();
    context.subscriptions.push(ready, panel, vscode.commands.registerCommand('airk.hostReview.WorkbenchFullAccess', async () => {
        await panel.openDestination('Search');
        ready.hide();
        await panel.receive({ type: 'composer.acknowledge' });
    }));
};
