// SPDX-License-Identifier: Apache-2.0
// The disposable CLI fixture supplies the native owner. The renderer uses the
// same page components as the browser, attached to the real editor message port.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { readFile } from 'node:fs/promises';
import Module, { createRequire } from 'node:module';
import { once } from 'node:events';
import { editorExports } from './catalog-export-check.mjs';
import { browserHarness } from '../../ui/test/browserHarness.mjs';
import { person } from '../../admin/test/person.mjs';

const require = createRequire(import.meta.url);
const subscription = () => ({ dispose() {} });
const clipboard = [];
const vscode = {
  workspace: { isTrusted: true, workspaceFolders: [], getConfiguration: () => ({ inspect: () => ({ globalValue: true }), get: () => undefined }),
    onDidChangeConfiguration: subscription },
  Disposable: { from: (...items) => ({ dispose: () => items.forEach(item => item.dispose()) }) },
  env: { clipboard: { async writeText(value) { clipboard.push(value); } } },
  window: { showInformationMessage() {}, showErrorMessage(message) { assert.fail(message); } },
};

export async function editorJourney(fixture, inputs, hostOnly = false, pages) {
  const { AirkctlSession } = require('../out/airkctl/session.js');
  const { spawnBounded, airkctlEnvironment, exitClass } = require('../out/airkctl/runner.js');
  const original = Module._load;
  let Controller;
  try {
    Module._load = function(name, ...args) { return name === 'vscode' ? vscode : original.call(this, name, ...args); };
    ({ ManagementController: Controller } = require('../out/management/panel.js'));
  } finally { Module._load = original; }

  let exited;
  const session = new AirkctlSession({ clientVersion: fixture.version, launch(image) {
    const child = spawn(image.path, ['--service-runtime-dir', fixture.control, 'session'], { stdio: 'pipe', windowsHide: true });
    exited = once(child, 'exit');
    return child;
  } });
  const digest = async () => createHash('sha256').update(await readFile(fixture.cli)).digest('hex');
  const imageHash = await digest();
  session.bind({ path: fixture.cli, version: fixture.version, sha256: imageHash });
  const projections = [], seen = [], lost = [];
  const oneShot = async (args, options) => {
    assert.equal(await digest(), imageHash);
    assert.deepEqual(args, ['result', 'export', 'retained', '--output', 'json']);
    const result = await spawnBounded(fixture.cli, args, { env: airkctlEnvironment(), input: options.input,
      timeoutMs: 60_000, maxStdout: 16 * 1024 * 1024, maxStderr: 64 * 1024 });
    assert.equal(result.exitCode, 0, result.stderr.toString());
    assert.ok(!result.overflow && !result.timedOut);
    projections.push({ capture: JSON.parse(options.input), bytes: result.stdout });
    return { class: exitClass(result.exitCode), stdout: result.stdout.toString('utf8') };
  };
  // The page reads each index's status through the command, against the same private service.
  const oneShotJson = async args => {
    assert.deepEqual(args.slice(0, 3), ['index', 'status', '--index']);
    const result = await spawnBounded(fixture.cli, ['--service-runtime-dir', fixture.control, ...args, '--output', 'json'], { env: airkctlEnvironment(),
      timeoutMs: 60_000, maxStdout: 16 * 1024 * 1024, maxStderr: 64 * 1024 });
    assert.equal(result.exitCode, 0, result.stderr.toString());
    return JSON.parse(result.stdout.toString('utf8'));
  };
  const call = session.adminCall.bind(session);
  session.adminCall = async (identity, operation, input, options) => {
    const reply = await call(identity, operation, input, options)
      .catch(error => { lost.push({ operation, input, error: String(error?.stack ?? error) }); throw error; });
    seen.push({ operation, input, output: JSON.parse(reply.body), status: reply.httpStatus });
    return reply;
  };

  let controller, browser, receive, state, browserReady = false, waiter, serial = 0;
  let delivery = Promise.resolve();
  function waitForReply(request) {
    const requestId = 'management-ui-' + ++serial;
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => reject(Error('Editor reply deadline for ' + (request.operation ?? request.type))), 25_000);
      waiter = message => {
        if (message.type === 'management.admin-result' && message.requestId === requestId) {
          waiter = undefined;
          clearTimeout(timer);
          resolve(message.result);
        }
      };
      receive({ v: 1, epoch: 1, ...request, requestId });
    });
  }
  const admin = async (operation, input) => {
    const result = await waitForReply({ type: 'admin.call', operation, payload: { body: input } });
    assert.ok(result?.reply, 'Editor did not answer ' + operation + ': ' + JSON.stringify(result));
    assert.equal(result.reply.httpStatus, 200);
    const output = JSON.parse(result.reply.body);
    assert.deepEqual(seen.at(-1), { operation, input, status: 200, output });
    return output;
  };
  try {
    controller = new Controller({ subscriptions: [] }, { windowScope: { onDidChange: subscription } },
      { session, state: { kind: 'ready', health: { instance: fixture.instance } }, onDidChangeState: subscription, oneShot, oneShotJson }, async () => {});
    const webview = { html: '', onDidReceiveMessage(handler) { receive = handler; return subscription(); }, postMessage(message) {
      if (message.type === 'state') state = message.state;
      waiter?.(message);
      if (browserReady) delivery = delivery.then(() => browser.evaluate(
        'window.dispatchEvent(new MessageEvent("message", { data: ' + JSON.stringify(message) + ' }))'));
      return delivery;
    } };
    controller.attach({ webview, visible: true, onDidChangeViewState: subscription, onDidDispose: subscription });
    if (hostOnly) {
      receive({ type: 'screen', screen: 'indexes' });
      assert.equal(state.screen, 'indexes');
      const connection = await waitForReply({ type: 'admin.session' });
      assert.equal(connection.serviceInstance, fixture.instance);
      await admin('service.health', 'health');
      const indexes = await admin('indexes.list', { projects: { after: null, revision: null, limit: 32 } });
      const bindings = indexes.result.page.projects.map(project => project.registration.binding);
      assert.equal(bindings.length, fixture.members);
      assert.ok(bindings.includes(fixture.binding));
      await admin('catalog.page', { catalog_page: { request: { kind: 'indexes', index_id: null, project_id: null,
        after: null, expected_catalog_revision: null, limit: 32, max_bytes: 49152 } } });
      await admin('service.workers', { workers: { projects: bindings } });
      for (const project of bindings) await admin('indexes.progress', { progress: { project } });
      for (const [view, http] of inputs) {
        const result = await admin('usage.document', http.input);
        if (view !== 'quota_status') assert.deepEqual(result, http.output);
      }
      await admin('indexes.inspect', { inspection: { project: fixture.binding } });
      await admin('models.catalog', { model_catalog: {} });
      for (const paused of [true, false]) {
        const result = await admin('indexes.pause', { pause: { project: fixture.binding, paused } });
        assert.equal(result.result.project.paused, paused);
      }
      const watched = onceState(state => state.observations.at(-1)?.operation === 'indexes.watch_state');
      receive({ type: 'catalog-watch-status', project: fixture.binding });
      function onceState(condition) {
        return new Promise((resolve, reject) => {
          const timer = setTimeout(() => reject(Error('Index watch read deadline')), 25_000);
          waiter = message => {
            if (message.type === 'state' && condition(message.state)) {
              waiter = undefined; clearTimeout(timer); resolve(message.state.observations.at(-1));
            }
          };
        });
      }
      const watch = await watched;
      assert.equal(watch.ok, true, JSON.stringify(watch.output));
      assert.deepEqual(watch.input, { watch: { project: fixture.binding } });
      return;
    }

    browser = await browserHarness();
    await browser.evaluate(`window.outbox = []; window.copied = [];
      window.acquireVsCodeApi = () => ({ postMessage: message => outbox.push(message) });
      Object.defineProperty(navigator, 'clipboard', { value: { writeText: async text => copied.push(text) } });`);
    const { frameTree } = await browser.call('Page.getFrameTree');
    await browser.call('Page.setDocumentContent', { frameId: frameTree.frame.id, html: webview.html });
    browserReady = true;
    await webview.postMessage({ type: 'state', state: { ...state, serviceInstance: fixture.instance } });

    // The page's messages reach the editor, and its answers reach the page, at each look.
    const user = person(browser, { async between() {
      for (const message of await browser.evaluate('outbox.splice(0)')) receive(message);
      await delivery;
    } });
    const { press, choose, open } = user;
    const observed = condition => user.see(condition).catch(error => { throw Error(error.message
      + '\nReads without an answer: ' + JSON.stringify(lost) + '\nRefused reads: ' + JSON.stringify(seen.filter(row => row.status !== 200)), { cause: error }); });
    const button = (label, scope = 'main') => '[...document.querySelectorAll(' + JSON.stringify(scope + ' button')
      + ')].find(node => node.getClientRects().length && !node.disabled && node.textContent.trim() === ' + JSON.stringify(label) + ')';
    await observed(button('Help', 'nav'));
    if (pages) {
      await editorExports({ browser, user, observed, state: () => state, waitForReply, clipboard, seen, projections, pages: pages.pages,
        expected: pages.expected, revision: fixture.exportRevision });
      return;
    }

    await press('document.querySelector(\'#navigation button[aria-label="Indexes and sources"]\')');
    await observed('document.querySelector(\'table[aria-label="Indexes"] tbody tr\')');
    const index = seen.filter(row => row.operation === 'catalog.page').flatMap(row => row.output.result.page.items)
      .find(entry => entry.kind === 'index' && entry.value.id === fixture.index);
    assert.equal(index.value.backing.binding, fixture.binding);
    const pick = '[...document.querySelectorAll("main table[aria-label=\\"Indexes\\"] tbody tr")].find(row => row.cells[0]?.innerText.trim() === '
      + JSON.stringify(index.value.name) + ')?.querySelector("button")';
    // The list shows this index as the browser does.
    await observed('[...document.querySelectorAll("main table[aria-label=\\"Indexes\\"] tbody tr")].find(row => row.cells[0]?.innerText.trim() === '
      + JSON.stringify(index.value.name) + ')?.cells[2].innerText.trim() === "Ready"');
    await press(pick);
    await press(button('Settings', '[aria-label="Index views"]'));
    // One saved setting at a time is read under Details on this tab.
    const setting = '[...document.querySelectorAll("main select")].find(field => field.querySelector("option[value=extraction_policy]")).closest("details")';
    await open(setting);
    const publicResult = view => '[...(' + setting + ').querySelectorAll("details.airk-technical-details pre")]'
      + '.map(node => JSON.parse(node.textContent)).find(result => result.input?.usage_document?.read?.settings?.view === ' + JSON.stringify(view) + ')';
    for (const [view, http] of inputs) {
      await observed(button('Check settings'));
      await choose('(' + setting + ').querySelector("select")', view);
      await press(button('Check settings'));
      await observed(publicResult(view));
      const shown = await browser.evaluate(publicResult(view));
      const wire = seen.findLast(row => row.input?.usage_document?.read?.settings?.view === view);
      assert.deepEqual(shown.input, http.input);
      assert.deepEqual(shown.input, wire.input);
      assert.equal(wire.status, 200);
      assert.deepEqual(shown.result.envelope, wire.output);
      if (view !== 'quota_status') assert.deepEqual(shown.result.envelope, http.output);
    }
    assert.equal(session.hello.serviceInstance, fixture.instance);
    assert.equal(await browser.evaluate('document.querySelector("main").innerText.includes(' + JSON.stringify(fixture.binding) + ')'), false);
  } finally {
    browserReady = false;
    await delivery;
    controller?.dispose(); session.dispose();
    if (exited) await exited;
    if (browser) {
      await browser.close();
      assert.equal(browser.observation.profile_removed, true);
      if (process.platform === 'win32') assert.equal(browser.observation.job_drained, true);
    }
  }
}
