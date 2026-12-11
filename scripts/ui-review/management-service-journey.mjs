// SPDX-License-Identifier: Apache-2.0
// Exercise the branch renderer over the private service's existing HTTP and I2 transports.
import assert from 'node:assert/strict';
import { execFile, spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { once } from 'node:events';
import { mkdir, readFile, realpath, writeFile } from 'node:fs/promises';
import Module, { createRequire } from 'node:module';
import { basename, dirname, isAbsolute, join, relative, sep } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { promisify } from 'node:util';
import { browserHarness } from '../../packages/ui/test/browserHarness.mjs';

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
  + '.find(node => node.getClientRects().length && (node.getAttribute("aria-label") ?? node.textContent.trim()) === ' + quote(label) + ')';

function view(browser) {
  const main = 'document.querySelector("main")';
  return {
    async click(label, scope = 'main button') {
      const node = nodeNamed(scope, label);
      await browser.observed(node + ' && !(' + node + ').disabled');
      await browser.evaluate('(' + node + ').click()');
    },
    async text(text) { await browser.observed(main + '?.innerText.includes(' + quote(text) + ')'); },
    async snapshot() { return browser.evaluate(main + '?.innerText'); },
    async select(labels, value, name) {
      const field = '[...document.querySelectorAll("main label")].find(node => node.getClientRects().length && '
        + quote(labels) + '.includes(node.firstChild?.textContent.trim()))?.querySelector("select")';
      const option = '[...(' + field + ').options].find(option => option.value === ' + quote(value) + ')';
      await browser.observed(field + ' && ' + option);
      const shown = await browser.evaluate('(' + option + ').text.trim()');
      assert.ok(shown === name || shown === name + ' (paused)' || shown.startsWith(name + ' · '), 'the picker should show the observed name');
      assert.ok(!shown.includes(value.slice(0, 12)), 'the displayed option exposes the binding');
      await browser.evaluate('{ const select = ' + field + '; select.value = ' + quote(value)
        + '; select.dispatchEvent(new Event("change", { bubbles: true })); }');
    },
    async fill(label, value) {
      const field = '[...document.querySelectorAll("main label")].find(node => node.getClientRects().length && '
        + 'node.firstChild?.textContent.trim() === ' + quote(label) + ')?.querySelector("input")';
      await browser.observed(field);
      await browser.evaluate('{ const field = ' + field + '; field.value = ' + quote(value)
        + '; field.dispatchEvent(new Event("input", { bubbles: true })); }');
    },
    async disclose(label) {
      const node = nodeNamed('main summary', label);
      await browser.observed(node);
      await browser.evaluate('(' + node + ').click()');
    },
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
      if (path.startsWith('/admin/api/v1/call/') && init?.body) {
        void reply.clone().json().then(output => {
          window.managementWire.push({ operation: path.split('/').at(-1), input: JSON.parse(init.body), status: reply.status, output });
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
  const subscription = () => ({ dispose() {} });
  const vscode = {
    workspace: { isTrusted: true, workspaceFolders: [{ uri: { scheme: 'file', fsPath: fixture.folder } }],
      onDidChangeConfiguration: subscription, getConfiguration: () => ({ inspect: () => ({ globalValue: true }), get: () => undefined }) },
    Disposable: { from: (...items) => ({ dispose: () => items.forEach(item => item.dispose()) }) },
    commands: { async executeCommand(...args) { commands.push(args); } },
    window: { async showInformationMessage() {}, async showWarningMessage() {}, async showErrorMessage() {} },
  };
  const original = Module._load;
  let Controller;
  try {
    Module._load = function(name, ...args) { return name === 'vscode' ? vscode : original.call(this, name, ...args); };
    ({ ManagementController: Controller } = require('../../packages/vscode/out/management/panel.js'));
  } finally { Module._load = original; }

  const args = ['--service-runtime-dir', fixture.control];
  const cwd = fixture.folder;
  async function oneShotJson(argv) {
    const { stdout } = await readProcess(fixture.cli, [...args, ...argv, '--output', 'json'],
      { cwd, windowsHide: true, timeout: deadlineMs, maxBuffer: 8 * 1024 * 1024 });
    const output = JSON.parse(stdout);
    commandWire.push({ argv, output });
    return output;
  }
  const session = new AirkctlSession({ clientVersion: fixture.version, launch(image) {
    const child = spawn(image.path, [...args, 'session'], { cwd, stdio: 'pipe', windowsHide: true });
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
  async function close() {
    controller?.dispose();
    session.dispose();
    await Promise.all(children);
    await browser?.close();
  }
  try {
    browser = await browserHarness();
    controller = new Controller({ subscriptions: [] }, { windowScope }, {
      session, oneShotJson, state: { kind: 'ready', health: { instance: fixture.instance } }, onDidChangeState: subscription,
    }, async () => {});
    const webview = { html: '', onDidReceiveMessage(handler) { receive = handler; return subscription(); },
      postMessage(message) {
        if (message.type === 'state') state = message.state;
        if (connected) delivery = delivery.then(() => browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data: ' + quote(message) + '}))'));
        return delivery;
      } };
    controller.attach({ webview, visible: true, onDidChangeViewState: subscription, onDidDispose: subscription });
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
    const page = { ...browser, observed };
    const port = view(page);
    const names = { indexes: 'Indexes and sources', jobs: 'Jobs and logs', service: 'Service and recovery',
      workspace: 'Workspace switching', agents: 'Agents', records: 'Record settings', scoring: 'Local scoring status' };
    async function goto(destination) {
      const label = names[destination];
      await port.click(label, '#navigation button');
      await observed('document.querySelector("#navigation [aria-current=page]")?.getAttribute("aria-label") === ' + quote(label));
    }
    async function ownerObservation(operation) {
      const deadline = performance.now() + deadlineMs;
      do {
        await pump();
        const result = !state?.busy && state?.observations.find(row => row.operation === operation);
        if (result) {
          assert.ok(result.ok, operation + ' was refused');
          return result;
        }
        await browser.evaluate('new Promise(resolve => requestAnimationFrame(resolve))');
      } while (performance.now() < deadline);
      assert.fail('No result from the editor owner for ' + operation);
    }
    return { ...port, goto, page, close, messages, commands, commandWire, ownerObservation, windowScope,
      wire: async () => { await pump(); return adminWire.slice(); } };
  } catch (error) {
    await close();
    throw error;
  }
}

async function received(port, name, action, inputMatches = () => true) {
  const prior = action ? (await port.wire()).filter(row => row.operation === name && inputMatches(row.input)).length : 0;
  if (action) await action();
  const deadline = performance.now() + deadlineMs;
  const browser = port.page ?? port.browser;
  let receipt;
  do {
    receipt = (await port.wire()).filter(row => row.operation === name && inputMatches(row.input))[prior];
    if (receipt) break;
    await browser.evaluate('new Promise(resolve => requestAnimationFrame(resolve))');
  } while (performance.now() < deadline);
  if (!receipt) {
    const candidates = (await port.wire()).filter(row => row.operation === name).map(({ input, status, diagnostic }) => ({
      input, status, diagnostic,
    }));
    assert.fail(name + ' did not produce a matching service response: ' + JSON.stringify(candidates));
  }
  return receipt;
}
async function operation(port, name, action, verify, inputMatches) {
  const receipt = await received(port, name, action, inputMatches);
  assert.equal(receipt.status, 200, name + ' returned HTTP ' + receipt.status);
  assert.equal(receipt.output.ok, true, name + ' returned a refusal');
  assert.equal(receipt.output.operation, name);
  if (verify) await verify(receipt.output.result, receipt.input);
  return receipt;
}

async function navigationCheck(port, kind) {
  const browser = port.browser ?? port.page;
  const target = kind === 'browser' ? 'Overview' : 'Back to Workbench';
  const scope = kind === 'browser' ? '#console-navigation button' : '#navigation button';
  const active = await browser.evaluate('!!document.querySelector(' + quote((kind === 'browser' ? '#console-navigation' : '#navigation') + ' [aria-current=page]') + ')');
  assert.equal(active, true, 'the rail marks the current destination');
  await browser.observed(nodeNamed(scope, target));
  const slider = 'document.querySelector(".wk-title-bar button[role=switch]")';
  await browser.observed(slider);
  const original = await browser.evaluate('document.body.dataset.airkAppearance');
  await browser.evaluate(slider + '.click()');
  await browser.observed('document.body.dataset.airkAppearance !== ' + quote(original));
  await browser.evaluate(slider + '.click()');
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
        visible: await port.snapshot().catch(() => undefined), elapsedMs: Math.round(performance.now() - started) });
    }
    console.log(host + ' ' + results.at(-1).status + ' ' + control);
  };
  const browserHost = host === 'browser';
  const jobs = '[aria-label="Jobs and logs views"] button';
  const service = '[aria-label="Service and recovery views"] button';
  const observeTechnical = async receipt => {
    const candidate = '[...document.querySelectorAll("main details.airk-technical-details")]'
      + '.find(detail => { const pre = detail.querySelector("pre"); return pre?.textContent.includes('
      + quote('"' + receipt.operation + '"') + '); })';
    await browser.observed(candidate);
    assert.equal(await browser.evaluate('(' + candidate + ').open'), false);
    await browser.evaluate('(' + candidate + ').querySelector("summary").click()');
    assert.equal(await browser.evaluate('(' + candidate + ').open'), true);
    const value = await browser.evaluate('JSON.parse((' + candidate + ').querySelector("pre").textContent)');
    const envelope = value.output ?? value.result?.envelope ?? value.response?.envelope;
    if (envelope) assert.deepEqual(envelope, receipt.output);
    return { closedInitially: true, exactNativeEnvelope: Boolean(envelope) };
  };
  await run('Indexes and sources / Reload and named rows', 'catalog.page', async () => {
    await port.goto(browserHost ? 'index-library' : 'indexes');
    const named = fixture.indexName ?? 'Add your first folder';
    await port.text(named);
    if (!fixture.indexName) {
      const packet = await operation(port, 'catalog.page');
      assert.deepEqual(packet.output.result.page.items, []);
      return packet;
    }
    return operation(port, 'catalog.page', () => port.click('Reload'), async native => {
      assert.ok(native.page.items.some(item => item.kind === 'index' && item.value.id === fixture.indexId && item.value.name === fixture.nativeName));
      await port.text(named);
    }, input => input.catalog_page?.request?.kind === 'indexes');
  });
  if (fixture.indexName) {
    await run('Open details / selected index and source', 'catalog.detail', () =>
      operation(port, 'catalog.detail', () => port.click('Open details',
        'main tr:has([data-index-id="' + fixture.indexId + '"]) button'), async native => {
        assert.equal(native.detail.item.value.id, fixture.indexId);
        assert.equal(native.detail.item.value.name, fixture.nativeName);
        await port.text('Selected index · ' + fixture.indexName);
      }, input => input.catalog_detail?.entity?.id === fixture.indexId));
    await run('Index settings / Check settings', 'usage.document', async () => {
      await port.click('Settings');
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
    await run('Pause and resume the selected index', 'indexes.pause', async () => {
      const replies = [];
      for (const [label, paused] of [['Pause indexing', true], ['Resume indexing', false]]) {
        await port.click(label + '…');
        replies.push(await operation(port, 'indexes.pause', () => port.click(label), async (native, input) => {
          assert.deepEqual(input, { pause: { project: fixture.binding, paused } });
          assert.equal(native.project.paused, paused);
          await port.text('Index change accepted');
        }));
      }
      return replies;
    });
    await run('Update the selected index', 'jobs.enqueue', async () => {
      await port.click('Update the index…');
      return operation(port, 'jobs.enqueue', () => port.click('Update the index'), async (_native, input) => {
        assert.deepEqual(input, { enqueue: { project: fixture.binding, kind: 'index' } });
        await port.text('Index change accepted');
      });
    });
    await run('Close index details', 'Local navigation', async () => {
      await port.click('Close index details');
      await browser.observed('!(' + nodeNamed('main button', 'Close index details') + ')');
    });
  }
  await run('Add folder / refusal, review, completion and original receipt', 'catalog.index_setup_draft, catalog.index_setup_apply, catalog.index_setup_receipt', async () => {
    await port.goto(browserHost ? 'index-library' : 'indexes');
    await port.click('Add a folder', '[aria-label="Index library views"] button');
    const staging = join(dirname(fixture.control), 'management-setup-' + host);
    const missing = join(staging, 'Missing notes');
    const folder = join(staging, 'Management field notes');
    const data = join(staging, 'index-cache');
    await mkdir(staging);
    await mkdir(folder);
    await writeFile(join(folder, 'notes.txt'), 'Fictional management test notes.\n', { flag: 'wx' });
    await port.fill('Folder to index', missing);
    await port.fill('Index storage folder', data);
    const refused = await received(port, 'catalog.index_setup_draft', () => port.click('Review setup'));
    assert.equal(refused.output.ok, false);
    assert.equal(refused.output.error.code, 'index_setup_path_missing');
    await port.text('This source folder could not be found.');
    assert.doesNotMatch(await port.snapshot(), /index_setup_path_missing/);

    await port.fill('Folder to index', folder);
    const draft = await operation(port, 'catalog.index_setup_draft', () => port.click('Review setup'), async result => {
      assert.equal(result.draft.request.name, 'Management field notes');
      assert.equal(await realpath(result.draft.request.registration.root), await realpath(folder));
      await port.text('Review Management field notes');
    });
    const applied = await operation(port, 'catalog.index_setup_apply', () => port.click('Add folder'));
    const state = applied.output.request?.state;
    if (state === 'completed') await port.text('Folder added');
    else {
      assert.equal(state, 'accepted');
      await port.text('Indexing request accepted');
    }
    const disclosure = 'document.querySelector(".apply > .airk-outcome details.airk-technical-details")';
    await browser.observed(disclosure);
    assert.equal(await browser.evaluate(disclosure + '.open'), false);
    await browser.evaluate(disclosure + '.querySelector("summary").click()');
    const publicResult = await browser.evaluate('JSON.parse(' + disclosure + '.querySelector("pre").textContent)');
    const expectedReply = { ...applied.output };
    delete expectedReply.review;
    assert.deepEqual(publicResult.input, applied.input.method);
    assert.deepEqual(publicResult.response.envelope, expectedReply);
    assert.equal(Object.hasOwn(publicResult.input, 'review'), false);
    const after = await operation(port, 'catalog.index_setup_receipt', () => port.click('Check original request'));
    assert.equal(after.output.result.receipt.index_id, applied.output.result.receipt.index_id);
    return { refused, draft: { operation: draft.operation, output: draft.output.result }, applied: {
      operation: applied.operation, status: applied.status, publicResult }, receipt: after.output };
  });
  await run('Jobs and logs / recent events', 'events.page', async () => {
    await port.goto(browserHost ? 'activity' : 'jobs');
    await port.text('Pause or resume an index');
    return operation(port, 'events.page');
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
  await run('Logs / Check recent service logs', 'logs.recent', async () => {
    await port.click('Logs', jobs);
    const packet = await operation(port, 'logs.recent', () => port.click('Check recent service logs'), async native => {
      assert.ok(Array.isArray(native.page.records));
      if (native.page.records.some(record => record.kind === 'service_started')) await port.text('Service started');
      else if (!native.page.records.length) await port.text('No recent logs');
      else await port.text('loaded entries shown');
    });
    return { ...packet, technicalDetails: await observeTechnical(packet) };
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
    await port.text('The service is running.');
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
  await run('Review stop and Cancel', 'Local review', async () => {
    const original = (await port.wire()).filter(row => row.operation === 'service.stop').length;
    await port.click('Review stop');
    await port.text('Stopping ends the service connection.');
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
      const table = 'document.querySelector(\'table[aria-label="Verification plan checks"] tbody\')';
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
  await run('Workspace switching / saved folder defaults', 'scope.defaults', async () => {
    await port.goto(browserHost ? 'agents#agents?view=workspaces' : 'workspace');
    await port.text('Saved folder defaults');
    if (browserHost) return operation(port, 'scope.defaults');
    return port.ownerObservation('scope.defaults');
  });
  if (!browserHost) await run('This window / apply and clear a folder scope', 'window scope select and release', async () => {
    const before = (await port.ownerObservation('scope.defaults')).output;
    const control = '[...document.querySelectorAll(\'main [aria-label="This window"] input[type=checkbox]\')].find(node => !node.disabled && node.value === ' +
      quote(fixture.indexId) + ')';
    await browser.observed(control);
    if (await browser.evaluate('!(' + control + ').checked')) await browser.evaluate('(' + control + ').click()');
    await port.click('Review selection');
    await port.click('Apply to this window');
    await port.text('The search selection for this window was updated.');
    assert.deepEqual(port.windowScope.managementSelection()?.index_ids, [fixture.indexId]);
    const afterApply = await operation(port, 'scope.defaults', () => port.click('Check again', '[aria-labelledby="workspace-defaults-heading"] button'));
    assert.deepEqual(afterApply.output.result.entries, before.entries);
    await port.page.observed(control + ' && (' + control + ').checked');
    await browser.evaluate('(' + control + ').click()');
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
    await port.fill('Folder path', fixture.folder);
    const checkbox = 'document.querySelector(' + quote(panel + ' input[value="' + fixture.indexId + '"]') + ')';
    await browser.observed(checkbox + ' && !' + checkbox + '.disabled');
    if (await browser.evaluate('!' + checkbox + '.checked')) await browser.evaluate(checkbox + '.click()');
    await port.click('Review folder default', panel + ' button');
    const applied = await operation(port, 'scope.default', () => port.click('Apply folder default', panel + ' button'));
    await browser.observed(nodeNamed(panel + ' button', 'Review removal') + ' && !(' + nodeNamed(panel + ' button', 'Review removal') + ').disabled');
    const saved = await operation(port, 'scope.defaults', () => port.click('Check again', panel + ' button'));
    const sameFolder = path => comparableFolder(path) === comparableFolder(fixture.folder);
    assert.ok(saved.output.result.entries.some(entry => sameFolder(entry.folder) && entry.index_ids.includes(fixture.indexId)));
    await port.click('Review removal', panel + ' button');
    const removed = await operation(port, 'scope.default', () => port.click('Apply folder default', panel + ' button'));
    const cleared = await operation(port, 'scope.defaults', () => port.click('Check again', panel + ' button'));
    assert.ok(!cleared.output.result.entries.some(entry => sameFolder(entry.folder)));
    return { applied, saved, removed, cleared };
  });
  await run('Record settings / current policy', browserHost ? 'agents.settings' : 'airk settings show', async () => {
    await port.goto('records');
    await port.text('Conversation records');
    if (browserHost) return operation(port, 'agents.settings', () => port.click('Check again'));
    return port.ownerObservation('workbench.records.settings');
  });
  await run('Local scoring / current settings', browserHost ? 'workbench.scoring_status' : 'airk scoring status', async () => {
    await port.goto('scoring');
    await port.text('Local scoring');
    if (browserHost) return operation(port, 'workbench.scoring_status', () => port.click('Check again'));
    return port.ownerObservation('workbench.scoring_status');
  });
  await run('Agents / installed client inventory', browserHost ? 'workbench.client_inventory' : 'airk agents list', async () => {
    await port.goto('agents');
    await port.text('Agent connections');
    if (browserHost) return operation(port, 'workbench.client_inventory', () => port.click('Check installed agents'),
      async native => { assert.ok(Array.isArray(native.clients)); });
    return port.ownerObservation('agents.list');
  });
  await run('Appearance and active destination', 'Local appearance', () => navigationCheck(port, host));
  await run(browserHost ? 'Overview' : 'Back to Workbench', 'Local navigation', async () => {
    if (browserHost) {
      await port.click('Overview', '#console-navigation button');
      await browser.observed('location.pathname === ' + quote(routes + 'overview'));
    } else {
      await port.click('Back to Workbench', '#navigation button');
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
    project: fixture.project, indexId: fixture.indexId, indexName: fixture.indexName, trace };
  await writeFile(descriptor, JSON.stringify(input, null, 2) + '\n', { flag: 'wx' });
  const env = { ...process.env, AIRK_MANAGEMENT_RETURN_DESCRIPTOR: descriptor };
  delete env.NODE_OPTIONS;
  const driver = join(workspace, 'packages/vscode/scripts/management-native-capture.cjs');
  let generated;
  try {
    const { stdout } = await readProcess(process.execPath, [driver, editor, directory],
      { env, cwd: workspace, windowsHide: true, maxBuffer: 2 * 1024 * 1024 });
    generated = JSON.parse(await readFile(join(directory, 'back-to-workbench.json'), 'utf8'));
    console.log(stdout.trim());
  } finally {
    await writeFile(receiptPath, JSON.stringify({ nativeRevision: process.env.AIRK_MANAGEMENT_LIVE_NATIVE_REVISION,
      control: fixture.control, folder: fixture.folder, result: generated }, null, 2) + '\n', { flag: 'wx' });
  }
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
  const options = { cwd: folder, windowsHide: true, timeout: deadlineMs, maxBuffer: 8 * 1024 * 1024 };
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
    cliSha256: hashes[0], version, indexId: index.value.id, nativeName: index.value.name,
    indexName: /^[a-f0-9]{64}$/i.test(index.value.name) ? source.split(/[\\/]/).at(-1) : index.value.name,
    binding: index.value.backing.binding };
  if (selection === 'returns') return returnJourney(fixture, receiptPath);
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
      await exercise(port, fixture, host, observation.controls);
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
