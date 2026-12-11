// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import Module from 'node:module';
import test from 'node:test';

const namespace = '10'.repeat(16), identity = '20'.repeat(32);
const index = 'idx_' + '30'.repeat(16), project = 'prj_' + '40'.repeat(16), root = 'src_' + '50'.repeat(16);
const selected = { scope_identity: identity, window_scope_selection: {
    namespace, expected_catalog_revision: 3, index_ids: [index], project_ids: [project],
} };
const ref = { class: 'saved_query', id: 'ab'.repeat(16) };
const snapshot = '66'.repeat(32);

function dialogFixture(task: string, approve = false, scope: typeof selected = selected) {
    const ownerWrites: Record<string, unknown>[] = [];
    const launches: string[][] = [];
    const prompts: string[] = [];
    const outcomes: import('../management/impact/resultData').ResultState[] = [];
    const answers = ['settlement date', 'api/', 'api/internal/', 'Settlement exceptions'];
    const vscode = {
        workspace: { workspaceFolders: [{ uri: { scheme: 'file', fsPath: 'Coastal Atlas' } }] },
        window: {
            showQuickPick: async (items: (string | { label: string })[], options: { canPickMany?: boolean; title?: string } = {}) => {
                if (options.title) prompts.push(options.title);
                if (items.includes(task)) return task;
                if (options.canPickMany) return [items[0]];
                return items[0];
            },
            showInputBox: async ({ prompt, validateInput }: { prompt: string; validateInput?: (value: string) => unknown }) => {
                prompts.push(prompt);
                const answer = answers.shift();
                if (answer !== undefined) assert.equal(validateInput?.(answer), undefined);
                return answer;
            },
            showWarningMessage: async (message: string, { modal }: { modal: boolean }, action: string) => {
                assert.equal(modal, true);
                prompts.push(message);
                return approve ? action : undefined;
            },
            showInformationMessage: async (message: string, action: string) => {
                prompts.push(message);
                return approve ? action : undefined;
            },
            showSaveDialog: async ({ title }: { title: string }) => {
                prompts.push(title);
                return undefined;
            },
        },
    };
    const resolver = Module as unknown as { _load: (name: string, ...args: unknown[]) => unknown };
    const original = resolver._load;
    resolver._load = (name, ...args) => name === 'vscode' ? vscode
        : name === './management/impact/resultPanel' ? {
            HostResultPanel: class { show(value: import('../management/impact/resultData').ResultState) { outcomes.push(value); } },
        } : original.call(resolver, name, ...args);
    let manage: typeof import('../workbenchRecipes').manageWorkbenchRecipes;
    try {
        delete require.cache[require.resolve('../workbenchRecipes')];
        ({ manageWorkbenchRecipes: manage } = require('../workbenchRecipes'));
    } finally { resolver._load = original; }

    const airkctl = {
        session: {
            hello: { serviceInstance: 'fictional service' },
            control: async ({ catalog_page: { request } }: { catalog_page: { request: { kind: string } } }) => ({
                status: 'catalog_page',
                page: { namespace, revision: 3, continuation: null, items: request.kind === 'sources'
                    ? [{ kind: 'source', value: { index_id: index, id: root, enabled: true } }]
                    : [{ kind: 'membership', value: { index_id: index, project_id: project,
                        scope: [{ kind: 'subtree', path: '', source_root_id: root }] } }] },
            }),
            invoke: async (argv: string[]) => {
                assert.equal(argv[2], 'read_work');
                assert.deepEqual(JSON.parse(argv[4]), {
                    view: 'list', project_id: project, classes: ['saved_query', 'reusable_read_plan'], limit: 32,
                });
                const result = { project_id: project, index_id: index, next_cursor: null,
                    records: [{ ref, record: { title: 'Settlement exceptions' } }] };
                return { class: 'success', stdout: JSON.stringify({
                    isError: false, structuredContent: { schema: 'airk.workbench.read-work-list/1', result },
                }) };
            },
        },
        openAdmin: async (argv: string[]) => { launches.push(argv); return { class: 'success' }; },
        oneShotJson: async (argv: string[], { input }: { input: string }) => {
            assert.deepEqual(argv, ['records', 'owner']);
            const body = JSON.parse(input);
            ownerWrites.push(body);
            assert.equal(body.action, 'recipe');
            assert.deepEqual(body.scope, { index_id: index, roots: [root] });
            if (body.request.operation === 'preview_removal') return { status: 'previewed', preview: { snapshot } };
            return { status: body.request.operation === 'remove' ? 'removed' : 'saved' };
        },
    };
    const host = { trusted: () => true, windowScope: {
        retryScope: () => scope, searchScopeSummary: () => ({ automatic: false, label: 'Coastal Atlas' }),
    } };
    return { run: () => manage(airkctl as never, host as never, () => true), prompts, outcomes, ownerWrites, launches };
}

