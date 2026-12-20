// SPDX-License-Identifier: Apache-2.0
// U105, U110: the window search scope as the workspace default agents use,
// the follow hook after user and automatic grants, and
// descriptions (`library describe` argv, bounds, catalog descriptions). Every
// session exchange is a recorded fake; expected frames and argv are written
// out here, never derived from the code under test.
import { strict as assert } from 'node:assert';
import { test } from 'node:test';
import { describeArgv, libraryCommands, WindowScope, type ScopeSelectionChange, type ScopeSession, WINDOW_SCOPE_KEY, WINDOW_SCOPE_CLEARED_KEY } from '../airkctl/features/windowScope';
import { WindowAgents } from '../airkctl/features/windowAgents';

const namespace = 'ab'.repeat(16);
const idx = (n: number) => 'idx_' + n.toString(16).padStart(2, '0').repeat(16);
const prj = (n: number) => 'prj_' + n.toString(16).padStart(2, '0').repeat(16);
const workspace = '/src/w';
const whole = (index_id: string) => [{ at: { index_id, source_root_id: 'src_' + '0f'.repeat(16), path: '' }, mode: 'subtree' }];
const page = (revision: number, items: unknown[]) => ({ status: 'catalog_page', page: { namespace, revision, items, continuation: null } });
const index = (n: number, extra: Record<string, unknown> = {}) => ({ kind: 'index', value: { id: idx(n), name: `Index ${n}`, tombstone: false, definition_revision: 1, source_revision: 1, backing: { root: `/src/${n}` }, ...extra } });
function memento(initial: Record<string, unknown> = {}) {
    const values = new Map(Object.entries(initial));
    return { values, get: <T>(key: string) => values.get(key) as T | undefined, update: async (key: string, value: unknown) => { if (value === undefined) { values.delete(key); } else { values.set(key, value); } } };
}
const ready = () => ['session/2', 'tools/1', 'window-scope/1'];
const base = () => ({ command: '/install/airk', installDir: '/install', root: '/src/demo' });

/** Set 1 holds idx 1 and 2 and carries a description; set 2 holds idx 4 (the workspace index) and 5. Each description write bumps the revision. */
function session() {
    const events: string[] = [];
    let revision = 7;
    const holds: Record<string, number[]> = { [prj(1)]: [1, 2], [prj(2)]: [4, 5] };
    const fake: ScopeSession = {
        control: async (method: any) => {
            const request = method.catalog_page.request, r = revision;
            events.push(`page:${request.kind}:${r}`);
            if (request.expected_catalog_revision !== null && request.expected_catalog_revision !== r) { return { status: 'failure', code: 'catalog_revision_changed' }; }
            if (request.kind === 'indexes') { return page(r, [index(1, { description: 'Line one\nLine <two>' }), index(2), index(4, { backing: { binding: workspace, root: '/src/w' } }), index(5)]); }
            if (request.kind === 'projects') {
                return page(r, Object.keys(holds).map(id => ({ kind: 'project', value: { id, name: `Set ${parseInt(id.slice(4, 6), 16)}`, definition_revision: 1, scope_revision: 1, defaults_revision: 1, default_indexes: [],
                    ...(id === prj(1) ? { description: 'Application services' } : {}) } })));
            }
            if (request.kind === 'memberships') {
                return page(r, Object.entries(holds).flatMap(([set, list]) => list.map(n => ({ set, n })))
                    .filter(row => (request.project_id === null || row.set === request.project_id) && (request.index_id === null || idx(row.n) === request.index_id))
                    .map(row => ({ kind: 'membership', value: { project_id: row.set, index_id: idx(row.n), revision: 1, rules: whole(idx(row.n)) } })));
            }
            throw new Error('unexpected control');
        },
        scopeSelect: async selection => ({ status: 'scope', scope_identity: 'cd'.repeat(32), catalog_revision: selection.expected_catalog_revision, expires_at_ms: 99 }) as any,
        scopeRelease: async () => ({ status: 'scope_released' }) as any,
    };
    const described: unknown[][] = [];
    const library = {
        createSet: async () => ({}),
        resolveFolder: async () => ({ selection: { namespace, expected_catalog_revision: revision, index_ids: [idx(4)], project_ids: [prj(2)] },
            index: { id: idx(4), name: 'Workspace index', root: workspace } }),
        describe: async (kind: string, id: string, text: string | undefined) => { described.push([kind, id, text]); revision++; return { argv: describeArgv(kind as 'index', id, text), class: 'success', steps: [{ status: 'catalog_applied' }] }; },
    };
    return { fake, library, events, described };
}

