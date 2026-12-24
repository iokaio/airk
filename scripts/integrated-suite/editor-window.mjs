// SPDX-License-Identifier: Apache-2.0
// One private VS Code window, used through its visible controls: its own
// profile, extensions folder and home, and Chromium's debugging protocol on
// this computer. It never touches the profile or the extensions of the user.
import assert from 'node:assert/strict';
import { execFile, spawn } from 'node:child_process';
import { once } from 'node:events';
import { closeSync, openSync } from 'node:fs';
import { mkdir, readFile, readdir, realpath, rm, writeFile } from 'node:fs/promises';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';
import { PATIENCE_MS, person } from '../../packages/admin/test/person.mjs';
import { readBrowserEndpoint } from '../../packages/ui/test/browserCdp.mjs';

const execute = promisify(execFile), text = value => JSON.stringify(value);
export const EXTENSION = 'iokaio.airk';
const HOLDER = fileURLToPath(new URL('./editor-holder.cjs', import.meta.url));
const RESIZE = fileURLToPath(new URL('./resize-editor-window.ps1', import.meta.url));
/** A window that asks nothing by itself, so a dialog is always one that AIRK opened. */
const SETTINGS = {
  'airk.mcp.registrationEnabled': false, 'chat.disableAIFeatures': true, 'extensions.autoCheckUpdates': false, 'extensions.autoUpdate': false,
  'extensions.ignoreRecommendations': true, 'git.openRepositoryInParentFolders': 'never', 'security.workspace.trust.enabled': false, 'telemetry.telemetryLevel': 'off', 'update.mode': 'none',
  'window.dialogStyle': 'custom', 'window.restoreWindows': 'none', 'workbench.colorTheme': 'Default Dark Modern',
  'workbench.enableExperiments': false, 'workbench.startupEditor': 'none', 'workbench.tips.enabled': false,
};
const PRIVATE = /^(?:VSCODE_.*|ELECTRON_RUN_AS_NODE|NODE_COMPILE_CACHE|AIRK_.*|HOME|USERPROFILE|HOMEDRIVE|HOMEPATH|APPDATA|LOCALAPPDATA|XDG_CONFIG_HOME|CODEX_HOME|CLAUDE_CONFIG_DIR|COPILOT_HOME)$/i;

/** The folders of one private editor and the environment that keeps every client in them. */
export async function privateEditor({ editor, directory, settings = {} }) {
  const at = name => join(directory, name), home = at('home'), roaming = join(home, 'AppData', 'Roaming');
  for (const path of [at('profile/User'), at('extensions'), at('shared'), roaming, join(home, 'AppData', 'Local')]) await mkdir(path, { recursive: true });
  await writeFile(at('profile/User/settings.json'), JSON.stringify({ ...SETTINGS, ...settings }, null, 2), { flag: 'wx' });
  const env = { ...Object.fromEntries(Object.entries(process.env).filter(([name]) => !PRIVATE.test(name))),
    HOME: home, USERPROFILE: home, APPDATA: roaming, LOCALAPPDATA: join(home, 'AppData', 'Local'), XDG_CONFIG_HOME: join(home, '.config'),
    CODEX_HOME: join(home, '.codex'), CLAUDE_CONFIG_DIR: join(home, '.claude'), COPILOT_HOME: join(home, '.copilot') };
  const launcher = await readFile(join(dirname(editor), 'bin', 'code.cmd'), 'utf8'), [, build = ''] = /"%~dp0\.\.\\([0-9a-f]+\\)?resources\\app\\out\\cli\.js"/i.exec(launcher) ?? assert.fail('This VS Code has no known command line');
  const app = join(dirname(editor), build, 'resources/app');
  // VS Code asks about its own arguments file when the home has none.
  const { dataFolderName } = JSON.parse(await readFile(join(app, 'product.json'), 'utf8'));
  await mkdir(join(home, dataFolderName), { recursive: true });
  await writeFile(join(home, dataFolderName, 'argv.json'), '{}\n', { flag: 'wx' });
  return { editor, directory, home, env, extensions: at('extensions'), cli: join(app, 'out/cli.js'),
    folders: ['--user-data-dir', at('profile'), '--extensions-dir', at('extensions'), '--shared-data-dir', at('shared')] };
}

/** VS Code's own command line, for the private editor only. */
const code = (own, ...args) => execute(own.editor, [own.cli, ...own.folders, ...args], { env: { ...own.env, ELECTRON_RUN_AS_NODE: '1' }, timeout: 180_000, windowsHide: true });
/** Installs a VSIX with VS Code's own command and returns the folder of the extension. */
export async function installExtension(own, vsix, version) {
  await code(own, '--install-extension', vsix, '--force');
  const { stdout } = await code(own, '--list-extensions', '--show-versions');
  assert.ok(stdout.split(/\r?\n/).includes(`${EXTENSION}@${version}`), `VS Code lists ${stdout.trim()}, not AIRK ${version}`);
  const folder = (await readdir(own.extensions)).find(name => name.toLowerCase().startsWith(`${EXTENSION}-${version}`));
  assert.ok(folder, 'The installed extension has no folder');
  return join(own.extensions, folder);
}

