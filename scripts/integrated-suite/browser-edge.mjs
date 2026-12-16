// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { watch } from 'node:fs';
import { readFile, readdir } from 'node:fs/promises';
import { basename, join } from 'node:path';
import { once } from 'node:events';
import { chromium } from 'playwright-core';
import { cdpCall } from '../../packages/ui/test/browserCdp.mjs';
import { launchWindowsBrowserJob } from '../../packages/ui/test/windowsBrowserJob.mjs';

import { command } from './browser-common.mjs';

export async function edgeListener(port, pid, cwd) {
  const result = await command(join(process.env.SystemRoot,'System32','netstat.exe'),
    ['-ano','-p','tcp'], cwd, 10000);
  assert.equal(result.code, 0, 'Could not verify the CDP listener');
  const rows = result.stdout.split(/\r?\n/).flatMap(line => {
    const entries = line.trim().split(/\s+/);
    return entries[0] === 'TCP' && entries[1]?.endsWith(':'+port) && /:0$/.test(entries[2] ?? '') ? [entries] : [];
  });
  assert.equal(rows.length, 1, 'Expected exactly one CDP listener');
  assert.equal(rows[0][1], '127.0.0.1:'+port, 'CDP listener escaped IPv4 loopback');
  assert.equal(Number(rows[0].at(-1)), pid, 'CDP listener is outside the private Edge job');
}

async function endpoint(profile, job) {
  const watcher = watch(profile);
  const portFile = join(profile, 'DevToolsActivePort');
  const deadline = AbortSignal.timeout(15000);
  try {
    for (;;) {
      const change = once(watcher, 'change', { signal: deadline });
      void change.catch(() => {});
      const text = await readFile(portFile, 'utf8').catch(error => {
        // Chromium creates this file exclusively before publishing its port. Close-write
        // produces a directory event under the original endpoint deadline.
        if (!['ENOENT','EBUSY'].includes(error.code)) throw error;
      });
      const match = /^(\d{1,5})\r?\n(\/devtools\/browser\/[a-f0-9-]+)\s*$/i.exec(text ?? '');
      if (match && Number(match[1]) > 0 && Number(match[1]) <= 65535) return match.slice(1);
      await Promise.race([change, job.waitForExit().then(() => { throw Error('Private Edge exited before CDP was ready'); })]);
    }
  } finally { watcher.close(); }
}

export async function openPrivateEdge({ profile, edge, verifyListener }) {
  assert.ok(typeof edge === 'string' && basename(edge).toLowerCase() === 'msedge.exe',
    'Name Microsoft Edge explicitly. Pass -Edge to the installed suite or set AIRK_BROWSER for an Edge fixture.');
  return openPrivateBrowser(edge, profile, {edge: true, verifyListener});
}

export async function openFixtureChromium(executablePath, profile) {
  assert.ok(executablePath && basename(executablePath).toLowerCase() === 'chrome.exe',
    'Set AIRK_BROWSER to Playwright Chromium for the simulated suite cases');
  return openPrivateBrowser(executablePath, profile.userDataDir, {lease: profile});
}

async function openPrivateBrowser(executable, profile, {edge = false, lease, verifyListener}) {
  assert.equal(process.platform, 'win32');
  assert.deepEqual(await readdir(profile), [], 'Private browser needs a fresh, checked directory');
  const observation = { private_profile: profile };
  const job = launchWindowsBrowserJob(executable, [
    '--headless', '--no-first-run', '--no-default-browser-check',
    '--disable-background-networking', '--disable-extensions',
    '--disable-component-extensions-with-background-pages', '--remote-debugging-port=0',
    '--remote-debugging-address=127.0.0.1', '--user-data-dir=' + profile, 'about:blank',
  ], observation, lease, {edgeProfile: edge ? profile : undefined});
  let socket, call, browser, closing;
  const close = () => closing ??= (async () => {
    try {
      if (call) await call('Browser.close');
    } catch {
      // The Windows job must drain even if the last CDP response is lost.
    } finally {
      socket?.close();
      await job.drain(true);
    }
  })();
  try {
    const [port, path] = await endpoint(profile, job);
    const address = 'http://127.0.0.1:' + port;
    const response = await fetch(address + '/json/version', { redirect: 'error', signal: AbortSignal.timeout(5000) });
    assert.ok(response.ok, 'Private browser DevTools endpoint unavailable');
    const data = await response.json();
    if (edge) assert.match(data.Browser + ' ' + data['User-Agent'], /Edg(e)?\/|Microsoft Edge/i);
    else assert.match(data.Browser, /^(Headless)?Chrome\//);
    const ws = 'ws://127.0.0.1:' + port + path;
    assert.equal(data.webSocketDebuggerUrl, ws);
    if (verifyListener) await verifyListener(Number(port), observation.pid);
    socket = new WebSocket(ws);
    await once(socket, 'open', { signal: AbortSignal.timeout(5000) });
    call = cdpCall(socket, observation);
    browser = await chromium.connectOverCDP(ws, { timeout: 12000 });
    return { browser, close, observation };
  } catch (error) {
    await close();
    throw error;
  }
}

export async function privateContext(browser, origin, { denyTurn } = {}) {
  const context = await browser.newContext({ serviceWorkers: 'block', viewport: {width: 1440, height: 900} });
  await context.route('**/*', route => {
    const url = new URL(route.request().url());
    if (url.origin !== origin || (denyTurn && (url.pathname.endsWith('/workbench.admission.claim') || /\/(?:turn|composer)\.(?:send|start|submit|dispatch|admit)(?:$|\/)/.test(url.pathname)))) {
      return route.abort('blockedbyclient');
    }
    return route.continue();
  });
  context.setDefaultTimeout(9000);
  return context;
}
