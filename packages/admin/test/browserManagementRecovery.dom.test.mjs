// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { EventEmitter, once } from 'node:events';
import { createServer } from 'node:http';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { mkdtemp, rmdir } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { download } from './catalogExports.mjs';
import { person } from './person.mjs';
import { build } from 'esbuild';
import { browserSkip, browserHarness } from '../../ui/test/browserHarness.mjs';
import { captureFixturePage } from '../../../scripts/ui-review/capture-fixture.mjs';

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
const edge = { skip: browserSkip };
const prefix = '/admin/api/v1/call/';
const auditDirectory = process.env.AIRK_MANAGEMENT_BROWSER_AUDIT_CAPTURE;
const auditStyle = auditDirectory ? (await build({ absWorkingDir: root, entryPoints: ['src/browser.css'], bundle: true,
  write: false })).outputFiles[0].contents : undefined;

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
  const notice = 'document.querySelector("main")?.innerText.includes("previous service session ended without a recorded stop")';
  const details = '[...document.querySelectorAll("main .airk-technical-details")].find(node => node.querySelector("pre")?.textContent.includes("previous_exit"))';
  async function observedExit(browser) {
    await browser.observed(notice + ' && !!(' + details + ')');
    assert.equal(await browser.evaluate('(' + details + ').open'), false);
    await browser.evaluate('(' + details + ').querySelector("summary").click()');
    return browser.evaluate('JSON.parse((' + details + ').querySelector("pre").textContent).result.envelope.result');
  }
  await withPage(t, 'service', answer, async (browser, calls) => {
    await browser.observed(notice);
    await browser.observed("document.querySelector('main').textContent.includes('Last observed')");
    assert.deepEqual(calls.map(({ operation, body }) => [operation, body]).sort(),
      [['service.health', 'health'], ['service.resources', 'resources']],
      'Service reuses its opening health response for the previous-exit notice');
    assert.deepEqual((await observedExit(browser)).observation.previous_exit, previousExit);
  });
  await withPage(t, 'logs', answer, async (browser, calls) => {
    const load = "[...document.querySelectorAll('button')].find(button => button.textContent.trim() === 'Check recent service logs')";
    await browser.observed('!!' + load);
    await browser.evaluate(load + '.click()');
    await browser.observed(notice);
    const records = (await observedExit(browser)).page.records;
    assert.deepEqual(records.map(record => record.previous_exit), [previousExit, { instance: '33'.repeat(16), last_log_unix_ms: 42 }]);
    assert.deepEqual(calls.filter(call => ['service.health', 'logs.recent'].includes(call.operation)).map(({ operation, body }) => [operation, body]),
      [['service.health', 'health'], ['logs.recent', { logs: { limit: 32 } }]],
      'the Jobs notice uses the loaded log record without another health read');
  });
});

test('a delayed native disk or quota failure in Jobs and logs leads to Storage cleanup', edge, async t => {
  const requests = new EventEmitter();
  const release = new EventEmitter();
  const check = once(requests, 'logs');
  await withPage(t, 'logs', async operation => {
    if (operation === 'service.health') return { status: 'health', observation: { instance: '44'.repeat(16) } };
    if (operation !== 'logs.recent') return {};
    const ready = once(release, 'reply');
    requests.emit('logs');
    await ready;
    return { status: 'logs', page: { records: [
      { kind: 'job_failed', code: 'filesystem_storage_full' },
      { kind: 'job_failed', code: 'storage_quota_collection' },
      { kind: 'job_failed', code: 'helper_unavailable' },
    ] } };
  }, async browser => {
    const { press, see } = person(browser);
    try {
      await press('[...document.querySelectorAll("main button")].find(node => node.textContent.trim() === "Check recent service logs")');
      await see('document.querySelector("main")?.innerText.includes("Checking recent logs")');
      await check;
    } finally { release.emit('reply'); }
    await see('document.querySelector("main")?.innerText.includes("The disk used by AIRK is full.")');
    const rows = await browser.evaluate(`[...document.querySelectorAll('table[aria-label="Log entries"] tbody tr')]
      .map(row => [row.innerText, row.querySelector('a')?.getAttribute('href') ?? null])`);
    assert.match(rows[0][0], /The disk used by AIRK is full/);
    assert.match(rows[1][0], /AIRK reached a storage limit/);
    assert.equal(rows[0][1], '/admin/spaces/service/manage/storage');
    assert.equal(rows[1][1], rows[0][1]);
    assert.equal(rows[2][1], null);
    await press('document.querySelector(\'a[href="/admin/spaces/service/manage/storage"]\')');
    await see('document.querySelector("main")?.innerText.includes("Clean up the cache")');
  });
});

