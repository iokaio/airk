// SPDX-License-Identifier: Apache-2.0
// Isolated Chromium profile and real DOM events; no product/service state.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { appendFile, mkdir, mkdtemp, rm, rmdir } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { basename, join, resolve, sep } from 'node:path';
import { launchWindowsBrowserJob } from './windowsBrowserJob.mjs';
import { attachPageCdp, cdpCall, createFixtureTarget, readBrowserEndpoint } from './browserCdp.mjs';
import { logBrowserStartup } from './browserWorkerDiagnostics.mjs';
import { createWindowsProfile, sweepWindowsProfiles } from './browserProfiles.mjs';
import browserChoice from './browserExecutable.cjs';
const { browserIsExecutable, chromiumUnavailable, resolveBrowser } = browserChoice;
export const browserPath = resolveBrowser();
export const browserAvailable = browserIsExecutable(browserPath);
export const browserSkip = browserAvailable ? false : chromiumUnavailable;

/** Stop accepting requests and release active HTTP connections in an owned DOM fixture. */
export function closeFixtureServer(server) {
  return new Promise((resolve, reject) => {
    server.close(error => error ? reject(error) : resolve());
    server.closeAllConnections();
  });
}

let startupSweep;
export async function browserHarness(onProtocolEvent) {
  if (browserSkip) throw new Error(browserSkip);
  let profile;
  logBrowserStartup('creating isolated browser profile');
  if (process.platform === 'win32') {
    await (startupSweep ??= sweepWindowsProfiles());
    profile = await createWindowsProfile();
  }
  const directory = profile?.directory ?? await mkdtemp(join(tmpdir(), 'airk-shared-ui-dom-'));
  // Chromium includes the final user-data directory name in a Windows global atom.
  const userDataDir = profile?.userDataDir ?? join(directory, 'profile');
  if (!profile) {
    try { await mkdir(userDataDir); }
    catch (error) { await rmdir(directory); throw error; }
  }
  // These tests load the Admin or editor bundle directly; a browser extension's
  // background store is unrelated to the page and can outlive Browser.close.
  const args = ['--headless', '--no-startup-window', '--no-first-run', '--no-default-browser-check',
    '--disable-extensions', '--disable-component-extensions-with-background-pages',
    '--remote-debugging-port=0', '--remote-debugging-address=127.0.0.1', `--user-data-dir=${userDataDir}`];
  if (process.platform === 'win32' && basename(browserPath).toLowerCase() === 'msedge.exe') {
    // Edge's OneAuth account work can occupy browser workers needed by
    // synchronous system font lookups during layout in these local DOM tests.
    args.push('--disable-features=msOneAuthWAM,msForceOneAuthWAM');
  }
  const observation = { profile: directory, user_data_dir: userDataDir, executable: browserPath,
    spawned_at_utc: new Date().toISOString(), browser_close_acknowledged: false,
    profile_removed: false };
  const startup = step => logBrowserStartup(step, {
    profile: directory, executable: browserPath, marker: profile?.marker, job_id: profile?.id,
    browser_pid: observation.pid, job_owner_pid: observation.job_owner_pid,
  });
  startup('launching browser in leased profile');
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
  let socket, browserSocket, browserCall, saved;
  /** Fulfilled when the first file that a page saves is written. */
  const download = new Promise(done => { saved = done; });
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
    if (profile && process.env.AIRK_DOM_JOB_AUDIT === '1') {
      await appendFile(join(profile.root, 'airk-dom-jobs.jsonl'), JSON.stringify(profile.id) + '\n');
    }
    startup('waiting for DevToolsActivePort');
    const { port, browserEndpoint } = await readBrowserEndpoint(userDataDir, fail => {
      if (job) void job.waitForExit().then(() => fail(Error('Browser job exited before its endpoint was ready')), fail);
      else browser.once('error', fail);
    });
    startup('opening browser CDP socket');
    browserSocket = new WebSocket(`ws://127.0.0.1:${port}${browserEndpoint}`);
    await once(browserSocket, 'open');
    browserCall = cdpCall(browserSocket, observation, { onProtocolEvent: (method, { state } = {}) => {
      if (method === 'Browser.downloadProgress' && state === 'completed') saved();
    } });
    // Without this, Chromium writes the files that a page saves into the
    // Downloads folder of the person. It holds as long as this socket is open.
    observation.downloads = join(userDataDir, 'downloads');
    await mkdir(observation.downloads);
    await browserCall('Browser.setDownloadBehavior', { behavior: 'allow', downloadPath: observation.downloads, eventsEnabled: true });
    startup('browser CDP connected, creating fixture page');
    // Edge can open its own startup tabs before its debugger endpoint is ready.
    const target = await createFixtureTarget(browserCall, async () =>
      (await fetch(`http://127.0.0.1:${port}/json/list`)).json());
    startup('opening page CDP socket');
    socket = new WebSocket(target.webSocketDebuggerUrl);
    await once(socket, 'open');
    startup('page CDP connected, enabling page events');
    const call = await attachPageCdp(socket, observation, browserCall, target, onProtocolEvent);
    const evaluate = async expression => {
      const result = await call('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true });
      assert.equal(result.exceptionDetails, undefined, result.exceptionDetails?.text);
      return result.result.value;
    };
    const observed = condition => evaluate(`new Promise((resolve,reject)=>{const deadline=performance.now()+5000;const observe=()=>{
      if(${condition})return resolve(true);if(performance.now()>deadline)return reject(Error('DOM observation deadline'));requestAnimationFrame(observe);};observe();})`);
    startup('browser harness ready');
    return { close, call, evaluate, observed, observation, download };
  } catch (error) { await close(); throw error; }
}