/** Removes the extension with VS Code's own command. */
export async function removeExtension(own) {
  await code(own, '--uninstall-extension', EXTENSION);
  const { stdout } = await code(own, '--list-extensions');
  assert.ok(!stdout.split(/\r?\n/).some(id => id.toLowerCase() === EXTENSION), 'VS Code still lists AIRK');
}

/** The debugging protocol of the whole window, with one session for each page. */
async function protocol(url) {
  const socket = new WebSocket(url), waiting = new Map(), contexts = new Map();
  let next = 0;
  await once(socket, 'open');
  socket.addEventListener('close', () => { for (const { reject } of waiting.values()) reject(new Error('The VS Code window closed')); waiting.clear(); });
  socket.addEventListener('message', ({ data }) => {
    const { id, result, error, method, params, sessionId } = JSON.parse(data), own = contexts.get(sessionId);
    if (method === 'Runtime.executionContextCreated') own?.add(params.context.id);
    if (method === 'Runtime.executionContextDestroyed') own?.delete(params.executionContextId);
    if (method === 'Runtime.executionContextsCleared') own?.clear();
    if (method === 'Target.detachedFromTarget') contexts.delete(params.sessionId);
    const request = waiting.get(id);
    if (!request) return;
    waiting.delete(id);
    if (error) request.reject(new Error(`${request.method}: ${error.message}`)); else request.resolve(result);
  });
  const call = (method, params = {}, sessionId) => new Promise((resolve, reject) => {
    if (socket.readyState !== WebSocket.OPEN) { reject(new Error('The VS Code window is closed')); return; }
    waiting.set(++next, { resolve, reject, method });
    socket.send(JSON.stringify({ id: next, method, params, sessionId }));
  });
  const attached = new Map();
  return {
    call, contexts: sessionId => [...contexts.get(sessionId) ?? []], close: () => socket.close(),
    async evaluate(expression, sessionId, contextId) {
      const { result, exceptionDetails } = await call('Runtime.evaluate', { expression, contextId, awaitPromise: true, returnByValue: true }, sessionId);
      if (exceptionDetails) throw new Error(exceptionDetails.exception?.description ?? exceptionDetails.text);
      return result.value;
    },
    /** The session of each target that the check accepts. */
    async sessions(accepts) {
      const { targetInfos } = await call('Target.getTargets'), found = [];
      for (const target of targetInfos.filter(accepts)) {
        let sessionId = attached.get(target.targetId);
        if (!contexts.has(sessionId)) {
          ({ sessionId } = await call('Target.attachToTarget', { targetId: target.targetId, flatten: true }));
          attached.set(target.targetId, sessionId);
          contexts.set(sessionId, new Set());
          await call('Runtime.enable', {}, sessionId);
        }
        found.push({ target, sessionId });
      }
      return found;
    },
  };
}
const inTime = async (work, what, patience = PATIENCE_MS) => {
  for (const end = Date.now() + patience; ;) {
    const value = await work();
    if (value) return value;
    if (Date.now() > end) throw new Error(`After ${patience / 1000} s VS Code does not show ${what}`);
    await new Promise(done => setTimeout(done, 100));
  }
};

/**
 * Opens the window. `development` runs that extension folder in VS Code's test mode, where
 * `installHome` can name the home folder of a fixture installation instead of the user's.
 */
