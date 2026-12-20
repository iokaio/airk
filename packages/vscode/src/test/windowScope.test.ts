// SPDX-License-Identifier: Apache-2.0
// Window scope and unselected reads use recorded session frames.
import { strict as assert } from 'node:assert';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import * as path from 'node:path';
import { test } from 'node:test';
import { SCOPE_PAGE_BYTES, WINDOW_SCOPE_CLEARED_KEY, WINDOW_SCOPE_KEY, WindowScope, WindowScopeError, libraryCommands, windowScopeKey, type ScopeSession } from '../airkctl/features/windowScope';
import { AirkctlToolSession, readFailureCode, selectionArguments } from '../airkctl/tools';

const namespace = 'ab'.repeat(16);
const idx = (n: number) => 'idx_' + n.toString(16).padStart(2, '0').repeat(16);
const prj = (n: number) => 'prj_' + n.toString(16).padStart(2, '0').repeat(16);
const index = (n: number) => ({ kind: 'index', value: { id: idx(n), name: `Index ${n}`, tombstone: false, definition_revision: 1, source_revision: 1, backing: { root: `/src/${n}` } } });
const project = (n: number) => ({ kind: 'project', value: { id: prj(n), name: `Set ${n}`, definition_revision: 1, scope_revision: 1, defaults_revision: 1, default_indexes: [] } });
const atom = { source_root_id: 'src_' + '0f'.repeat(16), path: '' };
/** A member whose rules only leave a folder out, so the project includes nothing of that index. */
const excluded = [{ ...atom, path: 'drafts', mode: 'exclude' }];
const membership = (p: number, i: number, rules: { source_root_id: string; path: string; mode?: string }[] = [atom]) => ({ kind: 'membership', value: {
    project_id: prj(p), index_id: idx(i), revision: 1,
    rules: rules.map(({ mode = 'subtree', ...at }) => ({ at: { index_id: idx(i), ...at }, mode })) } });
const cursor = (kind: string, revision: number, after: string, extra: Record<string, unknown> = {}) => ({ kind, namespace, revision, after, index_id: null, project_id: null, ...extra });
const page = (revision: number, items: unknown[], continuation: unknown = null) => ({ status: 'catalog_page', page: { namespace, revision, items, continuation } });

/** A scripted session: `control` answers by request kind (and `after`/`project_id`); window frames are recorded. */
function session(revision: () => number, outcomes: { select?: (selection: any) => any; release?: () => any } = {}) {
    const controls: any[] = [], selects: any[] = [], releases: number[] = [];
    const fake: ScopeSession = {
        control: async (method: any) => {
            controls.push(structuredClone(method));
            const request = method.catalog_page.request, r = revision();
            if (request.expected_catalog_revision !== null && request.expected_catalog_revision !== r) { return { status: 'failure', code: 'catalog_revision_changed' }; }
            if (request.kind === 'indexes') { return request.after ? page(r, [index(2)]) : page(r, [index(1)], cursor('indexes', r, idx(1))); }
            if (request.kind === 'projects') { return page(r, [project(1), project(2)]); }
            if (request.kind === 'memberships') {
                // A member that only leaves a folder out is not one of the derived indexes.
                if (request.project_id === prj(1)) { return request.after ? page(r, [membership(1, 2), membership(1, 3, excluded)]) : page(r, [membership(1, 1)], cursor('memberships', r, idx(1), { project_id: prj(1) })); }
                // By index (U103): idx 1 and 2 are read through set 1; idx 3's only member leaves a folder out.
                if (request.index_id === idx(1)) { return page(r, [membership(1, 1)]); }
                if (request.index_id === idx(2)) { return page(r, [membership(1, 2)]); }
                if (request.index_id === idx(3)) { return page(r, [membership(1, 3, excluded)]); }
                if (request.index_id === null && request.project_id === null) { return page(r, [membership(1, 1), membership(1, 2), membership(1, 3, excluded)]); }
                return page(r, []);
            }
            throw new Error('unexpected control');
        },
        scopeSelect: async selection => { selects.push(structuredClone(selection)); return outcomes.select?.(selection) ?? { status: 'scope', scope_identity: 'cd'.repeat(32), catalog_revision: selection.expected_catalog_revision, expires_at_ms: 99 }; },
        scopeRelease: async () => { releases.push(1); return outcomes.release?.() ?? { status: 'scope_released' }; },
    };
    return { fake, controls, selects, releases };
}
function memento(initial: Record<string, unknown> = {}) {
    const values = new Map(Object.entries(initial));
    return { values, get: <T>(key: string) => values.get(key) as T | undefined, update: async (key: string, value: unknown) => { if (value === undefined) { values.delete(key); } else { values.set(key, value); } } };
}
const ready = () => ['session/2', 'tools/1', 'window-scope/1'];
const base = () => ({ command: '/install/airk', installDir: '/install', root: '/src/demo' });

test('a stored default admits a source by its index or by a project that covers the path, and no folders admit nothing', async () => {
    const enabled = new Map([[idx(1), true], [idx(4), true]]);
    const root = (index: string) => 'src_' + index.slice(4);
    const fake: any = {
        control: async (input: any) => {
            const detail = input.catalog_detail, request = input.catalog_page?.request;
            if (detail) {
                const index = 'idx_' + detail.entity.id.slice(4);
                return { status: 'catalog_detail', detail: { namespace, revision: 7, item: { kind: 'source', value: { id: detail.entity.id, index_id: index, enabled: enabled.get(index) } } } };
            }
            if (request.kind === 'indexes') return page(7, [index(1)]);
            return page(7, [membership(1, 1, [{ source_root_id: root(idx(1)), path: 'src' }])]);
        },
        scopeSelect: async () => { throw new Error('unexpected select'); },
        scopeRelease: async () => ({ status: 'scope_released' }),
    };
    const workspaceDefault = JSON.stringify({ folder: '/src/demo', index_ids: [idx(4)], index_set_ids: [prj(1)], applied_unix_ms: 1 });
    const scope = new WindowScope(fake, ready, memento(), base, undefined, { resolveFolder: async () => ({ workspace: '/src/demo', workspaceDefault }) } as any);
    const at = (id: string, path: string) => ({ index_id: id, source_root_id: root(id), source_relative_path: path });
    const sources = [at(idx(4), 'any/file.rs'), at(idx(1), 'src/lib.rs'), at(idx(1), 'srcs/lib.rs')];
    await assert.rejects(scope.admissions(sources), (error: any) => error.code === 'request_superseded');
    await scope.ensureDefault('/src/demo');
    assert.deepEqual(await scope.admissions(sources), [{ projects: [], whole: true }, { projects: [prj(1)], whole: false }, { projects: [], whole: false }]);
    enabled.set(idx(4), false);
    assert.deepEqual((await scope.admissions(sources))[0], { projects: [], whole: false }, 'a folder that is no longer read');
    await scope.clearSearchScope();
    await assert.rejects(scope.admissions(sources), (error: any) => error.code === 'request_superseded');
});

