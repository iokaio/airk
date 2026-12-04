// SPDX-License-Identifier: Apache-2.0
// Windows qualification entry point; separate from *.test.mjs to avoid recursion.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdtemp, readFile, readdir, realpath, rmdir, unlink } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { parseArgs } from 'node:util';
import { fileURLToPath } from 'node:url';
import { browserAvailable, browserPath } from './browserHarness.mjs';
import { verifyEmptyWindowsJobs } from './windowsBrowserJob.mjs';

const {values} = parseArgs({options: {runs: {type: 'string', default: '2'}}});
const runs = Number(values.runs);
assert.ok(Number.isSafeInteger(runs) && runs >= 2, 'Expected at least two consecutive runs');
assert.equal(process.platform, 'win32', 'Windows Edge is required');
assert.ok(browserAvailable && /(?:^|[\\/])msedge\.exe$/i.test(browserPath), 'Install or select Microsoft Edge');
const repo = fileURLToPath(new URL('../../../', import.meta.url));
const root = await mkdtemp(join(await realpath(tmpdir()), 'airk-dom-two-runs-'));
const env = { ...process.env, TMP: root, TEMP: root, AIRK_DOM_JOB_AUDIT: '1' };
const audit = join(root, 'airk-dom-jobs.jsonl');
const workerReporter = new URL('./browserWorkerDiagnostics.mjs', import.meta.url).href;
console.log(`Node ${process.version} at ${process.execPath}; Edge at ${browserPath}; diagnostic root ${root}`);
const diagnostics = ['--report-on-fatalerror', '--report-uncaught-exception', '--report-exclude-env', '--report-directory=' + root];
for (let pass = 1; pass <= runs; pass++) {
  const suites = [
    ['Admin', repo, ['packages/admin/test/*.test.mjs']],
    ['shared UI', repo, ['packages/ui/test/*.test.mjs']],
    ['editor', join(repo, 'packages/vscode'), ['out/test/*.test.js', 'src/test/*.test.mjs']],
  ];
  for (const [label, cwd, tests] of suites) {
    console.log(`Pass ${pass} ${label}`);
    const tap = join(root, `pass-${pass}-${label.replace(' ', '-')}.tap`);
    const startupLog = tap.replace(/\.tap$/, '-startup.jsonl');
    const workerExits = tap.replace(/\.tap$/, '-worker-exits.jsonl');
    const reporters = ['--test-reporter=spec', '--test-reporter-destination=stdout',
      '--test-reporter=tap', '--test-reporter-destination=' + tap,
      '--test-reporter=' + workerReporter, '--test-reporter-destination=' + workerExits];
    const child = spawnSync(process.execPath, [...diagnostics, '--test', '--test-concurrency=1', ...reporters, ...tests],
      { cwd, env: { ...env, AIRK_DOM_STARTUP_LOG: startupLog }, stdio: 'inherit' });
    if (child.error) throw child.error;
    const abnormalExits = await readFile(workerExits, 'utf8');
    if (abnormalExits) process.stderr.write(abnormalExits);
    assert.equal(child.status, 0, label + ' suite failed (' + (child.signal ?? child.status) + '); TAP: ' + tap);
    assert.equal(abnormalExits, '', label + ' recorded an unexpected test worker exit');
  }
  const ids = (await readFile(audit, 'utf8')).trim().split('\n').map(line => JSON.parse(line));
  assert.ok(ids.length > 0, 'No browser jobs observed');
  assert.equal(new Set(ids).size, ids.length);
  await verifyEmptyWindowsJobs(ids);
  const profiles = (await readdir(root)).filter(name => name.startsWith('airk-shared-ui-dom-'));
  assert.deepEqual(profiles, [], 'A browser profile or its ownership marker survived teardown');
  console.log(`Pass ${pass}: ${ids.length} browser jobs checked, zero active members and zero profiles.`);
  await unlink(audit);
}
// Some unrelated suites retain diagnostic fixtures in TMP. Never delete their outputs.
if (!(await readdir(root)).length) await rmdir(root);
