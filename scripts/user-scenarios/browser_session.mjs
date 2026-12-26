// SPDX-License-Identifier: Apache-2.0
// Hold one private headless Chromium and drive its AIRK pages one step at a time.
//
//   node browser_session.mjs start <folder>            start the browser with its own profile
//   node browser_session.mjs enter <folder> <airk>     sign in with a debug test-support client
//   node browser_session.mjs run <folder> [tab]        run the step read from standard input
//   node browser_session.mjs stop <folder>             close the browser
//
// A step is the body of `async (page, context, h) => { ... }`. Its return value is printed.
// The one-time sign-in link is never printed or saved.
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { join, resolve } from 'node:path';
import { createInterface } from 'node:readline';

const require = createRequire(import.meta.url);
const { chromium } = require(process.env.AIRK_PLAYWRIGHT ?? '../integrated-suite/node_modules/playwright-core');
const [mode, folderArgument, extra] = process.argv.slice(2);
if (!mode || !folderArgument) throw Error('Usage: browser_session.mjs start|enter|run|stop <folder> [value]');
const folder = resolve(folderArgument);
const bindingFile = join(folder, 'browser-session.json');
const KEY_DELAY_MS = 100;

async function connect() {
  const { port } = JSON.parse(await readFile(bindingFile, 'utf8'));
  const browser = await chromium.connectOverCDP('http://127.0.0.1:' + port);
  return { browser, context: browser.contexts()[0] };
}

async function start() {
  const executable = process.env.AIRK_BROWSER;
  if (!executable) throw Error('Set AIRK_BROWSER to the private Chromium');
  const profile = join(folder, 'profile');
  // A page saves its files below the folder of this session, never in the
  // Downloads folder of the person. Each step opens its own connection, so the
  // profile itself must say it.
  const downloads = join(folder, 'downloads'), preferences = join(profile, 'Default', 'Preferences');
  await mkdir(join(profile, 'Default'), { recursive: true });
  await mkdir(downloads, { recursive: true });
  const saved = JSON.parse(await readFile(preferences, 'utf8').catch(() => '{}'));
  saved.download = { ...saved.download, default_directory: downloads, prompt_for_download: false };
  await writeFile(preferences, JSON.stringify(saved));
  const child = spawn(executable, ['--headless=new', '--remote-debugging-port=0', '--user-data-dir=' + profile,
    '--no-first-run', '--no-default-browser-check', '--disable-extensions', '--window-size=1280,900', 'about:blank'],
    { detached: true, stdio: 'ignore', windowsHide: true });
  child.unref();
  const deadline = Date.now() + 30000;
  for (;;) {
    const active = await readFile(join(profile, 'DevToolsActivePort'), 'utf8').catch(() => '');
    const port = Number(active.split('\n')[0]);
    if (port && await fetch('http://127.0.0.1:' + port + '/json/version').then(reply => reply.ok, () => false)) {
      await writeFile(bindingFile, JSON.stringify({ port, pid: child.pid }));
      return 'started, process ' + child.pid;
    }
    if (Date.now() > deadline) throw Error('The private browser did not start');
    await new Promise(done => setTimeout(done, 100));
  }
}

async function enter() {
  if (!extra) throw Error('Name the debug test-support client');
  const child = spawn(extra, ['--test-browser-entry', 'open'],
    { stdio: ['ignore', 'pipe', 'ignore'], windowsHide: true });
  const lines = createInterface({ input: child.stdout, crlfDelay: Infinity });
  const [entry] = await Promise.race([
    once(lines, 'line', { signal: AbortSignal.timeout(15000) }),
    once(child, 'close').then(() => []),
  ]);
  const url = URL.parse(entry ?? '');
  if (url?.hostname !== '127.0.0.1' || url.pathname !== '/admin/enter' || !/^\?l=[a-f0-9]{64}$/.test(url.search)) {
    throw Error('The debug client did not issue a browser entry');
  }
  const { browser, context } = await connect();
  try {
    const page = context.pages()[0] ?? await context.newPage();
    const response = await page.goto(entry, { waitUntil: 'domcontentloaded' }).catch(() => null);
    if (!response) throw Error('The private browser could not redeem the entry');
    if (page.url() === entry) await page.evaluate(() => history.replaceState(history.state, '', '/admin/enter'));
    return 'HTTP ' + response.status() + ' ' + new URL(page.url()).pathname;
  } finally {
    lines.close();
    if (child.exitCode === null) child.kill();
    await browser.close();
  }
}

async function run() {
  let source = '';
  for await (const chunk of process.stdin) source += chunk;
  const { browser, context } = await connect();
  try {
    const pages = context.pages();
    // A tab is chosen by its number, or by a word in its address, title or selected project.
    let page = pages[Number(extra ?? 0)];
    for (const tab of page ? [] : pages) {
      const label = await tab.evaluate(() => location.pathname + ' ' + document.title + ' ' +
        (document.querySelector('select[aria-label="Project"]')?.selectedOptions[0]?.textContent ?? '')).catch(() => '');
      if (label.includes(extra)) { page = tab; break; }
    }
    if (!page) throw Error('No tab matches ' + extra);
    page.setDefaultTimeout(Number(process.env.AIRK_STEP_TIMEOUT_MS ?? 20000));
    const h = {
      pictures: join(folder, 'pictures'),
      /** A full-page picture under the evidence name. */
      shot: async (name, target = page) => {
        await mkdir(h.pictures, { recursive: true });
        await target.bringToFront(); // a tab in the background is not drawn
        await target.screenshot({ path: join(h.pictures, name + '.jpg'), fullPage: true, type: 'jpeg', quality: 80 });
        return name;
      },
      /** The text a person can read in one part of the page. */
      text: async (selector = 'body', target = page) => (await target.locator(selector).first().innerText()).replace(/\n{3,}/g, '\n\n'),
      /** Type at a person's pace. */
      type: (locator, value) => locator.pressSequentially(value, { delay: KEY_DELAY_MS }),
      path: (target = page) => { const url = new URL(target.url()); return url.pathname + url.search.replace(/[a-f0-9]{48,}/g, '[long value]'); },
    };
    const step = new Function('page', 'context', 'h', 'return (async () => {' + source + '\n})()');
    const result = await step(page, context, h);
    return typeof result === 'string' ? result : JSON.stringify(result, null, 1);
  } finally {
    await browser.close();
  }
}

async function stop() {
  const { port, pid } = JSON.parse(await readFile(bindingFile, 'utf8'));
  const { webSocketDebuggerUrl } = await (await fetch('http://127.0.0.1:' + port + '/json/version')).json();
  const socket = new WebSocket(webSocketDebuggerUrl);
  await once(socket, 'open');
  socket.send(JSON.stringify({ id: 1, method: 'Browser.close' }));
  await once(socket, 'close').catch(() => {});
  return 'closed, process ' + pid;
}

const action = { start, enter, run, stop }[mode];
if (!action) throw Error('Unknown mode ' + mode);
try {
  console.log(await action());
} catch (error) {
  console.error('Step failed: ' + String(error?.message ?? error).replace(/\/admin\/enter\?[^\s"'<>]*/g, '[entry omitted]'));
  process.exitCode = 1;
}