test('automatic workspace grants resolve the admitted project name through canonical catalog detail', async () => {
    const s = session(() => 7);
    const selection = { namespace, expected_catalog_revision: 7, project_ids: [prj(1)], index_ids: [idx(1)] };
    const detail = { namespace, revision: 7, item: project(1) };
    let result = { status: 'catalog_detail', detail };
    const calls: unknown[] = [];
    const scope = new WindowScope({ ...s.fake, async control(method) { calls.push(method); return result; } },
        ready, memento(), base, undefined, {
            createSet: async () => { throw Error('Unexpected mutation'); },
            resolveFolder: async () => ({ selection, index: { id: idx(1), name: 'Export index', root: '/src/demo' } }),
        });
    await scope.ensureDefault('/src/demo');
    assert.deepEqual(s.selects, [selection]);
    assert.equal(await scope.projectDisplayName(prj(2)), undefined);
    assert.equal(await scope.projectDisplayName(prj(1)), 'Set 1');
    assert.deepEqual(calls, [{ catalog_detail: { entity: { kind: 'project', id: prj(1) }, expected_catalog_revision: 7 } }]);
    result = { status: 'catalog_detail', detail: { ...detail, namespace: 'ef'.repeat(16) } };
    await assert.rejects(scope.projectDisplayName(prj(1)), { code: 'scoped_read_unavailable' });
    result = { status: 'catalog_detail', detail: { ...detail, item: { ...detail.item, value: { ...detail.item.value, name: '' } } } };
    assert.equal(await scope.projectDisplayName(prj(1)), undefined);
    assert.deepEqual(scope.managementSelection(), selection);
});

test('scope choices page both kinds at one catalog revision and continue the index page at that revision', async () => {
    const s = session(() => 7), scope = new WindowScope(s.fake, ready, memento(), base);
    const choices = await scope.readSearchScope();
    assert.deepEqual(s.controls, [
        { catalog_page: { request: { kind: 'indexes', index_id: null, project_id: null, after: null, expected_catalog_revision: null, limit: 16, max_bytes: SCOPE_PAGE_BYTES } } },
        { catalog_page: { request: { kind: 'projects', index_id: null, project_id: null, after: null, expected_catalog_revision: 7, limit: 16, max_bytes: 49152 } } },
    ]);
    assert.deepEqual(choices.indexes.map(item => item.id), [idx(1)]);
    assert.deepEqual(choices.projects.map(item => item.id), [prj(1), prj(2)]);
    assert.equal(choices.revision, 7); assert.equal(choices.namespace, namespace); assert.equal(choices.active, false);
    await scope.readSearchScope('indexes', true);
    assert.deepEqual(s.controls[2], { catalog_page: { request: { kind: 'indexes', index_id: null, project_id: null, after: cursor('indexes', 7, idx(1)), expected_catalog_revision: 7, limit: 16, max_bytes: 49152 } } });
    assert.deepEqual(scope.searchScopeChoices()!.indexes.map(item => item.id), [idx(1), idx(2)]);
    assert.equal(scope.searchScopeChoices()!.responses.length, 3, 'every complete native page is retained');
    await assert.rejects(scope.readSearchScope('projects', true), (error: any) => error.code === 'catalog_continuation_unavailable');
});

test('apply sends exactly one scope_select frame with the set members at the read revision, persists it and clear releases', async () => {
    const store = memento(), s = session(() => 7), scope = new WindowScope(s.fake, ready, store, base);
    let changes = 0; scope.onDidChange(() => { changes++; });
    await scope.readSearchScope();
    const outcome = await scope.applySearchScope({ index_ids: [], project_ids: [prj(1)] });
    assert.deepEqual(s.selects, [{ namespace, expected_catalog_revision: 7, index_ids: [idx(1), idx(2)], project_ids: [prj(1)] }]);
    assert.deepEqual(s.controls.slice(2).map(method => [method.catalog_page.request.kind, method.catalog_page.request.project_id, method.catalog_page.request.expected_catalog_revision]),
        [['memberships', prj(1), 7], ['memberships', prj(1), 7]], 'memberships are paged at the read revision');
    assert.equal(outcome.status, 'scope');
    assert.equal(scope.active, true);
    assert.deepEqual(scope.searchScopeSummary(), { available: true, active: true, outOfDate: false, remembered: true, label: 'Set 1',
        indexIds: [idx(1), idx(2)], projectIds: [prj(1)], scopeIdentity: 'cd'.repeat(32), catalogRevision: 7 });
    assert.deepEqual(store.values.get(WINDOW_SCOPE_KEY), { namespace, project_ids: [prj(1)], index_ids: [], explicit: false, union: true }, 'U104: the checked choice is remembered as a union');
    const spec = scope.spec()!;
    assert.equal(spec.windowScope!.key, windowScopeKey({ namespace, project_ids: [prj(1)], index_ids: [idx(2), idx(1)] }), 'the key ignores order');
    assert.match(spec.service!.project, /^[0-9a-f]{64}$/);
    // U104: an index outside the chosen sets is added through its own sets; one in no set, without a
    // set-create command, is refused before any frame with the way to give it a set.
    await assert.rejects(scope.applySearchScope({ index_ids: [idx(9)], project_ids: [prj(1)] }), (error: any) => error.code === 'window_scope_index_not_readable');
    await assert.rejects(scope.applySearchScope({ index_ids: [idx(9)], project_ids: [] }), (error: any) => error.code === 'window_scope_index_not_readable'
        && error.message === 'The selected index is outside every project. In AIRK Management, open Projects to add this index to a project, or open Indexes and sources to make this folder searchable.'
        && error.nativeResponse.index_ids[0] === idx(9));
    assert.equal(s.selects.length, 1);
    await scope.applySearchScope({ index_ids: [], project_ids: [] });
    assert.deepEqual(s.releases, [1]); assert.equal(scope.active, false);
    assert.equal(store.values.has(WINDOW_SCOPE_KEY), false, 'clearing forgets the remembered choice');
    assert.ok(changes >= 3);
});

test('management applies only its reviewed revision and does not create an index set', async () => {
    let revision = 7, creates = 0;
    const s = session(() => revision);
    const scope = new WindowScope(s.fake, ready, memento(), base, undefined, {
        createSet: async () => { creates++; return {}; },
    });
    await scope.readSearchScope();
    const reviewed = { namespace, revision };
    revision = 8;
    await scope.readSearchScope();
    await assert.rejects(scope.applySearchScope({ project_ids: [prj(1)] }, reviewed),
        (error: any) => error.code === 'catalog_revision_changed_refresh');
    await assert.rejects(scope.applySearchScope({ index_ids: [idx(3)] }, { namespace, revision }),
        (error: any) => error.code === 'window_scope_index_not_readable');
    assert.deepEqual(s.selects, []);
    assert.equal(creates, 0);
    await scope.applySearchScope({ project_ids: [prj(1)], index_ids: [idx(1)] }, { namespace, revision });
    assert.deepEqual(s.selects, [{ namespace, expected_catalog_revision: 8, index_ids: [idx(1)], project_ids: [prj(1)] }]);
});