test('U105 reports the live grant and separates transient and automatic selection events from default changes', async () => {
    const s = session(), scope = new WindowScope(s.fake, ready, memento(), base, () => {}, s.library);
    const changes: ScopeSelectionChange[] = [];
    scope.onDidChangeSelection(change => changes.push(structuredClone(change)));
    assert.equal(scope.agentDefaultScope(), undefined);
    await scope.ensureDefault(workspace);
    assert.deepEqual(scope.agentDefaultScope(), { index_ids: [idx(4)], project_ids: [] }, 'automatic: the window\'s index');
    await scope.readSearchScope();
    await scope.applySearchScope({ project_ids: [prj(1)], index_ids: [idx(5)] });
    assert.deepEqual(scope.agentDefaultScope(), { index_ids: [idx(5)], project_ids: [prj(1)] }, 'union: the checked sets and indexes');
    await scope.selectTransient([prj(2)], [idx(5)]);
    assert.deepEqual(scope.agentDefaultScope(), { index_ids: [idx(5)], project_ids: [] }, 'exact: indexes narrowing a set are sent as indexes');
    await scope.selectTransient([prj(2)], []);
    assert.deepEqual(scope.agentDefaultScope(), { index_ids: [], project_ids: [prj(2)] });
    await scope.applySearchScope({ project_ids: [], index_ids: [] });
    assert.equal(scope.agentDefaultScope(), undefined);
    assert.deepEqual(changes, [
        { kind: 'automatic' },
        { kind: 'apply', scope: { index_ids: [idx(5)], project_ids: [prj(1)] } },
        { kind: 'transient' },
        { kind: 'transient' },
        { kind: 'clear' },
    ]);
});

test('U110 applying a scope stores it as the workspace default of the window folders; a refusal does not fail the apply', async () => {
    const s = session(), store = memento();
    const scope = new WindowScope(s.fake, ready, store, base, () => {}, s.library);
    const calls: string[][] = [];
    const agents = new WindowAgents({ session: { json: async argv => { calls.push([...argv]); throw Object.assign(new Error('Unwritable.'), { code: 'workspace_defaults_unwritable' }); } } },
        () => ['/work/app', '/work/lib'], () => {}, () => {}, { scope });
    agents.followExplicitScope(scope);
    await scope.ensureDefault(workspace);
    await agents.settled();
    assert.deepEqual(calls, [], 'the real inferred WindowScope event performs no default write');
    await scope.readSearchScope();
    const outcome = await scope.applySearchScope({ project_ids: [prj(1)], index_ids: [] });
    assert.equal(outcome.status, 'scope', 'the apply succeeds although storing the default was refused');
    await agents.settled();
    assert.deepEqual(calls, [['scope', 'default', '--workspace', '/work/app', '--workspace', '/work/lib', '--set', prj(1)]]);
});

test('a queued folder default clear never writes to folders that changed after consent', async () => {
    let folders = ['/private/first', '/private/second'];
    const calls: string[][] = [], warnings: string[] = [];
    let release!: () => void;
    const firstReply = new Promise<void>(resolve => { release = resolve; });
    const agents = new WindowAgents({ session: { json: async argv => {
        calls.push([...argv]);
        await firstReply;
        return {};
    } } }, () => folders, () => {}, undefined, { folderDefaultRefused: message => warnings.push(message) });
    const running = agents.storeWorkspaceDefault({ kind: 'apply', scope: {
        index_ids: [], project_ids: ['prj_01010101010101010101010101010101'],
    } });
    const clearing = agents.storeWorkspaceDefault({ kind: 'clear' });
    folders = ['/private/first', '/private/new'];
    release();
    await Promise.all([running, clearing]);
    assert.deepEqual(calls, [[
        'scope', 'default', '--workspace', '/private/first', '--workspace', '/private/second',
        '--set', 'prj_01010101010101010101010101010101',
    ]]);
    assert.deepEqual(warnings, ['The open folders changed. Review the folder defaults in Projects before applying again.']);
});

