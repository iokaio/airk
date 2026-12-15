// SPDX-License-Identifier: Apache-2.0
// Exercise the branch renderer over the private service's existing HTTP and I2 transports.
import assert from 'node:assert/strict';
import { execFile, spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { once } from 'node:events';
import { mkdir, readFile, readdir, realpath, writeFile } from 'node:fs/promises';
import Module, { createRequire } from 'node:module';
import { basename, dirname, isAbsolute, join, relative, sep } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { promisify } from 'node:util';
import { browserHarness } from '../../packages/ui/test/browserHarness.mjs';
import { TERMS } from '../../packages/ui/src/terms.ts';
import { person } from '../../packages/admin/test/person.mjs';

const require = createRequire(import.meta.url);
const admin = fileURLToPath(new URL('../../packages/admin/', import.meta.url));
const { build } = createRequire(join(admin, 'package.json'))('esbuild');
const readProcess = promisify(execFile);
const workspace = fileURLToPath(new URL('../../', import.meta.url));
const quote = JSON.stringify;
const routes = '/admin/spaces/service/manage/';
const deadlineMs = 25000;

function comparableFolder(path) {
  return path?.replaceAll('\\', '/').replace(/^\/\/\?\//, '').replace(/\/+$/, '').toLowerCase();
}

function inside(root, target) {
  const subpath = relative(root, target);
  return subpath && !isAbsolute(subpath) && subpath !== '..' && !subpath.startsWith('..' + sep);
}

const nodeNamed = (scope, label) => '[...document.querySelectorAll(' + quote(scope) + ')]'
  + '.find(node => node.checkVisibility() && (node.getAttribute("aria-label") ?? node.textContent.trim()) === ' + quote(label) + ')';

export function view(browser) {
  const main = 'document.querySelector("main")';
  // Every action is a person's: pointer and keys at a human pace, on what the page shows.
  const user = person(browser, { between: browser.pump });
  const patience = { patience: deadlineMs };
  return {
    async press(node) { await user.press(node, patience); },
    async choose(list, value) { await user.choose(list, value, patience); },
    async tick(box, wanted = true) { await user.check(box, wanted, patience); },
    async click(label, scope = 'main button') { await user.press(nodeNamed(scope, label), patience); },
    async text(text) { await browser.observed(main + '?.innerText.includes(' + quote(text) + ')'); },
    async snapshot() { return browser.evaluate(main + '?.innerText'); },
    async select(labels, value, name) {
      const field = '[...document.querySelectorAll("main label")].find(node => node.checkVisibility() && '
        + quote(labels) + '.includes(node.firstChild?.textContent.trim()))?.querySelector("select")';
      const option = '[...(' + field + ').options].find(option => option.value === ' + quote(value) + ')';
      await browser.observed(field + ' && ' + option + ' && !(' + option + ').disabled');
      const shown = await browser.evaluate('(' + option + ').text.trim()');
      const expectedNames = Array.isArray(name) ? name : [name];
      assert.ok(expectedNames.some(expected => shown === expected || shown === expected + ' (paused)'
        || shown.startsWith(expected + ' · ')), 'the picker should show the observed name: ' + shown);
      if (/^(?:(?:idx|prj)_)?[0-9a-f]{32,}$/i.test(value)) {
        assert.ok(!shown.includes(value.slice(0, 12)), 'the displayed option exposes the binding');
      }
      await user.choose(field, value, patience);
    },
    async fill(label, value) {
      const field = '[...document.querySelectorAll("main label")].find(node => node.checkVisibility() && '
        + 'node.textContent.trim() === ' + quote(label) + ')?.querySelector("input")';
      await user.type(field, value, patience);
    },
    async disclose(label) { await user.open(nodeNamed('main summary', label) + '?.parentElement', patience); },
  };
}

// Replace the checked-in static renderer only. Browser authentication, request
// admission, data and actions still come from the live service at its own origin.
async function browserPage(fixture) {
  const entry = new URL(fixture.launch);
  assert.equal(entry.origin, fixture.origin);
  assert.equal(entry.protocol, 'http:');
  assert.equal(entry.hostname, '127.0.0.1');
  assert.equal(entry.pathname, '/admin/enter');
  assert.ok(entry.port && entry.searchParams.has('l'));
  const bundle = await build({ absWorkingDir: admin, entryPoints: ['src/main.tsx', 'src/browser.css'],
    bundle: true, write: false, outdir: 'fixture', format: 'esm', platform: 'browser', jsx: 'automatic', jsxImportSource: 'preact' });
  function asset(extension, type) {
    const content = Buffer.from(bundle.outputFiles.find(file => file.path.endsWith(extension)).contents);
    const hash = createHash('sha256').update(content);
    const digest = hash.copy().digest('hex');
    return { url: '/admin/assets/app.' + digest.slice(0, 8) + extension,
      integrity: 'sha256-' + hash.digest('base64'), digest, content, type };
  }
  const js = asset('.js', 'text/javascript'), css = asset('.css', 'text/css');
  const template = await readFile(join(admin, 'src/index.html'), 'utf8');
  const html = Buffer.from(template.replace('{{APP_CSS}}', css.url).replace('{{APP_CSS_SRI}}', css.integrity)
    .replace('{{APP_JS}}', js.url).replace('{{APP_JS_SRI}}', js.integrity));
  const staged = join(fixture.scratch, 'management-admin-assets');
  await mkdir(staged);
  const files = Object.fromEntries([js, css].map(file => [file.url.split('/').at(-1), { sha256: file.digest, content_type: file.type }]));
  files['index.html'] = { sha256: createHash('sha256').update(html).digest('hex'), content_type: 'text/html' };
  const manifest = JSON.stringify({ schema: 'airk-admin-assets/1', files });
  for (const file of [js, css]) await writeFile(join(staged, file.url.split('/').at(-1)), file.content, { flag: 'wx' });
  await writeFile(join(staged, 'index.html'), html, { flag: 'wx' });
  await writeFile(join(staged, 'manifest.json'), manifest, { flag: 'wx' });
  const overlayPath = process.env.AIRK_MANAGEMENT_STATIC_OVERLAY;
  assert.ok(overlayPath && isAbsolute(overlayPath), 'Pass the checked Foundation static overlay helper');
  const { branchAdminAssets } = await import(pathToFileURL(overlayPath));
  const overlay = await branchAdminAssets(staged, entry.origin);
  let browser, interception;
  async function open(url) {
    const nav = await browser.call('Page.navigate', { url });
    assert.equal(nav.errorText, undefined);
    await browser.observed('!!document.querySelector("main") && !!document.querySelector(".wk-title-bar [role=switch]")');
    if (interception) throw interception;
  }
  function observeRequests() {
    window.managementWire = [];
    const rawFetch = window.fetch;
    window.fetch = async function(resource, init) {
      const reply = await rawFetch.call(this, resource, init);
      const path = new URL(resource, location.href).pathname;
      if (/^\/admin\/api\/v1\/(?:spaces\/[^/]+\/)?call\/[^/]+$/.test(path) && init?.body) {
        void reply.clone().json().then(output => {
          window.managementWire.push({ path, operation: path.split('/').at(-1), input: JSON.parse(init.body), status: reply.status, output });
        }).catch(() => { /* Response observation may not change the original reply. */ });
      }
      return reply;
    };
  }
  try {
    browser = await browserHarness((method, event) => {
      if (method === 'Fetch.requestPaused') void overlay.respond(browser, event).catch(error => { interception = error; });
    });
    await browser.call('Fetch.enable', { patterns: overlay.patterns });
    await browser.call('Page.addScriptToEvaluateOnNewDocument', { source: '(' + observeRequests.toString() + ')()' });
    await open(entry.href);
    return { ...view(browser), browser, goto: path => open(entry.origin + routes + path),
      gotoProject: path => open(entry.origin + '/admin/spaces/' + fixture.project + '/manage/' + path),
      wire: () => browser.evaluate('window.managementWire.slice()'),
      assets: { revision: process.env.AIRK_MANAGEMENT_RENDERER_REVISION, method: 'Same-origin static response overlay',
        manifestSha256: createHash('sha256').update(manifest).digest('hex'), files: overlay.files,
        servedShellSha256: overlay.servedShellSha256 }, close: () => browser.close() };
  } catch (error) {
    await browser?.close();
    throw error;
  }
}

async function editorPage(fixture) {
  const { AirkctlSession } = require('../../packages/vscode/out/airkctl/session.js');
  const { WindowScope, libraryCommands } = require('../../packages/vscode/out/airkctl/features/windowScope.js');
  const commands = [], children = [], adminWire = [], commandWire = [];
  const exports = [], agentReviews = [];
  const pathForReview = /(?:repair|connect|AIRK)/i;
  const exportRoot = join(fixture.scratch, 'management-editor-exports');
  await mkdir(exportRoot);
  const subscription = () => ({ dispose() {} });
  const vscode = {
    workspace: { isTrusted: true, workspaceFolders: [{ uri: { scheme: 'file', fsPath: fixture.folder } }],
      onDidChangeConfiguration: subscription, getConfiguration: () => ({ inspect: () => ({ globalValue: true }), get: () => undefined }),
      fs: { async writeFile(target, contents) {
        assert.ok(inside(exportRoot, target.fsPath));
        await writeFile(target.fsPath, contents, { flag: 'wx' });
        exports.push({ kind: 'save', path: target.fsPath });
      } } },
    env: { clipboard: { async writeText(text) { exports.push({ kind: 'copy', text }); } } },
    Uri: { joinPath: () => ({}) }, ViewColumn: { Active: 1 },
    Disposable: { from: (...items) => ({ dispose: () => items.forEach(item => item.dispose()) }) },
    commands: { async executeCommand(...args) { commands.push(args); } },
    window: {
      async showInformationMessage() {}, async showErrorMessage() {},
      async showWarningMessage(message, options, action) {
        if (options?.modal && ['Run reviewed action', 'Disconnect agents'].includes(action)) {
          assert.ok(pathForReview.test(message));
          agentReviews.push({ message, action });
          return action;
        }
      },
      async showQuickPick(items, options) {
        assert.equal(options.title, 'Disconnect AIRK agents');
        assert.equal(options.canPickMany, true);
        assert.ok(items.length > 0);
        for (const item of items) {
          assert.equal(item.detail, 'Workspace configuration');
          assert.ok(inside(await realpath(fixture.folder), await realpath(item.description)));
        }
        agentReviews.push({ action: 'Choose connections', count: items.length });
        return items;
      },
      async showSaveDialog(options) {
        assert.equal(options.title, 'Save AIRK management results');
        const extension = options.filters.JSON?.[0] ?? options.filters.Markdown?.[0];
        assert.ok(extension === 'md' || extension === 'json');
        return { fsPath: join(exportRoot, 'results-' + exports.length + '.' + extension) };
      },
    },
  };
  const original = Module._load;
  let Controller;
  try {
    Module._load = function(name, ...args) { return name === 'vscode' ? vscode : original.call(this, name, ...args); };
    ({ ManagementController: Controller } = require('../../packages/vscode/out/management/panel.js'));
  } finally { Module._load = original; }

  const args = ['--service-runtime-dir', fixture.control];
  const cwd = fixture.folder;
  const env = { ...process.env, ...fixture.agentHomes };
  async function oneShotJson(argv, options) {
    const output = JSON.parse(await command([...argv, '--output', 'json'], options));
    commandWire.push({ argv, output });
    return output;
  }
  // The extension exports a retained list through this command.
  async function oneShot(argv, options) {
    return { class: 'success', stdout: await command(argv, options) };
  }
  async function command(argv, { input } = {}) {
    const command = [...args, ...argv];
    const options = { cwd, env, windowsHide: true, timeout: deadlineMs, maxBuffer: 8 * 1024 * 1024 };
    const { stdout } = input === undefined ? await readProcess(fixture.cli, command, options)
      : await new Promise((resolve, reject) => {
        const child = execFile(fixture.cli, command, options, (error, stdout) => {
          if (error) reject(error);
          else resolve({ stdout });
        });
        child.stdin.once('error', reject);
        child.stdin.end(input);
      });
    return stdout;
  }
  const session = new AirkctlSession({ clientVersion: fixture.version, launch(image) {
    const child = spawn(image.path, [...args, 'session'], { cwd, env, stdio: 'pipe', windowsHide: true });
    children.push(once(child, 'exit').catch(() => undefined));
    return child;
  } });
  session.bind({ path: fixture.cli, version: fixture.version, sha256: fixture.cliSha256.toLowerCase() });
  const call = session.adminCall.bind(session);
  session.adminCall = async (identity, operation, input, options) => {
    const reply = await call(identity, operation, input, options);
    adminWire.push('body' in reply
      ? { operation, input, status: reply.httpStatus, output: JSON.parse(reply.body) }
      : { operation, input, status: reply.httpStatus, transport: true, diagnostic: reply.message });
    return reply;
  };

  const preferences = new Map();
  const windowScope = new WindowScope(session, () => session.hello?.capabilities,
    { get: key => preferences.get(key), async update(key, value) { preferences.set(key, value); } },
    () => ({ command: fixture.cli, installDir: dirname(dirname(fixture.cli)), root: fixture.folder }),
    () => {}, libraryCommands(session));
  let browser, controller, receive, state, connected = false, delivery = Promise.resolve();
  const setupRefreshes = [];
  // What crossed between the page and the extension, so a failed check can show what it waited for.
  const trace = [];
  const traced = (direction, { type, requestId, operation, epoch, screen, state, result, response = result }) => trace.push(
    [new Date().toISOString().slice(14, 23), direction, type, requestId, operation, epoch, screen ?? state?.screen, state && 'busy ' + state.busy,
      response?.current === false && 'not current', response?.refusal, response?.reply?.message].filter(Boolean).join(' '));
  async function close() {
    controller?.dispose();
    session.dispose();
    await Promise.all(children);
    await browser?.close();
  }
  try {
    browser = await browserHarness();
    controller = new Controller({ subscriptions: [] }, { windowScope }, {
      session, oneShot, oneShotJson, state: { kind: 'ready', health: { instance: fixture.instance },
        get capabilities() { return session.hello?.capabilities; } }, onDidChangeState: subscription,
    }, async () => {}, {
      // The headless editor adapter stands in for an opted-in VS Code window.
      registration: async () => ({ state: 'ready' }),
      manage: async () => assert.fail('The connection journey must not change Copilot registration'),
    }, fixture.setupFolder ? {
      read: () => ({ facts: {}, folderOpen: true, checking: false, outdated: false, starting: false }),
      changed: subscription, visible() {}, refresh(explicit) { setupRefreshes.push(explicit); },
    } : undefined);
    const webview = { html: '', onDidReceiveMessage(handler) { receive = handler; return subscription(); },
      postMessage(message) {
        if (message.type === 'state') state = message.state;
        traced('to page', message);
        if (connected) delivery = delivery.then(() => browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data: ' + quote(message) + '}))'));
        return delivery;
      } };
    const surface = { webview, visible: true, onDidChangeViewState: subscription, onDidDispose: subscription,
      reveal() {}, dispose() {} };
    if (fixture.setupFolder) {
      vscode.window.createWebviewPanel = () => surface;
      await controller.openIndexSetup(fixture.setupFolder);
    } else controller.attach(surface);
    await browser.evaluate('window.outbox = []; window.acquireVsCodeApi = () => ({ postMessage: data => outbox.push(data) });');
    const { frameTree } = await browser.call('Page.getFrameTree');
    await browser.call('Page.setDocumentContent', { frameId: frameTree.frame.id, html: webview.html });
    connected = true;
    const messages = [];
    async function pump() {
      await delivery;
      for (const message of await browser.evaluate('window.outbox.splice(0)')) {
        if (message.type === 'appearance.ready' || message.type === 'appearance.set') {
          const appearance = { type: 'appearance.state', mode: message.mode ?? 'dark' };
          await browser.evaluate('window.dispatchEvent(new MessageEvent("message", {data: ' + quote(appearance) + '}))');
        } else {
          messages.push(message);
          traced('from page', message);
          receive(message);
        }
      }
      await delivery;
    }
    async function observed(condition) {
      const deadline = performance.now() + deadlineMs;
      do {
        await pump();
        if (await browser.evaluate('Boolean(' + condition + ')')) return;
        await browser.evaluate('new Promise(resolve => requestAnimationFrame(resolve))');
      } while (performance.now() < deadline);
      assert.fail('Editor Management observation deadline: ' + condition);
    }
    const page = { ...browser, observed, pump };
    const port = view(page);
    const names = { overview: 'Overview', indexes: 'Indexes and sources', jobs: 'Jobs and logs', service: 'Service and recovery',
      workspace: 'Projects', agents: 'Agents', records: 'Record settings', scoring: 'Local scoring status' };
    async function goto(destination) {
      const label = names[destination];
      const settings = destination === 'records' || destination === 'scoring';
      if (settings) {
        if (!await browser.evaluate('document.querySelector("#management-settings")?.checkVisibility() ?? false'))
          await port.click('Settings', '#navigation button');
        await port.click(label, '#management-settings button');
      } else await port.click(label, '#navigation button');
      await observed('document.getElementById("title")?.textContent === ' + quote(label));
    }
    async function ownerObservation(operation, match = () => true, { acceptFailure = false } = {}) {
      const deadline = performance.now() + deadlineMs;
      do {
        await pump();
        const result = !state?.busy && state?.observations.findLast(row => row.operation === operation && match(row.output));
        if (result) {
          assert.ok(result.ok || acceptFailure, operation + ' was refused: ' + JSON.stringify({ error: result.error,
            code: result.nativeError?.code, output: result.output }));
          return result;
        }
        await browser.evaluate('new Promise(resolve => requestAnimationFrame(resolve))');
      } while (performance.now() < deadline);
      const last = state?.observations.slice(-8).map(row => ({ operation: row.operation, ok: row.ok, error: row.error }));
      assert.fail('No result from the editor owner for ' + operation + ': ' + JSON.stringify({ last, agentReviews }));
    }
    return { ...port, goto, page, close, messages, trace, commands, commandWire, exports, agentReviews, ownerObservation, windowScope,
      setupRefreshes, readOriginalSetup(review) {
        receive({ v: 1, epoch: 1, type: 'admin.call', requestId: 'setup-proof-receipt', operation: 'catalog.index_setup_receipt',
          payload: { body: { method: { catalog_index_setup_receipt: {} }, review } } });
      },
      wire: async () => {
        await pump();
        const observations = commandWire.filter(({ argv }) => argv[0] === 'index' && argv[1] === 'status' && argv[2] === '--index')
          .map(({ argv, output }) => ({ operation: 'indexes.status', input: { index_id: argv[3] }, argv, output, transport: 'cli' }));
        return [...adminWire, ...observations];
      } };
  } catch (error) {
    await close();
    throw error;
  }
}