test('management refreshes a stale set-only choice before granting its exact members', async () => {
    let revision = 7;
    const s = session(() => revision), scope = new WindowScope(s.fake, ready, memento(), base);
    const choice = { index_ids: [], project_ids: [prj(1)] };
    await scope.readSearchScope();

    revision = 8;
    await assert.rejects(scope.applySearchScope(choice, { namespace, revision: 7 }), {
        code: 'catalog_revision_changed',
        message: 'The list of projects and indexes changed. Refresh Projects and apply your selection again.',
        nativeResponse: { status: 'failure', code: 'catalog_revision_changed' },
    });
    assert.deepEqual(s.selects, []);

    await scope.readSearchScope();
    await scope.applySearchScope(choice, { namespace, revision: 8 });
    assert.deepEqual(s.selects, [{
        namespace, expected_catalog_revision: 8, index_ids: [idx(1), idx(2)], project_ids: [prj(1)],
    }]);
    assert.equal(scope.searchScopeSummary().label, 'Set 1');
});

test('active file coverage uses the exact source membership of the held Window scope', async (t) => {
    const root = await mkdtemp(path.join(tmpdir(), 'airk-window-scope-'));
    t.after(() => rm(root, { recursive: true }));
    const scopedFile = 'indexed.ts';
    const outsideScope = 'other.ts';
    await Promise.all([scopedFile, outsideScope].map(file => writeFile(path.join(root, file), '')));
    const scopeSpelling = process.platform === 'win32' ? scopedFile.toUpperCase() : scopedFile;
    const s = session(() => 7), control = s.fake.control;
    s.fake.control = async (input: any) => {
        if (input.catalog_detail) {
            assert.deepEqual(input.catalog_detail, {
                entity: { kind: 'source', id: atom.source_root_id }, expected_catalog_revision: 7,
            });
            return { status: 'catalog_detail', detail: { namespace, revision: 7, item: {
                kind: 'source', value: { id: atom.source_root_id, index_id: idx(1), enabled: true, canonical_path: root, aliases: [] },
            } } };
        }
        if (input.catalog_page.request.kind === 'memberships') {
            return page(7, [membership(1, 1, [{ ...atom, path: scopeSpelling }])]);
        }
        return control(input);
    };
    const scope = new WindowScope(s.fake, ready, memento(), base);
    await scope.readSearchScope();
    await scope.applySearchScope({ index_ids: [], project_ids: [prj(1)] }, { namespace, revision: 7 });
    assert.equal(await scope.containsFile(path.join(root, scopedFile), () => true), true);
    assert.equal(await scope.containsFile(path.join(root, outsideScope), () => true), false);
    assert.equal(await scope.containsFile(path.join(root, scopedFile), () => false), undefined);
    assert.equal(scope.spec()?.windowScope?.grantAnchor, 'cd'.repeat(32));
    scope.refused('scoped_read_unavailable');
    assert.equal(scope.spec()?.windowScope?.outOfDate, true);
    assert.equal(scope.managementSelection(), undefined);
});

test('a refused grant keeps its code; scoped_read_unavailable marks an active scope out of date', async () => {
    let refuse = false;
    const s = session(() => 7, { select: () => refuse ? { status: 'refused', code: 'scoped_read_unavailable', retryable: false } : undefined });
    const scope = new WindowScope(s.fake, ready, memento(), base);
    await scope.readSearchScope(); await scope.applySearchScope({ project_ids: [prj(1)] });
    refuse = true;
    await assert.rejects(scope.applySearchScope({ project_ids: [prj(1)], index_ids: [idx(1)] }), (error: any) => error.code === 'scoped_read_unavailable' && error.message === 'Selection out of date. Choose what to search in Projects.');
    assert.equal(scope.active, true, 'a refused grant leaves the previous one'); assert.equal(scope.searchScopeSummary().outOfDate, true);
});

test('a refused window read (Q4 already re-selected once) marks the scope out of date; other codes do not', async () => {
    const s = session(() => 7), scope = new WindowScope(s.fake, ready, memento(), base);
    await scope.readSearchScope(); await scope.applySearchScope({ project_ids: [prj(1)] });
    scope.refused('not_yet_served'); assert.equal(scope.searchScopeSummary().outOfDate, false);
    scope.refused('scoped_read_unavailable'); assert.equal(scope.searchScopeSummary().outOfDate, true);
    assert.equal(scope.searchScopeChoices()!.outOfDate, true);
});

test('without window-scope/1 nothing is read, granted or shown', async () => {
    const s = session(() => 7), scope = new WindowScope(s.fake, () => ['session/2', 'tools/1'], memento({ [WINDOW_SCOPE_KEY]: { namespace, project_ids: [prj(1)], index_ids: [idx(1)], explicit: true } }), base);
    await assert.rejects(scope.readSearchScope(), (error: any) => error.code === 'window_scope_unavailable');
    await assert.rejects(scope.applySearchScope({ project_ids: [prj(1)] }), (error: any) => error.code === 'window_scope_unavailable');
    await scope.restore();
    assert.deepEqual([s.controls.length, s.selects.length], [0, 0]);
    assert.equal(scope.searchScopeSummary().available, false); assert.equal(scope.spec(), undefined);
});

test('a remembered choice is applied again only after the catalog is read at its current revision', async () => {
    let revision = 7;
    const store = memento(), s = session(() => revision), scope = new WindowScope(s.fake, ready, store, base);
    await scope.readSearchScope(); await scope.applySearchScope({ project_ids: [prj(1)], index_ids: [idx(2)] });
    scope.lost(); assert.equal(scope.active, false);
    revision = 9; s.controls.length = 0;
    await scope.restore();
    assert.deepEqual(s.controls.slice(0, 2).map(method => [method.catalog_page.request.kind, method.catalog_page.request.expected_catalog_revision]), [['indexes', null], ['projects', 9]],
        'the catalog is read again before the grant');
    assert.deepEqual(s.selects.at(-1), { namespace, expected_catalog_revision: 9, index_ids: [idx(1), idx(2)], project_ids: [prj(1)] },
        'the current revision, never the stale one; U104: a checked member index does not narrow its set');
    assert.equal(scope.active, true);
    // A remembered index no longer in its set is not applied; the user reselects.
    const stale = memento({ [WINDOW_SCOPE_KEY]: { namespace, project_ids: [prj(1)], index_ids: [idx(5)], explicit: true } }), s2 = session(() => 3);
    const other = new WindowScope(s2.fake, ready, stale, base, () => {});
    await other.restore();
    assert.equal(s2.selects.length, 0); assert.equal(other.active, false); assert.equal(other.searchScopeSummary().outOfDate, true);
});