test('import handoff opens the browser Workbench for the selected project only when accepted', async () => {
    const confirmed = dialogFixture('Import saved searches and guides', true);
    await confirmed.run();
    assert.deepEqual(confirmed.launches, [['--path', `/admin/spaces/${project}/workbench/records`]]);
    assert.deepEqual(confirmed.ownerWrites, []);
    const canceled = dialogFixture('Import saved searches and guides');
    await canceled.run();
    assert.deepEqual(canceled.launches, []);
});

test('import handoff refuses a malformed project before requesting a browser bookmark', async () => {
    const f = dialogFixture('Import saved searches and guides', true, { ...selected,
        window_scope_selection: { ...selected.window_scope_selection, project_ids: ['prj_invalid'] } });
    await assert.rejects(f.run(), /Apply one project and one index/);
    assert.deepEqual(f.launches, []);
});

test('saved record removal requires confirmation and submits only the reviewed snapshot', async () => {
    for (const approve of [false, true]) {
        const f = dialogFixture('Review removal', approve);
        await f.run();
        assert.ok(f.prompts.includes('Remove Settlement exceptions from Coastal Atlas?'));
        const expected = [{ action: 'recipe', scope: { index_id: index, roots: [root] },
            request: { operation: 'preview_removal', ...ref } }];
        if (approve) expected.push({ action: 'recipe', scope: { index_id: index, roots: [root] },
            request: { operation: 'remove', ...ref, expected_snapshot: snapshot } as typeof expected[0]['request'] });
        assert.deepEqual(f.ownerWrites, expected);
        assert.ok(f.outcomes.some(outcome => outcome.title === 'Review removal'));
        assert.equal(f.outcomes.at(-1)?.title, approve ? 'Remove saved item' : 'Review removal');
    }
});

test('canceling the saved record destination runs no export write', async () => {
    const f = dialogFixture('Export saved searches and guides');
    await f.run();
    assert.deepEqual(f.prompts, ['Choose what to export', 'Save AIRK record bundle']);
    assert.deepEqual(f.ownerWrites, []);
    assert.deepEqual(f.outcomes, []);
});

test('Save a search sends the reviewed query and folder filters and reports its name', async () => {
    const f = dialogFixture('Save a search');
    await f.run();
    assert.equal(f.ownerWrites.length, 1);
    const body = f.ownerWrites[0] as { request: { id: string; operation: string; recipe: unknown } };
    assert.match(body.request.id, /^[0-9a-f]{32}$/);
    assert.equal(body.request.operation, 'save_query');
    assert.deepEqual(body.request.recipe, { title: 'Settlement exceptions', capture: 'full_text', inputs: {
        query: 'settlement date', path_prefix: 'api/', exclude_path_prefix: 'api/internal/',
    } });
    const saved = f.outcomes.at(-1);
    assert.equal(saved?.phase, 'success');
    assert.match(saved.summary.status, /Settlement exceptions was saved/);
});
