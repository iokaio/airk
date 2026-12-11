// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { once } from 'node:events';
import { createServer } from 'node:http';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { build } from 'esbuild';
import { browserAvailable, browserHarness } from '../../ui/test/browserHarness.mjs';
import { captureFixturePage } from '../../../scripts/ui-review/capture-fixture.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));
const bookmark = '/admin/spaces/service/manage/service';
const instance = '21'.repeat(16);
const preparation = '32'.repeat(16);

test('browser Service and recovery keeps the original Stop or Restart with its full navigation', {
  skip: browserAvailable ? false : 'Chromium is unavailable.',
}, async t => {
  const bundle = await build({ absWorkingDir: root, entryPoints: ['src/main.tsx', 'src/browser.css'],
    bundle: true, write: false, outdir: 'fixture', format: 'esm', platform: 'browser', jsx: 'automatic', jsxImportSource: 'preact' });
  const assets = new Map(bundle.outputFiles.map(file => [file.path.split(/[\\/]/).at(-1), file.contents]));
  const calls = [];
  let scenario = 'accepted';
  let observedUnavailable = false;
  const prefix = '/admin/api/v1/call/';
  const server = createServer(async (request, response) => {
    const path = request.url;
    if (path === bookmark) {
      response.writeHead(200, { 'Content-Type': 'text/html' }).end('<!doctype html><link rel="stylesheet" href="/browser.css"><div id="app"></div><script type="module" src="/main.js"></script>');
      return;
    }
    if (assets.has(path.slice(1))) {
      response.writeHead(200, { 'Content-Type': path.endsWith('.css') ? 'text/css' : 'text/javascript' }).end(assets.get(path.slice(1)));
      return;
    }
    if (!path.startsWith(prefix)) { response.writeHead(404).end(); return; }
    const operation = path.slice(prefix.length);
    const chunks = [];
    for await (const chunk of request) chunks.push(chunk);
    const body = JSON.parse(Buffer.concat(chunks).toString());
    const ok = (result, data) => response.writeHead(200, { 'Content-Type': 'application/json' })
      .end(JSON.stringify({ schema: 'airk-admin/1', ok: true, operation, result, ...data }));
    if (operation === 'service.health') {
      if (observedUnavailable) { response.writeHead(503).end(); return; }
      ok({ status: 'health', observation: { instance } });
      return;
    }
    if (operation === 'service.resources') { ok({ status: 'resources', observation: { running_jobs: 1 } }); return; }
    if (operation !== 'service.stop' && operation !== 'service.restart') { ok({}); return; }
    calls.push({ operation, body });
    if (body.acknowledged) { ok({ acknowledged: preparation }); return; }
    if (!body.prepared && !body.recover) { ok({ preparation, receipt_operation: null }); return; }
    if (scenario === 'unknown' && !body.recover) {
      response.writeHead(503, { 'Content-Type': 'application/json' }).end(JSON.stringify({ schema: 'airk-admin/1', ok: false,
        error: { class: 'unavailable', code: 'service_request_outcome_unknown', retryable: false } }));
      return;
    }
    if (scenario === 'refused') {
      response.writeHead(409, { 'Content-Type': 'application/json' }).end(JSON.stringify({ schema: 'airk-admin/1', ok: false,
        error: { class: 'refused', code: 'service_instance_changed', retryable: false } }));
      return;
    }
    if (scenario === 'unavailable') observedUnavailable = true;
    ok({ status: 'lifecycle_accepted', service_instance: instance }, { request: { state: 'accepted', nonce: preparation } });
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  t.after(() => new Promise(resolve => server.close(resolve)));
  const browser = await browserHarness();
  t.after(async () => {
    try { await browser.close(); }
    finally { t.diagnostic(JSON.stringify({ browser_ownership: browser.observation })); }
  });
  const origin = 'http://127.0.0.1:' + server.address().port;
  const directory = process.env.AIRK_MANAGEMENT_BROWSER_CAPTURES;
  const button = (label, selector = 'main button') => '[...document.querySelectorAll(' + JSON.stringify(selector)
    + ')].find(button => !button.closest("[hidden]") && button.textContent.trim() === ' + JSON.stringify(label) + ')';
  async function click(label, selector) {
    const target = button(label, selector);
    await browser.observed(target + ' && !' + target + '.disabled');
    await browser.evaluate(target + '.click()');
  }
  function contains(label) { return browser.observed('document.querySelector("main")?.innerText.includes(' + JSON.stringify(label) + ')'); }
  async function capture(scene) {
    assert.equal(await browser.evaluate('document.querySelectorAll(".wk-title-bar [role=switch]").length'), 1);
    assert.equal(await browser.evaluate('!!document.querySelector("nav[aria-label]")'), true);
    if (directory) t.diagnostic(JSON.stringify({ screenshots: await captureFixturePage(browser, { origin, directory, scene }) }));
  }

  for (const [action, state, notice] of [
    ['stop', 'accepted', 'Stop accepted.'],
    ['restart', 'accepted', 'Stop for restart accepted.'],
    ['stop', 'unknown', 'Check original request'],
    ['restart', 'refused', 'Stop for restart refused.'],
    ['stop', 'unavailable', 'Service unavailable at this address.'],
  ]) {
    scenario = state;
    observedUnavailable = false;
    const previous = calls.length;
    await browser.call('Page.navigate', { url: origin + bookmark });
    await contains('The service is running');
    await click('Review ' + action);
    const phrase = action + ' service';
    const field = 'document.querySelector("form.confirm input")';
    await browser.observed(field + ' !== null');
    assert.equal(calls.length, previous, 'review never submits');
    if (state === 'accepted') await capture('browser-service-' + action + '-review');
    await browser.evaluate('(() => { const field = ' + field + '; field.value = ' + JSON.stringify(phrase)
      + '; field.dispatchEvent(new Event("input", { bubbles: true })); })()');
    await click(action === 'stop' ? 'Stop AIRK Service' : 'Stop for restart', 'main form.confirm button');
    await contains(notice);
    assert.deepEqual(calls[previous + 1], { operation: 'service.' + action, body: { prepared: preparation } });
    assert.equal(await browser.evaluate(button('Review restart') + '.disabled'), state !== 'refused');
    await capture('browser-service-' + action + '-' + state);
    if (state === 'unknown') {
      await click('Check original request');
      await contains('Stop accepted.');
      assert.deepEqual(calls[previous + 2], { operation: 'service.stop', body: { recover: preparation } });
      await capture('browser-service-stop-recovered');
    }
  }
});