test('reads under the window scope name no selection and report scoped_read_unavailable; project reads name the project', async () => {
    assert.deepEqual(selectionArguments({ window: true, project: 'ab'.repeat(32) }), []);
    const seen: string[][] = [], failed: string[] = [];
    let window = true;
    const refused = { exitCode: 1, class: 'refused' as const, stdout: '', stderr: '', error: { code: 'scoped_read_unavailable', message: 'The catalog changed.', retryable: false } };
    let answer: any = { exitCode: 0, class: 'success' as const, stdout: '{"content":[{"type":"text","text":"{}"}]}', stderr: '' };
    const fake = { closed: false, invoke: async (argv: string[]) => { seen.push(argv); return answer; } };
    const tools = new AirkctlToolSession(fake as never, () => window ? { window: true } : { project: 'ab'.repeat(32) }, { windowReadFailed: code => failed.push(code) });
    await tools.request('tools/call', { name: 'airk_search', arguments: { query: 'x' } }, 1000);
    assert.deepEqual(seen[0], ['tools', 'call', 'airk_search', '--args', '{"query":"x"}', '--output', 'json']);
    window = false;
    await tools.request('tools/call', { name: 'airk_search', arguments: { query: 'x' } }, 1000);
    assert.deepEqual(seen[1], ['tools', 'call', 'airk_search', '--args', '{"query":"x"}', '--service-project', 'ab'.repeat(32), '--output', 'json'], 'the selection is chosen per call');
    window = true; answer = refused;
    await assert.rejects(tools.request('tools/call', { name: 'airk_search', arguments: {} }, 1000));
    assert.deepEqual(failed, ['scoped_read_unavailable']);
    answer = { exitCode: 0, class: 'success', stdout: JSON.stringify({ isError: true, content: [{ type: 'text', text: JSON.stringify({ error: { code: 'window_scope_not_granted' } }) }] }), stderr: '' };
    await tools.request('tools/call', { name: 'airk_search', arguments: {} }, 1000);
    assert.deepEqual(failed, ['scoped_read_unavailable', 'window_scope_not_granted'], 'an error envelope on a success exit is seen too');
    assert.equal(readFailureCode({ exitCode: 1, class: 'refused', stdout: '{"error":{"code":"not_yet_served"}}', stderr: '' }), 'not_yet_served');
});


test('Transient selections acquire their scope after reading the catalog at its current revision', async () => {
    let revision = 4;
    const s = session(() => revision), scope = new WindowScope(s.fake, ready, memento(), base);
    await scope.readSearchScope(); revision = 5;
    await scope.selectTransient([prj(1)], [idx(1)]);
    assert.deepEqual(s.controls.slice(2, 4).map(method => [method.catalog_page.request.kind, method.catalog_page.request.expected_catalog_revision]), [['indexes', null], ['projects', 5]]);
    assert.deepEqual(s.selects, [{ namespace, expected_catalog_revision: 5, index_ids: [idx(1)], project_ids: [prj(1)] }]);
    // U103: an index alone resolves to the index sets that hold it; only the index is shown checked.
    await scope.selectTransient(undefined, [idx(2)]);
    assert.deepEqual(s.selects.at(-1), { namespace, expected_catalog_revision: 5, index_ids: [idx(2)], project_ids: [prj(1)] });
    assert.deepEqual(scope.searchScopeSelection(), { index_ids: [idx(2)], project_ids: [], active: true });
    await assert.rejects(scope.selectTransient(undefined, [idx(3)]), (error: any) => error.code === 'window_scope_index_not_readable', 'an empty-scope membership is no index set');
    await assert.rejects(scope.selectTransient(undefined, undefined), (error: any) => error.code === 'window_scope_project_required');
    assert.equal(s.selects.length, 2);
});

test('opening one project replaces only the live grant, reads past the first page for its name and keeps the saved choice', async () => {
    const s = session(() => 7), saved = { namespace, project_ids: [prj(2)], index_ids: [], explicit: false };
    const store = memento({ [WINDOW_SCOPE_KEY]: saved }), changes: unknown[] = [];
    const answer = s.fake.control;
    const control = async (method: any) => {
        const { kind, after } = method.catalog_page.request;
        if (kind !== 'projects') return answer(method);
        return after ? page(7, [project(1)]) : page(7, [project(2)], cursor('projects', 7, prj(2)));
    };
    const scope = new WindowScope({ ...s.fake, control }, ready, store, base);
    scope.onDidChangeSelection(change => { changes.push(change); });
    await scope.selectProject(prj(1));
    assert.deepEqual(s.selects, [{ namespace, expected_catalog_revision: 7, index_ids: [idx(1), idx(2)], project_ids: [prj(1)] }]);
    assert.equal(scope.searchScopeSummary().label, 'Set 1');
    assert.deepEqual(store.values.get(WINDOW_SCOPE_KEY), saved);
    assert.deepEqual(changes, [{ kind: 'management' }], 'no stored workspace default and no agent setting changes');
    await assert.rejects(scope.selectProject(prj(2)), { code: 'window_scope_empty' });
    assert.deepEqual(scope.managementSelection()!.project_ids, [prj(1)], 'a project without folders leaves the window as it was');
});

test('applying an index set alone grants its members but checks only the set; index sets of every index are read once', async () => {
    const s = session(() => 7), scope = new WindowScope(s.fake, ready, memento(), base);
    await scope.readSearchScope();
    await scope.applySearchScope({ project_ids: [prj(1)], index_ids: [] });
    assert.deepEqual(s.selects, [{ namespace, expected_catalog_revision: 7, index_ids: [idx(1), idx(2)], project_ids: [prj(1)] }]);
    assert.deepEqual(scope.searchScopeChoices()!.selectedIndexIds, [], 'member indexes are not shown as chosen');
    assert.deepEqual(scope.searchScopeChoices()!.selectedProjectIds, [prj(1)]);
    s.controls.length = 0;
    await scope.readIndexSets();
    assert.deepEqual(s.controls, [{ catalog_page: { request: { kind: 'memberships', index_id: null, project_id: null, after: null, expected_catalog_revision: 7, limit: 16, max_bytes: 49152 } } }]);
    const choices = scope.searchScopeChoices()!;
    assert.deepEqual(choices.indexSets, { [idx(1)]: [prj(1)], [idx(2)]: [prj(1)] }, 'an empty-scope membership grants no read authority');
    assert.equal(choices.indexSetsComplete, true);
    assert.equal(choices.responses.length, 3, 'the complete memberships response is kept with the choices');
});

