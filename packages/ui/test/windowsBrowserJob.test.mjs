// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { on, once } from 'node:events';
import { mkdtemp, readFile, rm } from 'node:fs/promises';
import { createServer } from 'node:net';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { launchWindowsBrowserJob } from './windowsBrowserJob.mjs';

test('the Windows browser job drains a profile user that outlives its launcher',
  { skip: process.platform !== 'win32', timeout: 20000 }, async () => {
    const directory = await mkdtemp(join(tmpdir(), 'airk-browser-job-test-'));
    const lock = join(directory, 'lockfile');
    const server = createServer();
    const deadline = AbortSignal.timeout(15000);
    server.listen(0, '127.0.0.1');
    let job, holder, drain;
    try {
      await once(server, 'listening', { signal: deadline });
      const connected = once(server, 'connection', { signal: deadline });
      // The launcher exits immediately. Detachment prevents libuv from putting
      // the child in the launcher's kill-on-exit job. It still inherits our job.
      const launcher = [
        'const { spawn } = require("node:child_process");',
        'spawn(process.execPath, ["-e", process.argv[1], ...process.argv.slice(2)], { detached: true, stdio: "ignore", windowsHide: true }).unref();',
      ].join(' ');
      const child = [
        'const { closeSync, openSync, writeSync } = require("node:fs");',
        'const lock = openSync(process.argv[1], "w");',
        'const socket = require("node:net").connect(+process.argv[2], "127.0.0.1");',
        'socket.once("data", () => { writeSync(lock, "released"); closeSync(lock); socket.end(); });',
      ].join(' ');
      const observation = {};
      job = launchWindowsBrowserJob(process.execPath, ['-e', launcher, child, lock, String(server.address().port)], observation);
      const messages = on(job.messages, 'line', { signal: deadline });
      try {
        [holder] = await connected;
        drain = job.drain(false);
        // The child stays connected until released. One member proves that
        // the launcher exited and the remaining profile user is still owned.
        const holderOnly = async () => {
          for await (const [line] of messages) {
            if (line === 'active 1') return;
          }
          throw new Error('Did not observe the job retain the profile user');
        };
        await Promise.race([holderOnly(), drain.then(() => {
          throw new Error('The job drained while the profile user was still connected');
        })]);
        const released = once(holder, 'end', { signal: deadline });
        holder.write('release');
        await Promise.all([drain, released]);
        assert.equal(observation.job_drained, true);
        assert.equal(await readFile(lock, 'utf8'), 'released');
      } finally {
        await messages.return();
      }
    } finally {
      holder?.destroy();
      try {
        if (job) await (drain ?? job.drain(true));
        await rm(directory, { recursive: true, force: true });
      } finally {
        await new Promise(resolve => server.close(resolve));
      }
    }
  });
