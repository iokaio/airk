// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import test from 'node:test';
import { observeSetupIndex, SetupObservationReader } from '../setupObservation';
import { RecentSetupProjects } from '../recentSetupProjects';
import { setupBinding, setupCatalogDetail, setupIndex, setupIndexProgress, setupIndexStatus } from './setupNativeFixtures';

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
        agent: async () => undefined,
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

test('CLI status and control distinguish published, building, failed and paused text indexes', async t => {
    const cases = [
        { name: 'published text and vectors with idle progress', published: true, state: 'idle',
            expected: { textReady: 'ready', vectorsReady: 'ready' } },
        { name: 'published text with partial vector coverage', published: true, state: 'idle', semantic: 'partial',
            expected: { textReady: 'ready', meaningSearch: 'not_ready' } },
        { name: 'published text without a usable semantic pipeline', published: true, state: 'idle', semantic: 'unavailable',
            expected: { textReady: 'ready', meaningSearch: 'not_ready' } },
        { name: 'published text with vectors disabled', published: true, state: 'idle', semantic: 'disabled',
            expected: { textReady: 'ready', meaningSearch: 'not_set_up' } },
        { name: 'published text when vector status was not reported', published: true, state: 'idle', semantic: null,
            expected: { textReady: 'ready' } },
        { name: 'first build running without work in status', published: false, state: 'running',
            expected: { textReady: 'building', textFilesDone: 96, textFilesTotal: 312 } },
        { name: 'finished since last read even if progress is older', published: true, state: 'running',
            expected: { textReady: 'ready', vectorsReady: 'ready' } },
        { name: 'first text build queued behind model preparation', published: false, state: 'queued',
            expected: { textReady: 'building' } },
        { name: 'failed on the first build', published: false, state: 'failed', expected: { textReady: 'failed' } },
        { name: 'paused on the first build', published: false, state: 'paused', expected: {} },
        { name: 'unpublished and no active build', published: false, state: 'idle', expected: {} },
    ] as const;
    for (const example of cases) await t.test(example.name, async () => {
        const status = setupIndexStatus(example.published);
        if ('semantic' in example) {
            if (example.semantic === null) delete (status.structuredContent as Partial<typeof status.structuredContent>).semantic_readiness;
            else status.structuredContent.semantic_readiness.state = example.semantic;
            status.content[0].text = JSON.stringify(status.structuredContent);
        }
        assert.equal(Object.hasOwn(status.structuredContent, 'work'), false);
        const methods: unknown[] = [];
        const facts = await observeSetupIndex({
            async json(argv) {
                assert.deepEqual(argv, ['index', 'status', '--index', setupIndex]);
                return status;
            },
            async invoke() { return assert.fail('Progress uses control, with no additional CLI invocation.'); },
            async control(method) {
                methods.push(method);
                return methods.length === 1 ? setupCatalogDetail(setupIndex) : setupIndexProgress(example.state);
            },
        }, setupIndex);
        assert.deepEqual(facts, example.expected);
        assert.deepEqual(methods, [
            { catalog_detail: { entity: { kind: 'index', id: setupIndex }, expected_catalog_revision: null } },
            ...(example.published ? [] : [{ progress: { project: setupBinding } }]),
        ]);
    });
});

test('idle progress across a publication boundary reads CLI status once more', async t => {
    const cases = [
        { name: 'publication arrives', published: true, progress: 'idle' },
        { name: 'publication arrives before the terminal job reply', published: true, progress: 'settled' },
        { name: 'still unpublished', published: false, progress: 'idle' },
    ] as const;
    for (const { name, published, progress } of cases) await t.test(name, async () => {
        const order: string[] = [];
        let readAfterProgress = false;
        const facts = await observeSetupIndex({
            async json(argv) {
                assert.deepEqual(argv, ['index', 'status', '--index', setupIndex]);
                order.push('status');
                return setupIndexStatus(readAfterProgress && published);
            },
            async invoke() { return assert.fail('The reader must use status JSON and native control.'); },
            async control(method) {
                if (Object.hasOwn(method as object, 'catalog_detail')) return setupCatalogDetail(setupIndex);
                assert.deepEqual(method, { progress: { project: setupBinding } });
                order.push('progress');
                readAfterProgress = true;
                return setupIndexProgress(progress);
            },
        }, setupIndex);
        assert.deepEqual(facts, published ? { textReady: 'ready', vectorsReady: 'ready' } : {});
        assert.deepEqual(order, ['status', 'progress', 'status']);
    });
});

test('Check again waits for a timer observation, then reads the index once', { timeout: 5000 }, async () => {
    const entered = deferred<void>(), release = deferred<void>();
    const first = deferred<void>();
    let reads = 0;
    let timer: (() => void) | undefined;
    let now = 0;
    const reader = new SetupObservationReader({
        async folder() { return { indexId: setupIndex, indexCount: 1 }; },
        async index() {
            if (++reads === 2) {
                entered.release();
                await release.promise;
            }
            return reads === 3 ? { textReady: 'ready' } : { textReady: 'building', textFilesDone: reads, textFilesTotal: 3 };
        },
        agent: async () => undefined,
        changed() { if (reader.observation.textFilesDone === 1) first.release(); },
    }, { now: () => now, later(callback) { timer = callback; return () => { timer = undefined; }; } });
    reader.setFocused(true);
    reader.setVisible(true);
    await reader.refresh('fixture', 'Harbor Atlas');
    await first.promise;
    assert.ok(timer);
    now = 10_000;
    timer();
    await entered.promise;
    const explicit = reader.refresh('fixture', 'Harbor Atlas', true);
    const secondClick = reader.refresh('fixture', 'Harbor Atlas', true);
    try {
        // The folder and index reads resolve on successive microtasks, before this
        // checkpoint, if an explicit refresh was started alongside the held timer.
        await new Promise<void>(resolve => setImmediate(resolve));
        assert.equal(reads, 2);
        assert.equal(reader.observation.textFilesDone, 1);
    } finally {
        release.release();
        await Promise.all([explicit, secondClick]);
        reader.dispose();
    }
    assert.equal(reads, 3);
    assert.equal(reader.observation.textReady, 'ready');
});