// U103: the window's own index without a chosen scope.
const workspace = '/src/w';
function autoSession(options: { sets: boolean; revision?: () => number; listed?: boolean; workspaceDefault?: () => object | undefined }) {
    const controls: any[] = [], selects: any[] = [], releases: number[] = [];
    const indexRow = { kind: 'index', value: { id: idx(4), name: 'Workspace index', tombstone: false, definition_revision: 1, source_revision: 1,
        backing: { binding: workspace, root: '/src/w', data_root: '/data/w', collection: 'w' } } };
    const fake: ScopeSession = {
        control: async (method: any) => {
            controls.push(structuredClone(method));
            const request = method.catalog_page.request, r = options.revision?.() ?? 7;
            if (request.kind === 'indexes') { return page(r, options.listed === false ? [index(1)] : [index(1), indexRow]); }
            if (request.kind === 'projects') { return page(r, [project(5)]); }
            if (request.kind === 'memberships') {
                if (request.index_id === idx(4)) { return page(r, options.sets ? [membership(5, 4)] : []); }
                if (request.project_id === prj(5)) { return page(r, options.sets ? [membership(5, 4)] : []); }
                return page(r, []);
            }
            throw new Error('unexpected control');
        },
        scopeSelect: async selection => { selects.push(structuredClone(selection)); return { status: 'scope', scope_identity: 'cd'.repeat(32), catalog_revision: selection.expected_catalog_revision, expires_at_ms: 99 } as any; },
        scopeRelease: async () => { releases.push(1); return { status: 'scope_released' } as any; },
    };
    const resolutions: string[][] = [];
    const library = libraryCommands({ invoke: async argv => {
        resolutions.push([...argv]);
        const stored = options.workspaceDefault?.();
        if (stored) return { exitCode: 0, class: 'success', stderr: '', stdout: JSON.stringify({ workspace, default: stored }) };
        const reason = options.listed === false ? { covering_indexes: [] } : { uncovered_index: { id: idx(4), name: 'Workspace index' } };
        if (!options.sets || options.listed === false) return { exitCode: 1, class: 'refused', stdout: '', stderr: '', error: {
            airkctl_error: 1, class: 'refused', code: 'scoped_read_unavailable', retryable: false,
            message: options.listed === false ? 'This folder is outside the catalog indexes.' : 'No project membership covers this folder.', native: reason,
        } };
        return { exitCode: 0, class: 'success', stderr: '', stdout: JSON.stringify({
            selection: { namespace, expected_catalog_revision: options.revision?.() ?? 7, index_ids: [idx(4)], project_ids: [prj(5)] },
            index_name: 'Workspace index', index_root: '/src/w',
        }) };
    } });
    return { fake, controls, selects, releases, resolutions, library };
}

test('without a chosen scope the workspace index is granted once through the index sets that hold it, and again only after the catalog changed', async () => {
    let revision = 7;
    const store = memento(), s = autoSession({ sets: true, revision: () => revision }), scope = new WindowScope(s.fake, ready, store, base, undefined, s.library);
    await scope.ensureDefault(workspace);
    assert.deepEqual(s.resolutions, [['--root', '/src/w', 'scope', 'resolve', '--output', 'json']]);
    assert.deepEqual(s.controls, [], 'the editor does not infer memberships from catalog pages');
    assert.deepEqual(scope.automaticIndex(), { id: idx(4), name: 'Workspace index', root: '/src/w' });
    assert.deepEqual(s.selects, [{ namespace, expected_catalog_revision: 7, index_ids: [idx(4)], project_ids: [prj(5)] }]);
    assert.deepEqual(scope.readRoute(), { state: 'scope', automatic: true, indexId: idx(4), indexName: 'Workspace index' });
    assert.equal(scope.active, true);
    assert.equal(store.values.has(WINDOW_SCOPE_KEY), false, 'an automatic scope is never remembered as a user choice');
    await scope.ensureDefault(workspace);
    assert.equal(s.selects.length, 1, 'the same revision and sets are not granted again');
    revision = 8;
    await scope.ensureDefault(workspace);
    assert.deepEqual(s.selects.at(-1), { namespace, expected_catalog_revision: 8, index_ids: [idx(4)], project_ids: [prj(5)] });
});

test('the native workspace default releases an inferred grant and routes reads through Open', async () => {
    const stored = { folder: '/src', index_ids: [idx(1)], index_set_ids: [], applied_unix_ms: 120 };
    let workspaceDefault: object | undefined;
    const s = autoSession({ sets: true, workspaceDefault: () => workspaceDefault });
    const scope = new WindowScope(s.fake, ready, memento(), base, undefined, s.library);
    const changes: unknown[] = [];
    scope.onDidChangeSelection(change => changes.push(change));
    await scope.ensureDefault(workspace);
    workspaceDefault = stored;
    await scope.ensureDefault(workspace);
    assert.equal(s.selects.length, 1, 'the stored default does not grant a second window scope');
    assert.equal(s.releases.length, 1);
    assert.equal(changes.length, 1, 'observing a stored default never writes another default');
    assert.equal(scope.active, false);
    assert.deepEqual(scope.readRoute(), { state: 'workspace', workspace, workspaceDefault: JSON.stringify(stored) });
    assert.deepEqual(scope.retryScope(), { workspace, default: JSON.stringify(stored) });
});

test('the automatic scope never replaces a scope the user applied or cleared, also in a later window', async () => {
    const store = memento(), s = autoSession({ sets: true }), scope = new WindowScope(s.fake, ready, store, base, undefined, s.library);
    await scope.readSearchScope();
    await scope.applySearchScope({ project_ids: [prj(5)], index_ids: [] });
    assert.equal(s.selects.length, 1);
    await scope.ensureDefault(workspace);
    assert.equal(s.selects.length, 1, 'the applied choice is kept');
    assert.deepEqual(scope.readRoute(), { state: 'scope', automatic: false });
    await scope.applySearchScope({ project_ids: [], index_ids: [] });
    assert.deepEqual(s.releases, [1]);
    assert.equal(store.values.get(WINDOW_SCOPE_CLEARED_KEY), true);
    await scope.ensureDefault(workspace);
    assert.equal(s.selects.length, 1, 'a cleared scope stays cleared');
    assert.deepEqual(scope.readRoute(), { state: 'cleared' });
    const later = autoSession({ sets: true }), reopened = new WindowScope(later.fake, ready, store, base, undefined, later.library);
    await reopened.ensureDefault(workspace);
    assert.deepEqual([later.selects.length, later.controls.length], [0, 0], 'the cleared choice is remembered for the workspace');
    assert.deepEqual(reopened.readRoute(), { state: 'cleared' });
    await reopened.readSearchScope(); await reopened.applySearchScope({ project_ids: [], index_ids: [idx(4)] });
    assert.deepEqual(later.selects, [{ namespace, expected_catalog_revision: 7, index_ids: [idx(4)], project_ids: [prj(5)] }], 'a new choice ends the cleared state');
    assert.equal(store.values.has(WINDOW_SCOPE_CLEARED_KEY), false);
});