export async function received(port, name, action, inputMatches = () => true) {
  const prior = action ? (await port.wire()).filter(row => row.operation === name && inputMatches(row.input)).length : 0;
  if (action) await action();
  const deadline = performance.now() + deadlineMs;
  const browser = port.page ?? port.browser;
  let receipt;
  do {
    receipt = (await port.wire()).filter(row => row.operation === name && inputMatches(row.input))[prior];
    if (receipt) break;
    if (port.waitWire) await port.waitWire(deadline - performance.now());
    else await browser.evaluate('new Promise(resolve => requestAnimationFrame(resolve))');
  } while (performance.now() < deadline);
  if (!receipt) {
    const candidates = (await port.wire()).filter(row => row.operation === name).map(({ input, status, diagnostic }) => ({
      input, status, diagnostic,
    }));
    assert.fail(name + ' did not produce a matching service response: ' + JSON.stringify(candidates));
  }
  return receipt;
}
export async function operation(port, name, action, verify, inputMatches) {
  const receipt = await received(port, name, action, inputMatches);
  assert.equal(receipt.status, 200, name + ' returned HTTP ' + receipt.status);
  assert.equal(receipt.output.ok, true, name + ' returned a refusal');
  assert.equal(receipt.output.operation, name);
  if (verify) await verify(receipt.output.result, receipt.input);
  return receipt;
}

