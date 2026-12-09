// SPDX-License-Identifier: Apache-2.0
import { execFile, spawn } from 'node:child_process';
import { promisify } from 'node:util';
import { join, resolve } from 'node:path';
import { createInterface } from 'node:readline';
import { fileURLToPath } from 'node:url';

const launcher = fileURLToPath(new URL('./windowsBrowserJob.ps1', import.meta.url));

const processPath = join(process.env.SystemRoot ?? '', 'System32', 'WindowsPowerShell', 'v1.0', 'powershell.exe');
const launchArgs = ['-NoProfile', '-NonInteractive', '-File', launcher];

// Query the kernel by the recorded job name, even when its Node worker exited.
export async function verifyEmptyWindowsJobs(ids, {waitForDrain = false} = {}) {
  if (!ids.length) return;
  const args = [...launchArgs, '-Inspect', ids.join(',')];
  if (waitForDrain) args.push('-WaitForDrain');
  await promisify(execFile)(processPath, args,
    { windowsHide: true, timeout: 12000 });
}

export class BrowserProfileProcessTimeout extends Error {
  constructor(holders) {
    const labels = holders.map(({ pid, image, role }) => `${image} PID ${pid} (${role})`);
    super('Edge profile process exit was not confirmed before the browser teardown deadline' +
      (labels.length ? ': ' + labels.join(', ') : ''));
    this.name = 'BrowserProfileProcessTimeout';
    this.code = 'browser_profile_process_timeout';
    this.holders = holders;
  }
}

export function launchWindowsBrowserJob(executable, args, observation, profile, { edgeProfile } = {}) {
  const payload = Buffer.from(JSON.stringify([resolve(executable), ...args])).toString('base64');
  const profileArgs = profile ? ['-Id', profile.id, '-Marker', profile.marker] : [];
  if (edgeProfile) profileArgs.push('-EdgeProfile', edgeProfile);
  const browser = spawn(processPath, [...launchArgs, '-EncodedArguments', payload, ...profileArgs],
    { windowsHide: true, stdio: ['pipe', 'pipe', 'pipe'] });
  const messages = createInterface({ input: browser.stdout });
  let empty = false, profileTimedOut = false;
  const holders = [];
  messages.on('line', line => {
    if (line === 'edge-profile-timeout') profileTimedOut = true;
    const holder = /^edge-profile-holder (\d+) ([a-z0-9_.-]+) ([a-z0-9-]+)$/.exec(line);
    if (holder) holders.push({ pid: Number(holder[1]), image: holder[2], role: holder[3] });
    const started = /^started (\d+)$/.exec(line);
    if (started) observation.pid = Number(started[1]);
    const active = /^active (\d+)$/.exec(line);
    if (active) {
      observation.job_active_at_close ??= Number(active[1]);
      empty = Number(active[1]) === 0;
    }
  });
  let error, stderr = '';
  browser.once('error', cause => { error = cause; });
  browser.stderr.setEncoding('utf8').on('data', data => { stderr = (stderr + data).slice(-4096); });
  // The owner may have already failed before receiving the request. Its actual
  // close status below governs whether the profile can be removed.
  browser.stdin.on('error', cause => { error ??= cause; });
  const closed = new Promise(ready => browser.once('close', (code, signal) => ready({ code, signal })));

  async function waitForExit() {
    const { code, signal } = await closed;
    if (profileTimedOut) throw new BrowserProfileProcessTimeout(holders);
    if (code !== 0) throw new Error(error?.message || stderr.trim() || 'Browser job owner exited with ' + (code ?? signal));
  }

  async function drain(terminate) {
    browser.stdin.end(terminate ? 'terminate\n' : 'drain\n');
    let timer;
    try {
      await Promise.race([waitForExit(), new Promise((_, reject) => {
        timer = setTimeout(() => {
          // The owner's last job handle terminates its members if the owner itself hangs.
          browser.kill();
          reject(new Error('Browser job owner shutdown deadline'));
        }, 12000);
      })]);
      if (!empty) throw new Error('Browser job owner did not confirm an empty job');
      observation.job_drained = true;
    } finally {
      clearTimeout(timer);
    }
  }

  return { browser, messages, waitForExit, drain };
}
