// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { EventEmitter, once } from 'node:events';
import { createServer } from 'node:http';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { build } from 'esbuild';
import { browserAvailable, browserHarness } from '../../ui/test/browserHarness.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));
const bundle = await build({
  absWorkingDir: root, bundle: true,
  stdin: { resolveDir: root, contents: `
    import { currentSession, onSessionChange } from './src/session';
    import './src/main';
    const sessions = [];
    onSessionChange(session => sessions.push(session));
    window.sessionWitness = { currentSession, sessions };
  ` },
  write: false, platform: 'browser', format: 'iife',
});
const edge = { skip: browserAvailable ? false : 'Chromium unavailable.' };
const prefix = '/admin/api/v1/call/';

const previousExit = {
  instance: '11111111111111111111111111111111',
  process_id: 4321,
  last_log_unix_ms: 1796772221025,
  exit_status: 37,
};

test('browser Admin Service and Jobs and logs show the previous instance exit', edge, async t => {
  const answer = operation => {
    if (operation === 'service.health') {
      return { status: 'health', observation: {
        instance: '22222222222222222222222222222222',
        previous_exit: previousExit,
      } };
    }
    if (operation === 'logs.recent') {
      return { status: 'logs', page: { records: [{
        kind: 'previous_instance_ended_without_record',
        observed_unix_ms: previousExit.last_log_unix_ms + 1000,
        previous_exit: previousExit,
      }, {
        kind: 'previous_instance_ended_without_record',
        observed_unix_ms: previousExit.last_log_unix_ms,
        previous_exit: { instance: '33'.repeat(16), last_log_unix_ms: 42 },
      }] } };
    }
    return {};
  };
  const notice = "document.querySelector('main')?.textContent.includes('PID 4321')";
  await withPage(t, 'service', answer, async (browser, calls) => {
    await browser.observed(notice);
    await browser.observed("document.querySelector('main').textContent.includes('Last observed')");
    assert.deepEqual(calls.map(({ operation, body }) => [operation, body]).sort(),
      [['service.health', 'health'], ['service.resources', 'resources']],
      'Service reuses its opening health response for the previous-exit notice');
    assert.equal(await browser.evaluate("document.querySelector('main').textContent.includes('Exit status 37')"), true);
    assert.equal(await browser.evaluate("document.querySelector('main').textContent.includes('" + previousExit.instance + "')"), true);
  });
  await withPage(t, 'logs', answer, async (browser, calls) => {
    const load = "[...document.querySelectorAll('button')].find(button => button.textContent === 'Load recent logs')";
    await browser.observed('!!' + load);
    await browser.evaluate(load + '.click()');
    await browser.observed(notice);
    assert.equal(await browser.evaluate("document.querySelector('main').textContent.includes('Exit status 37')"), true);
    assert.equal(await browser.evaluate("document.querySelector('main').textContent.includes('PID unavailable')"), true);
    assert.deepEqual(calls.map(({ operation, body }) => [operation, body]),
      [['service.health', 'health'], ['logs.recent', { logs: { limit: 32 } }]],
      'the Jobs notice uses the loaded log record without another health read');
  });
});

class Refusal {
  constructor(status, code, kind = 'unauthenticated') {
    this.status = status;
    this.envelope = { schema: 'airk-admin/1', ok: false,
      error: { class: kind, code, retryable: false } };
  }
}

