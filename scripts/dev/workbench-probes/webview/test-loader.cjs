// SPDX-License-Identifier: Apache-2.0
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs/promises');
const path = require('node:path');
const crypto = require('node:crypto');
const { loadSpikeBundle, cacheVerifiedBytes } = require(path.resolve(process.argv[2], 'packages/vscode/out/workbenchSpike/bundleLoader.js'));
const runRoot = path.resolve(process.argv[3]);
const digest = bytes => crypto.createHash('sha256').update(bytes).digest('hex');
const files = { 'app.js': Buffer.from('(()=>{globalThis.__spike=true;})();\n'), 'app.css': Buffer.from('body{color:green}\n') };
const manifestBytes = () => Buffer.from(JSON.stringify({ schema: 'airk.workbench-ui-manifest/1', bundle: 'fixture', files: Object.fromEntries(Object.entries(files).map(([name, bytes]) => [name, { sha256: digest(bytes), bytes: bytes.length }])) }));
const manifestUrl = 'http://127.0.0.1:9/manifest.json';
async function test(name, body) { await fs.rm(path.join(runRoot, name), { recursive: true, force: true }); await fs.mkdir(path.join(runRoot, name), { recursive: true }); await body(path.join(runRoot, name)); console.log(`ok ${name}`); }
(async () => {
  let count = 0;
  await test('valid-cache', async root => {
    let fetches = 0;
    const load = async () => loadSpikeBundle({ manifestUrl, cacheRoot: path.join(root, 'cache'), fetchBytes: async url => { fetches++; return url.pathname.endsWith('manifest.json') ? manifestBytes() : files[path.basename(url.pathname)]; } });
    const first = await load(); assert.equal(first.refreshed, 2); const second = await load(); assert.equal(second.cacheHits, 2); assert.equal(fetches, 4); count++;
  });
  await test('corrupted-file', async root => {
    const bad = Buffer.from('corrupt');
    await assert.rejects(loadSpikeBundle({ manifestUrl, cacheRoot: path.join(root, 'cache'), fetchBytes: async url => url.pathname.endsWith('manifest.json') ? manifestBytes() : bad }), error => error.code === 'bundle_digest_mismatch');
    const cacheRows = await fs.readdir(path.join(root, 'cache')).catch(error => error.code === 'ENOENT' ? [] : Promise.reject(error)); assert.equal(cacheRows.length, 0); count++;
  });
  await test('partial-write', async root => {
    const cache = path.join(root, 'cache'); const expected = digest(files['app.js']);
    await assert.rejects(cacheVerifiedBytes(cache, 'app.js', expected, files['app.js'], () => { throw new Error('injected pre-rename interruption'); }), error => error.code === 'bundle_cache_failed');
    const rows = await fs.readdir(path.join(cache, expected)); assert.equal(rows.length, 0, 'partial staging bytes must not become cache entries'); count++;
  });
  await test('stale-cache', async root => {
    const cache = path.join(root, 'cache'), name = 'app.js', expected = digest(files[name]);
    const final = await cacheVerifiedBytes(cache, name, expected, files[name]); await fs.writeFile(final, 'stale'); let fetched = 0;
    const loaded = await loadSpikeBundle({ manifestUrl, cacheRoot: cache, fetchBytes: async url => { fetched++; return url.pathname.endsWith('manifest.json') ? manifestBytes() : files[path.basename(url.pathname)]; } });
    assert.equal(loaded.refreshed, 2); assert.equal(loaded.cacheHits, 0); assert.equal(digest(await fs.readFile(loaded.files[name])), expected); assert.equal(fetched, 3); count++;
  });
  await test('service-absent', async root => {
    await assert.rejects(loadSpikeBundle({ manifestUrl, cacheRoot: path.join(root, 'cache'), fetchBytes: async () => { throw new Error('ECONNREFUSED'); } }), error => error.code === 'bundle_service_unavailable');
    count++;
  });
  console.log(JSON.stringify({ tests: count, passed: count, failed: 0 }));
})().catch(error => { console.error(error.stack || error); process.exitCode = 1; });