// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import test from 'node:test';
import { observeSetupIndex, SetupObservationReader } from '../setupObservation';
import { RecentSetupProjects } from '../recentSetupProjects';

function deferred<T>() {
    let release!: (value: T) => void;
    const promise = new Promise<T>(resolve => { release = resolve; });
    return { promise, release };
}

test('a superseded folder read cannot replace the active folder facts', async () => {
    const old = deferred<{ indexCount: number }>();
    const reader = new SetupObservationReader({
        folder: folder => folder === 'old' ? old.promise : Promise.resolve({ indexCount: 0 }),
        index: async () => assert.fail('Neither folder has a single verified index.'),
        agent: async () => false,
        changed() {},
    });
    const pending = reader.refresh('old', 'old');
    assert.equal(reader.observation.checking, true);
    await reader.refresh('current', 'current');
    assert.equal(reader.observation.indexCount, 0);
    old.release({ indexCount: 2 });
    await pending;
    assert.equal(reader.observation.indexCount, 0);
    assert.equal(reader.observation.checking, false);
});

test('only the visible first index polls, until it is published or the poll budget ends', async t => {
    for (const published of [true, false]) await t.test(published ? 'publication' : 'budget', async () => {
        let calls = 0, now = 0;
        const queued = new Set<() => void>();
        const settled = new Set<() => void>();
        const reader = new SetupObservationReader({
            folder: async () => ({ indexCount: 1, indexId: 'idx_' + 'a'.repeat(32), projectHasIndex: true }),
            index: async () => {
                calls++;
                return published && calls > 2 ? { textReady: 'ready' } : { textReady: 'building', textFilesDone: calls };
            },
            agent: async () => undefined,
            changed() { for (const resolve of settled) resolve(); settled.clear(); },
        }, { now: () => now, later: (callback, delay) => {
            assert.equal(delay, 10_000);
            queued.add(callback);
            return () => { queued.delete(callback); };
        } });
        await reader.refresh('first', 'folder');
        assert.equal(calls, 1);
        assert.equal(queued.size, 0);
        reader.setVisible(true);
        reader.setVisible(true);
        assert.equal(queued.size, 1);
        reader.setVisible(false);
        assert.equal(queued.size, 0);
        assert.equal(calls, 1);
        reader.setVisible(true);
        const iterations = published ? 2 : 30;
        for (let i = 0; i < iterations; i++) {
            const [tick] = queued;
            assert.ok(tick);
            queued.delete(tick);
            const state = new Promise<void>(resolve => { settled.add(resolve); });
            now += 10_000;
            tick();
            await state;
        }
        assert.equal(calls, 1 + iterations);
        assert.equal(queued.size, 0);
        assert.equal(reader.observation.textReady, published ? 'ready' : 'building');
        reader.dispose();
    });
});

test('recent projects retain five IDs with current names and no paths across reload', async () => {
    let state: unknown, time = 0;
    const store = { get: () => state, update: async (_key: string, value: unknown) => { state = structuredClone(value); } };
    const project = (i: number) => 'prj_' + String(i).repeat(32);
    const projects = new RecentSetupProjects(store, () => ++time);
    for (let i = 1; i <= 6; i++) await projects.rememberOpened(project(i), 'Project ' + i);
    assert.deepEqual(state, [
        { id: project(6), name: 'Project 6', lastOpened: 6 },
        { id: project(5), name: 'Project 5', lastOpened: 5 },
        { id: project(4), name: 'Project 4', lastOpened: 4 },
        { id: project(3), name: 'Project 3', lastOpened: 3 },
        { id: project(2), name: 'Project 2', lastOpened: 2 },
    ]);
    const reloaded = new RecentSetupProjects(store);
    const names = new Map([[project(6), 'Harbor Atlas'], [project(4), 'Copper Garden'], [project(3), 'Project 3'], [project(2), 'Project 2']]);
    const updated = await reloaded.validate(async id => names.get(id), () => true);
    assert.deepEqual(updated, [
        { id: project(6), name: 'Harbor Atlas', lastOpened: 6 },
        { id: project(4), name: 'Copper Garden', lastOpened: 4 },
        { id: project(3), name: 'Project 3', lastOpened: 3 },
        { id: project(2), name: 'Project 2', lastOpened: 2 },
    ]);
    assert.deepEqual(state, updated);
    await assert.rejects(reloaded.validate(async () => { throw Error('catalog refused'); }, () => true), /catalog refused/);
    assert.deepEqual(state, updated);

    let current = true;
    const staleName = deferred<string>();
    const pending = reloaded.validate(() => staleName.promise, () => current);
    current = false;
    staleName.release('Old name from the obsolete check');
    assert.deepEqual(await pending, []);
    assert.deepEqual(state, updated);

    state = [{ id: project(1), name: 'Old shape', lastOpened: 1, path: 'C:/fictional/older' }];
    assert.deepEqual(await reloaded.validate(async () => assert.fail('Unreadable storage must not trigger service reads.'), () => true), []);
});

test('progress for the first index uses its catalog binding when the status read is refused', async () => {
    const index = 'idx_' + '9'.repeat(32), binding = '8'.repeat(64);
    const methods: unknown[] = [];
    const result = await observeSetupIndex({
        async json(argv) {
            assert.deepEqual(argv, ['index', 'status', '--index', index]);
            throw Error('The text index has not published.');
        },
        async invoke() { return assert.fail('Progress does not run a second CLI command.'); },
        async control(method) {
            methods.push(method);
            return methods.length === 1 ? { status: 'catalog_detail', detail: {
                item: { kind: 'index', value: { id: index, backing: { binding } } },
            } } : { status: 'progress', observation: { job: { kind: 'index', state: 'running' },
                progress: { captured_files: 96, total_files: 312 } } };
        },
    }, index);
    assert.deepEqual(methods, [
        { catalog_detail: { entity: { kind: 'index', id: index }, expected_catalog_revision: null } },
        { progress: { project: binding } },
    ]);
    assert.deepEqual(result, { textReady: 'building', textFilesDone: 96, textFilesTotal: 312 });
});