test('a folder outside the index sets or catalog receives the native refusal without a fallback grant', async () => {
    const s = autoSession({ sets: false }), scope = new WindowScope(s.fake, ready, memento(), base, undefined, s.library);
    let changes = 0; scope.onDidChange(() => { changes++; });
    await scope.ensureDefault(workspace);
    assert.equal(s.selects.length, 0);
    assert.equal(scope.active, false);
    const route = scope.readRoute()!;
    assert.equal(route.state, 'not_readable'); assert.equal(route.code, 'scoped_read_unavailable'); assert.equal(route.indexId, idx(4));
    assert.match(route.message!, /No project membership/);
    assert.deepEqual(scope.searchScopeSummary().route, route, 'the Explorer header and Overview read the same route');
    assert.ok(changes >= 1);
    const legacy = autoSession({ sets: true, listed: false }), unlisted = new WindowScope(legacy.fake, ready, memento(), base, undefined, legacy.library);
    await unlisted.ensureDefault(workspace);
    assert.deepEqual(unlisted.readRoute(), { state: 'failed', code: 'scoped_read_unavailable', message: 'This folder is outside the catalog indexes.' });
    assert.equal(legacy.selects.length, 0);
    const none = new WindowScope(legacy.fake, () => ['session/2'], memento(), base);
    await none.ensureDefault(workspace);
    assert.equal(none.readRoute(), undefined, 'without window-scope/1 nothing is resolved');
});

type AutomaticStage = 'resolve' | 'grant';
function automaticGate() {
    let resolve!: () => void, reject!: (error: Error) => void;
    const work = new Promise<void>((yes, no) => { resolve = yes; reject = no; });
    return { work, resolve, reject };
}
/** A/B/C catalog with an observed asynchronous boundary, never a timed pause. */
function switchingAutomatic(stage: AutomaticStage) {
    const entered = automaticGate(), resume = automaticGate();
    const folder = (n: number) => `/src/${n}`;
    let held = false, failThird = false;
    const selects: any[] = [], agentChanges: any[] = [];
    const pause = async (at: AutomaticStage, n: number) => {
        if (!held && n === 2 && at === stage) { held = true; entered.resolve(); await resume.work; }
    };
    const fake: ScopeSession = {
        control: async (method: any) => {
            const request = method.catalog_page.request;
            if (request.kind === 'indexes') { return page(7, [1, 2, 3].map(index)); }
            if (request.kind === 'projects') { return page(7, [project(1), project(2), project(3)]); }
            if (request.kind === 'memberships') {
                const byIndex = request.index_id !== null;
                const n = [1, 2, 3].find(value => (byIndex ? idx(value) : prj(value)) === (byIndex ? request.index_id : request.project_id))!;
                return page(7, [membership(n, n)]);
            }
            throw new Error('unexpected automatic catalog request');
        },
        scopeSelect: async selection => {
            selects.push(structuredClone(selection));
            await pause('grant', selection.index_ids.includes(idx(2)) ? 2 : 1);
            return { status: 'scope', scope_identity: 'cd'.repeat(32), catalog_revision: 7, expires_at_ms: 99 };
        },
        scopeRelease: async () => ({ status: 'scope_released' }),
    };
    const scope = new WindowScope(fake, ready, memento(), base, undefined, {
        createSet: async () => ({}),
        resolveFolder: async target => {
            const n = Number(target.split('/').at(-1));
            await pause('resolve', n);
            if (n === 3 && failThird) throw new WindowScopeError('scoped_read_unavailable', 'C catalog unavailable');
            return { selection: { namespace, expected_catalog_revision: 7, index_ids: [idx(n)], project_ids: [prj(n)] },
                index: { id: idx(n), name: `Index ${n}`, root: target } };
        },
    });
    scope.onDidChangeSelection(change => agentChanges.push(structuredClone(change)));
    return { scope, selects, agentChanges, entered, resume,
        follow: (n: number, fail = false) => { failThird = fail; return scope.ensureDefault(folder(n)); } };
}

for (const stage of ['resolve', 'grant'] as const) {
    test(`R02 switching automatic A to B suspends reads while ${stage} is pending and after failure`, async () => {
        const f = switchingAutomatic(stage);
        await f.follow(1);
        assert.equal(f.scope.active, true);
        const switching = f.follow(2);
        await f.entered.work;
        try {
            assert.equal(f.scope.readRoute()?.state, 'checking');
            assert.equal(f.scope.active, false, 'B context must not admit the held A grant');
            assert.equal(f.scope.identity(), undefined);
            assert.equal(f.scope.spec(), undefined);
            assert.equal(f.scope.searchScopeSummary().active, false);
            assert.equal(f.scope.agentDefaultScope(), undefined);
        } finally { f.resume.reject(new Error(`B ${stage} unavailable`)); await switching; }
        assert.equal(f.scope.readRoute()?.state, 'failed');
        assert.equal(f.scope.active, false, 'a failed B lookup never restores A admission');
        assert.equal(f.scope.identity(), undefined);
        assert.equal(f.scope.searchScopeSummary().scopeIdentity, undefined);
    });
}

for (const stage of ['resolve', 'grant'] as const) {
    test(`R02 superseding B at ${stage} cannot publish B after C resolution fails`, async () => {
        const f = switchingAutomatic(stage);
        await f.follow(1);
        const older = f.follow(2);
        await f.entered.work;
        const latest = f.follow(3, true);
        f.resume.resolve();
        await Promise.all([older, latest]);
        assert.equal(f.scope.readRoute()?.state, 'failed');
        assert.equal(f.scope.active, false);
        assert.equal(f.scope.identity(), undefined);
        assert.deepEqual(f.agentChanges, [{ kind: 'automatic' }], 'superseded B never updates following agents');
        if (stage !== 'grant') {
            assert.deepEqual(f.selects.map(selection => selection.index_ids), [[idx(1)]], 'obsolete work stops before native grant');
        }
    });
}

test('R02 session loss invalidates an automatic grant acknowledgment still in flight', async () => {
    const f = switchingAutomatic('grant');
    await f.follow(1);
    const pending = f.follow(2);
    await f.entered.work;
    f.scope.lost();
    f.resume.resolve();
    await pending;
    assert.equal(f.scope.active, false);
    assert.equal(f.scope.identity(), undefined);
    assert.deepEqual(f.agentChanges, [{ kind: 'automatic' }]);
});

test('R02 successful automatic switch grants B and explicit multi-index scope survives backing changes', async () => {
    const f = switchingAutomatic('resolve');
    await f.follow(1);
    const pending = f.follow(2);
    await f.entered.work;
    f.resume.resolve();
    await pending;
    assert.equal(f.scope.active, true);
    assert.deepEqual(f.scope.searchScopeSelection().index_ids, [idx(2)]);
    await f.scope.readSearchScope();
    await f.scope.applySearchScope({ project_ids: [prj(1), prj(2)], index_ids: [] });
    const explicit = f.scope.identity(), calls = f.selects.length;
    await f.follow(3, true);
    assert.equal(f.scope.active, true);
    assert.equal(f.scope.identity(), explicit);
    assert.equal(f.selects.length, calls, 'a selected multi-index scope does not resolve or grant the new backing index');
    assert.deepEqual(f.scope.readRoute(), { state: 'scope', automatic: false });
});