async function withPage(t, view, answer, exercise) {
  const route = '/admin/spaces/service/manage/' + view;
  const calls = [];
  const server = createServer(async (request, response) => {
    if (request.url === route) {
      response.writeHead(200, { 'Content-Type': 'text/html',
        'Set-Cookie': 'airk_admin=fixture; HttpOnly; SameSite=Strict; Path=/admin' });
      response.end('<!doctype html><div id="app"></div><script defer src="/admin-fixture.js"></script>');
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
    const result = await answer(operation, body, request.headers.cookie);
    if (result === undefined) {
      // Deliver headers before dropping the body so Chromium cannot retry a
      // request on a connection it considers stale.
      response.writeHead(200, { 'Content-Length': '64', Connection: 'close' });
      response.write('{', () => request.socket.end());
      return;
    }
    const { status, envelope } = result instanceof Refusal ? result : {
      status: 200, envelope: { schema: 'airk-admin/1', ok: true, operation, result },
    };
    response.writeHead(status, { 'Content-Type': 'application/json' });
    response.end(JSON.stringify(envelope));
  });
  let browser;
  try {
    server.listen(0, '127.0.0.1');
    await once(server, 'listening');
    const url = 'http://127.0.0.1:' + server.address().port + route;
    const navigation = new EventEmitter();
    let frameId;
    browser = await browserHarness((method, params) => {
      if (method === 'Page.frameNavigated' && !params.frame.parentId && params.frame.url === url) frameId = params.frame.id;
      if (method === 'Page.frameStoppedLoading' && params.frameId === frameId) navigation.emit('loaded');
    });
    await Promise.all([
      once(navigation, 'loaded', { signal: AbortSignal.timeout(5_000) }),
      browser.call('Page.navigate', { url }),
    ]);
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

const replacementCases = [
  {
    title: 'drops the original session when health reports a different instance after Start',
    reply: { observation: { instance: '22222222222222222222222222222222' } },
    status: 'Service restarted. Sign in again.',
  },
  {
    title: 'drops the original session when the replacement rejects the cookie after Start',
    reply: new Refusal(401, 'admin_session_invalid'),
    status: 'Service reachable. Sign-in required.',
  },
];

for (const replacement of replacementCases) {
  test('browser Admin ' + replacement.title, edge, async t => {
    const original = '11111111111111111111111111111111';
    const preparation = '37373737373737373737373737373737';
    const originalHealth = { observation: { instance: original } };
    const probes = [
      { name: 'unavailable' },
      { name: 'original', result: originalHealth },
      { name: 'replacement', result: replacement.reply },
    ].map(probe => ({ ...probe, release: Promise.withResolvers(), arrived: false }));
    const [unavailable, originalAvailable, replacementAvailable] = probes;
    const health = new EventEmitter();
    let stopSubmitted = false;
    let nextProbe = 0;
    let replacementCookie;
    const releaseProbe = async probe => {
      if (!probe.arrived) await once(health, probe.name, { signal: AbortSignal.timeout(5_000) });
      probe.release.resolve();
    };
    await withPage(t, 'service', async (operation, body, cookie) => {
      if (operation === 'service.health') {
        if (!stopSubmitted) return originalHealth;
        const probe = probes[nextProbe++];
        if (!probe) return replacement.reply;
        probe.arrived = true;
        if (probe.name === 'replacement') replacementCookie = cookie;
        health.emit(probe.name);
        // A poll can arrive before the test sees the preceding status in the DOM.
        await probe.release.promise;
        return probe.result;
      }
      if (operation === 'service.stop') {
        if (body.prepared === preparation) {
          stopSubmitted = true;
          return;
        }
        return { preparation, receipt_operation: null };
      }
      return {};
    }, async (browser, calls, url) => {
      const stopForm = "[...document.querySelectorAll('form.confirm')].find(form => form.querySelector('button')?.textContent === 'Stop')";
      const status = "document.querySelector('[aria-label=\"Service lifecycle\"] [role=\"status\"]')?.textContent";
      const sessions = "window.sessionWitness.sessions.map(session => session?.serviceInstance ?? null)";
      const observeProbe = (probe, condition) => Promise.all([releaseProbe(probe), browser.observed(condition)]);
      await browser.observed("document.querySelector('main')?.textContent.includes('Last observed') && !!" + stopForm);
      assert.deepEqual(await browser.evaluate(sessions), [original]);

      await browser.evaluate("(() => { const form = " + stopForm + "; form.closest('details').open = true; const input = form.querySelector('input'); input.value = 'stop service'; input.dispatchEvent(new Event('input', { bubbles: true })); })()");
      await browser.observed('!' + stopForm + ".querySelector('button').disabled");
      try {
        await browser.evaluate(stopForm + ".querySelector('button').click()");
        await observeProbe(unavailable, status + "?.includes('Stop outcome unknown. Check service status. Service unavailable')");

        await observeProbe(originalAvailable, status + "?.includes('The original service still answers.')");
        assert.equal(await browser.evaluate('window.sessionWitness.currentSession() === window.sessionWitness.sessions[0]'), true);
        assert.equal(await browser.evaluate(stopForm + ".querySelector('button').disabled"), true);
        const originalCallCount = calls.filter(call => call.operation === 'service.resources').length;

        await observeProbe(replacementAvailable, status + ' === ' + JSON.stringify('Stop outcome unknown. Check service status. ' + replacement.status));
        assert.equal(nextProbe, probes.length);
        assert.equal(replacementCookie, 'airk_admin=fixture');
        assert.equal(await browser.evaluate('window.sessionWitness.currentSession()'), null);
        assert.deepEqual(await browser.evaluate(sessions), [original, null]);
        assert.equal(await browser.evaluate("!!document.querySelector('.gate') && !document.querySelector('main.admin-workspace, main[aria-label=\"Admin workspace\"]')"), true);
        assert.equal(await browser.evaluate("document.querySelector('.gate p code')?.textContent"), 'airk open');
        assert.equal(await browser.evaluate('location.href'), url);
        assert.equal(calls.filter(call => call.operation === 'service.resources').length, originalCallCount);
        assert.deepEqual(calls.filter(call => ['service.stop', 'service.restart'].includes(call.operation)), [
          { operation: 'service.stop', body: { lifecycle: { action: 'stop' } }, method: 'POST', intent: '1' },
          { operation: 'service.stop', body: { prepared: preparation }, method: 'POST', intent: '1' },
        ]);
      } finally {
        for (const probe of probes) probe.release.resolve();
      }
    });
  });
}


test('browser Stop shows its pending button and reads canonical health after a typed refusal', edge, async t => {
  const preparation = '37'.repeat(16);
  const refusal = Promise.withResolvers();
  await withPage(t, 'service', (operation, body) => {
    if (operation === 'service.health') return { observation: { instance: '11'.repeat(16) } };
    if (operation === 'service.stop') return body.prepared === preparation
      ? refusal.promise : { preparation, receipt_operation: null };
    return {};
  }, async (browser, calls) => {
    const stopForm = "[...document.querySelectorAll('form.confirm')].find(form => form.querySelector('code')?.textContent === 'stop service')";
    await browser.observed(stopForm);
    try {
      await browser.evaluate("(() => { const form = " + stopForm + "; form.closest('details').open = true; const input = form.querySelector('input'); input.value = 'stop service'; input.dispatchEvent(new Event('input', { bubbles: true })); })()");
      await browser.observed('!' + stopForm + ".querySelector('button').disabled");
      await browser.evaluate(stopForm + ".querySelector('button').click()");
      await browser.observed(stopForm + ".querySelector('button[aria-busy=true]')?.textContent==='Stopping AIRK…'");
    } finally { refusal.resolve(new Refusal(409, 'lifecycle_request_in_progress', 'refused')); }
    await browser.observed("document.querySelector('[aria-label=\"Service lifecycle\"] [role=\"status\"]')?.textContent === 'Stop refused. The original service still answers.'");
    await browser.observed("document.body.textContent.includes('lifecycle_request_in_progress')");
    const submitted = calls.findIndex(call => call.operation === 'service.stop');
    assert.ok(submitted >= 0);
    assert.deepEqual(calls.slice(submitted).filter(call => call.operation === 'service.stop' || call.operation === 'service.health'), [
      { operation: 'service.stop', body: { lifecycle: { action: 'stop' } }, method: 'POST', intent: '1' },
      { operation: 'service.stop', body: { prepared: preparation }, method: 'POST', intent: '1' },
      { operation: 'service.stop', body: { acknowledged: preparation }, method: 'POST', intent: '1' },
      { operation: 'service.health', body: 'health', method: 'POST', intent: '1' },
    ]);
  });
});