test('Clear retains the open folders even while the window grant is releasing', async () => {
    let folders = ['/private/reviewed'];
    const s = session();
    let markStarted!: () => void, releaseRead!: () => void;
    const started = new Promise<void>(resolve => { markStarted = resolve; });
    const release = new Promise<void>(resolve => { releaseRead = resolve; });
    const releaseScope = s.fake.scopeRelease.bind(s.fake);
    s.fake.scopeRelease = async () => {
        markStarted();
        await release;
        return releaseScope();
    };
    const scope = new WindowScope(s.fake, ready, memento(), base, undefined, s.library, () => undefined, () => folders);
    const calls: string[][] = [], warnings: string[] = [];
    const agents = new WindowAgents({ session: { json: async argv => { calls.push([...argv]); return {}; } } },
        () => folders, () => {}, undefined, { folderDefaultRefused: message => warnings.push(message) });
    agents.followExplicitScope(scope);
    const clearing = scope.clearSearchScope();
    await started;
    folders = ['/private/replacement'];
    releaseRead();
    await clearing;
    await agents.settled();
    assert.deepEqual(calls, []);
    assert.deepEqual(warnings, ['The open folders changed. Review the folder defaults in Projects before applying again.']);
});

test('transient scope selections preserve the saved default while Search scope Apply and Clear write it', async () => {
    const s = session();
    const remembered = { namespace, index_ids: [], project_ids: [prj(1)], explicit: false, union: true };
    const store = memento({ [WINDOW_SCOPE_KEY]: remembered });
    const scope = new WindowScope(s.fake, ready, store, base, undefined, s.library);
    const calls: string[][] = [];
    let stored: string | undefined = prj(1);
    const agents = new WindowAgents({ session: { json: async argv => {
        calls.push([...argv]);
        const at = argv.indexOf('--set');
        stored = at === -1 ? undefined : argv[at + 1];
        return {};
    } } }, () => [workspace], () => {});
    const listening = agents.followExplicitScope(scope);
    try {
        await scope.restore();
        await scope.selectTransient([prj(2)], [idx(4)]);
        await agents.settled();
        assert.deepEqual(scope.managementSelection()?.index_ids, [idx(4)]);
        assert.deepEqual(calls, []);
        assert.equal(stored, prj(1));
        assert.deepEqual(store.values.get(WINDOW_SCOPE_KEY), remembered);

        await scope.selectTransient([prj(2)], [idx(5)]);
        await agents.settled();
        assert.deepEqual(scope.managementSelection()?.index_ids, [idx(5)]);
        assert.deepEqual(calls, []);
        assert.equal(stored, prj(1));
        assert.deepEqual(store.values.get(WINDOW_SCOPE_KEY), remembered);
        assert.equal(store.values.has(WINDOW_SCOPE_CLEARED_KEY), false);

        await scope.resumeDefaultSearch(workspace);
        await agents.settled();
        assert.deepEqual(scope.managementSelection()?.index_ids, [idx(1), idx(2)]);
        assert.equal(stored, prj(1));
        assert.deepEqual(calls, []);

        await scope.applySearchScope({ project_ids: [prj(2)], index_ids: [] });
        await agents.settled();
        assert.deepEqual(calls, [['scope', 'default', '--workspace', workspace, '--set', prj(2)]]);
        assert.equal(stored, prj(2));
        await scope.clearSearchScope();
        await agents.settled();
        assert.deepEqual(calls, [
            ['scope', 'default', '--workspace', workspace, '--set', prj(2)],
            ['scope', 'default', '--workspace', workspace],
        ]);
        assert.equal(stored, undefined);
        assert.equal(store.values.has(WINDOW_SCOPE_KEY), false);
    } finally { listening.dispose(); }
});

