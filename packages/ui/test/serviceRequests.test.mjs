// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import test from 'node:test';
import { fileURLToPath } from 'node:url';

const require = createRequire(new URL('../../vscode/package.json', import.meta.url));
const { build } = require('esbuild');
const module = fileURLToPath(new URL('../../vscode/src/management/serviceRequestPage.ts', import.meta.url));
const bundle = await build({ entryPoints: [module], write: false, bundle: true, platform: 'node', format: 'esm' });
const { savedRequestPage } = await import('data:text/javascript;base64,' + Buffer.from(bundle.outputFiles[0].text).toString('base64'));

test('paging 64 native requests keeps order, identity and every field', () => {
    const snapshot = Object.freeze(Array.from({ length: 64 }, (_, i) =>
        Object.freeze({ nonce: String(i).padStart(32, '0'), project: 'a'.repeat(64), kind: 'index', future_detail: { i } })));
    const pages = [0, 1, 2, 3].map(index => savedRequestPage(snapshot, index));
    assert.deepEqual(pages.map(page => [page.current, page.pageCount, page.offset, page.rows.length]), [
        [0, 4, 0, 16], [1, 4, 16, 16], [2, 4, 32, 16], [3, 4, 48, 16],
    ]);
    assert.deepEqual(pages.flatMap(page => page.rows), snapshot);
    assert.strictEqual(pages[3].rows[0], snapshot[48]);
    assert.deepEqual(savedRequestPage([], 3), { current: 0, pageCount: 1, offset: 0, rows: [] });
    assert.deepEqual(savedRequestPage(snapshot.slice(0, 17), 3).rows, [snapshot[16]]);
});
