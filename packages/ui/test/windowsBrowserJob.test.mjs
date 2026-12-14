// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { execFile, spawn } from 'node:child_process';
import { on, once } from 'node:events';
import { lstat, mkdir, mkdtemp, readFile, realpath, rm, rmdir, symlink, unlink } from 'node:fs/promises';
import { createServer } from 'node:net';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';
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

test('the Edge profile wait follows new holders and reports only live processes for that profile',
  { skip: process.platform !== 'win32', timeout: 15000 }, async () => {
    const script = String.raw`
$ErrorActionPreference = 'Stop'
. $env:AIRK_TEST_EDGE_JOB_SOURCE -Inspect '00000000-0000-0000-0000-000000000000'
$profile = 'C:\Fixtures\Private Profile'
$browser = [BrowserProfileJob+ProfileProcess]::new(501, 'msedge.exe', 'msedge.exe "--user-data-dir=C:\Fixtures\Private Profile"', 0)
$utility = [BrowserProfileJob+ProfileProcess]::new(502, 'msedge.exe', 'msedge.exe --type=utility --user-data-dir "c:/fixtures/private profile"', 0)
$crashpad = [BrowserProfileJob+ProfileProcess]::new(503, 'msedge.exe', 'msedge.exe --type=crashpad-handler "--database=C:\Fixtures\Private Profile\Crashpad"', 0)
$sibling = [BrowserProfileJob+ProfileProcess]::new(504, 'msedge_crashpad_handler.exe', 'handler.exe "--database=C:\Fixtures\Private Profile-old\Crashpad"', 0)
$other = [BrowserProfileJob+ProfileProcess]::new(505, 'helper.exe', 'helper.exe "--user-data-dir=C:\Fixtures\Private Profile"', 0)
$mention = [BrowserProfileJob+ProfileProcess]::new(506, 'msedge.exe', 'msedge.exe "file:///C:/Fixtures/Private Profile/notice.txt"', 0)
$script:scans = 0
$script:budget = 100
$reader = [Func[int,BrowserProfileJob+ProfileProcess[]]] {
  param($budget)
  $script:scans++
  [Console]::WriteLine("scan $budget")
  if ($script:scans -eq 1) {
    return ,([BrowserProfileJob+ProfileProcess[]]@($sibling, $other, $mention, $browser))
  }
  return ,([BrowserProfileJob+ProfileProcess[]]@($sibling, $other, $mention, $utility, $crashpad))
}
$wait = [Func[BrowserProfileJob+ProfileProcess,int,bool]] {
  param($owner, $budget)
  [Console]::WriteLine("wait $($owner.Pid) $budget")
  if ($owner.Pid -eq 501) {
    $script:budget = 60
    return $true
  }
  if ($budget -gt 0) { $script:budget = 0 }
  return $false
}
$remaining = [Func[int]] { $script:budget }
try {
  [BrowserProfileJob]::WaitForEdgeProfileExit($profile, $reader, $wait, $remaining)
  throw 'The profile wait returned with live Edge processes'
} catch {
  if ($_.Exception.InnerException -isnot [TimeoutException]) { throw }
}
$script:budget = 100
$reader = [Func[int,BrowserProfileJob+ProfileProcess[]]] {
  param($budget)
  return ,([BrowserProfileJob+ProfileProcess[]]@($sibling, $other, $mention))
}
[BrowserProfileJob]::WaitForEdgeProfileExit($profile, $reader, $wait, $remaining)
`;
    const { stdout } = await promisify(execFile)(
      join(process.env.SystemRoot, 'System32/WindowsPowerShell/v1.0/powershell.exe'),
      ['-NoProfile', '-NonInteractive', '-EncodedCommand', Buffer.from(script, 'utf16le').toString('base64')],
      { windowsHide: true, timeout: 12000, env: {
        ...process.env, AIRK_TEST_EDGE_JOB_SOURCE: fileURLToPath(new URL('./windowsBrowserJob.ps1', import.meta.url)),
      } },
    );
    assert.deepEqual(stdout.trim().split(/\r?\n/).filter(line => /^(scan |wait |edge-profile-)/.test(line)), [
      'scan 100', 'wait 501 100', 'scan 60', 'wait 502 60', 'edge-profile-timeout',
      'wait 502 0', 'edge-profile-holder 502 msedge.exe utility',
      'wait 503 0', 'edge-profile-holder 503 msedge.exe crashpad-handler',
    ]);
  });