test('Management This window applies and releases an exact reviewed scope without writing or publishing saved defaults', async () => {
    const s = session();
    const remembered = { namespace, index_ids: [], project_ids: [prj(1)], explicit: false, union: true };
    const store = memento({ [WINDOW_SCOPE_KEY]: remembered });
    const nativeChanges: unknown[] = [];
    const scope = new WindowScope({
        ...s.fake,
        scopeSelect: async selection => { nativeChanges.push(selection); return s.fake.scopeSelect(selection); },
        scopeRelease: async () => { nativeChanges.push('release'); return s.fake.scopeRelease(); },
    }, ready, store, base, undefined, s.library);
    const savedDefaultWrites: string[][] = [];
    const agents = new WindowAgents({ session: { json: async argv => { savedDefaultWrites.push([...argv]); return {}; } } },
        () => [workspace], () => {});
    const following = agents.followExplicitScope(scope);
    const changes: ScopeSelectionChange[] = [];
    const listening = scope.onDidChangeSelection(change => changes.push(change));
    try {
        await scope.restore();
        await scope.readSearchScope();
        nativeChanges.length = 0;
        changes.length = 0;
        const reviewed = { namespace, revision: 7 };
        const selection = { project_ids: [prj(2)], index_ids: [idx(5)] };

        const grant = await scope.applyManagementSelection(selection, reviewed);
        assert.equal(grant.status, 'scope');
        assert.deepEqual(scope.managementSelection()?.index_ids, [idx(5)]);
        assert.deepEqual(nativeChanges, [{ namespace, expected_catalog_revision: 7, ...selection }]);
        assert.equal(await scope.resumeDefaultSearch(workspace), false, 'a new search keeps the Management window selection');
        await agents.settled();
        assert.deepEqual(savedDefaultWrites, []);
        assert.deepEqual([...store.values], [[WINDOW_SCOPE_KEY, remembered]]);
        assert.deepEqual(changes, [{ kind: 'management' }]);

        for (const nextSelection of [selection, {}]) {
            await assert.rejects(scope.applyManagementSelection(nextSelection, { namespace, revision: 6 }),
                (error: { code: string }) => error.code === 'catalog_revision_changed_refresh');
        }
        assert.equal(nativeChanges.length, 1, 'a stale review sends neither an apply nor a release');
        assert.deepEqual(await scope.applyManagementSelection({}, reviewed), { status: 'scope_released' });
        await scope.restore();
        await scope.ensureDefault(workspace);
        await agents.settled();
        assert.equal(scope.managementSelection(), undefined);
        assert.equal(scope.readRoute()?.state, 'cleared');
        assert.deepEqual(nativeChanges, [{ namespace, expected_catalog_revision: 7, ...selection }, 'release']);
        assert.deepEqual(savedDefaultWrites, []);
        assert.deepEqual([...store.values], [[WINDOW_SCOPE_KEY, remembered]]);
        assert.deepEqual(changes, [{ kind: 'management' }, { kind: 'management' }]);

        await scope.applySearchScope({ project_ids: [prj(2)], index_ids: [idx(1)] });
        await agents.settled();
        assert.deepEqual(scope.managementSelection()?.index_ids, [idx(4), idx(5), idx(1)]);
        assert.deepEqual(store.values.get(WINDOW_SCOPE_KEY), {
            namespace, project_ids: [prj(2)], index_ids: [idx(1)], explicit: true, union: true,
        });
        await scope.clearSearchScope();
        await agents.settled();
        assert.deepEqual(savedDefaultWrites, [
            ['scope', 'default', '--workspace', workspace, '--index', idx(1), '--set', prj(2)],
            ['scope', 'default', '--workspace', workspace],
        ]);
        assert.deepEqual([...store.values], [[WINDOW_SCOPE_CLEARED_KEY, true]]);
        assert.deepEqual(changes.slice(-2), [
            { kind: 'apply', scope: { project_ids: [prj(2)], index_ids: [idx(1)] } },
            { kind: 'clear' },
        ]);
    } finally { following.dispose(); listening.dispose(); }
});