test('native selected-scope observations require arrays and are cleared with the grant',async()=>{
    const s=session(()=>7),scope=new WindowScope(s.fake,ready,memento(),base);
    await scope.readSearchScope(); await scope.applySearchScope({project_ids:[prj(1)],index_ids:[]});
    const selection=s.selects.at(-1),observation={identity:'ab'.repeat(32),index_ids:[...selection.index_ids],project_ids:[...selection.project_ids],
        member_availability:'report',selection:{catalog_revision:selection.expected_catalog_revision,owner:'window',scope_identity:'cd'.repeat(32)}};
    scope.observeSelectedScope(observation); assert.deepEqual(scope.selectedScopeObservation(),observation);
    scope.observeSelectedScope({...observation,identity:'ef'.repeat(32),index_ids:{not:'an array'},project_ids:{not:'an array'}} as any);
    assert.deepEqual(scope.selectedScopeObservation(),observation,'malformed membership fields cannot replace or forge the observation');
    scope.lost(); assert.equal(scope.selectedScopeObservation(),undefined,'lost grants clear the retained observation');
    await scope.restore(); scope.observeSelectedScope(observation); assert.deepEqual(scope.selectedScopeObservation(),observation);
    await scope.clearSearchScope(); assert.equal(scope.selectedScopeObservation(),undefined,'clear releases the observation with the grant');
});

test('window retry scope exposes a copied public epoch and disappears when the grant is lost',async()=>{
    const s=session(()=>7),scope=new WindowScope(s.fake,ready,memento(),base);
    await scope.readSearchScope();await scope.applySearchScope({project_ids:[prj(1)],index_ids:[]});
    const observed=scope as unknown as {retryScope():any};
    const first=observed.retryScope();
    assert.deepEqual(first,{window_scope_selection:s.selects.at(-1),scope_identity:'cd'.repeat(32)});
    assert.doesNotMatch(JSON.stringify(first),/grant_nonce|service_instance|lease|cookie/);
    first.window_scope_selection.index_ids.length=0;
    assert.notDeepEqual(observed.retryScope(),first,'caller cannot mutate the active scope');
    scope.lost();assert.equal(observed.retryScope(),undefined);
});

test('a stored workspace default resolves at the current catalog revision, and a changed default is not confirmed', async () => {
    // Set 1 grants idx 1 at revision 7; at revision 8 it also grants idx 2. The stored default never changes.
    let revision = 7;
    const granted: Record<number, number[]> = { 7: [1], 8: [1, 2] };
    const requests: any[] = [];
    const fake: ScopeSession = {
        control: async (method: any) => {
            const request = method.catalog_page.request;
            requests.push(structuredClone(request));
            if (request.expected_catalog_revision !== null && request.expected_catalog_revision !== revision) { return { status: 'failure', code: 'catalog_revision_changed' }; }
            if (request.kind === 'indexes') { return page(revision, [index(1)]); }
            if (request.kind === 'memberships' && request.project_id === prj(1)) { return page(revision, [...granted[revision].map(n => membership(1, n)), membership(1, 3, excluded)]); }
            throw new Error('unexpected control');
        },
        scopeSelect: async () => { throw new Error('unexpected select'); },
        scopeRelease: async () => { throw new Error('unexpected release'); },
    };
    const stored = (index_ids: string[], index_set_ids: string[]) => JSON.stringify({ folder: '/src/demo', index_ids, index_set_ids, applied_unix_ms: 1 });
    let resolved: any = { workspace: '/src/demo', workspaceDefault: stored([idx(4)], [prj(1)]) }, resolutions = 0;
    const scope = new WindowScope(fake, ready, memento(), base, undefined, { resolveFolder: async () => { resolutions++; return resolved; } } as any);
    await scope.ensureDefault('/src/demo');
    assert.deepEqual(scope.readRoute(), { state: 'workspace', ...resolved });
    requests.length = 0;
    assert.deepEqual(await scope.openDefaultSelection(resolved.workspaceDefault),
        { revision: 7, indexes: [idx(4), idx(1)], projects: [prj(1)], via: { [idx(1)]: [prj(1)] } });
    // The current revision is read first, and the sets expand at exactly that revision.
    assert.deepEqual(requests.map(request => [request.kind, request.project_id, request.expected_catalog_revision]),
        [['indexes', null, null], ['memberships', prj(1), 7]]);
    // Membership drift under the same stored default resolves to a different selection at a different revision.
    revision = 8;
    assert.deepEqual(await scope.openDefaultSelection(resolved.workspaceDefault),
        { revision: 8, indexes: [idx(4), idx(1), idx(2)], projects: [prj(1)], via: { [idx(1)]: [prj(1)], [idx(2)]: [prj(1)] } });
    // A directly named index reads whole even when a chosen set also contains it.
    assert.deepEqual(await scope.openDefaultSelection(stored([idx(1)], [prj(1)])),
        { revision: 8, indexes: [idx(1), idx(2)], projects: [prj(1)], via: { [idx(2)]: [prj(1)] } });
    assert.deepEqual(await scope.openDefaultSelection(stored([idx(4)], [])), { revision: 8, indexes: [idx(4)], projects: [], via: {} });
    await assert.rejects(scope.openDefaultSelection(stored([], [])), (error: any) => error.code === 'window_scope_selection_invalid');
    const captured = scope.readRoute() as any;
    assert.equal(await scope.confirmWorkspaceDefault(captured), true);
    // Another client replaced the default between the request and the reply.
    resolved = { workspace: '/src/demo', workspaceDefault: stored([idx(4)], []) };
    const before = resolutions;
    assert.equal(await scope.confirmWorkspaceDefault(captured), false);
    await new Promise(resolve => setTimeout(resolve, 5));
    assert.ok(resolutions > before + 1, 'the changed default is resolved again');
    assert.deepEqual(scope.readRoute(), { state: 'workspace', ...resolved }, 'the window now reads the new default');
    assert.equal(await scope.confirmWorkspaceDefault(captured), false, 'the captured default stays unconfirmed');
});

