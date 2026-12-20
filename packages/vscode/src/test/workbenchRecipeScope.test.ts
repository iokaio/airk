// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import test from 'node:test';
import Module from 'node:module';
import { selectionArguments } from '../airkctl/tools';
import { captureRecipeWindow, recipeMembershipRoots, recipeReadMatchesScope, serializeRecipeResponse } from '../workbenchRecipeScope';

const namespace = '10'.repeat(16);
const identity = '20'.repeat(32);
const index = 'idx_' + '30'.repeat(16);
const project = 'prj_' + '40'.repeat(16);
const root = 'src_' + '50'.repeat(16);
const otherRoot = 'src_' + '60'.repeat(16);
const revision = 3;
const selection = { namespace, expected_catalog_revision: revision, project_ids: [project], index_ids: [index] };
const admitted = { namespace, identity, index, project, revision };

test('recipe window capture rejects missing, ambiguous and malformed scope', () => {
    assert.equal(captureRecipeWindow(undefined), undefined);
    assert.equal(captureRecipeWindow({ scope_identity: identity }), undefined);
    assert.equal(captureRecipeWindow({ scope_identity: 'wrong', window_scope_selection: selection }), undefined);
    assert.equal(captureRecipeWindow({ scope_identity: identity, window_scope_selection: { ...selection, index_ids: [] } }), undefined);
    assert.equal(captureRecipeWindow({ scope_identity: identity, window_scope_selection: { ...selection, project_ids: [project, project] } }), undefined);
    assert.deepEqual(captureRecipeWindow({ scope_identity: identity, window_scope_selection: selection }), admitted);
    assert.deepEqual(selectionArguments({ window: true, requireWindowScope: selection }),
        ['--require-window-scope', JSON.stringify(selection)]);
});

test('recipe roots follow the exact catalog membership and disclose whole roots separately', () => {
    const catalog = { status: 'catalog_page', page: { namespace, revision, continuation: null, items: [{
        kind: 'membership', value: { index_id: index, project_id: project, rules: [
            { at: { index_id: index, source_root_id: root, path: '' }, mode: 'subtree' },
            { at: { index_id: index, source_root_id: otherRoot, path: 'api' }, mode: 'subtree' },
        ] as Record<string, unknown>[] },
    }] } };
    assert.deepEqual(recipeMembershipRoots(catalog, admitted), [root, otherRoot]);
    assert.deepEqual(recipeMembershipRoots(catalog, admitted, true), [root]);
    assert.deepEqual(recipeMembershipRoots(catalog, { ...admitted, revision: revision + 1 }), []);
    assert.deepEqual(recipeMembershipRoots({ ...catalog, page: { ...catalog.page, continuation: {} } }, admitted), []);
    // AIRK refuses to read such a project as a whole, so a recipe gets no root of it either.
    for (const change of [{ mode: 'repository' }, { mode: 'exclude' }, { review: 'root_replaced' }]) {
        const changed = structuredClone(catalog);
        Object.assign(changed.page.items[0].value.rules[1], change);
        assert.deepEqual(recipeMembershipRoots(changed, admitted), []);
    }
});

test('recipe native results keep the exact owner, index, project, revision and allowed source roots', () => {
    for (const owner of ['admin', 'window'] as const) {
        const scope = { ...admitted, owner, roots: [root] };
        const observation = {
            schema: 1, qualifier: 'selected_subset', fingerprint: '70'.repeat(32),
            selection: { owner, scope_identity: identity, catalog_revision: revision },
            members: [{ index_id: index, memberships: [{ project_id: project }], source_root_ids: [root] }],
        };
        const preview = { scope_observation: observation, steps: [] };
        assert.equal(recipeReadMatchesScope(preview, scope, 'airk_parse', {}), true);
        assert.equal(recipeReadMatchesScope({ ...preview, scope_observation: undefined }, scope, 'airk_parse', {}), false);
        assert.equal(recipeReadMatchesScope(preview, { ...scope, revision: revision + 1 }, 'airk_parse', {}), false);
        assert.equal(recipeReadMatchesScope(preview, { ...scope, identity: '80'.repeat(32) }, 'airk_parse', {}), false);
        assert.equal(recipeReadMatchesScope(preview, { ...scope, roots: [otherRoot] }, 'airk_parse', {}), false);
        const crossed = { ...observation, members: [{ ...observation.members[0], source_root_ids: [root, otherRoot] }] };
        assert.equal(recipeReadMatchesScope({ ...preview, steps: [{ result: { scope_observation: crossed } }] },
            scope, 'airk_parse', {}), false);
    }
});

test('record views keep their native selector and final UTF-8 byte bounds', () => {
    const scope = { ...admitted, owner: 'window' as const, roots: [root] };
    const list = { schema: 'airk.workbench.read-work-list/1', result: { project_id: project, index_id: index } };
    assert.equal(recipeReadMatchesScope(list, scope, 'read_work', { view: 'list' }), true);
    assert.equal(recipeReadMatchesScope(list, { ...scope, index: 'idx_' + '80'.repeat(16) }, 'read_work', { view: 'list' }), false);
    const ref = { class: 'saved_query', id: 'ab'.repeat(16) };
    const detail = { schema: 'airk.workbench.read-work/1', result: { view: 'detail', ref } };
    assert.equal(recipeReadMatchesScope(detail, scope, 'read_work', { view: 'detail', ref }), true);
    assert.equal(recipeReadMatchesScope(detail, scope, 'read_work', { view: 'detail', ref: { ...ref, id: root } }), false);
    assert.equal(serializeRecipeResponse({ body: 'é' }), '{"body":"é"}');
    assert.throws(() => serializeRecipeResponse({ body: '日'.repeat(1_400_000) }), /serialized byte limit/);
});

