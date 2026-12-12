// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdir, mkdtemp, rmdir, unlink, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

test('a worker exiting before its first test result fails the suite and records its startup state', async () => {
  const root = await mkdtemp(join(tmpdir(), 'airk-dom-worker-diagnostic-'));
  const profile = join(root, 'leased');
  const marker = profile + '.owner';
  const port = join(profile, 'DevToolsActivePort');
  const journal = join(root, 'startup.jsonl');
  const reporter = new URL('./browserWorkerDiagnostics.mjs', import.meta.url).href;
  const fixture = fileURLToPath(new URL('./fixtures/browserWorkerEarlyExit.mjs', import.meta.url));
  try {
    await mkdir(profile);
    await writeFile(marker, '{}');
    await writeFile(port, 'fixture endpoint');
    const env = { ...process.env, AIRK_DOM_STARTUP_LOG: journal, AIRK_DOM_STARTUP_FIXTURE_PROFILE: profile };
    delete env.NODE_TEST_CONTEXT; // Start a fresh supervisor, even inside node:test.
    for (const { exit, status, hex } of [{ exit: 23, status: 1, hex: '0x00000017' }, { exit: 0, status: 0, hex: '0x00000000' }]) {
      const child = spawnSync(process.execPath, ['--test', '--test-reporter=' + reporter, fixture],
        { encoding: 'utf8', timeout: 10000, env: { ...env, AIRK_DOM_STARTUP_FIXTURE_EXIT: String(exit) } });
      assert.ifError(child.error);
      assert.equal(child.status, status, child.stderr);
      // The qualification runner also checks that this reporter produced no
      // record. Node alone returns zero in the clean early-exit case.
      const record = JSON.parse(child.stdout);
      assert.equal(record.failure, 'test worker exited before its first result');
      assert.equal(record.file, fixture);
      assert.equal(record.previous_results, 0);
      assert.equal(record.worker_exit_code, exit);
      assert.equal(record.worker_exit_hex, hex);
      assert.equal(record.last_harness_step, 'opening browser CDP socket');
      assert.equal(record.profile, profile);
      assert.deepEqual(record.profile_state, { directory: 'directory', marker: 'present', devtools_active_port: 'present' });
    }
  } finally {
    for (const file of [journal, port, marker]) await unlink(file).catch(error => {
      if (error.code !== 'ENOENT') throw error;
    });
    await rmdir(profile).catch(error => {
      if (error.code !== 'ENOENT') throw error;
    });
    await rmdir(root);
  }
});
