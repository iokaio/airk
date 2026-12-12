// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import Module from 'node:module';
import test from 'node:test';

type Listener = (event: { affectsConfiguration(key: string): boolean }) => void;

function fixture(workspaceFolders: readonly string[] = ['/fictional/payouts']) {
    const stored = new Map<string, string>();
    const listeners = new Set<Listener>();
    const writes: unknown[] = [], errors: string[] = [];
    let fail = false;
    const external = (key: string, mode: string) => {
        stored.set(key, mode);
        for (const listen of listeners) listen({ affectsConfiguration: name => name === 'airk.' + key });
    };
    const vscode = { ConfigurationTarget: { Global: 1, Workspace: 2 },
        workspace: {
            workspaceFolders,
            onDidChangeConfiguration: (listen: Listener) => {
                listeners.add(listen);
                return { dispose: () => listeners.delete(listen) };
            },
            getConfiguration: (section: string) => {
                assert.equal(section, 'airk');
                return {
                    get: (key: string) => stored.get(key),
                    async update(key: string, mode: string, target: number) {
                        if (fail) throw Error('Workspace settings are read-only');
                        writes.push({ key, mode, target });
                        external(key, mode);
                    },
                };
            },
        },
        window: { showErrorMessage: (message: string) => errors.push(message) },
    };
    const loader = Module as unknown as { _load(name: string, ...args: unknown[]): unknown };
    const original = loader._load;
    loader._load = function (name, ...args) { return name === 'vscode' ? vscode : original.call(this, name, ...args); };
    let bindAppearance: typeof import('../appearance').bindAppearance;
    try {
        delete require.cache[require.resolve('../appearance')];
        ({ bindAppearance } = require('../appearance'));
    } finally { loader._load = original; }
    const view = () => {
        const posts: unknown[] = [];
        const link = bindAppearance({ postMessage: async message => { posts.push(message); return true; } });
        assert.equal(link.receive({ type: 'appearance.ready' }), true);
        return { ...link, posts };
    };
    return { view, external, writes, errors, listeners, refuse: () => { fail = true; } };
}

test('the global user setting round trips across all open views and newly attached renderers', async () => {
    const f = fixture();
    const views = Array.from({ length: 6 }, () => f.view());
    for (const view of views) assert.deepEqual(view.posts, [{ type: 'appearance.state', mode: 'dark' }]);
    assert.equal(views[0].receive({ type: 'appearance.set', mode: 'light' }), true);
    await new Promise<void>(resolve => setImmediate(resolve));
    assert.deepEqual(f.writes, [{ key: 'appearance', mode: 'light', target: 1 }]);
    for (const view of views) assert.deepEqual(view.posts.at(-1), { type: 'appearance.state', mode: 'light' });
    assert.deepEqual(f.view().posts, [{ type: 'appearance.state', mode: 'light' }]);
    const inactive = views[0];
    inactive.dispose();
    f.external('appearance', 'dark');
    assert.deepEqual(inactive.posts.at(-1), { type: 'appearance.state', mode: 'light' });
    for (const active of views.slice(1)) assert.deepEqual(active.posts.at(-1), { type: 'appearance.state', mode: 'dark' });
});

test('empty windows use the user setting and unrelated configuration never triggers a broadcast', () => {
    const f = fixture([]);
    const view = f.view();
    assert.equal(view.receive({ type: 'appearance.set', mode: 'light', target: 'foreign' }), false);
    assert.equal(view.receive({ type: 'appearance.set', mode: 'other' }), false);
    f.external('irrelevant', 'light');
    assert.deepEqual(view.posts, [{ type: 'appearance.state', mode: 'dark' }]);
    assert.equal(view.receive({ type: 'appearance.set', mode: 'light' }), true);
    assert.deepEqual(f.writes, [{ key: 'appearance', mode: 'light', target: 1 }]);
});

test('legacy AIRK and editor style values resolve to Dark', () => {
    const f = fixture();
    for (const value of ['airk', 'vscode']) {
        f.external('appearance', value);
        assert.deepEqual(f.view().posts, [{ type: 'appearance.state', mode: 'dark' }]);
    }
});

test('a failed appearance write restores the saved mode and reports the error', async () => {
    const f = fixture();
    const view = f.view();
    f.refuse();
    view.receive({ type: 'appearance.set', mode: 'light' });
    await new Promise<void>(resolve => setImmediate(resolve));
    assert.deepEqual(f.errors, ['AIRK could not save the appearance setting.']);
    assert.deepEqual(f.writes, []);
    assert.deepEqual(view.posts, Array(2).fill({ type: 'appearance.state', mode: 'dark' }));
});