test('Management previews the nine native recipes on the reviewed window selection', async () => {
    const cases = [
        { id: 'definition', parameters: { name: 'Queue' } }, { id: 'documents', parameters: { name: 'Queue' } },
        { id: 'impact', parameters: { name: 'Queue' } }, { id: 'tests', parameters: { name: 'Queue' } },
        { id: 'component', parameters: {} }, { id: 'readiness', parameters: {} },
        { id: 'airk.core/bug', parameters: { query: 'queue text', symbol: 'Queue' } },
        { id: 'airk.core/api', parameters: { query: 'queue text', symbol: 'Queue' } },
        { id: 'airk.core/explain', parameters: {} },
    ];
    let chosen = '', rendered: import('../management/impact/resultData').ResultState | undefined;
    const reads: string[][] = [];
    const reviewNotices: string[] = [];
    const ui = {
        window: {
            showQuickPick: async (options: (string | { value: string })[]) => options.includes('Preview a workflow guide')
                ? 'Preview a workflow guide' : options.find(option => typeof option === 'object' && option.value === chosen),
            showInputBox: async ({ title, prompt }: { title?: string; prompt: string }) => {
                if (title === 'Folder within this index (optional)') {
                    assert.equal(prompt, 'Leave blank to use the whole selected index.');
                    return 'lib/';
                }
                return prompt === 'Search words' ? 'queue text' : 'Queue';
            },
            showTextDocument: async () => { assert.fail('Workflow review must never open an exact-data document.'); },
            showInformationMessage: async (message: string) => { reviewNotices.push(message); return undefined; },
        },
    };
    const loader = Module as unknown as { _load(name: string, ...args: unknown[]): unknown };
    const original = loader._load;
    loader._load = function (name, ...args) {
        if (name === 'vscode') return ui;
        if (name === './management/impact/resultPanel') return {
            HostResultPanel: class { show(result: import('../management/impact/resultData').ResultState) { rendered = result; } },
        };
        return original.call(this, name, ...args);
    };
    let manage: typeof import('../workbenchRecipes').manageWorkbenchRecipes;
    try { ({ manageWorkbenchRecipes: manage } = require('../workbenchRecipes')); }
    finally { loader._load = original; }
    const response = { isError: false, structuredContent: { status: 'prepared', executed: false, plan: { digest: 'abcd' },
        scope_observation: { schema: 1, qualifier: 'selected_subset', fingerprint: '70'.repeat(32),
            selection: { owner: 'window', scope_identity: identity, catalog_revision: revision },
            members: [{ index_id: index, memberships: [{ project_id: project }], source_root_ids: [root] }] } } };
    const session = { hello: { serviceInstance: 'test-service' }, closed: false,
        control: async () => ({ status: 'catalog_page', page: { namespace, revision, continuation: null,
            items: [{ kind: 'membership', value: { index_id: index, project_id: project,
                rules: [{ at: { index_id: index, source_root_id: root, path: '' }, mode: 'subtree' }] } }] } }),
        invoke: async (argv: string[]) => { reads.push(argv); return { class: 'success', stdout: JSON.stringify(response) }; } };
    const host = { trusted: () => true, windowScope: {
        retryScope: () => ({ scope_identity: identity, window_scope_selection: selection }),
        searchScopeSummary: () => ({ automatic: false }),
    } };
    for (const recipe of cases) {
        reads.length = 0;
        chosen = recipe.id.replace('airk.core/', '');
        const stepCount = recipe.id === 'definition' ? 1 : 2;
        Object.assign(response.structuredContent.plan, { steps: Array.from({ length: stepCount }, () => ({})) });
        await manage({ session } as never, host as never, () => true);
        assert.equal(reads.length, 1, recipe.id);
        const argv = reads[0];
        assert.deepEqual(argv.slice(0, 4), ['tools', 'call', 'airk_parse', '--args']);
        const args = { schema: 'airk.parse.request/1', mode: 'prepare', recipe, path_prefix: 'lib/', response_mode: 'full' };
        assert.deepEqual(JSON.parse(argv[4]), args);
        assert.equal(argv[5], '--require-window-scope');
        assert.deepEqual(JSON.parse(argv[6]), selection);
        assert.deepEqual(argv.slice(7), ['--output', 'json']);
        assert.equal(rendered?.phase, 'success');
        assert.match(rendered?.summary.status ?? '', /review the reads/i);
        assert.equal(reviewNotices.at(-1), stepCount === 1
            ? 'Review the step below before running or saving this guide.'
            : 'Review the 2 workflow steps below before running or saving this guide.');
        assert.deepEqual(rendered?.technical?.value, { request: { name: 'airk_parse', arguments: args }, response });
    }
});
