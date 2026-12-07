// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { on, once } from 'node:events';
import { lstat, mkdir, mkdtemp, readFile, rm, rmdir, symlink, unlink } from 'node:fs/promises';
import { createServer } from 'node:net';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { test } from 'node:test';
import { createWindowsProfile } from './browserProfiles.mjs';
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

const holdPendingDelete = `
$ErrorActionPreference = 'Stop'
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;

public static class PendingDeleteFixture
{
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, ExactSpelling = true, SetLastError = true)]
    private static extern IntPtr CreateFileW(string path, uint access, uint share, IntPtr security,
        uint disposition, uint flags, IntPtr template);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool SetFileInformationByHandle(IntPtr handle, int info, ref byte value, uint size);

    [DllImport("kernel32.dll")]
    private static extern bool CloseHandle(IntPtr handle);

    public static void Hold(string path)
    {
        var file = CreateFileW(path, 0x10000 /* DELETE */, 7 /* share all */, IntPtr.Zero,
            1 /* CREATE_NEW */, 0x80 /* NORMAL */, IntPtr.Zero);
        if (file == new IntPtr(-1))
            throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());
        try
        {
            byte remove = 1;
            if (!SetFileInformationByHandle(file, 4 /* FileDispositionInfo */, ref remove, 1))
                throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());
            Console.WriteLine("locked");
            Console.ReadLine();
        }
        finally { CloseHandle(file); }
    }
}
'@
[PendingDeleteFixture]::Hold($env:AIRK_FIXTURE_LOCKED_FILE)
`;

async function verifyProfileFileHandle(leaf, allowDelete, { throughJunction = false, deletePending = false } = {}) {
  const profile = await createWindowsProfile();
  const target = throughJunction && await mkdtemp(join(tmpdir(), 'airk-profile-job-bystander-'));
  const file = join(target || profile.directory, leaf);
  await mkdir(dirname(file), { recursive: true });
  if (target) await symlink(target, join(profile.directory, 'linked'), 'junction');
  let profileRemoved = false;
  const hold = deletePending ? holdPendingDelete : [
    "$ErrorActionPreference='Stop'",
    "$file=[IO.File]::Open($env:AIRK_FIXTURE_LOCKED_FILE,'CreateNew','ReadWrite',$env:AIRK_FIXTURE_SHARE)",
    "try { [Console]::WriteLine('locked'); [void][Console]::ReadLine() } finally { $file.Dispose() }",
  ].join(';');
  const holder = spawn(join(process.env.SystemRoot, 'System32/WindowsPowerShell/v1.0/powershell.exe'),
    ['-NoProfile', '-NonInteractive', '-EncodedCommand', Buffer.from(hold, 'utf16le').toString('base64')],
    { env: {...process.env, AIRK_FIXTURE_LOCKED_FILE: file, AIRK_FIXTURE_SHARE: allowDelete ? 'ReadWrite, Delete' : 'None'}, stdio: ['pipe','pipe','inherit'], windowsHide: true });
  const ended = once(holder, 'exit');
  const signal = AbortSignal.timeout(15000);
  let job, drain;
  try {
    const [output] = await once(holder.stdout, 'data', {signal});
    assert.equal(output.toString().trim(), 'locked');
    const observation = {};
    job = launchWindowsBrowserJob(process.execPath, ['-e', 'process.stdin.resume()'], observation, profile);
    const lines = on(job.messages, 'line', {signal});
    try {
      drain = job.drain(true);
      const pending = async () => {
        let empty = false;
        for await (const [line] of lines) {
          if (line === 'active 0') empty = true;
          if (line === 'pending ' + leaf) { assert.equal(empty, true); return; }
        }
        throw Error('Missing locked file observation for ' + leaf);
      };
      const first = await Promise.race([pending().then(() => 'pending'), drain.then(() => 'drained')]);
      const waitForRelease = deletePending || (!allowDelete && !throughJunction);
      assert.equal(first, waitForRelease ? 'pending' : 'drained');
      if (throughJunction) {
        await profile.remove();
        profileRemoved = true;
        assert.ok((await lstat(file)).isFile());
      } else if (deletePending) assert.equal(observation.job_drained, undefined);
      else if (allowDelete) await unlink(file);
      else await assert.rejects(unlink(file), {code: 'EBUSY'});
    } finally { await lines.return(); }
  } finally {
    holder.stdin.end('\n');
    const [code] = await ended;
    assert.equal(code, 0);
    if (job) await (drain ?? job.drain(true));
    if (deletePending) await assert.rejects(lstat(file), {code: 'ENOENT'});
    if (!profileRemoved) await profile.remove();
    if (target) {
      await unlink(file);
      await rmdir(target);
    }
  }
}

for (const leaf of ['CrashpadMetrics-active.pma', 'lockfile', 'Default/Shared Dictionary/db']) {
  test(`a drained job waits for the leased profile ${leaf} handle to release`,
    { skip: process.platform !== 'win32', timeout: 20000 }, () => verifyProfileFileHandle(leaf, false));
  test(`a drained job accepts a delete-sharing handle on ${leaf}`,
    { skip: process.platform !== 'win32', timeout: 20000 }, () => verifyProfileFileHandle(leaf, true));
}

test('a drained job waits for a delete-pending profile entry to disappear',
  { skip: process.platform !== 'win32', timeout: 20000 },
  () => verifyProfileFileHandle('release-pending.tmp', true, { deletePending: true }));

test('a drained job leaves a locked file outside a nested profile junction alone',
  { skip: process.platform !== 'win32', timeout: 20000 },
  () => verifyProfileFileHandle('locked', false, { throughJunction: true }));
