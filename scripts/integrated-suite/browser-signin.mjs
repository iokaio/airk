// SPDX-License-Identifier: Apache-2.0
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { win32 } from 'node:path';
import { createInterface } from 'node:readline';

const pendingSecrets = new Set();
export const entryLifetimeMs = 60000;
export const adminOverview = '/admin/spaces/service/manage/overview';

export function isEntry(value, origin) {
  const url = URL.parse(value);
  return url?.origin === origin && url.pathname === '/admin/enter' &&
    /^\?l=[a-f0-9]{64}$/.test(url.search) && !url.hash && !url.username && !url.password;
}

export function publicUrl(value) {
  const url = URL.parse(value);
  if (!url) return '[unavailable]';
  return url.origin + url.pathname;
}

export function withoutEntry(value) {
  let safe = String(value).replace(/(?:https?:\/\/127\.0\.0\.1:\d+)?\/admin\/enter\?[^\s"'<>]*/gi, '[browser entry omitted]');
  for (const proof of pendingSecrets) safe = safe.replaceAll(proof, '[browser proof omitted]');
  return safe;
}

export function browserEntryArgs(kind, {project, runtimeDir} = {}) {
  if (kind === 'admin') return ['open', '--page', 'overview'];
  if (kind !== 'workbench') throw Error('Unknown browser entry kind');
  if (project && !/^prj_[a-f0-9]{32}$/.test(project)) throw Error('Invalid Workbench fixture project');
  if (runtimeDir && (!project || !win32.isAbsolute(runtimeDir))) {
    throw Error('A Workbench fixture runtime requires a project and an absolute service state path');
  }
  return ['workbench', '--web', ...(project ? ['--project', project] : []),
    ...(runtimeDir ? ['--service-runtime-dir', runtimeDir] : [])];
}

export async function mintBrowserEntry({ signInAirk, origin, cwd, project, runtimeDir }, kind) {
  if (!signInAirk) throw Error('A Windows debug test-support client is required for browser sign-in');
  const args = browserEntryArgs(kind, {project,runtimeDir});
  const child = spawn(signInAirk, ['--test-browser-entry', ...args], {
    cwd, stdio: ['ignore', 'pipe', 'ignore'], windowsHide: true,
  });
  const stopped = new Promise(resolve => child.once('close', code => resolve(code)));
  const lines = createInterface({ input: child.stdout, crlfDelay: Infinity });
  let proof;
  const close = async () => {
    pendingSecrets.delete(proof);
    lines.close();
    if (child.exitCode === null && child.signalCode === null) child.kill();
    await stopped;
  };
  try {
    // Never carry native stdout/stderr, the launch, or a Playwright launch error into an exception.
    const [entry] = await Promise.race([
      once(lines, 'line', { signal: AbortSignal.timeout(10000) }),
      once(child, 'error').then(() => []),
      stopped.then(() => []),
    ]);
    if (!isEntry(entry, origin)) throw Error('The debug client did not issue a valid browser entry');
    proof = new URL(entry).searchParams.get('l');
    pendingSecrets.add(proof);
    return { entry, close, pid: child.pid, issued: performance.now() };
  } catch {
    await close();
    throw Error('The debug client did not issue a browser entry over its private pipe');
  }
}

export async function navigateEntry(page, entry, origin, expectedStatus) {
  if (!isEntry(entry, origin)) throw Error('Invalid AIRK browser entry');
  try {
    const response = await page.goto(entry, { waitUntil: 'domcontentloaded' });
    const wanted = expectedStatus ?? 200;
    if (response?.status() !== wanted) {
      const error = Error('AIRK browser entry returned HTTP ' + (response?.status() ?? 'no response'));
      error.name = 'BrowserEntryStatusError';
      throw error;
    }
    if (page.url() === entry) {
      await page.evaluate(() => history.replaceState(history.state, '', '/admin/enter'));
    }
    return publicUrl(page.url());
  } catch (cause) {
    if (cause?.name === 'BrowserEntryStatusError') throw cause;
    const timedOut = cause?.name === 'TimeoutError';
    const error = Error(timedOut ? 'AIRK browser entry timed out before the private page was ready'
      : 'The private browser could not redeem the AIRK entry');
    if (timedOut) error.name = 'TimeoutError';
    throw error;
  }
}
