// SPDX-License-Identifier: Apache-2.0
import { strict as assert } from 'node:assert';
import { test } from 'node:test';
import { WINDOW_SCOPE_KEY, WindowScope, type ScopeSession } from '../airkctl/features/windowScope';

test('a same-build reinstall cannot restore the predecessor selection from the editor profile', async () => {
    const predecessor = {
        namespace: 'ce'.repeat(16),
        index_ids: ['idx_' + '31'.repeat(16)],
        project_ids: ['prj_' + '41'.repeat(16)],
        explicit: true,
    };
    const successor = 'df'.repeat(16);
    const stored = new Map<string, unknown>([[WINDOW_SCOPE_KEY, predecessor]]);
    const memento = {
        get: <T>(key: string) => stored.get(key) as T | undefined,
        update: async (key: string, value: unknown) => { stored.set(key, value); },
    };
    const reads: unknown[] = [];
    const session: ScopeSession = {
        control: async method => {
            reads.push(method);
            return {
                status: 'catalog_page',
                page: { namespace: successor, revision: 7, items: [], continuation: null },
            };
        },
        scopeSelect: async () => assert.fail('predecessor selection became a grant'),
        scopeRelease: async () => assert.fail('the successor has no predecessor grant to release'),
    };
    const scope = new WindowScope(session, () => ['session/2', 'tools/1', 'window-scope/1'],
        memento, () => ({ command: '/same-install/airkctl', installDir: '/same-install', root: '/src/demo' }));
    await scope.restore();
    assert.equal(reads.length, 2);
    assert.equal(scope.searchScopeChoices()?.namespace, successor);
    assert.deepEqual(scope.searchScopeChoices()?.indexes, []);
    assert.equal(scope.searchScopeSummary().outOfDate, true);
    assert.equal(scope.active, false);
    assert.equal(scope.retryScope(), undefined);
    assert.deepEqual(stored.get(WINDOW_SCOPE_KEY), predecessor);
});
