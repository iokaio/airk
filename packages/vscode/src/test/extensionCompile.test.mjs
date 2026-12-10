// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import test from 'node:test';
import { prepareOutput, fingerprint, sealOutput, checkOutput } from '../../scripts/compile.cjs';
import { currentTests } from '../../scripts/test-current.cjs';

function fixture(t) {
    const root = mkdtempSync(join(tmpdir(), 'airk-extension-output-'));
    t.after(() => rmSync(root, { recursive: true }));
    return root;
}

function write(root, name, contents = '') {
    const file = join(root, name);
    mkdirSync(dirname(file), { recursive: true });
    writeFileSync(file, contents);
}

test('compile preparation removes orphan host modules and tests before emitting a new tree', t => {
    const root = fixture(t);
    write(root, 'out/retiredHost.js');
    write(root, 'out/test/retired.test.js');
    write(root, 'src/live.ts');
    const out = prepareOutput(root);
    assert.equal(existsSync(join(out, 'retiredHost.js')), false);
    assert.equal(existsSync(join(out, 'test', 'retired.test.js')), false);
    assert.equal(existsSync(join(root, 'src', 'live.ts')), true);
});

test('authored test roster excludes orphan JS and requires each emitted test', t => {
    const root = fixture(t);
    write(root, 'src/test/live.test.ts');
    write(root, 'src/test/dom.test.mjs');
    write(root, 'out/test/retired.test.js');
    assert.throws(() => currentTests(root), /Missing compiled extension test:.*live\.test\.js/);
    write(root, 'out/test/live.test.js');
    assert.deepEqual(currentTests(root), [join('out', 'test', 'live.test.js'), join('src', 'test', 'dom.test.mjs')]);
});

test('freshness rejects missing proof, changed sources and orphan output', t => {
    const root = fixture(t);
    const out = prepareOutput(root);
    write(root, 'src/live.ts', 'original source');
    write(root, 'out/live.js', 'compiled source');
    const source = fingerprint(root, ['src']);
    assert.throws(() => checkOutput(root, source), /Compiled extension is stale or missing/);
    sealOutput(out, source);
    assert.doesNotThrow(() => checkOutput(root, source));
    write(root, 'src/live.ts', 'different source');
    assert.throws(() => checkOutput(root, fingerprint(root, ['src'])), /source bytes changed/);
    write(root, 'out/retiredHost.js');
    assert.throws(() => checkOutput(root, source), /compiled files changed/);
});