async function navigationCheck(port, kind) {
  const browser = port.browser ?? port.page;
  const target = kind === 'browser' ? 'Overview' : 'Open Workbench';
  const scope = kind === 'browser' ? '#console-navigation button' : '#navigation button';
  const active = await browser.evaluate('!!document.querySelector(' + quote((kind === 'browser' ? '#console-navigation' : '#navigation') + ' [aria-current=page]') + ')');
  assert.equal(active, true, 'the rail marks the current destination');
  await browser.observed(nodeNamed(scope, target));
  const slider = 'document.querySelector(".wk-title-bar button[role=switch]")';
  await browser.observed(slider);
  const original = await browser.evaluate('document.body.dataset.airkAppearance');
  await port.press(slider);
  await browser.observed('document.body.dataset.airkAppearance !== ' + quote(original));
  await port.press(slider);
  await browser.observed('document.body.dataset.airkAppearance === ' + quote(original));
  return { destination: target, appearance: original };
}

async function exercise(port, fixture, host, results) {
  const browser = port.browser ?? port.page;
  const run = async (control, nativeOperation, verify) => {
    const started = performance.now();
    try {
      const evidence = await verify();
      results.push({ control, nativeOperation, status: 'pass', evidence, elapsedMs: Math.round(performance.now() - started) });
    } catch (error) {
      results.push({ control, nativeOperation, status: 'fail', diagnostic: error.message,
        refusedReplies: (await port.wire().catch(() => [])).filter(row => row.status !== 200 && !(row.output && !row.output.error)).slice(-4),
        recentMessages: port.trace?.slice(-40),
        visible: await port.snapshot().catch(() => undefined), elapsedMs: Math.round(performance.now() - started) });
    }
    console.log([host, results.at(-1).status, control, results.at(-1).diagnostic?.slice(0, 2000)].filter(Boolean).join(' '));
  };
  const browserHost = host === 'browser';
  const captureBrowser = async (scene, reveal) => {
    const directory = process.env.AIRK_MANAGEMENT_LIVE_CAPTURE_DIRECTORY;
    if (!browserHost || !directory) return;
    const evidence = await realpath(join(workspace, 'temp', 'management-review'));
    assert.ok(isAbsolute(directory) && inside(evidence, await realpath(directory)));
    const { captureFixturePage } = await import('./capture-fixture.mjs');
    if (reveal) {
      await browser.call('Emulation.setDeviceMetricsOverride', { width: 1280, height: 800, deviceScaleFactor: 1, mobile: false });
      await browser.evaluate('(' + reveal + ')?.scrollIntoView({ block: "nearest" })');
    }
    try { return await captureFixturePage(browser, { origin: fixture.origin, directory, scene }); }
    finally { if (reveal) await browser.evaluate('document.querySelector("main").scrollTop = 0'); }
  };
  const jobs = '[aria-label="Jobs and logs views"] button';
  const service = '[aria-label="Service and recovery views"] button';
  const observeTechnical = async receipt => {
    const candidate = '[...document.querySelectorAll("main details.airk-technical-details")]'
      + '.find(detail => { const pre = detail.querySelector("pre"); return pre?.textContent.includes('
      + quote('"' + receipt.operation + '"') + '); })';
    await browser.observed(candidate);
    assert.equal(await browser.evaluate('(' + candidate + ').open'), false);
    await port.press('(' + candidate + ').querySelector("summary")');
    await browser.observed('(' + candidate + ').open');
    const value = await browser.evaluate('JSON.parse((' + candidate + ').querySelector("pre").textContent)');
    const envelope = value.output ?? value.result?.envelope ?? value.response?.envelope;
    if (envelope) assert.deepEqual(envelope, receipt.output);
    return { closedInitially: true, exactNativeEnvelope: Boolean(envelope) };
  };
  // The folder picker moves its fields down when the places to start from arrive.
  const starts = 'document.querySelector(\'main [role="dialog"] button[title]\')';
  const heading = name => browser.observed('[...document.querySelectorAll("main .page-head :is(h1, h2)")]'
    + '.some(node => node.checkVisibility() && node.textContent === ' + quote(name) + ')');
  await run('Indexes and sources / Refresh and named rows', 'catalog.page', async () => {
    await port.goto(browserHost ? 'index-library' : 'indexes');
    const named = fixture.indexName ?? 'Add your first folder';
    await port.text(named);
    if (!fixture.indexName) {
      const packet = await operation(port, 'catalog.page');
      assert.deepEqual(packet.output.result.page.items, []);
      return packet;
    }
    return operation(port, 'catalog.page', () => port.click('Refresh'), async native => {
      assert.ok(native.page.items.some(item => item.kind === 'index' && item.value.id === fixture.indexId && item.value.name === fixture.nativeName));
      await port.text(named);
    }, input => input.catalog_page?.request?.kind === 'indexes');
  });
  if (fixture.indexName) {
    await run('Indexes / whole source path in a narrow window', 'Local presentation of the native catalog folder', async () => {
      const row = 'document.querySelector(' + quote('table[aria-label="Indexes"] tr:has([data-index-id="' + fixture.indexId + '"])') + ')';
      const folder = '(' + row + ')?.querySelector(".folder-path")';
      await browser.observed(folder);
      await browser.call('Emulation.setDeviceMetricsOverride', { width: 600, height: 800, deviceScaleFactor: 1, mobile: false });
      let measured;
      try {
        measured = await browser.evaluate('(() => { const row = ' + row + '; const state = row.cells[2]; return {'
          + 'width: state.clientWidth, contentWidth: row.clientWidth, wordWrap: getComputedStyle(state).overflowWrap,'
          + 'status: state.innerText.trim()}; })()');
        assert.equal(measured.wordWrap, 'normal');
        assert.ok(measured.width >= 65, 'the status should retain room for a complete word');
        assert.ok(await browser.evaluate(folder + '.checkVisibility()'));
        const shown = await browser.evaluate(folder + '.innerText');
        assert.equal(comparableFolder(shown), comparableFolder(fixture.folder));
      } finally { await browser.call('Emulation.clearDeviceMetricsOverride'); }
      return { exactFolderShown: true, measured };
    });
    await run('Indexes / filter loaded rows and clear', 'Local filter of native catalog rows', async () => {
      await port.fill('Filter', 'ZZ-no-index-with-this-name-zz');
      await port.click('Clear filter');
      await port.text(fixture.indexName);
      const named = await browser.evaluate('[...document.querySelectorAll("main table tbody tr")].some(row => row.cells[0]?.textContent === '
        + quote(fixture.indexName) + ')');
      assert.equal(named, true);
      return { index: fixture.indexName, cleared: true };
    });
    await run('Open an index by its name', 'catalog.detail', () =>
      operation(port, 'catalog.detail', () => port.click(fixture.indexName,
        'main tr:has([data-index-id="' + fixture.indexId + '"]) button'), async native => {
        assert.equal(native.detail.item.value.id, fixture.indexId);
        assert.equal(native.detail.item.value.name, fixture.nativeName);
        await heading(fixture.indexName);
      }, input => input.catalog_detail?.entity?.id === fixture.indexId));
    await run('Index page / Refresh', 'catalog.detail', () =>
      operation(port, 'catalog.detail', () => port.click('Refresh'), async native => {
        assert.equal(native.detail.item.value.name, fixture.nativeName);
        assert.equal(comparableFolder(native.detail.item.value.backing.root), comparableFolder(fixture.folder));
        await heading(fixture.indexName);
      }, input => input.catalog_detail?.entity?.id === fixture.indexId));
    await run('Index Sources / configured primary folder', 'catalog.page', async () => {
      await port.click('Sources');
      return operation(port, 'catalog.page', () => port.click('Refresh'), async native => {
        const original = native.page.items.find(item => item.kind === 'source' && item.value.owner === true);
        assert.ok(original);
        assert.equal(comparableFolder(original.value.canonical_path), comparableFolder(fixture.folder));
        const rows = '[...document.querySelectorAll(\'table[aria-label="Sources"] tbody tr\')]';
        await browser.observed(rows + '.length');
        const shown = await browser.evaluate(rows + '.map(row => [row.cells[0].innerText, row.cells[1].innerText])');
        assert.ok(shown.some(([path, state]) => comparableFolder(path) === comparableFolder(fixture.folder) && state === 'Included'));
      }, input => input.catalog_page?.request?.kind === 'sources' && input.catalog_page?.request?.index_id === fixture.indexId);
    });
    await run('Index settings / Check settings', 'usage.document', async () => {
      await port.click('Settings', '[aria-label="Index views"] button');
      await port.disclose('Details');
      await port.select(['Setting to check'], 'roots', 'Source folders');
      return operation(port, 'usage.document', () => port.click('Check settings'), async (native, input) => {
        assert.deepEqual(input, { usage_document: { project: fixture.binding, read: { settings: { view: 'roots' } } } });
        const facts = 'document.querySelector(' + quote('section[aria-label="Source folders for ' + fixture.indexName + '"] dl') + ')';
        await browser.observed(facts);
        const shown = await browser.evaluate('Object.fromEntries([...(' + facts + ').querySelectorAll("dt")].map(term => '
          + '[term.textContent, term.nextElementSibling.textContent]))');
        assert.equal(shown['Primary folder'], native.document.primary_root);
        assert.equal(shown['Indexed version'], native.document.generation.toLocaleString());
        assert.equal(shown['Folder changes waiting to be indexed'], native.document.pending_index ? 'Yes' : 'No');
      }, input => input.usage_document?.read?.settings?.view === 'roots');
    });
    await run('Index settings / check extraction and semantic rules', 'usage.document', async () => {
      const receipts = [];
      for (const [view, name] of [['extraction_policy', 'File extraction'], ['vector_selection', 'Meaning-based search rules']]) {
        await port.select(['Setting to check'], view, name);
        receipts.push(await operation(port, 'usage.document', () => port.click('Check settings'), async native => {
          if (view === 'extraction_policy') assert.deepEqual(native.document.policy.rules, []);
          else {
            assert.deepEqual(native.document.policy.exclusions, []);
            assert.deepEqual(native.document.policy.inclusions ?? [], []);
          }
          await port.text('No matching rules are configured.');
          assert.equal(await browser.evaluate('!!document.querySelector(\'table[aria-label="Configured matching rules"]\')'), false);
        }, input => input.usage_document?.read?.settings?.view === view));
      }
      await captureBrowser('browser-indexes-no-semantic-rules', '[...document.querySelectorAll("main p")]'
        + '.find(node => node.textContent === "No matching rules are configured.")');
      return receipts;
    });
    await run('Pause and resume the selected index', 'indexes.pause', async () => {
      const replies = [];
      // The page offers only the action that applies, so start from the fixture's own state.
      const changes = [['Pause indexing', true], ['Resume indexing', false]];
      const offered = changes.map(([label]) => nodeNamed('main button', label + '…'));
      await browser.observed(offered.join(' || '));
      if (!await browser.evaluate('!!(' + offered[0] + ')')) changes.reverse();
      for (const [label, paused] of changes) {
        await port.click(label + '…');
        replies.push(await operation(port, 'indexes.pause', () => port.click(label), async (native, input) => {
          assert.deepEqual(input, { pause: { project: fixture.binding, paused } });
          assert.equal(native.project.paused, paused);
          await port.text('Indexing ' + (paused ? 'paused' : 'resumed') + ' for ' + fixture.indexName);
          await browser.observed(nodeNamed('main button', (paused ? 'Resume' : 'Pause') + ' indexing…'));
        }));
      }
      return replies;
    });
    await run('Watch and stop watching the selected index', 'indexes.watch', async () => {
      const replies = [];
      for (const [name, enabled] of [['Start watching', true], ['Stop watching', false]]) {
        await port.click(name + '…');
        replies.push(await operation(port, 'indexes.watch', () => port.click(name), async (native, input) => {
          assert.deepEqual(input, { configure_watch: { project: fixture.binding, enabled } });
          assert.equal(native.observation.enabled, enabled);
          await port.text('Watching for file changes is ' + (enabled ? 'on' : 'off') + ' for ' + fixture.indexName);
          await browser.observed(nodeNamed('main button', (enabled ? 'Stop' : 'Start') + ' watching…'));
        }));
      }
      return replies;
    });
    await run('Update the selected index', 'jobs.enqueue', async () => {
      await port.click('Update the index…');
      return operation(port, 'jobs.enqueue', () => port.click('Update the index'), async (_native, input) => {
        assert.deepEqual(input, { enqueue: { project: fixture.binding, kind: 'index' } });
        const shown = '[...document.querySelectorAll("main .airk-outcome h3")].find(node => node.checkVisibility() && node.textContent.startsWith("Index update "))?.textContent';
        await browser.observed(shown);
        assert.match(await browser.evaluate(shown), /^Index update (queued|running|completed) for /);
        assert.ok((await browser.evaluate(shown)).endsWith(' for ' + fixture.indexName));
      });
    });
    await run('Return to the index list', 'Local navigation', async () => {
      await port.click('← Indexes and sources');
      await browser.observed('document.querySelector(\'table[aria-label="Indexes"]\')?.checkVisibility()');
      await browser.observed('!(' + nodeNamed('main button', '← Indexes and sources') + ')');
    });
  }
  await run('Add folder / refusal, review, completion and original receipt', 'catalog.index_setup_draft, catalog.index_setup_apply, catalog.index_setup_receipt', async () => {
    await port.goto(browserHost ? 'index-library' : 'indexes');
    await port.click('Add a folder');
    const staging = join(dirname(fixture.control), 'management-setup-' + host);
    const missing = join(staging, 'Missing notes');
    const title = browserHost ? 'Browser Management field notes' : 'Editor Management field notes';
    const folder = join(staging, title);
    const data = join(staging, 'index-cache');
    await mkdir(staging);
    await mkdir(folder);
    await mkdir(data);
    const related = join(staging, 'Related notes');
    await mkdir(related);
    await writeFile(join(folder, 'notes.txt'), 'Fictional management test notes.\n', { flag: 'wx' });
    await port.fill('Folder to index', folder);
    await port.disclose('Advanced');
    await port.fill('Index storage folder', data);
    await port.fill('Name', title);
    await run('Add folder / browse primary, storage and additional folders', 'files.browse', async () => {
      const dialog = 'main [role="dialog"][aria-modal="true"]';
      const paths = [];
      for (const [label, path] of [['Folder to index', folder], ['Index storage folder', data], ['Add another source folder', related]]) {
        const show = 'document.querySelector(' + quote(dialog) + ')';
        const open = () => {
          const control = '[...document.querySelectorAll("main form .row")].find(row => row.querySelector("label")?.textContent.trim() === '
            + quote(label) + ')?.querySelector("button")';
          return port.press(control);
        };
        const expected = input => comparableFolder(input.folder_browse?.path) === comparableFolder(path);
        const current = label === 'Add another source folder' ? await (async () => {
          await port.click(label);
          await browser.observed(starts);
          await port.fill('Path', path);
          return operation(port, 'files.browse', () => port.click('Go', dialog + ' button'), undefined, expected);
        })() : await operation(port, 'files.browse', open, undefined, expected);
        assert.equal(comparableFolder(current.output.result.listing.path), comparableFolder(path));
        const selected = '[...(' + show + '?.querySelectorAll("p") ?? [])].find(node => node.textContent.startsWith("Selected:"))?.querySelector("strong")?.title';
        await browser.observed(selected);
        assert.equal(comparableFolder(await browser.evaluate(selected)), comparableFolder(current.output.result.listing.path));
        await port.click('Use this folder', dialog + ' button');
        await browser.observed('!' + show);
        paths.push(current);
      }
      await port.text('Related notes');
      await port.click('Remove ' + related, '[aria-label="Other source folders"] button');
      assert.equal(await browser.evaluate('!!document.querySelector(\'[aria-label="Other source folders"]\')'), false);
      return paths;
    });
    const watch = '[...document.querySelectorAll("main form label")].find(node => node.textContent.trim() === "Watch for file changes and keep the index current")?.querySelector("input")';
    await browser.observed(watch);
    await port.tick(watch);
    await port.fill('Folder to index', missing);
    const refused = await received(port, 'catalog.index_setup_draft', () => port.click('Review setup'));
    assert.equal(refused.output.ok, false);
    assert.equal(refused.output.error.code, 'index_setup_path_missing');
    await port.text('This source folder could not be found.');
    assert.doesNotMatch(await port.snapshot(), /index_setup_path_missing/);

    // The refusal keeps the form as it was filled in, and opens the folder picker over it.
    await port.click('Choose another folder');
    const picker = 'document.querySelector(\'main [role="dialog"][aria-modal="true"]\')';
    await browser.observed(starts);
    await port.fill('Path', folder);
    await port.click('Go', 'main [role="dialog"] button');
    await browser.observed('[...(' + picker + '?.querySelectorAll("p") ?? [])].some(node => node.textContent.startsWith("Selected:") && node.querySelector("strong")?.title.endsWith(' + quote(title) + '))');
    await port.click('Use this folder', 'main [role="dialog"] button');
    await browser.observed('!' + picker);
    const draft = await operation(port, 'catalog.index_setup_draft', () => port.click('Review setup'), async result => {
      assert.equal(result.draft.request.name, title);
      assert.equal(result.draft.request.setup_watch, true);
      assert.equal(await realpath(result.draft.request.registration.root), await realpath(folder));
      await port.text('Review ' + title);
    });
    const applied = await operation(port, 'catalog.index_setup_apply', () => port.click('Add folder'));
    const created = applied.output.result.receipt.index_id;
    assert.equal(applied.output.request?.state, 'completed');
    assert.equal(applied.output.result.receipt.stage, 'ready');
    await port.text('Folder added');
    const outcome = '[...document.querySelectorAll("main .airk-outcome-success")].find(node => node.checkVisibility() && node.querySelector("h3")?.textContent === "Folder added")';
    const disclosure = '(' + outcome + ')?.querySelector("details.airk-technical-details")';
    await browser.observed(disclosure);
    assert.equal(await browser.evaluate(disclosure + '.open'), false);
    await port.press(disclosure + '.querySelector("summary")');
    const publicResult = await browser.evaluate('JSON.parse(' + disclosure + '.querySelector("pre").textContent).apply');
    const expectedReply = { ...applied.output };
    delete expectedReply.review;
    assert.deepEqual(publicResult.input, applied.input.method);
    assert.deepEqual(publicResult.response.envelope, expectedReply);
    assert.equal(Object.hasOwn(publicResult.input, 'review'), false);
    // A confirmed folder offers its index, not a check of the original request.
    const opened = await operation(port, 'catalog.detail', () => port.click('Follow progress'), () => heading(title),
      input => input.catalog_detail?.entity?.id === created);
    assert.equal(opened.output.result.detail.item.value.id, created);
    return { refused, draft: { operation: draft.operation, output: draft.output.result }, applied: {
      operation: applied.operation, status: applied.status, publicResult }, opened: opened.output };
  });
  await run('Jobs and logs / recent events', 'events.page', async () => {
    await port.goto(browserHost ? 'activity' : 'jobs');
    await port.text('Pause or resume an index');
    return operation(port, 'events.page');
  });
  await run('Select a recent job and return from its log filter', 'jobs.get', async () => {
    const row = '[...document.querySelectorAll(\'table[aria-label="Recent jobs"] tbody tr\')].find(row => '
      + 'row.cells[1].textContent === ' + quote(fixture.indexName) + ')';
    await browser.observed(row);
    const selected = await operation(port, 'jobs.get', () => port.press('(' + row + ').querySelector("button")'),
      async native => {
        assert.equal(native.job.project, fixture.binding);
        const facts = 'document.querySelector(".job-card dl")';
        await browser.observed(facts);
        const shown = await browser.evaluate('Object.fromEntries([...(' + facts + ').querySelectorAll("dt")].map(term => '
          + '[term.textContent, term.nextElementSibling.textContent.trim()]))');
        assert.equal(shown.Index, fixture.indexName);
        assert.equal(shown.Attempts, String(native.job.attempts));
      });
    await port.click('View job logs');
    await port.text('Selected job');
    await port.click('Clear job filter');
    await browser.observed('!(' + nodeNamed('main button', 'Clear job filter') + ')');
    return selected;
  });
  await run('Events / Refresh', 'events.page', async () => {
    await port.click('Events', jobs);
    return operation(port, 'events.page', () => port.click('Refresh'), async native => {
      assert.ok(Array.isArray(native.page.events));
      await port.text('Recent events');
    });
  });
  await run('Requests / Refresh', 'requests.list', async () => {
    await port.click('Requests', jobs);
    return operation(port, 'requests.list', () => port.click('Refresh'), async native => {
      assert.ok(Array.isArray(native.pending));
      if (!native.pending.length) await port.text('No requests are waiting.');
    });
  });
  let logsReceipt;
  await run('Logs / Check recent service logs', 'logs.recent', async () => {
    await port.click('Logs', jobs);
    // The folder list comes after the page and moves the button beside it.
    await port.text(fixture.indexName ? fixture.indexName : 'All service logs');
    if (browserHost) await port.select(['Folder'], '', 'All service logs');
    const packet = await operation(port, 'logs.recent', () => port.click('Check recent service logs'), async native => {
      assert.ok(Array.isArray(native.page.records));
      if (native.page.records.some(record => record.kind === 'service_started')) await port.text('Service started');
      else if (!native.page.records.length) await port.text('No recent logs');
      else await port.text('loaded entries shown');
    });
    logsReceipt = packet;
    return { ...packet, technicalDetails: await observeTechnical(packet) };
  });
  if (!browserHost) await run('Export this page as JSON or Markdown', 'Retained native observations and private file delivery', async () => {
    const exact = await port.ownerObservation('logs.recent', output => output?.operation === 'logs.recent');
    assert.deepEqual(exact.output, logsReceipt.output);
    const opener = '#management-export > summary';
    const selection = '[...document.querySelectorAll("#management-export-items input[type=checkbox]")]'
      + '.findLast(node => node.parentElement.textContent.startsWith("Service logs ·"))';
    await port.click('Export this page', opener);
    await browser.observed(selection + ' && document.querySelector(\'#management-export option[value="selected"]\').disabled');
    await port.tick(selection);
    const proofs = [];
    for (const selected of [false, true]) for (const markdown of [false, true]) for (const kind of ['copy', 'save']) {
      const label = (kind === 'copy' ? 'Copy' : 'Save') + (selected ? ' selected' : ' all') + (markdown ? ' as Markdown' : '');
      const menu = 'document.getElementById("management-export")';
      if (!await browser.evaluate(menu + '.open')) await port.click('Export this page', opener);
      await port.choose(menu + '.querySelector(\'select[aria-label="Export scope"]\')', selected ? 'selected' : 'all');
      await port.choose(menu + '.querySelector(\'select[aria-label="Export format"]\')', markdown ? 'markdown' : 'json');
      const prior = port.exports.length;
      await port.click(kind === 'copy' ? 'Copy' : 'Save', '#management-export button');
      const deadline = performance.now() + deadlineMs;
      while (port.exports.length === prior && performance.now() < deadline) {
        await port.wire();
        await browser.evaluate('new Promise(resolve => requestAnimationFrame(resolve))');
      }
      const delivered = port.exports[prior];
      assert.equal(delivered?.kind, kind);
      const text = delivered.path ? await readFile(delivered.path, 'utf8') : delivered.text;
      const json = markdown ? text.match(/^`{3,}json\r?\n([\s\S]*?)^\x60{3,}$/m)?.[1] : text;
      const value = JSON.parse(json);
      assert.equal(value.schema, 'airk.management.export/1');
      assert.deepEqual(value.selection, selected ? [exact.id] : 'complete');
      assert.equal(value.complete, !selected);
      const publicObservation = JSON.parse(JSON.stringify(exact));
      if (selected) assert.deepEqual(value.observations, [publicObservation]);
      else assert.deepEqual(value.observations.find(row => row.id === exact.id), publicObservation);
      await browser.observed('!' + menu + '.open');
      proofs.push({ label, jsonExact: true, byteLength: Buffer.byteLength(text), delivery: delivered.path ? 'private file' : 'test clipboard' });
    }
    return proofs;
  });
  if (fixture.indexName) await run('Usage / Index picker and Show usage', 'usage.document', async () => {
    await port.click('Usage', jobs);
    await port.select(['Index and source folder', 'Index'], fixture.binding, fixture.indexName);
    return operation(port, 'usage.document', () => port.click('Show usage'), async (_native, input) => {
      assert.equal(input.usage_document.project, fixture.binding);
      await port.text(fixture.indexName);
    }, input => Boolean(input.usage_document?.read?.report));
  });
  await run('Service and recovery / Check again', 'service.health', async () => {
    await port.goto('service');
    if (!browserHost) await port.ownerObservation('service.health');
    return operation(port, 'service.health', () => port.click('Check again'), async native => {
      assert.equal(native.observation.instance, fixture.instance);
      await port.text('The service is running.');
    });
  });
  await run('Refresh resources', 'service.resources', () => operation(port, 'service.resources',
    () => port.click('Refresh resources'), () => port.text('Last observed')));
  await run('Start at sign-in / Check status', 'service.login_startup_status', async () => {
    await port.disclose('Start AIRK when I sign in');
    const observation = await operation(port, 'service.login_startup_status', () => port.click('Check status'), async native => {
      assert.equal(typeof native.login.supported, 'boolean');
      if (native.login.supported && native.login.detail === undefined) {
        await port.text('Start at sign-in is ' + (native.login.registered ? 'On' : 'Off') + '.');
      } else await port.text('This service cannot manage startup at sign-in here.');
    });
    await port.disclose('Start AIRK when I sign in');
    return observation;
  });
  await run('Review the service stop and Cancel', 'Local review', async () => {
    const original = (await port.wire()).filter(row => row.operation === 'service.stop').length;
    await port.click(browserHost ? 'Stop the service…' : 'Review stop');
    await port.text(browserHost
      ? 'This page will disconnect. Start the service again in a terminal or use Start AIRK Service in VS Code, then reopen Management.'
      : 'Stopping ends the service connection.');
    await port.click('Cancel');
    assert.equal((await port.wire()).filter(row => row.operation === 'service.stop').length, original);
  });
  let storage;
  await run('Storage / Check storage', 'storage.inventory', async () => {
    await port.click('Storage', service);
    storage = await operation(port, 'storage.inventory', () => port.click('Check storage'), async native => {
      const first = native.inventory.locations.find(location => typeof location.bytes === 'number');
      assert.ok(first);
      await port.text(first.path);
    });
    return storage;
  });
  await run('Storage / reviewed private cache files and removal', 'storage.purge_plan, storage.purge', async () => {
    const cache = storage.output.result.inventory.locations.find(location => location.kind === 'cache').path;
    assert.ok(inside(fixture.scratch, await realpath(cache)), 'cleanup location must belong to this fixture');
    const file = 'management-reviewed-cache.tmp';
    const content = 'Fictional cached item\n';
    await writeFile(join(cache, file), content, { flag: 'wx' });
    const target = 'main section:has(> h2):has(> p) > button';
    const preview = await operation(port, 'storage.purge_plan', () => port.click('Review purge plan', target),
      async native => {
        assert.equal(comparableFolder(native.plan.path), comparableFolder(cache));
        assert.deepEqual(native.plan.files.find(entry => entry.relative === file), {
          relative: file, bytes: Buffer.byteLength(content),
        });
        const row = '[...document.querySelectorAll(\'table[aria-label="Files in this cleanup"] tbody tr\')].find(row => row.cells[0].textContent === ' + quote(file) + ')';
        await browser.observed(row);
        assert.deepEqual(await browser.evaluate('[...(' + row + ').cells].map(cell => cell.textContent)'),
          [file, Buffer.byteLength(content) + ' bytes', 'Remove file']);
      }, input => input.storage_purge_plan?.kind === 'cache');
    const phrase = preview.output.result.plan.path;
    const remove = nodeNamed('main button', 'Remove reviewed files');
    await browser.observed(remove + ' && (' + remove + ').disabled');
    await port.fill('Type ' + phrase + ' to confirm', phrase);
    const receipt = await operation(port, 'storage.purge', () => port.click('Remove reviewed files'),
      async native => {
        assert.ok(native.receipt.files.find(entry => entry.relative === file)?.deleted);
        await assert.rejects(readFile(join(cache, file)), { code: 'ENOENT' });
        const row = '[...document.querySelectorAll(\'table[aria-label="Cleanup results"] tbody tr\')].find(row => row.cells[0].textContent === ' + quote(file) + ')';
        await browser.observed(row + '?.cells[1].textContent === "Removed"');
      });
    return { preview, receipt };
  });
  if (fixture.indexName) await run('Verification / prepare a plan and view planned checks', 'recovery.plan_create, recovery.plan_items', async () => {
    await port.click('Verification', service);
    await port.select(['Folder'], fixture.binding, fixture.indexName);
    await port.click('Review verification plan');
    await port.text('Prepare a verification plan for ' + fixture.indexName);
    const plan = await operation(port, 'recovery.plan_create', () => port.click('Prepare plan'),
      async native => assert.ok(native.plan.id), input => Boolean(input?.prepared));
    const items = await operation(port, 'recovery.plan_items', () => port.click('View planned checks'), async native => {
      assert.equal(native.page.items.length, 1);
      const [item] = native.page.items;
      assert.equal(item.project, fixture.binding);
      const table = 'document.querySelector(\'table[aria-label="Last planned checks read"] tbody\')';
      await browser.observed(table + '?.rows.length === 1');
      const [index, stage, proposed, impact, outcome] = await browser.evaluate('[...(' + table + ').rows[0].cells].map(cell => cell.textContent)');
      assert.equal(index, fixture.indexName);
      const expectedStage = { inspect_queued: 'Inspection queued', inspecting: 'Inspecting', ready: 'Ready for review' };
      assert.equal(stage, expectedStage[item.phase]);
      assert.equal(proposed, item.action === 'verify' ? 'Verify index' : 'Not proposed yet');
      assert.equal(impact, item.availability === 'read_only' ? 'Read-only check' : 'Not reported');
      assert.equal(outcome, 'Not recorded');
      assert.doesNotMatch(await port.snapshot(), new RegExp(fixture.binding));
    });
    return { plan, items };
  });
  await run('Folder defaults / saved folder defaults', 'scope.defaults', async () => {
    await port.goto(browserHost ? 'agents#agents?view=workspaces' : 'workspace');
    await browser.observed('document.querySelector("#workspace-defaults-heading")?.checkVisibility()');
    await port.text(TERMS.folderDefaults);
    if (browserHost) return operation(port, 'scope.defaults');
    return port.ownerObservation('scope.defaults');
  });
  if (!browserHost) await run('This window / apply and clear a folder scope', 'window scope select and release', async () => {
    const before = (await port.ownerObservation('scope.defaults', value => Array.isArray(value.entries))).output;
    const control = '[...document.querySelectorAll(\'main [aria-label="This window"] input[type=checkbox]\')].find(node => !node.disabled && node.value === ' +
      quote(fixture.indexId) + ')';
    await browser.observed(control);
    await port.tick(control);
    await port.click('Review selection');
    await port.click('Apply to this window');
    await port.text('The search selection for this window was updated.');
    assert.deepEqual(port.windowScope.managementSelection()?.index_ids, [fixture.indexId]);
    const afterApply = await operation(port, 'scope.defaults', () => port.click('Check again', '[aria-labelledby="workspace-defaults-heading"] button'));
    assert.deepEqual(afterApply.output.result.entries, before.entries);
    await run('Logs / select a folder and read scoped logs', 'logs.project_recent', async () => {
      await port.goto('jobs');
      await port.click('Logs', jobs);
      await port.select(['Folder'], fixture.binding, [fixture.indexName, basename(fixture.folder)]);
      return operation(port, 'logs.project_recent', () => port.click('Check folder logs'), async (native, input) => {
        assert.equal(input.scoped_logs.request.project, fixture.binding);
        assert.equal(native.page.project, fixture.binding);
        assert.ok(native.page.records.every(row => row.project === fixture.binding));
        await port.text(native.page.records.length ? 'loaded entries shown' : 'No recent logs');
      });
    });
    await run('Record settings / check saved sessions for the selected folder', 'airk agents sessions', async () => {
      await port.goto('records');
      await port.text('Conversation records');
      await port.disclose('Browse saved run activity');
      await port.select(['Recording folder'], fixture.indexId, fixture.indexName);
      await port.click('Check saved sessions');
      const list = await port.ownerObservation('agents.sessions');
      assert.equal(list.output.index_id, fixture.indexId);
      assert.deepEqual(list.output.sessions, []);
      await port.text('No saved sessions in this scan');
      return list;
    });
    await port.goto('workspace');
    await port.page.observed(control + ' && (' + control + ').checked');
    await port.tick(control, false);
    await port.click('Review selection');
    await port.click('Apply to this window');
    const deadline = performance.now() + deadlineMs;
    while (port.windowScope.managementSelection() && performance.now() < deadline) {
      await port.wire();
      await browser.evaluate('new Promise(resolve => requestAnimationFrame(resolve))');
    }
    assert.equal(port.windowScope.managementSelection(), undefined);
    const current = await operation(port, 'scope.defaults', () => port.click('Check again', '[aria-labelledby="workspace-defaults-heading"] button'));
    assert.deepEqual(current.output.result.entries, before.entries);
    return { index: fixture.indexName, savedDefaultsUnchanged: true };
  });
  await run('Saved folder defaults / apply and remove', 'scope.default and scope.defaults', async () => {
    const panel = '[aria-labelledby="workspace-defaults-heading"]';
    // The browser's settings pages share one Refresh beside their title.
    const reread = () => browserHost ? port.click('Refresh', '.page-head button') : port.click('Check again', panel + ' button');
    await port.fill('Folder path', fixture.folder);
    const checkbox = 'document.querySelector(' + quote(panel + ' input[value="' + fixture.indexId + '"]') + ')';
    await browser.observed(checkbox + ' && !' + checkbox + '.disabled');
    await port.tick(checkbox);
    await port.click('Review folder default', panel + ' button');
    const applied = await operation(port, 'scope.default', () => port.click('Apply folder default', panel + ' button'));
    await browser.observed(nodeNamed(panel + ' button', 'Review removal') + ' && !(' + nodeNamed(panel + ' button', 'Review removal') + ').disabled');
    const saved = await operation(port, 'scope.defaults', reread);
    const sameFolder = path => comparableFolder(path) === comparableFolder(fixture.folder);
    assert.ok(saved.output.result.entries.some(entry => sameFolder(entry.folder) && entry.index_ids.includes(fixture.indexId)));
    await port.click('Review removal', panel + ' button');
    const removed = await operation(port, 'scope.default', () => port.click('Apply folder default', panel + ' button'));
    const cleared = await operation(port, 'scope.defaults', reread);
    assert.ok(!cleared.output.result.entries.some(entry => sameFolder(entry.folder)));
    return { applied, saved, removed, cleared };
  });
  const recordValue = (document, kind, key) => document.entries.find(entry => entry.key === 'workbench.records.' + kind + '.' + key)?.value;
  async function observedChoice(field, value, label) {
    if (browserHost) {
      const term = '[...document.querySelectorAll("main dl.summary dt")].find(node => node.textContent === ' + quote(field) + ')';
      await browser.observed('(' + term + ')?.nextElementSibling?.textContent === ' + quote(label));
      return;
    }
    const element = '[...document.querySelectorAll("main label")].find(node => node.getClientRects().length'
      + ' && node.firstChild?.textContent.trim() === ' + quote(field) + ')?.querySelector("select")';
    await browser.observed(element + '?.value === ' + quote(value));
    assert.equal(await browser.evaluate(element + '?.selectedOptions[0]?.textContent'), label);
  }
  let recordDocument;
  await run('Record settings / current policy', browserHost ? 'agents.settings' : 'airk settings show', async () => {
    await port.goto('records');
    await port.text('Conversation records');
    const observation = browserHost ? await operation(port, 'agents.settings', () => port.click('Check again'))
      : await port.ownerObservation('workbench.records.settings');
    recordDocument = browserHost ? observation.output.result.document : observation.output;
    for (const [id, name] of [['activity', 'Run activity'], ['conversation', 'Conversation records']]) {
      await port.select(['Record class'], id, name);
      await port.text(name);
      const capture = recordValue(recordDocument, id, 'capture');
      const retention = recordValue(recordDocument, id, 'retention');
      assert.ok(['outline', 'full_text'].includes(capture));
      await observedChoice('Capture', capture, capture === 'outline' ? 'Outline only' : 'Full text');
      await observedChoice('Retention', retention, retention === 'days_90' ? '90 days' : 'Until removed');
    }
    return observation;
  });
  if (!browserHost) await run('Record settings / change and restore retention', 'airk records settings set', async () => {
    assert.ok(inside(fixture.scratch, await realpath(dirname(recordDocument.path))), 'record setting must belong to the private service');
    const old = recordValue(recordDocument, 'conversation', 'retention');
    const other = old === 'days_90' ? 'until_removed' : 'days_90';
    const results = [];
    for (const value of [other, old]) {
      const name = value === 'days_90' ? '90 days' : 'Until removed';
      await port.select(['Retention'], value, name);
      await port.click('Review changes');
      await port.text('Retention changes from');
      await port.click('Apply changes');
      await port.text('Record settings were saved.');
      const current = await port.ownerObservation('workbench.records.settings',
        document => recordValue(document, 'conversation', 'retention') === value);
      await observedChoice('Retention', value, name);
      results.push(current);
    }
    return results;
  });
  if (!browserHost) await run('Record settings / review and restore local program access', 'airk records settings disclosure', async () => {
    assert.ok(inside(fixture.scratch, await realpath(dirname(recordDocument.path))));
    const original = (await port.ownerObservation('workbench.records.settings.disclosure')).output.full_text;
    assert.equal(typeof original, 'boolean');
    const receipts = [];
    for (const enabled of [!original, original]) {
      await port.click('Review access');
      await port.text(enabled ? 'Allow local programs to read full text' : 'Restrict access to full text');
      await port.click(enabled ? 'Allow full text' : 'Restrict full text');
      const current = await port.ownerObservation('workbench.records.settings.disclosure', value => value.full_text === enabled);
      await port.text(enabled ? 'can request full saved-record text' : 'receive outlines through ordinary record reads');
      receipts.push(current);
    }
    return receipts;
  });
  let scoringStatus;
  function scoringCheck(label) {
    return '[...document.querySelectorAll(\'main [aria-label="Local scoring settings"] label\')].find(node => '
      + 'node.textContent.trim() === ' + quote(label) + ')?.querySelector("input")';
  }
  async function scoringFields(native) {
    for (const [label, enabled] of [['Sort passage search results', native.search_enabled],
      ['Select screen context', native.screen_context_enabled]]) {
      if (browserHost) {
        const setting = "[...document.querySelectorAll('main [aria-label=\"Local scoring settings\"] .airk-scoring-choice span')]"
          + '.find(node => node.textContent === ' + quote(label) + ')';
        await browser.observed('(' + setting + ')?.closest(".airk-scoring-choice").querySelector("strong").textContent === '
          + quote(enabled ? 'On' : 'Off'));
      } else await browser.observed(scoringCheck(label) + '?.checked === ' + quote(enabled));
    }
    await port.text(native.availability === 'verified' ? 'Local scoring is ready'
      : native.availability === null && native.verification === 'verified' ? 'Local scoring is idle' : 'Local scoring is unavailable');
  }
  await run('Local scoring / current settings', browserHost ? 'workbench.scoring_status' : 'airk scoring status', async () => {
    await port.goto('scoring');
    await port.text('Local scoring');
    const observation = browserHost ? await operation(port, 'workbench.scoring_status', () => port.click('Check again'))
      : await port.ownerObservation('workbench.scoring_status');
    scoringStatus = browserHost ? observation.output.result.scoring : observation.output;
    await scoringFields(scoringStatus);
    return observation;
  });
  if (!browserHost) await run('Local scoring / review, change and restore preferences', 'airk scoring on and off', async () => {
    assert.ok(inside(fixture.scratch, await realpath(dirname(recordDocument.path))), 'scoring settings must belong to the private service');
    const observed = [];
    for (const [label, field, row] of [['Sort passage search results', 'search_enabled', 1],
      ['Select screen context', 'screen_context_enabled', 2]]) {
      for (const enabled of [!scoringStatus[field], scoringStatus[field]]) {
        const review = '[aria-label="Local scoring settings"] li:nth-child(' + row + ') button';
        await port.click('Review setting', review);
        await port.text((enabled ? 'Turn on ' : 'Turn off ') + label.toLowerCase());
        await port.click(enabled ? 'Turn on' : 'Turn off');
        await port.text('Local scoring setting saved');
        const native = await port.ownerObservation('workbench.scoring_status', status => status[field] === enabled);
        await scoringFields(native.output);
        observed.push(native);
      }
    }
    return observed;
  });
  await run('Agents / installed client inventory', browserHost ? 'workbench.client_inventory' : 'airk agents list', async () => {
    await port.goto('agents');
    if (browserHost) {
      await port.text('Installed agents');
      return operation(port, 'workbench.client_inventory', () => port.click('Find installed agents'), async native => {
        assert.ok(Array.isArray(native.clients));
        const count = native.clients.length;
        await port.text(count === 0 ? 'No supported agents found.'
          : count === 1 ? '1 installed agent found.' : count + ' installed agents found.');
      });
    }
    await port.text('Agent connections');
    return port.ownerObservation('agents.list');
  });
  let configuredAgent;
  if (!browserHost && fixture.agentHomes) await run('Agents / connect a private project and verify the isolated hook', 'airk agents hooks status, agents connect', async () => {
    const fixtureFolder = await realpath(fixture.folder);
    assert.ok(inside(fixture.scratch, fixtureFolder), 'Agent commands must run in the private fixture folder');
    await port.disclose('Show folder path');
    await port.text(fixture.folder);
    const config = join(fixture.folder, '.vscode', 'mcp.json');
    await assert.rejects(readFile(config), { code: 'ENOENT' });
    const preflightHooks = await fixture.invoke(['agents', 'hooks', 'status', '--client', 'copilot']);
    const hookTarget = preflightHooks.file;
    assert.ok(typeof hookTarget === 'string' && isAbsolute(hookTarget), 'The native hook read must name its target before Connect');
    assert.equal(await realpath(dirname(hookTarget)), fixture.agentHomes.COPILOT_HOME,
      'The native hook read must identify the isolated Copilot home before enabling Connect');
    await port.text('AIRK is available to Copilot in this window.');
    await port.click('Connect', 'li[aria-label="GitHub Copilot"] button');
    await port.text('Add the AIRK entry to the GitHub Copilot configuration.');
    await port.text('AIRK also tries to install user-level activity recording hooks.');
    await port.click('Connect', '[aria-label="Connect GitHub Copilot"] button');
    const connected = await port.ownerObservation('agents.connect');
    const hookFile = connected.output.hooks?.file;
    assert.ok(typeof hookFile === 'string' && isAbsolute(hookFile), 'Native Connect must report its hook destination');
    assert.ok(inside(fixture.agentHomes.COPILOT_HOME, await realpath(hookFile)),
      'The GitHub Copilot hook receipt must identify a file in the isolated Copilot home');
    assert.equal(connected.output.client, 'copilot');
    assert.deepEqual(connected.input.argv, [
      'agents', 'connect', '--client', 'vscode', '--project-folder', fixture.folder, '--output', 'json',
    ]);
    await port.page.observed('document.querySelector(\'li[aria-label="GitHub Copilot"] [aria-label="Connection result"]\')?.innerText.includes("Connection added")');
    await port.text('Recording hooks installed.');
    assert.ok(inside(fixtureFolder, await realpath(config)), 'The native connection must remain in the private fixture folder');
    const entries = JSON.parse(await readFile(config, 'utf8')).servers;
    const endpoint = await port.ownerObservation('agents.endpoint', value => Boolean(value?.result?.endpoint?.url));
    assert.equal(entries.airk.url, endpoint.output.result.endpoint.url);
    assert.equal(new URL(entries.airk.url).hostname, '127.0.0.1');
    configuredAgent = config;
    return { preflightHooks, connected, reviews: port.agentReviews.slice() };
  });
  if (!browserHost && fixture.agentHomes) await run('Agents / check hooks, pause and resume recording for the private folder', 'airk agents hooks status, agents silence', async () => {
    assert.ok(inside(fixture.scratch, await realpath(fixture.control)));
    assert.ok(configuredAgent, 'The fixture must connect GitHub Copilot before checking its recording controls');
    await port.click('Agent settings for GitHub Copilot');
    await port.disclose('Activity recording');
    await port.click('Check recording hooks');
    const hooks = await port.ownerObservation('agents.hooks');
    assert.deepEqual(hooks.input.argv, ['agents', 'hooks', 'status', '--client', 'copilot', '--output', 'json']);
    assert.ok(inside(fixture.agentHomes.COPILOT_HOME, await realpath(hooks.output.file)),
      'Check must read the hook configuration in the isolated Copilot home');
    await port.text('installed for GitHub Copilot.');
    await port.click('Check paused folders');
    const before = await port.ownerObservation('agents.silence', value => Array.isArray(value.silent_folders));
    assert.ok(!before.output.silent_folders.some(path => comparableFolder(path) === comparableFolder(fixture.folder)));
    for (const [verb, paused] of [['Pause', true], ['Resume', false]]) {
      await port.click(verb + ' activity for this folder…');
      await port.click(verb + ' activity for this folder');
      const reply = await port.ownerObservation('agents.silence',
        value => value.silent_folders?.some(path => comparableFolder(path) === comparableFolder(fixture.folder)) === paused);
      if (paused) await port.text(reply.output.silent_folders.find(path => comparableFolder(path) === comparableFolder(fixture.folder)));
      else await port.text('No workspace folders have activity paused.');
    }
    await port.click('Back to Agents');
    await port.text('Agent connections');
    return { hooks, restored: true, folder: fixture.folder, reviews: port.agentReviews.slice() };
  });
  if (configuredAgent) await run('Agents / check existing project connections', 'airk agents repair', async () => {
    await port.click('Review repairs');
    await port.click('Repair connections');
    const repaired = await port.ownerObservation('agents.repair');
    await port.text('Connections checked');
    return repaired;
  });
  if (configuredAgent) await run('Agents / refuse removal when a recovery copy is unavailable', 'airk agents remove', async () => {
    const before = await readFile(configuredAgent, 'utf8');
    await port.click('Review disconnection');
    await port.click('Disconnect agents');
    const refused = await port.ownerObservation('agents.remove', output =>
      output?.result?.actions?.some(row => row.reason === 'recovery_copy_unavailable' && row.changed === null), { acceptFailure: true });
    assert.equal(refused.ok, false);
    assert.equal(await readFile(configuredAgent, 'utf8'), before);
    await port.text('Could not save a recovery copy');
    await port.text('Save a copy of the configuration before editing it manually.');
    await port.text('Remove the AIRK entry manually from this configuration.');
    return { refused, configurationUnchanged: true };
  });
  if (configuredAgent && process.env.AIRK_MANAGEMENT_FIXTURE_GIT) await run('Agents / disconnect the exact reviewed project entry', 'airk agents remove', async () => {
    const root = await realpath(fixture.folder);
    const cliGit = process.env.AIRK_MANAGEMENT_FIXTURE_GIT;
    assert.ok(inside(fixture.scratch, root) && isAbsolute(cliGit));
    const configHome = dirname(configuredAgent);
    const ignore = join(root, '.gitignore');
    const manifest = join(root, 'package.json');
    for (const target of [ignore, manifest, join(root, '.git')]) await assert.rejects(realpath(target), { code: 'ENOENT' });
    await writeFile(ignore, '/.vscode/.airk/agent-edits/\n', { flag: 'wx' });
    await writeFile(manifest, JSON.stringify({ name: 'private-management-fixture', private: true,
      packageManager: 'npm@11.12.1', files: [] }), { flag: 'wx' });
    await readProcess(cliGit, ['init', '--quiet', '--template=', '--initial-branch=fixture', root],
      { cwd: root, windowsHide: true, timeout: deadlineMs });
    await port.click('Review disconnection');
    await port.click('Disconnect agents');
    const removed = await port.ownerObservation('agents.remove', output => output?.result?.actions?.some(row => row.changed),
      { acceptFailure: false });
    await port.text('Connections removed');
    assert.equal(JSON.parse(await readFile(configuredAgent, 'utf8')).servers?.airk, undefined);
    const archive = join(configHome, '.airk', 'agent-edits', 'v1');
    assert.ok(inside(fixture.scratch, await realpath(archive)));
    const retained = (await readdir(archive, { withFileTypes: true })).filter(entry => entry.isDirectory());
    assert.equal(retained.length, 1);
    assert.ok(JSON.parse(await readFile(join(archive, retained[0].name, 'before'), 'utf8')).servers?.airk);
    return { removed, recoveryCopyVerified: true, reviews: port.agentReviews.slice() };
  });

  await run('Appearance and active destination', 'Local appearance', () => navigationCheck(port, host));
  await run(browserHost ? 'Overview' : 'Open Workbench', 'Local navigation', async () => {
    if (browserHost) {
      await port.click('Overview', '#console-navigation button');
      await browser.observed('location.pathname === ' + quote(routes + 'overview'));
    } else {
      await port.click('Open Workbench', '#navigation button');
      await browser.observed('!!document.querySelector("#navigation")');
      assert.ok(port.messages.some(message => message.type === 'open-workbench'));
      assert.ok(port.commands.some(command => command[0] === 'airk.workbench2.open'));
    }
  });
}


async function returnJourney(fixture, receiptPath) {
  assert.equal(process.env.AIRK_MANAGEMENT_VISIBLE_CAPTURE, '1', 'Use only the scheduled private editor slot');
  const editor = process.env.AIRK_MANAGEMENT_RETURN_EDITOR;
  const directory = process.env.AIRK_MANAGEMENT_RETURN_DIRECTORY;
  assert.ok(editor && isAbsolute(editor) && directory && isAbsolute(directory));
  const descriptor = join(dirname(receiptPath), `${basename(receiptPath, '.json')}-fixture.json`);
  const trace = join(directory, 'scope-observations.jsonl');
  // The editor's activation receives only the verified private service and selected scope.
  const input = { cli: fixture.cli, cliSha256: fixture.cliSha256, control: fixture.control,
    version: fixture.version, instance: fixture.instance, folder: fixture.folder,
    project: fixture.project, indexId: fixture.indexId, indexName: fixture.indexName, trace,
    ...(process.env.AIRK_MANAGEMENT_FOLLOW_UP === '1' ? {
      followUp: true, agentHomes: fixture.agentHomes, scratch: fixture.scratch, binding: fixture.binding,
      nativeName: fixture.nativeName, origin: fixture.origin,
    } : {}) };
  await writeFile(descriptor, JSON.stringify(input, null, 2) + '\n', { flag: 'wx' });
  const env = { ...process.env, AIRK_MANAGEMENT_RETURN_DESCRIPTOR: descriptor };
  delete env.NODE_OPTIONS;
  const driver = join(workspace, 'packages/vscode/scripts/management-native-capture.cjs');
  let generated;
  try {
    const { stdout } = await readProcess(process.execPath, [driver, editor, directory],
      { env, cwd: workspace, windowsHide: true, maxBuffer: 2 * 1024 * 1024 });
    const proof = input.followUp ? 'management-editor-followup.json' : 'back-to-workbench.json';
    generated = JSON.parse(await readFile(join(directory, proof), 'utf8'));
    console.log(stdout.trim());
  } finally {
    await writeFile(receiptPath, JSON.stringify({ nativeRevision: process.env.AIRK_MANAGEMENT_LIVE_NATIVE_REVISION,
      control: fixture.control, folder: fixture.folder, result: generated }, null, 2) + '\n', { flag: 'wx' });
  }
}

async function editorSetupProof(port, fixture, controls) {
  const field = '[...document.querySelectorAll("main label")].find(node => node.textContent.trim() === "Folder to index")'
    + '?.querySelector("input")';
  await port.page.observed(field + '?.value === ' + quote(fixture.setupFolder));
  await port.disclose('Advanced');
  await port.fill('Index storage folder', fixture.setupStorage);
  const reviewed = await received(port, 'catalog.index_setup_draft', () => port.click('Review setup'));
  assert.equal(reviewed.status, 200, JSON.stringify(reviewed.output.error));
  assert.equal(reviewed.output.ok, true);
  assert.match(reviewed.output.review, /^[0-9a-f]{32}$/);
  assert.equal(comparableFolder(reviewed.output.result.draft.request.registration.root), comparableFolder(fixture.setupFolder));
  const applied = await operation(port, 'catalog.index_setup_apply', () => port.click('Add folder'));
  await port.text('Folder added');
  assert.equal(applied.output.result.receipt.stage, 'ready');
  assert.deepEqual(port.setupRefreshes, [true]);
  const receipt = await operation(port, 'catalog.index_setup_receipt', () => port.readOriginalSetup(reviewed.output.review));
  await port.page.pump();
  assert.equal(receipt.output.result.receipt.stage, 'ready');
  assert.equal(receipt.output.result.receipt.index_id, applied.output.result.receipt.index_id);
  assert.deepEqual(port.setupRefreshes, [true, true]);
  assert.equal((await port.wire()).filter(row => row.operation === 'catalog.index_setup_apply').length, 1);
  controls.push({ status: 'pass', control: 'Editor prefill, confirmed apply and original receipt refresh setup',
    applied, receipt, refreshes: port.setupRefreshes });
}

export async function run({ entry, project, client, control, folder, catalogRoot }) {
  const evidenceRoot = await realpath(join(workspace, 'temp', 'management-review'));
  const receiptPath = process.env.AIRK_MANAGEMENT_LIVE_RECEIPT;
  const selection = process.env.AIRK_MANAGEMENT_LIVE_HOST ?? 'both';
  assert.ok(receiptPath && ['both', 'browser', 'editor', 'returns'].includes(selection));
  const receiptParent = await realpath(dirname(receiptPath));
  assert.ok(receiptParent === evidenceRoot || inside(evidenceRoot, receiptParent), 'receipt must stay in the Management worktree');
  const scratch = await realpath(process.env.TEMP);
  for (const path of [client, control, folder, catalogRoot]) {
    assert.ok(inside(scratch, await realpath(path)), 'native fixture escaped the private temp root');
  }
  assert.match(project, /^prj_[a-f0-9]{32}$/);
  const hashes = [process.env.AIRK_MANAGEMENT_LIVE_CLI_SHA256, process.env.AIRK_MANAGEMENT_LIVE_SERVICE_SHA256];
  const images = [client, join(dirname(client), 'airksvc.exe')];
  for (const [index, path] of images.entries()) {
    assert.match(hashes[index], /^[0-9a-f]{64}$/i);
    const digest = createHash('sha256').update(await readFile(path)).digest('hex');
    assert.equal(digest, hashes[index].toLowerCase(), 'unexpected image bytes in the running fixture');
  }
  let agentHomes;
  if (process.env.AIRK_MANAGEMENT_FIXTURE_AGENT_HOMES) {
    const supplied = JSON.parse(process.env.AIRK_MANAGEMENT_FIXTURE_AGENT_HOMES);
    agentHomes = {};
    for (const name of ['COPILOT_HOME', 'CODEX_HOME', 'CLAUDE_CONFIG_DIR']) {
      assert.ok(typeof supplied[name] === 'string' && isAbsolute(supplied[name]), 'Missing private agent home for ' + name);
      const path = await realpath(supplied[name]);
      assert.equal(dirname(path), scratch, 'Agent homes must be direct children of the guarded scratch path');
      agentHomes[name] = path;
    }
    assert.equal(new Set(Object.values(agentHomes)).size, 3, 'Private agent homes must be distinct');
  }
  const options = { cwd: folder, env: { ...process.env, ...agentHomes }, windowsHide: true,
    timeout: deadlineMs, maxBuffer: 8 * 1024 * 1024 };
  const invoke = async argv => {
    const { stdout } = await readProcess(client, ['--service-runtime-dir', control, ...argv, '--output', 'json'], options);
    return JSON.parse(stdout);
  };
  const status = await invoke(['service', 'status']);
  const instance = status.service?.health?.instance;
  assert.match(instance, /^[0-9a-f]{32}$/, 'the private service status must identify the live native instance');
  const { stdout: versionLine } = await readProcess(client, ['--version'], options);
  const version = versionLine.trim().match(/(\d+\.\d+\.\d+(?:-[a-zA-Z0-9.-]+)?)$/)?.[1];
  assert.ok(version, 'unexpected CLI version line');
  const catalog = await invoke(['library', 'list', '--all']);
  const items = (catalog.pages ?? [catalog]).flatMap(document => document.page?.items ?? []);
  const source = await realpath(folder);
  const index = items.find(item => item.kind === 'index' && comparableFolder(item.value.backing?.root) === comparableFolder(source));
  if (!index) {
    const keys = Object.keys(catalog);
    const roots = items.map(item => ({ kind: item.kind, root: item.value?.backing?.root }));
    await writeFile(receiptPath, JSON.stringify({ source, keys, roots, catalog }, null, 2) + '\n', { flag: 'wx' });
    assert.fail('The native catalog did not list the fixture folder. See the private preflight receipt.');
  }
  const fixture = { origin: entry.origin, launch: entry.href, cli: client, control, folder, catalogRoot, project, instance, scratch,
    cliSha256: hashes[0], version, agentHomes, invoke, indexId: index.value.id, nativeName: index.value.name,
    indexName: /^[a-f0-9]{64}$/i.test(index.value.name) ? source.split(/[\\/]/).at(-1) : index.value.name,
    binding: index.value.backing.binding };
  if (selection === 'returns') return returnJourney(fixture, receiptPath);
  if (process.env.AIRK_MANAGEMENT_EDITOR_SETUP_ONLY === '1') {
    assert.equal(selection, 'editor');
    const staging = join(dirname(fixture.control), 'SCR-07 setup proof');
    await mkdir(staging);
    fixture.setupFolder = join(staging, 'Private field notes');
    fixture.setupStorage = join(staging, 'Index storage');
    await mkdir(fixture.setupFolder);
    await mkdir(fixture.setupStorage);
    await writeFile(join(fixture.setupFolder, 'notes.txt'), 'Fictional field notes for the folder setup test.\n', { flag: 'wx' });
  }
  const editorMarkup = join(workspace, 'packages/vscode/out/management/webview.js');
  const editorBundle = selection === 'browser' ? undefined : createHash('sha256').update(await readFile(editorMarkup)).digest('hex');
  const result = { nativeRevision: process.env.AIRK_MANAGEMENT_LIVE_NATIVE_REVISION, instance, editorBundle,
    hashes: { cli: hashes[0], service: hashes[1] }, control, folder, runs: [] };
  for (const host of selection === 'both' ? ['browser', 'editor'] : [selection]) {
    const observation = { host, controls: [] };
    result.runs.push(observation);
    let port;
    try {
      port = await (host === 'browser' ? browserPage(fixture) : editorPage(fixture));
      if (port.assets) observation.assets = port.assets;
      if (fixture.setupFolder) await editorSetupProof(port, fixture, observation.controls);
      else if (process.env.AIRK_MANAGEMENT_FOLLOW_UP === '1') {
        const { managementFollowUp } = await import('./management-followup-journeys.mjs');
        await managementFollowUp(port, fixture, host, observation.controls, { operation, received });
      } else await exercise(port, fixture, host, observation.controls);
    } catch (error) {
      observation.failure = error.message;
    } finally {
      try { await port?.close(); }
      catch (error) { observation.teardown = error.message; }
    }
    console.log(host + ': ' + observation.controls.filter(control => control.status === 'pass').length + '/' + observation.controls.length + ' control checks passed');
  }
  // The launch proof and connection credentials never go into the retained file.
  await writeFile(receiptPath, JSON.stringify(result, null, 2) + '\n', { flag: 'wx' });
  assert.ok(result.runs.every(observation => !observation.failure && !observation.teardown && observation.controls.length &&
    observation.controls.every(control => control.status === 'pass')), 'a real Management control failed; see the checked receipt');
}
