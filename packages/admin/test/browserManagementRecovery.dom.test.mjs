// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { once } from 'node:events';
import { createServer } from 'node:http';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { build } from 'esbuild';
import { browserAvailable, browserHarness } from '../../ui/test/browserHarness.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));
const bundle = await build({
  absWorkingDir: root, entryPoints: ['src/main.tsx'], bundle: true,
  write: false, platform: 'browser', format: 'iife',
});
const edge = { skip: browserAvailable ? false : 'Chromium unavailable.' };
const prefix = '/admin/api/v1/call/';

async function withPage(t, view, answer, exercise) {
  const route = '/admin/spaces/service/manage/' + view;
  const calls = [];
  const server = createServer(async (request, response) => {
    if (request.url === route) {
      response.writeHead(200, { 'Content-Type': 'text/html' });
      response.end('<!doctype html><div id="app"></div>');
      return;
    }
    if (request.url === '/admin-fixture.js') {
      response.writeHead(200, { 'Content-Type': 'application/javascript' });
      response.end(bundle.outputFiles[0].text);
      return;
    }
    if (!request.url.startsWith(prefix)) {
      response.writeHead(404).end();
      return;
    }
    const operation = request.url.slice(prefix.length);
    let input = '';
    for await (const chunk of request) input += chunk;
    const body = JSON.parse(input);
    calls.push({ operation, body, method: request.method, intent: request.headers['x-airk-request'] });
    const result = answer(operation, body);
    if (result === undefined) {
      // Deliver headers before dropping the body so Chromium cannot retry a
      // request on a connection it considers stale.
      response.writeHead(200, { 'Content-Length': '64', Connection: 'close' });
      response.write('{', () => request.socket.end());
      return;
    }
    response.writeHead(200, { 'Content-Type': 'application/json' });
    response.end(JSON.stringify({ schema: 'airk-admin/1', ok: true, operation, result }));
  });
  let browser;
  try {
    server.listen(0, '127.0.0.1');
    await once(server, 'listening');
    browser = await browserHarness();
    const url = 'http://127.0.0.1:' + server.address().port + route;
    await browser.call('Page.navigate', { url });
    await browser.observed("!!document.querySelector('#app')");
    await browser.evaluate("document.head.append(Object.assign(document.createElement('script'), { src: '/admin-fixture.js' })); true");
    await exercise(browser, calls, url);
  } finally {
    try { await browser?.close(); } finally {
      const closed = once(server, 'close');
      server.close();
      await closed;
      t.diagnostic(JSON.stringify({ browser_ownership: browser?.observation }));
    }
  }
}

test('browser Admin Agents shows every installed CLI in native roster order', edge, async t => {
  const clients = [
    { adapter_id: 'claude', executable: 'C:\\fixture\\Claude\\claude.exe' },
    { adapter_id: 'copilot', executable: 'C:\\fixture\\Copilot\\copilot.exe' },
    { adapter_id: 'grok', executable: 'C:\\fixture\\Grok\\grok.exe' },
    { adapter_id: 'agy', executable: 'C:\\fixture\\Antigravity\\agy.exe' },
    { adapter_id: 'codex', executable: 'C:\\fixture\\Codex\\codex.exe' },
  ];
  const names = ['Claude Code', 'GitHub Copilot', 'Grok', 'Google Antigravity', 'OpenAI Codex'];
  await withPage(t, 'agents', operation => {
    if (operation === 'workbench.client_inventory') return { clients };
    if (operation === 'service.health') return { observation: { instance: '11'.repeat(16) } };
    return {};
  }, async (browser, calls) => {
    await browser.observed("document.querySelector('main')?.textContent.includes('C:\\\\fixture\\\\Codex\\\\codex.exe')");
    const rows = await browser.evaluate("[...document.querySelectorAll('main .panel li')].filter(row => row.querySelector('strong') && row.querySelectorAll('code').length === 2).map(row => ({ name: row.querySelector('strong').textContent, values: [...row.querySelectorAll('code')].map(code => code.textContent) }))");
    assert.deepEqual(rows, clients.map((client, index) => ({ name: names[index], values: [client.adapter_id, client.executable] })));
    assert.deepEqual(calls.filter(call => call.operation.startsWith('workbench.')), [
      { operation: 'workbench.client_inventory', body: {}, method: 'POST', intent: '1' },
    ]);
  });
});

test('browser Admin keeps a lost Stop reply unknown and rebinds after authenticated health shows a new instance', edge, async t => {
  const preparation = '37'.repeat(16);
  let service = 'original';
  await withPage(t, 'service', (operation, body) => {
    if (operation === 'service.health') {
      if (service === 'unavailable') return;
      return { observation: { instance: (service === 'original' ? '11' : '22').repeat(16) } };
    }
    if (operation === 'service.stop') {
      if (body.prepared === preparation) {
        service = 'unavailable';
        return;
      }
      return { preparation, receipt_operation: null };
    }
    return {};
  }, async (browser, calls, url) => {
    const stopForm = "[...document.querySelectorAll('form.confirm')].find(form => form.querySelector('button')?.textContent === 'Stop')";
    const status = "document.querySelector('[aria-label=\"Service lifecycle\"] [role=\"status\"]')?.textContent";
    await browser.observed('!!' + stopForm);
    await browser.evaluate("(() => { const form = " + stopForm + "; form.closest('details').open = true; const input = form.querySelector('input'); input.value = 'stop service'; input.dispatchEvent(new Event('input', { bubbles: true })); })()");
    await browser.observed('!' + stopForm + ".querySelector('button').disabled");
    await browser.evaluate(stopForm + ".querySelector('button').click()");
    await browser.observed(status + "?.includes('Stop outcome unknown. Check service status. Service unavailable')");
    assert.equal(await browser.evaluate(stopForm + ".querySelector('button').disabled"), true);
    const originalCallCount = calls.filter(call => call.operation === 'service.resources').length;

    service = 'replacement';
    await browser.observed(status + "?.includes('Stop outcome unknown. Check service status. Service running. This page reconnected.')");
    assert.equal(await browser.evaluate('location.href'), url);
    await browser.observed("document.querySelector('main').textContent.includes('Last observed')");
    assert.ok(calls.filter(call => call.operation === 'service.resources').length > originalCallCount);
    const actions = calls.filter(call => ['service.stop', 'service.restart'].includes(call.operation));
    assert.deepEqual(actions, [
      { operation: 'service.stop', body: { lifecycle: { action: 'stop' } }, method: 'POST', intent: '1' },
      { operation: 'service.stop', body: { prepared: preparation }, method: 'POST', intent: '1' },
    ]);
  });
});