const settled = async () => { for (let n = 0; n < 200; n++) await Promise.resolve(); };
/** A catalog in which project 1 holds indexes 1 and 2, with the source folder of each. `change` edits it. */
function living() {
    const state = { revision: 7, names: new Map<string, string>(), roots: new Map<string, string>(), paths: new Map<string, string>(), members: [1, 2], deaf: false, refuseSelect: false, reads: 0 };
    const source = (n: number) => 'src_' + idx(n).slice(4), selects: any[] = [];
    const fake: ScopeSession = {
        control: async (method: any) => {
            state.reads++;
            if (state.deaf) return { status: 'failure', code: 'service_unavailable' };
            const detail = method.catalog_detail, request = method.catalog_page?.request, expected = (detail ?? request).expected_catalog_revision;
            if (expected !== null && expected !== state.revision) return { status: 'failure', code: 'catalog_revision_changed' };
            if (detail) {
                const index = 'idx_' + detail.entity.id.slice(4);
                return { status: 'catalog_detail', detail: { namespace, revision: state.revision, item: { kind: 'source', value: { id: detail.entity.id, index_id: index, enabled: true,
                    canonical_path: state.roots.get(index) ?? '/src/' + index } } } };
            }
            if (request.kind === 'indexes') return page(state.revision, [1, 2, 3].map(n => { const row = index(n); row.value.name = state.names.get(idx(n)) ?? row.value.name; return row; }));
            if (request.kind === 'projects') return page(state.revision, [project(1), project(2)]);
            const all = state.members.map(n => membership(1, n, [{ source_root_id: source(n), path: state.paths.get(idx(n)) ?? '' }]));
            return page(state.revision, all);
        },
        scopeSelect: async selection => {
            selects.push(structuredClone(selection));
            return !state.refuseSelect && selection.expected_catalog_revision === state.revision
                ? { status: 'scope', scope_identity: state.revision.toString(16).padStart(2, '0').repeat(32), catalog_revision: state.revision, expires_at_ms: 99 }
                : { status: 'refused', code: 'scoped_read_unavailable' } as any;
        },
        scopeRelease: async () => ({ status: 'scope_released' }),
    };
    const store = memento(), scope = new WindowScope(fake, ready, store, base);
    const choose = async (selection: Record<string, unknown> = { project_ids: [prj(1)] }) => {
        await scope.readSearchScope();
        await scope.applyManagementSelection(selection, { namespace, revision: state.revision });
        scope.noteFolders();
        // The folders are noted at this revision, before the catalog changes.
        await settled();
        assert.equal(await scope.follow(), 'unchanged');
    };
    return { state, selects, scope, store, choose };
}

test('a change to another project gives the window its same folders at the new revision, and nobody is told of a new selection', async () => {
    const { state, selects, scope, choose } = living();
    await choose();
    const folders = scope.foldersId(), identity = scope.identity(), before = scope.searchScopeSummary().scopeIdentity;
    let selections = 0;
    scope.onDidChangeSelection(() => { selections++; });
    state.revision = 8;
    state.names.set(idx(1), 'Renamed');
    assert.deepEqual(await Promise.all([scope.follow(), scope.follow()]), ['same', 'same'], 'two reads share one check');
    assert.deepEqual(selects.map(row => row.expected_catalog_revision), [7, 8]);
    assert.equal(scope.foldersId(), folders);
    assert.equal(scope.identity(), identity);
    assert.equal(scope.searchScopeSummary().catalogRevision, 8);
    assert.notEqual(scope.searchScopeSummary().scopeIdentity, before);
    assert.equal(scope.sameFolders(before), true);
    assert.equal(scope.searchScopeChoices()!.indexes[0].name, 'Renamed', 'a new name is shown');
    assert.equal(scope.takeChanges(), '');
    assert.equal(selections, 0);
});

test('a folder that moved, left, came or covers another path is a change, and the window takes the new folders', async () => {
    for (const [change, said, indexes] of [
        [(state: any) => state.roots.set(idx(1), '/elsewhere'), 'Changed: Index 1.', [1, 2]],
        [(state: any) => state.paths.set(idx(2), 'docs'), 'Changed: Index 2.', [1, 2]],
        [(state: any) => { state.members = [1]; }, 'Removed: Index 2.', [1]],
        [(state: any) => { state.members = [1, 2, 3]; }, 'Added: Index 3.', [1, 2, 3]],
    ] as const) {
        const { state, scope, choose } = living();
        await choose();
        const before = scope.searchScopeSummary().scopeIdentity, folders = scope.foldersId();
        change(state);
        state.revision = 8;
        assert.equal(await scope.follow(), 'changed');
        assert.deepEqual(scope.managementSelection()!.index_ids, indexes.map(idx));
        assert.notEqual(scope.foldersId(), folders);
        assert.equal(scope.sameFolders(before), false);
        assert.equal(scope.takeChanges(), said);
        assert.equal(scope.takeChanges(), '', 'it is told once');
    }
});

test('a window that searches chosen folders of a project does not gain one that the project gained', async () => {
    const { state, scope, choose } = living();
    await choose({ project_ids: [prj(1)], index_ids: [idx(1)] });
    state.members = [1, 2, 3];
    state.revision = 8;
    assert.equal(await scope.follow(), 'same');
    assert.deepEqual(scope.managementSelection()!.index_ids, [idx(1)]);
});

test('a refused read asks the catalog before it calls the selection out of date', async () => {
    const { state, scope, choose } = living();
    await choose();
    state.revision = 8;
    scope.refused('scoped_read_unavailable');
    assert.equal(await scope.follow(), 'same');
    await settled();
    assert.equal(scope.searchScopeSummary().outOfDate, false);
    // Nothing changed, so the refusal is about what was asked: the window keeps its folders.
    scope.refused('scoped_read_unavailable');
    assert.equal(await scope.follow(), 'unchanged');
    await settled();
    assert.equal(scope.searchScopeSummary().outOfDate, false);
    // The same folders can no longer be selected, so the person chooses again.
    state.refuseSelect = true;
    scope.refused('scoped_read_unavailable');
    assert.equal(await scope.follow(), 'unchanged');
    await settled();
    assert.equal(scope.searchScopeSummary().outOfDate, true);
});

test('folders that cannot be confirmed stay as they are, and a project that is gone ends the selection', async () => {
    const { state, selects, scope, choose } = living();
    await choose();
    state.revision = 8;
    state.deaf = true;
    assert.equal(await scope.follow(), 'unconfirmed');
    assert.equal(scope.searchScopeSummary().catalogRevision, 7);
    assert.equal(scope.searchScopeSummary().outOfDate, false);
    state.deaf = false;
    state.members = [];
    assert.equal(await scope.follow(), 'gone');
    assert.equal(scope.searchScopeSummary().outOfDate, true);
    assert.deepEqual(selects.map(row => row.expected_catalog_revision), [7], 'nothing was granted in its place');
});

test('a catalog that changed before the window had read its folders gives them as new ones, without a claim of what changed', async () => {
    const { state, scope } = living();
    await scope.readSearchScope();
    await scope.applyManagementSelection({ project_ids: [prj(1)] }, { namespace, revision: 7 });
    state.revision = 8;
    const folders = scope.foldersId();
    scope.noteFolders();
    assert.equal(await scope.follow(), 'changed');
    assert.notEqual(scope.foldersId(), folders);
    assert.equal(scope.takeChanges(), 'AIRK could not tell which ones.');
    assert.equal(scope.searchScopeSummary().catalogRevision, 8);
});