test('U105 descriptions: library describe argv, bounds, and the catalog descriptions read again afterwards', async () => {
    assert.deepEqual(describeArgv('index', idx(1), 'Line one\nLine two'), ['library', 'describe', '--index', idx(1), '--text=Line one\nLine two', '--yes']);
    // One token, so a description starting with "-" is never read as an option.
    assert.deepEqual(describeArgv('index', idx(1), '- bullet'), ['library', 'describe', '--index', idx(1), '--text=- bullet', '--yes']);
    assert.deepEqual(describeArgv('set', prj(1), undefined), ['library', 'describe', '--set', prj(1), '--clear', '--yes']);
    const invoked: unknown[] = [];
    const steps = [
        { status: 'catalog_preview', preview: { operation: { operation: 'set_index_description', description: 'Text' } } },
        { status: 'catalog_applied', receipt: { catalog_revision: 8 } },
    ];
    const commands = libraryCommands({ invoke: async (argv, options) => {
        invoked.push([argv, options]);
        return argv.includes('--clear') ? { exitCode: 1, class: 'refused', stdout: '', stderr: '',
            error: { airkctl_error: 1, class: 'refused', code: 'catalog_revision_changed', message: 'Changed.', retryable: false } }
            : { exitCode: 0, class: 'success', stdout: JSON.stringify({ status: 'catalog_change', steps }) + '\n', stderr: '' };
    } });
    const args = ['library', 'describe', '--index', idx(1), '--text=Text', '--yes', '--output', 'json'];
    assert.deepEqual(await commands.describe!('index', idx(1), 'Text'), { status: 'catalog_change', argv: args, class: 'success', exitCode: 0, steps });
    await assert.rejects(commands.describe!('set', prj(1), undefined), (error: any) =>
        error.code === 'catalog_revision_changed' && /not cleared/.test(error.message) && error.nativeResponse.native === undefined);
    assert.deepEqual(invoked, [
        [args, { deadlineMs: 60_000 }],
        [['library', 'describe', '--set', prj(1), '--clear', '--yes', '--output', 'json'], { deadlineMs: 60_000 }],
    ]);

    const s = session(), scope = new WindowScope(s.fake, ready, memento(), base, () => {}, s.library);
    await scope.readSearchScope();
    assert.deepEqual(scope.choiceInfo('index', idx(1)), { name: 'Index 1', description: 'Line one\nLine <two>' });
    assert.deepEqual(scope.choiceInfo('set', prj(1)), { name: 'Set 1', description: 'Application services' });
    assert.deepEqual(scope.choiceInfo('index', idx(2)), { name: 'Index 2' });
    for (const [kind, id, text, code] of [['index', idx(1), 'x'.repeat(1025), 'description_invalid'], ['index', idx(1), 'tab\there', 'description_invalid'], ['index', idx(1), '   ', 'description_invalid'],
        ['set', idx(1), 'Text', 'description_target_invalid'], ['grant', idx(1), 'Text', 'description_target_invalid']] as const) {
        await assert.rejects(scope.describe(kind, id, text), (error: any) => error.code === code, `${kind} ${text.slice(0, 8)}`);
    }
    assert.equal(s.described.length, 0, 'invalid descriptions are never sent');
    s.events.length = 0;
    await scope.describe('index', idx(1), 'é'.repeat(512));
    await scope.describe('set', prj(1), undefined);
    assert.deepEqual(s.described, [['index', idx(1), 'é'.repeat(512)], ['set', prj(1), undefined]]);
    assert.deepEqual(s.events.slice(0, 2), ['page:indexes:8', 'page:projects:8'], 'the choices are read again at the new revision');
});