export async function openWindow(own, { workspace, goto, development, installHome, size } = {}) {
  // A window that ended leaves its address behind.
  await rm(join(own.directory, 'profile', 'DevToolsActivePort'), { force: true });
  const log = openSync(join(own.directory, `window-${Date.now()}.log`), 'wx');
  const child = spawn(own.editor, [...workspace ? [workspace] : [], ...goto ? ['--goto', goto] : [], ...own.folders, '--new-window', '--disable-workspace-trust',
    '--disable-telemetry', '--skip-welcome', '--skip-release-notes', '--remote-debugging-address=127.0.0.1', '--remote-debugging-port=0',
    ...development ? [`--extensionDevelopmentPath=${development}`, `--extensionTestsPath=${HOLDER}`] : []],
  { env: { ...own.env, ...installHome ? { AIRK_TEST_INSTALL_HOME: installHome } : {} }, stdio: ['ignore', log, log], windowsHide: !size });
  closeSync(log);
  const exited = new Promise(done => { child.once('exit', code => done({ code })); child.once('error', error => done({ error })); });
  let cdp, closing;
  const close = () => closing ??= end();
  async function end() {
    try { await cdp?.call('Browser.close').catch(() => {}); } finally {
      let timer;
      const ended = await Promise.race([exited, new Promise(done => { timer = setTimeout(done, 15_000); })]);
      clearTimeout(timer);
      cdp?.close();
      if (!ended && child.pid) {
        await execute('taskkill.exe', ['/PID', String(child.pid), '/T', '/F'], { windowsHide: true }).catch(() => {});
        throw new Error('VS Code did not close its private window');
      }
    }
  }
  try {
    const { port, browserEndpoint } = await readBrowserEndpoint(join(own.directory, 'profile'), fail => void exited.then(result => fail(new Error('VS Code ended before it opened: ' + text(result)))), { limit: 60_000 });
    cdp = await protocol(`ws://127.0.0.1:${port}${browserEndpoint}`);
    const [{ sessionId: main }] = await inTime(async () => { const found = await cdp.sessions(({ type, url }) => type === 'page' && /workbench/.test(url)); return found.length === 1 ? found : null; }, 'its window', 60_000);
    const frame = { evaluate: expression => cdp.evaluate(expression, main), call: (method, params) => cdp.call(method, params, main) }, user = person(frame);
    await user.see(`document.querySelector('.monaco-workbench .statusbar-item')`, { patience: 60_000 });
    if (size) {
      // Electron omits the Chromium Browser window management methods.
      await execute('pwsh', ['-NoProfile', '-NonInteractive', '-File', RESIZE,
        '-EditorProcess', String(child.pid), '-Width', String(size.width), '-Height', String(size.height)],
      { env: own.env, timeout: 20_000, windowsHide: true });
    }

    /** One page of AIRK. Pointer and keys go through the window, as from a person. */
    async function page(name) {
      const shown = `document.body?.classList.contains(${text('view-' + name)}) && document.querySelector('#app')?.childElementCount > 0`;
      const find = async () => {
        for (const { target, sessionId } of await cdp.sessions(({ type, url }) => type === 'iframe' && url.startsWith('vscode-webview:') && url.includes(`extensionId=${EXTENSION}`))) {
          for (const context of cdp.contexts(sessionId)) {
            if (await cdp.evaluate(shown, sessionId, context).catch(() => false)) return { id: new URL(target.url).searchParams.get('id'), sessionId, context };
          }
        }
        return null;
      };
      let at = await inTime(find, `the ${name} page of AIRK`, 30_000);
      const box = () => `(() => { const node = [...document.querySelectorAll('iframe')].find(node => node.src.includes(${text('id=')} + ${text(at.id)})), { x, y, width, height } = node.getBoundingClientRect(); return width && height ? { x, y, width, height } : null; })()`;
      const browser = {
        async evaluate(expression) {
          // An update draws the page again in the same view, which ends its earlier document.
          if (!cdp.contexts(at.sessionId).includes(at.context)) at = await inTime(find, `the ${name} page of AIRK`, 30_000);
          return cdp.evaluate(expression, at.sessionId, at.context);
        },
        async call(method, params) {
          if (method !== 'Input.dispatchMouseEvent') return method.startsWith('Input.') ? frame.call(method, params) : cdp.call(method, params, at.sessionId);
          const { x, y } = await frame.evaluate(box()) ?? assert.fail(`The ${name} page is hidden`);
          return frame.call(method, { ...params, x: params.x + x, y: params.y + y });
        },
      };
      return { browser, user: person(browser), size: () => frame.evaluate(box()),
        says: words => person(browser).see(`document.body.innerText.replace(/\\s+/g, ' ').includes(${text(words)})`),
        text: () => browser.evaluate(`document.body.innerText.replace(/\\s+/g, ' ').trim()`) };
    }
    const press = async (key, code, modifiers = 0) => {
      const event = { key, code, windowsVirtualKeyCode: /^F\d+$/.test(key) ? 111 + Number(key.slice(1)) : key.toUpperCase().charCodeAt(0), modifiers };
      await frame.call('Input.dispatchKeyEvent', { ...event, type: 'rawKeyDown' });
      await frame.call('Input.dispatchKeyEvent', { ...event, type: 'keyUp' });
    };
    const toast = words => `[...document.querySelectorAll('.notification-toast')].find(node => node.checkVisibility() && node.innerText.includes(${text(words)}))`;
    return {
      user, page, close, exited,
      evaluate: frame.evaluate,
      /** Ctrl is 2, Alt is 1 and Shift is 8. */
      keys: press,
      /** Runs a command by its name in the Command Palette. */
      async command(name) {
        await press('F1', 'F1');
        await user.see(`document.activeElement?.matches('.quick-input-widget input')`);
        await frame.call('Input.insertText', { text: name });
        await user.see(`document.querySelector('.quick-input-widget .monaco-list-row.focused')?.innerText.includes(${text(name)})`);
        await user.key('Enter');
        await user.see(`!document.activeElement?.matches('.quick-input-widget input')`);
      },
      notification: words => user.see(toast(words)),
      noNotification: words => user.see(`!(${toast(words)})`),
      answer: (words, button) => user.press(`[...(${toast(words)}).querySelectorAll('.monaco-button')].find(node => node.innerText.trim() === ${text(button)})`),
      async capture(file) {
        const { data } = await frame.call('Page.captureScreenshot', { format: 'png' });
        await writeFile(file, Buffer.from(data, 'base64'), { flag: 'wx' });
      },
    };
  } catch (error) { await close().catch(problem => { error.message += `\n${problem.message}`; }); throw error; }
}
/** The real path of an input file. */
export const input = file => realpath(resolve(file));