const profileReleaseRace = String.raw`
$ErrorActionPreference = 'Stop'
$helper = [IO.File]::ReadAllText($env:AIRK_TEST_JOB_SOURCE)
$definition = [regex]::Match($helper, "(?s)-TypeDefinition @'\r?\n(?<code>.*?)\r?\n'@")
if (!$definition.Success) { throw 'Could not locate the browser job C# source.' }
$fixture = @'
public static class ProfileReleaseFixture
{
    public static string Target, Scenario;
    public static bool Reached, VisitedChild;

    public static string Probe(string profile)
    {
        var method = typeof(BrowserProfileJob).GetMethod("WaitForProfileRelease",
            System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Static);
        try
        {
            method.Invoke(null, new object[] { profile, ".", Stopwatch.StartNew() });
            return "released";
        }
        catch (System.Reflection.TargetInvocationException error)
        {
            return error.InnerException.GetType().Name;
        }
    }

    private static bool SamePath(string left, string right)
    {
        return String.Equals(Path.GetFullPath(left), Path.GetFullPath(right), StringComparison.OrdinalIgnoreCase);
    }

    public static FileAttributes GetAttributes(string path)
    {
        if (SamePath(path, Path.Combine(Target, "listed"))) VisitedChild = true;
        if (SamePath(path, Target) && Scenario == "file-attributes")
        {
            System.IO.File.Delete(path);
            Reached = true;
        }
        return System.IO.File.GetAttributes(path);
    }

    public static IEnumerable<string> EnumerateFileSystemEntries(string path)
    {
        if (SamePath(path, Target) && Scenario == "folder-listing")
        {
            System.IO.Directory.Delete(path);
            Reached = true;
        }
        if (SamePath(path, Target) && Scenario == "folder-continuation") return ContinueAfterDeletion(path);
        if (SamePath(path, Target) && Scenario == "denied-listing")
        {
            Reached = true;
            throw new UnauthorizedAccessException("Fixture denied listing.");
        }
        return System.IO.Directory.EnumerateFileSystemEntries(path);
    }

    private static IEnumerable<string> ContinueAfterDeletion(string path)
    {
        var child = Path.Combine(path, "listed");
        yield return child;
        if (!VisitedChild) throw new InvalidOperationException("The first entry was not probed.");
        System.IO.File.Delete(child);
        System.IO.Directory.Delete(path);
        Reached = true;
        foreach (var remaining in System.IO.Directory.EnumerateFileSystemEntries(path)) yield return remaining;
    }
}
'@
$aliases = 'using File = ProfileReleaseFixture; using Directory = ProfileReleaseFixture;'
$lf = [string][char]10
Add-Type -ReferencedAssemblies 'System.Management.dll' -TypeDefinition ($aliases + $lf + $definition.Groups['code'].Value + $lf + $fixture)
foreach ($scenario in @('file-attributes','folder-listing','folder-continuation','denied-listing','replaced-root')) {
    $profile = Join-Path $env:AIRK_TEST_PROFILE_ROOT $scenario
    if ($scenario -eq 'replaced-root') {
        [IO.File]::WriteAllText($profile, 'replacement')
        $target = $profile
    } else {
        [void][IO.Directory]::CreateDirectory($profile)
        $target = Join-Path $profile 'entry'
        if ($scenario -eq 'file-attributes') { [IO.File]::WriteAllText($target,'cache') }
        else {
            [void][IO.Directory]::CreateDirectory($target)
            if ($scenario -eq 'folder-continuation') { [IO.File]::WriteAllText((Join-Path $target 'listed'),'cache') }
        }
    }

    [ProfileReleaseFixture]::Target = $target
    [ProfileReleaseFixture]::Scenario = $scenario
    [ProfileReleaseFixture]::Reached = $false
    [ProfileReleaseFixture]::VisitedChild = $false
    $outcome = [ProfileReleaseFixture]::Probe($profile)
    if ($scenario -ne 'replaced-root' -and ![ProfileReleaseFixture]::Reached) { throw "Did not exercise $scenario ($outcome)." }
    [Console]::WriteLine("$scenario $outcome")
}
`;

test('profile release accepts entries lost after probing or during enumeration',
  { skip: process.platform !== 'win32', timeout: 20000 }, async () => {
    // Compile the real traversal with test-only I/O aliases. The native probe
    // runs first, and the aliases remove fixtures at the exact vulnerable steps.
    const scratch = await realpath(tmpdir());
    const directory = await mkdtemp(join(scratch, 'airk-profile-release-race-'));
    assert.equal(dirname(directory), scratch);
    try {
      const { stdout } = await promisify(execFile)(
        join(process.env.SystemRoot, 'System32/WindowsPowerShell/v1.0/powershell.exe'),
        ['-NoProfile', '-NonInteractive', '-EncodedCommand', Buffer.from(profileReleaseRace, 'utf16le').toString('base64')],
        { windowsHide: true, timeout: 15000, env: {
          ...process.env, AIRK_TEST_PROFILE_ROOT: directory,
          AIRK_TEST_JOB_SOURCE: fileURLToPath(new URL('./windowsBrowserJob.ps1', import.meta.url)),
        } },
      ).catch(error => { throw new Error(error.stderr?.trim() || error.message); });
      assert.deepEqual(stdout.trim().split(/\r?\n/), [
        'file-attributes released',
        'folder-listing released',
        'folder-continuation released',
        'denied-listing UnauthorizedAccessException',
        'replaced-root InvalidOperationException',
      ]);
    } finally {
      await rm(directory, { recursive: true, force: true });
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