class FixtureEnvelope {
  constructor(status, envelope) { this.status = status; this.envelope = envelope; }
}

class Refusal extends FixtureEnvelope {
  constructor(status, code, kind = 'unauthenticated') {
    super(status, { schema: 'airk-admin/1', ok: false, error: { class: kind, code, retryable: false } });
  }
}

async function withPage(t, view, answer, exercise, project) {
  const route = '/admin/spaces/service/manage/' + view;
  const calls = [];
  const server = createServer(async (request, response) => {
    if (request.url === route || request.url === '/admin/spaces/service/manage/storage') {
      response.writeHead(200, { 'Content-Type': 'text/html',
        'Set-Cookie': 'airk_admin=fixture; HttpOnly; SameSite=Strict; Path=/admin' });
      response.end('<!doctype html>' + (auditStyle ? '<link rel="stylesheet" href="/audit-fixture.css">' : '')
        + '<div id="app"></div><script defer src="/admin-fixture.js"></script>');
      return;
    }
    if (request.url === '/audit-fixture.css' && auditStyle) {
      response.writeHead(200, { 'Content-Type': 'text/css' }).end(auditStyle);
      return;
    }
    if (request.url === '/admin-fixture.js') {
      response.writeHead(200, { 'Content-Type': 'application/javascript' });
      response.end(bundle.outputFiles[0].text);
      return;
    }
    const projectPrefix = project ? '/admin/api/v1/spaces/' + project + '/call/' : null;
    const projectCall = projectPrefix !== null && request.url.startsWith(projectPrefix);
    if (!projectCall && !request.url.startsWith(prefix)) {
      response.writeHead(404).end();
      return;
    }
    const operation = request.url.slice((projectCall ? projectPrefix : prefix).length);
    let input = '';
    for await (const chunk of request) input += chunk;
    const body = JSON.parse(input);
    calls.push({ operation, body, method: request.method, intent: request.headers['x-airk-request'],
      ...(projectCall ? { project } : {}) });
    const result = await answer(operation, body, request.headers.cookie);
    if (result === undefined) {
      // Deliver headers before dropping the body so Chromium cannot retry a
      // request on a connection it considers stale.
      response.writeHead(200, { 'Content-Length': '64', Connection: 'close' });
      response.write('{', () => request.socket.end());
      return;
    }
    const { status, envelope } = result instanceof FixtureEnvelope ? result : {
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

test('retry shows the named job and request phase and opens the original failed job', edge, async t => {
  const id = '53'.repeat(32);
  const retry = '54'.repeat(32);
  const binding = '55'.repeat(32);
  const namespace = '56'.repeat(16);
  const preparation = '57'.repeat(16);
  const event = { sequence: 1, job: id, project: binding, job_kind: 'index', kind: 'failed', observed_unix_ms: 1698123000000 };
  const job = jobId => ({ status: 'job', job: { id: jobId, project: binding, kind: 'index',
    state: jobId === id ? 'failed' : 'pending' } });
  await withPage(t, 'activity', (operation, body) => {
    if (operation === 'service.health') return { status: 'health', observation: { instance: namespace } };
    if (operation === 'catalog.page') return { status: 'catalog_page', page: { namespace, revision: 1, continuation: null, items: [
      { kind: 'index', value: { id: 'idx_' + '58'.repeat(16), name: 'Field Notes', backing: { binding, root: 'C:/Field Notes' } } },
    ] } };
    if (operation === 'indexes.list') return { status: 'registrations', page: { revision: 1, projects: [] } };
    if (operation === 'events.page') return { page: { namespace, oldest_sequence: 1, snapshot_through: 1, events: [event] } };
    if (operation === 'jobs.get') return job(body.job.id);
    if (operation === 'jobs.retry') return body.prepared === preparation ? new FixtureEnvelope(200, {
      schema: 'airk-admin/1', ok: true, operation, result: job(retry), request: { nonce: namespace, state: 'accepted' },
    }) : body.acknowledged === preparation ? { acknowledged: preparation } : { preparation, receipt_operation: null };
    return {};
  }, async (browser, calls, url) => {
    const choose = '[...document.querySelectorAll("table button")].find(node => node.textContent.trim() === "Indexing")';
    await browser.observed(choose);
    await browser.evaluate(choose + '.click()');
    const confirmation = '[...document.querySelectorAll("form.confirm")].find(form => form.querySelector("code")?.textContent === "retry indexing")';
    await browser.observed(confirmation);
    await browser.evaluate('{const form = ' + confirmation + '; const field = form.querySelector("input"); field.value = "retry indexing"; field.dispatchEvent(new Event("input", { bubbles: true }));}');
    await browser.observed(confirmation + '?.querySelector("button").disabled === false');
    await browser.evaluate(confirmation + '.querySelector("button").click()');
    const outcome = 'document.querySelector(".job-action-outcome")';
    await browser.observed(outcome + '?.innerText.includes("View original job")');
    const shown = await browser.evaluate(outcome + '.innerText');
    assert.match(shown, /Retry request for Indexing · Field Notes/);
    assert.match(shown, /AIRK accepted the request/);
    assert.match(shown, /Last original job event/);
    assert.ok(!shown.includes(id) && !shown.includes(retry));
    assert.equal(await browser.evaluate(outcome + '.parentElement.querySelector("details.airk-technical-details").open'), false);
    assert.deepEqual(calls.filter(call => call.operation === 'jobs.retry').map(({ body }) => body), [{ retry: { id } }, { prepared: preparation }, { acknowledged: preparation }]);
    if (auditDirectory) {
      assert.equal(await browser.evaluate('!!document.querySelector("nav [aria-current=page]")'), true);
      await browser.evaluate(outcome + '.scrollIntoView({ block: "center" })');
      t.diagnostic(JSON.stringify({ screenshots: await captureFixturePage(browser, {
        origin: new URL(url).origin, directory: auditDirectory, scene: 'browser-audit-original-job',
      }) }));
    }
    await browser.evaluate(outcome + '.querySelector("button").click()');
    await browser.observed('document.querySelector(".job-action-outcome") === null && [...document.querySelectorAll("form.confirm code")].some(code => code.textContent === "retry indexing")');
    assert.deepEqual(calls.filter(call => call.operation === 'jobs.get').map(({ body }) => body), [{ job: { id } }, { job: { id } }]);
  });
});

test('browser Admin Agents shows every installed CLI in native roster order', edge, async t => {
  const clients = [
    { adapter_id: 'claude', executable: 'C:\\fixture\\Claude\\claude.exe' },
    { adapter_id: 'copilot', executable: 'C:\\fixture\\Copilot\\copilot.exe' },
    { adapter_id: 'grok', executable: 'C:\\fixture\\Grok\\grok.exe' },
    { adapter_id: 'agy', executable: 'C:\\fixture\\Antigravity\\agy.exe' },
    { adapter_id: 'codex', executable: 'C:\\fixture\\Codex\\codex.exe' },
  ];
  const names = ['Claude Code', 'GitHub Copilot', 'Grok', 'Google Antigravity', 'Codex'];
  const searched = { folders: ['C:/fixture/fictional-owner-path-folder'],
    skipped: [{ folder: null, reason: 'non_local_folder' }, { folder: null, reason: 'future_skip' }] };
  const future_result = { nested: ['must', { label: 'be', searched: { folders: ['C:/fixture/fictional-hidden-nested-folder'] } }, 'preserved'] };
  let attempts = 0;
  let releaseInventory;
  const released = new Promise(resolve => { releaseInventory = resolve; });
  await withPage(t, 'agents', async operation => {
    if (operation === 'workbench.client_inventory') {
      attempts += 1;
      if (attempts === 2) return new Refusal(409, 'registry_busy', 'refused');
      if (attempts === 3) return { clients: [clients[4], { adapter_id: 'gemini', executable: 'C:/Fixture/Gemini.exe' }], searched };
      await released;
      return { clients, future_result, searched };
    }
    if (operation === 'service.health') return { observation: { instance: '11'.repeat(16) } };
    return {};
  }, async (browser, calls) => {
    const { press, see } = person(browser);
    const find = '[...document.querySelectorAll("main button")].find(button => button.textContent.trim() === "Find installed agents")';
    const discovery = 'document.querySelector(' + JSON.stringify('[aria-label="Agent discovery"]') + ')';
    try {
      await see(find + '?.disabled === false');
      assert.equal(calls.some(call => call.operation === 'workbench.client_inventory'), false);
      await press(find);
      await see(discovery + '?.innerText.includes("Checking installed agents")');
      assert.equal(await browser.evaluate(find + '.disabled'), true);
      const manualSetup = '[...document.querySelectorAll("main summary")].find(node => node.textContent === "Manual setup")';
      await press(manualSetup);
      await see(manualSetup + '.parentElement.open === true');
    } finally {
      releaseInventory();
    }
    const roster = 'document.querySelector(\'table[aria-label="Detected agents"] tbody\')';
    await browser.observed(roster + '?.rows.length === ' + clients.length);
    assert.deepEqual(await browser.evaluate('[...document.querySelectorAll(\'table[aria-label="Detected agents"] thead th\')]'
      + '.map(cell => cell.textContent)'), ['Client', 'Location']);
    assert.deepEqual(await browser.evaluate('[...(' + roster + ').rows].map(row => [...row.cells].map(cell => cell.textContent))'),
      names.map((name, index) => [name, clients[index].executable]));
    await see(find + '?.disabled === false');
    assert.equal(await browser.evaluate(discovery + '.innerText.includes("Checking installed agents")'), false);
    const folders = '[...document.querySelectorAll("main summary")].find(node => node.textContent === "Folders searched")';
    await press(folders);
    await see(folders + '.parentElement.innerText.includes("fictional-owner-path-folder")');
    await see(folders + '.parentElement.innerText.includes("AIRK searches local folders only.")');
    await see(folders + '.parentElement.innerText.includes("AIRK skipped part of the search.")');
    const details = '[...document.querySelectorAll("main .airk-technical-details")].find(node => node.querySelector("pre")?.textContent.includes("workbench.client_inventory"))';
    await browser.observed(details);
    assert.equal(await browser.evaluate('(' + details + ').open'), false);
    await press('(' + details + ').querySelector("summary")');
    await see('(' + details + ').open');

    await browser.evaluate(`Object.defineProperty(navigator, 'clipboard', {
      configurable: true, value: { writeText: async text => { window.copiedAgentReport = text; } },
    })`);
    const button = label => '[...(' + details + ').querySelectorAll("button")].find(button => button.textContent === ' + JSON.stringify(label) + ')';
    await press(button('Copy JSON'));
    await see('typeof window.copiedAgentReport === "string"');
    const directory = await mkdtemp(join(tmpdir(), 'airk-agent-inventory-export-'));
    try {
      await browser.call('Browser.setDownloadBehavior', { behavior: 'allow', downloadPath: directory });
      const downloaded = await download(person(browser).press, button('Download JSON'), 'airk-installed-agents.json', directory);
      const projections = [
        await browser.evaluate('(' + details + ').querySelector("pre").textContent'),
        await browser.evaluate('window.copiedAgentReport'),
        downloaded.toString(),
      ];
      for (const projection of projections) {
        assert.ok(!projection.includes('fictional-owner-path-folder'));
        assert.ok(!projection.includes('fictional-hidden-nested-folder'));
        assert.deepEqual(JSON.parse(projection).envelope.result, {
          clients, future_result: { nested: ['must', { label: 'be' }, 'preserved'] },
        });
      }
      assert.match(await browser.evaluate('(' + details + ').textContent'), /searched folders are left out/i);
    } finally {
      await rmdir(directory);
    }
    await press(find);
    await see(discovery + '?.innerText.includes("AIRK is already handling other work.")');
    await see(discovery + '?.querySelector("a")?.textContent === "Service and recovery"');
    await press(find);
    await see(roster + '?.innerText.includes("Workbench does not support starting Gemini CLI. Use Google Antigravity (agy).")');
    await see(roster + '?.innerText.includes("C:/Fixture/Gemini.exe")');
    await see(roster + '?.innerText.includes("Not found")');
    assert.deepEqual(await browser.evaluate('[...' + roster + '.querySelectorAll("button, select")].map(node => node.getAttribute("aria-label"))'),
      ['Details for Codex']);
    assert.deepEqual(calls.filter(call => call.operation.startsWith('workbench.')), [
      { operation: 'workbench.client_inventory', body: {}, method: 'POST', intent: '1' },
      { operation: 'workbench.client_inventory', body: {}, method: 'POST', intent: '1' },
      { operation: 'workbench.client_inventory', body: {}, method: 'POST', intent: '1' },
    ]);
  });
});

test('browser Agent details wait for the endpoint and copy the selected agent entry', { skip: browserSkip }, async t => {
  const endpoint = 'http://127.0.0.1:8210/mcp';
  const manual = [
    { client: 'claude', scope: 'project', format: 'json', file: '.mcp.json', text: '{"mcpServers":{"airk":{"url":"http://127.0.0.1:8210/mcp"}}}' },
    { client: 'codex', scope: 'project', format: 'toml', file: '.codex/config.toml', text: '[mcp_servers.airk]\nurl = "http://127.0.0.1:8210/mcp"\n' },
    { client: 'vscode', scope: 'project', format: 'json', file: '.vscode/mcp.json', text: '{"servers":{"airk":{"url":"http://127.0.0.1:8210/mcp"}}}' },
  ];
  const release = Promise.withResolvers();
  await withPage(t, 'agents', async operation => {
    if (operation === 'agents.endpoint') {
      await release.promise;
      return { status: 'agent_endpoint', endpoint: { state: 'ready', url: endpoint }, manual };
    }
    if (operation === 'workbench.client_inventory') return { clients: [
      { adapter_id: 'codex', executable: 'C:/Fixture/Codex/codex.exe' },
      { adapter_id: 'claude', executable: 'C:/Fixture/Claude/claude.exe' },
      { adapter_id: 'copilot', executable: 'C:/Fixture/Copilot/copilot.exe' },
    ] };
    return {};
  }, async (browser, calls, origin) => {
    const user = person(browser);
    const named = label => '[...document.querySelectorAll("main button")].find(button => button.checkVisibility() && '
      + '(button.getAttribute("aria-label") || button.textContent.trim()) === ' + JSON.stringify(label) + ')';
    const text = value => user.see('document.querySelector("main")?.innerText.includes(' + JSON.stringify(value) + ')');
    const capture = async scene => {
      if (auditDirectory) t.diagnostic(JSON.stringify({ screenshots: await captureFixturePage(browser, {
        origin: new URL(origin).origin, directory: auditDirectory, scene,
      }) }));
    };
    try {
      await text('Reading the endpoint…');
      await user.press(named('Find installed agents'));
      await user.press(named('Details for Codex'));
      await text('Check the local endpoint to get this agent’s manual configuration.');
      await text('C:/Fixture/Codex/codex.exe');
      assert.equal(await browser.evaluate('Boolean(' + named('Copy configuration') + ')'), false);
      await capture('browser-codex-details-pending');
    } finally { release.resolve(); }

    await browser.evaluate(`Object.defineProperty(navigator, 'clipboard', {
      configurable: true, value: { writeText: async text => { (window.agentCopies ??= []).push(text); } },
    })`);
    await text('.codex/config.toml');
    for (const [title, command] of [
      ['Skills', 'airk agents skills list --agent codex'],
      ['Policy', 'airk settings permission codex show'],
      ['Activity recording', 'airk agents hooks status --client codex'],
    ]) {
      const section = 'document.querySelector(' + JSON.stringify('section[aria-label="' + title + '"]') + ')';
      await user.see(section + '?.innerText.includes(' + JSON.stringify(command) + ')');
      await user.press(section + '.querySelector("button")');
      await user.see('window.agentCopies.at(-1) === ' + JSON.stringify(command));
    }
    await browser.evaluate('window.agentCopies = []');
    await capture('browser-codex-details-ready');
    await user.press(named('Copy command'));
    await user.see('window.agentCopies?.length === 1');
    assert.deepEqual(await browser.evaluate('window.agentCopies'), ['airk agents connect --client codex']);
    await user.press(named('Copy configuration'));
    await user.see('window.agentCopies?.length === 2');
    assert.equal(await browser.evaluate('window.agentCopies[1]'), manual[1].text);
    await user.press(named('Back to Agents'));
    await user.press(named('Details for Claude Code'));
    await text('.mcp.json');
    await user.press(named('Copy configuration'));
    await user.see('window.agentCopies?.length === 3');
    assert.equal(await browser.evaluate('window.agentCopies[2]'), manual[0].text);
    await user.press(named('Back to Agents'));
    await user.press(named('Details for GitHub Copilot'));
    await text('.vscode/mcp.json');
    await user.press(named('Copy configuration'));
    await user.see('window.agentCopies?.length === 4');
    assert.equal(await browser.evaluate('window.agentCopies[3]'), manual[2].text);
    await user.press(named('Back to Agents'));
    await user.press(named('Copy endpoint'));
    await user.see('window.agentCopies?.length === 5');
    assert.equal(await browser.evaluate('window.agentCopies[4]'), endpoint);
    assert.deepEqual(calls.filter(call => call.operation === 'workbench.client_inventory'
      || call.operation === 'agents.endpoint').map(({ operation, body }) => ({ operation, body })),
    [{ operation: 'agents.endpoint', body: { agent_endpoint: {} } },
      { operation: 'workbench.client_inventory', body: {} }]);
  });
});

test('browser Agent profiles offers a command until the selected project helper answers', { skip: browserSkip }, async t => {
  const project = 'prj_' + '24'.repeat(16);
  const otherProject = 'prj_' + '35'.repeat(16);
  const name = 'Orchard Notes';
  const command = 'airk workbench --web --project ' + project;
  let releaseCatalog;
  const catalogGate = new Promise(resolve => { releaseCatalog = resolve; });
  let releaseHelper;
  const helperGate = new Promise(resolve => { releaseHelper = resolve; });
  let releaseLate;
  const lateGate = new Promise(resolve => { releaseLate = resolve; });
  let checks = 0;
  await withPage(t, 'agent-settings', async operation => {
    if (operation === 'catalog.page') {
      await catalogGate;
      return { page: { namespace: '43'.repeat(16), revision: 7, continuation: null, items: [
        { kind: 'project', value: { id: project, name } },
        { kind: 'project', value: { id: otherProject, name: 'Tide Charts' } },
      ] } };
    }
    if (operation === 'workbench.capabilities') {
      checks += 1;
      if (checks === 1) {
        await helperGate;
        return new Refusal(409, 'workbench_helper_unavailable', 'refused');
      }
      if (checks === 3) {
        await lateGate;
        return new Refusal(409, 'workbench_helper_unavailable', 'refused');
      }
      return { status: 'capabilities', owner_generation: '25'.repeat(16), clients: [] };
    }
    if (operation === 'service.health') return { observation: { instance: '11'.repeat(16) } };
    return {};
  }, async (browser, calls) => {
    const { press, see, choose } = person(browser);
    const main = 'document.querySelector("main")';
    const button = label => '[...document.querySelectorAll("main button")].find(node => node.textContent.trim() === ' + JSON.stringify(label) + ')';
    const projects = '[...document.querySelectorAll("main select")].find(select => [...select.options].some(option => option.value === ' + JSON.stringify(project) + '))';
    try {
      await see(main + '?.querySelector("h1")?.textContent === "Agent profiles"');
      await see(main + '?.innerText.includes("Loading projects")');
      assert.equal(await browser.evaluate(main + '.querySelectorAll("select").length'), 0);
      releaseCatalog();
      await choose(projects, project);
      await see(main + '?.innerText.includes("Checking Workbench")');
      assert.equal(await browser.evaluate(projects + '.disabled'), false);
      assert.equal(await browser.evaluate(main + '.querySelector(\'a[href*="/workbench/"]\')'), null);
      assert.equal(await browser.evaluate('Boolean(' + button('Copy command') + ')'), false);
      releaseHelper();
      await see(button('Copy command') + '?.disabled === false');
      await see(main + '?.innerText.includes("Keep this terminal open")');
      await browser.evaluate('Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText: async value => { window.copiedProfileCommand = value; } } })');
      await press(button('Copy command'));
      await see('window.copiedProfileCommand === ' + JSON.stringify(command));
      await press(button('Check Workbench again'));
      const link = '/admin/spaces/' + project + '/workbench/search';
      await see('[...document.querySelectorAll("main a")].some(node => node.getAttribute("href") === '
        + JSON.stringify(link) + ' && node.textContent === "Open Workbench")');
      await choose(projects, '');
      await choose(projects, project);
      await see(main + '?.innerText.includes("Checking Workbench")');
      await see('performance.getEntriesByType("resource").filter(entry => entry.name.endsWith("/workbench.capabilities")).length === 2');
      assert.equal(calls.filter(call => call.operation === 'workbench.capabilities').length, 3);
      await choose(projects, '');
      await see(projects + '.value === "" && !' + main + '.innerText.includes("Checking Workbench")');
      releaseLate();
      await see('performance.getEntriesByType("resource").filter(entry => entry.name.endsWith("/workbench.capabilities")).length === 3');
      await browser.evaluate('new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)))');
      assert.equal(await browser.evaluate('Boolean(' + button('Copy command') + ')'), false);
      assert.equal(await browser.evaluate(main + '.querySelector(\'a[href*="/workbench/"]\')'), null);
      assert.deepEqual(calls.filter(call => call.operation === 'workbench.capabilities'), Array.from({ length: 3 }, () =>
        ({ operation: 'workbench.capabilities', body: {}, method: 'POST', intent: '1', project })));
    } finally {
      releaseCatalog();
      releaseHelper();
      releaseLate();
    }
  }, project);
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
      const stopForm = "[...document.querySelectorAll('form.confirm')].find(form => form.querySelector('code')?.textContent === 'stop service')";
      const review = "[...document.querySelectorAll('main button')].find(button => button.textContent === 'Stop the service…')";
      const status = "document.querySelector('[aria-label=\"Service lifecycle\"] [role=\"status\"]')?.textContent";
      const sessions = "window.sessionWitness.sessions.map(session => session?.serviceInstance ?? null)";
      const observeProbe = (probe, condition) => Promise.all([releaseProbe(probe), browser.observed(condition)]);
      await browser.observed("document.querySelector('main')?.textContent.includes('Last observed') && " + review + '?.disabled === false');
      await browser.evaluate(review + '.click()');
      await browser.observed(stopForm);
      assert.deepEqual(await browser.evaluate(sessions), [original]);

      await browser.evaluate("(() => { const form = " + stopForm + "; const input = form.querySelector('input'); input.value = 'stop service'; input.dispatchEvent(new Event('input', { bubbles: true })); })()");
      await browser.observed('!' + stopForm + ".querySelector('button').disabled");
      try {
        await browser.evaluate(stopForm + ".querySelector('button').click()");
        await observeProbe(unavailable, status + "?.includes('Stop outcome unknown. Check service status.') && document.querySelector('main').innerText.includes('Service unavailable at this address.')");

        await observeProbe(originalAvailable, "document.querySelector('main').innerText.includes('The service is running.')");
        assert.equal(await browser.evaluate('window.sessionWitness.currentSession() === window.sessionWitness.sessions[0]'), true);
        assert.equal(await browser.evaluate(review + '.disabled'), true);
        const originalCallCount = calls.filter(call => call.operation === 'service.resources').length;

        await observeProbe(replacementAvailable, status + ' === ' + JSON.stringify('Stop outcome unknown. Check service status. ' + replacement.status));
        assert.equal(nextProbe, probes.length);
        assert.equal(replacementCookie, 'airk_admin=fixture');
        assert.equal(await browser.evaluate('window.sessionWitness.currentSession()'), null);
        assert.deepEqual(await browser.evaluate(sessions), [original, null]);
        assert.equal(await browser.evaluate("!!document.querySelector('main .gate') && !!document.querySelector('#console-navigation [aria-current=page]')"), true);
        assert.equal(await browser.evaluate("document.querySelector('.gate code')?.textContent"), 'airk open');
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
    const review = "[...document.querySelectorAll('main button')].find(button => button.textContent === 'Stop the service…')";
    const user = person(browser);
    await user.press(review);
    await user.see(stopForm);
    try {
      await user.type('(' + stopForm + ").querySelector('input')", 'stop service');
      await user.press('(' + stopForm + ").querySelector('button')");
      await user.see('(' + stopForm + ").querySelector('button[aria-busy=true]')?.textContent==='Stopping AIRK…'");
    } finally { refusal.resolve(new Refusal(409, 'lifecycle_request_in_progress', 'refused')); }
    const receipt = 'document.querySelector(\'[aria-label="Service lifecycle"]\')';
    await browser.observed(receipt + '?.querySelector("[role=status]")?.textContent.trim() === "Stop refused."');
    await browser.observed('document.querySelector("main").innerText.includes("The service is running.")');
    const disclosure = receipt + '.querySelector(".airk-technical-details")';
    assert.equal(await browser.evaluate(disclosure + '.open'), false);
    await user.open(disclosure);
    assert.equal(await browser.evaluate('JSON.parse(' + disclosure + '.querySelector("pre").textContent).output.envelope.error.code'), 'lifecycle_request_in_progress');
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
