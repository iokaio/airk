// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { lstat, mkdir, mkdtemp, readFile, readdir, realpath, rmdir, symlink, unlink, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { basename, dirname, join } from 'node:path';
import { randomUUID } from 'node:crypto';
import test from 'node:test';
import { browserAvailable } from './browserHarness.mjs';
import { createWindowsProfile, retryWindowsRemoval } from './browserProfiles.mjs';
import { verifyEmptyWindowsJobs } from './windowsBrowserJob.mjs';

test('a new DOM worker reclaims a crashed worker profile and preserves live and unmarked neighbors',
  {skip: process.platform !== 'win32' || !browserAvailable, timeout: 30000}, async () => {
    const temp = await realpath(tmpdir());
    const root = await mkdtemp(join(temp, 'airk-dom-crash-test-'));
    const env = { ...process.env, TMP: root, TEMP: root, AIRK_DOM_JOB_AUDIT: '0' };
    const harness = new URL('./browserHarness.mjs', import.meta.url).href;
    const profiles = new URL('./browserProfiles.mjs', import.meta.url).href;
    const unmarked = join(root, 'airk-shared-ui-dom-' + randomUUID());
    const sentinel = join(unmarked, 'keep');
    await mkdir(unmarked);
    await writeFile(sentinel, 'unrelated');
    const forged = unmarked + '.owner';
    await writeFile(forged, JSON.stringify({ schema: 'another-harness' }));
    const worker = spawn(process.execPath, ['--input-type=module', '-e', `
      const browser = await (await import(${JSON.stringify(harness)})).browserHarness();
      process.send({ profile: browser.observation.profile, owner: browser.observation.job_owner_pid });
    `], { env, stdio: ['ignore','ignore','inherit','ipc'] });
    const exit = once(worker, 'exit');
    async function freshWorker(source) {
      const child = spawn(process.execPath, ['--input-type=module', '-e', source],
        {env, stdio: ['ignore','inherit','inherit']});
      const [code] = await once(child, 'exit');
      assert.equal(code, 0);
    }
    try {
      const ready = once(worker, 'message', {signal: AbortSignal.timeout(15000)});
      const [{profile, owner}] = await Promise.race([ready, exit.then(() => {
        throw Error('Browser worker exited before reporting ownership');
      })]);
      assert.equal(dirname(profile), root);
      const id = basename(profile).slice('airk-shared-ui-dom-'.length);
      await assert.rejects(verifyEmptyWindowsJobs([id]), /Browser job still active/);
      await freshWorker(`await (await import(${JSON.stringify(profiles)})).sweepWindowsProfiles()`);
      assert.ok((await lstat(profile)).isDirectory());
      // This built-in Edge background store held a directory open after job drain.
      await assert.rejects(lstat(join(profile, 'Default', 'Storage', 'ext', 'ihmafllikibpmigkcoadcmckbfhibefp')),
        {code: 'ENOENT'});
      assert.ok(Number.isInteger(owner));
      worker.kill();
      await exit;
      // This is normal harness startup in a new process, with the same temp root.
      await freshWorker(`const b = await (await import(${JSON.stringify(harness)})).browserHarness(); await b.close();`);
      await verifyEmptyWindowsJobs([id]);
      assert.equal(await readFile(sentinel, 'utf8'), 'unrelated');
      assert.deepEqual((await readdir(root)).sort(), [basename(unmarked), basename(forged)].sort());
      await unlink(forged);
      await unlink(sentinel);
      await rmdir(unmarked);
      await rmdir(root);
    } finally {
      if (worker.exitCode === null && worker.signalCode === null) worker.kill();
      await exit;
    }
  });

test('profile removal refuses a junction substituted for the owned directory',
  {skip: process.platform !== 'win32'}, async () => {
    const root = await realpath(tmpdir());
    const bystander = await mkdtemp(join(root, 'airk-dom-bystander-'));
    const sentinel = join(bystander, 'keep');
    await writeFile(sentinel, 'unrelated');
    const profile = await createWindowsProfile();
    await rmdir(profile.directory);
    try {
      await symlink(bystander, profile.directory, 'junction');
      await assert.rejects(profile.remove(), /replaced browser profile/);
      assert.equal(await readFile(sentinel, 'utf8'), 'unrelated');
      await unlink(profile.directory);
    } finally {
      await profile.remove();
      await unlink(sentinel);
      await rmdir(bystander);
    }
  });

test('profile removal retries only bounded Windows sharing and directory races',
  {skip: process.platform !== 'win32'}, async () => {
    for (const code of ['EBUSY', 'EPERM', 'ENOTEMPTY']) {
      let calls = 0;
      await retryWindowsRemoval(async () => {
        if (++calls === 1) throw Object.assign(Error('transient'), { code });
      });
      assert.equal(calls, 2);
    }
    for (const code of ['EACCES', 'EIO', 'ENOENT']) {
      let calls = 0;
      await assert.rejects(retryWindowsRemoval(async () => {
        calls++;
        throw Object.assign(Error('permanent'), { code });
      }), { code });
      assert.equal(calls, 1);
    }
    let calls = 0;
    await assert.rejects(retryWindowsRemoval(async () => {
      calls++;
      throw Object.assign(Error('still locked'), {code: 'EBUSY'});
    }), {code: 'EBUSY'});
    assert.ok(calls >= 2 && calls <= 8);
  });
