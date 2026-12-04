// SPDX-License-Identifier: Apache-2.0
// Isolated Chromium profile and real DOM events; no product/service state.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { watch } from 'node:fs';
import { access, appendFile, mkdtemp, readFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve, sep } from 'node:path';
import { launchWindowsBrowserJob } from './windowsBrowserJob.mjs';
import { createWindowsProfile, sweepWindowsProfiles } from './browserProfiles.mjs';
export const browserPath = process.env.AIRK_BROWSER ?? 'C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe';
export const browserAvailable = await access(browserPath).then(() => true, () => false);
let startupSweep;
export async function browserHarness(onProtocolEvent) {
  let profile;
  if (process.platform === 'win32') {
    await (startupSweep ??= sweepWindowsProfiles());
    profile = await createWindowsProfile();
  }
  const directory = profile?.directory ?? await mkdtemp(join(tmpdir(), 'airk-shared-ui-dom-'));
  // These tests load the Admin or editor bundle directly; a browser extension's
  // background store is unrelated to the page and can outlive Browser.close.
  const args = ['--headless', '--disable-gpu', '--no-first-run', '--no-default-browser-check',
    '--disable-extensions', '--disable-component-extensions-with-background-pages',
    '--remote-debugging-port=0', '--remote-debugging-address=127.0.0.1', `--user-data-dir=${directory}`, 'about:blank'];
  const observation = { profile: directory, executable: browserPath,
    spawned_at_utc: new Date().toISOString(), browser_close_acknowledged: false,
    profile_removed: false };
  const job = process.platform === 'win32' ? launchWindowsBrowserJob(browserPath, args, observation, profile) : undefined;
  const browser = job?.browser ?? spawn(browserPath, args, { stdio: 'ignore' });
  if (job) {
    observation.job_owner_pid = browser.pid;
    browser.once('exit', (code, signal) => Object.assign(observation,
      { job_owner_exit_code: code, job_owner_exit_signal: signal, job_owner_exited_at_utc: new Date().toISOString() }));
  } else {
    Object.assign(observation, { pid: browser.pid, exit_observed: false });
    browser.once('exit', (code, signal) => Object.assign(observation,
      { exit_observed: true, exit_code: code, exit_signal: signal, exited_at_utc: new Date().toISOString() }));
  }
  let socket, browserSocket, browserCall;
  let closing;
  const close = () => closing ??= shutdown();
  async function shutdown() {
    try {
      // Browser.close targets the browser process. A page socket can disappear
      // as its renderer shuts down, before the browser session has closed.
      if (browserCall) {
        await browserCall('Browser.close');
        observation.browser_close_acknowledged = true;
      }
    } finally {
      socket?.close();
      browserSocket?.close();
      // The Windows launcher can exit while the real browser still owns its
      // profile. The job owner exits successfully only after the full job drains.
      if (job) {
        await job.drain(true);
      } else if (browser.exitCode === null && browser.signalCode === null) {
        const exited=once(browser,'exit',{signal:AbortSignal.timeout(10000)});
        if(!browserCall)browser.kill();
        await exited;
      }
      if (profile) await profile.remove();
      else {
        assert.ok(resolve(directory).startsWith(`${resolve(tmpdir())}${sep}`));
        await rm(directory, { recursive: true, force: true });
      }
      observation.profile_removed = true;
    }
  }
  try {
    const portFile = join(directory, 'DevToolsActivePort'), watcher = watch(directory);
    try {
      await new Promise((ready, reject) => {
        const deadline = setTimeout(() => reject(Error('Browser endpoint deadline')), 15000);
        const observe = async () => { if (await access(portFile).then(() => true, () => false)) { clearTimeout(deadline); ready(); } };
        const fail = error => { clearTimeout(deadline); reject(error); };
        watcher.on('change', observe);
        if (job) void job.waitForExit().then(() => fail(Error('Browser job exited before its endpoint was ready')), fail);
        else browser.once('error', fail);
        void observe();
      });
    } finally { watcher.close(); }
    const [port, browserEndpoint] = (await readFile(portFile, 'utf8')).trim().split(/\r?\n/);
    assert.match(port, /^\d+$/);
    assert.match(browserEndpoint, /^\/devtools\/browser\/[0-9a-f-]+$/i);
    browserSocket = new WebSocket(`ws://127.0.0.1:${port}${browserEndpoint}`);
    await once(browserSocket, 'open');
    browserCall = cdpCall(browserSocket, observation);
    if (profile && process.env.AIRK_DOM_JOB_AUDIT === '1') {
      await appendFile(join(profile.root, 'airk-dom-jobs.jsonl'), JSON.stringify(profile.id) + '\n');
    }
    const targets = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
    socket = new WebSocket(targets.find(target => target.type === 'page').webSocketDebuggerUrl);
    await once(socket, 'open');
    const call = cdpCall(socket, observation, onProtocolEvent);
    const evaluate = async expression => {
      const result = await call('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true });
      assert.equal(result.exceptionDetails, undefined, result.exceptionDetails?.text);
      return result.result.value;
    };
    const observed = condition => evaluate(`new Promise((resolve,reject)=>{const deadline=performance.now()+5000;const observe=()=>{
      if(${condition})return resolve(true);if(performance.now()>deadline)return reject(Error('DOM observation deadline'));requestAnimationFrame(observe);};observe();})`);
    return { close, call, evaluate, observed, observation };
  } catch (error) { await close(); throw error; }
}

function cdpCall(socket, observation, onProtocolEvent) {
  let sequence = 0;
  const pending = new Map();
  socket.addEventListener('message', event => {
    const reply = JSON.parse(event.data), request = pending.get(reply.id);
    if (!request) {
      if (reply.method && onProtocolEvent) onProtocolEvent(reply.method,reply.params);
      return;
    }
    pending.delete(reply.id); clearTimeout(request.deadline);
    if (reply.error) request.reject(Error(JSON.stringify(reply.error))); else request.ready(reply.result);
  });
  return (method, params = {}) => new Promise((ready, reject) => {
    const id = ++sequence;
    Object.assign(observation, { last_cdp_method: method, last_cdp_id: id, last_cdp_at_utc: new Date().toISOString() });
    const deadline = setTimeout(() => { pending.delete(id); reject(Error(`CDP deadline: ${method}`)); }, 10000);
    pending.set(id, { ready, reject, deadline }); socket.send(JSON.stringify({ id, method, params }));
  });
}
