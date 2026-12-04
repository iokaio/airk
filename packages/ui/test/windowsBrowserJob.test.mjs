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
test('terminating the Windows browser job closes an uncooperative descendant',
  { skip: process.platform !== 'win32', timeout: 20000 }, async () => {
    const server = createServer();
    server.listen(0, '127.0.0.1');
    const deadline = AbortSignal.timeout(15000);
    let job, drain, holder;
    try {
      await once(server, 'listening', { signal: deadline });
      const connected = once(server, 'connection', { signal: deadline });
      // A detached helper owns its connection indefinitely, including after
      // the launcher exits. No voluntary-release message is sent to it.
      const helper = "require('node:net').connect(+process.argv[1], '127.0.0.1').resume()";
      const launcher = "require('node:child_process').spawn(process.execPath, ['-e', ...process.argv.slice(1)], " +
        "{detached:true, windowsHide:true, stdio:'ignore'}).unref()";
      const observation = {};
      job = launchWindowsBrowserJob(process.execPath, ['-e', launcher, helper, String(server.address().port)], observation);
      [holder] = await connected;
      const disconnected = new Promise((resolve, reject) => {
        holder.once('error', error => { if (error.code !== 'ECONNRESET') reject(error); });
        holder.once('close', resolve);
      });
      holder.resume();
      drain = job.drain(true);
      await Promise.all([drain, disconnected]);
      assert.ok(observation.job_active_at_close >= 1);
      assert.equal(observation.job_drained, true);
    } finally {
      holder?.destroy();
      try { if (job) await (drain ?? job.drain(true)); }
      finally { await new Promise(resolve => server.close(resolve)); }
    }
  });
