// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { once } from 'node:events';
import { createHash } from 'node:crypto';
import { readFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { build } from 'esbuild';
import { browserSkip, browserHarness, closeFixtureServer } from '../../ui/test/browserHarness.mjs';
import { captureFixturePage } from '../../../scripts/ui-review/capture-fixture.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));
const manage = '/admin/spaces/service/manage/';
const bookmark = manage + 'service';
const instance = '21'.repeat(16);
const preparation = '32'.repeat(16);

test('browser Service and recovery keeps the original Stop or Restart with its full navigation', {
  skip: browserSkip,
}, async t => {
  const bundle = await build({ absWorkingDir: root, entryPoints: ['src/main.tsx', 'src/browser.css'],
    bundle: true, write: false, outdir: 'fixture', format: 'esm', platform: 'browser', jsx: 'automatic', jsxImportSource: 'preact' });
  const assets = new Map(bundle.outputFiles.map(file => [file.path.split(/[\\/]/).at(-1), file.contents]));
  const directory = process.env.AIRK_MANAGEMENT_BROWSER_CAPTURES;
  const parity = process.env.AIRK_MANAGEMENT_BROWSER_PARITY === '1';
  const scenes = process.env.AIRK_MANAGEMENT_CAPTURE_SCENES?.split(',');
  const folder = 'C:\\Projects\\Coastal Atlas';
  const indexId = 'idx_' + '24'.repeat(16);
  const binding = '35'.repeat(32);
  const job = '68'.repeat(32);
  const namespace = '57'.repeat(16);
  const date = 1796925600000;
  const scoring = JSON.parse(await readFile(new URL('../../../fixtures/split/i3/cpu-scoring.json', import.meta.url), 'utf8')).status;
  const indexRow = { kind: 'index', value: { id: indexId, name: 'Coastal Atlas', tombstone: false,
    backing: { root: folder, binding }, definition_revision: 1, source_revision: 1, source_import: 'complete' } };
  const replies = {
    'agents.endpoint': { status: 'agent_endpoint', endpoint: { url: 'http://127.0.0.1:9898/mcp', state: 'ready' }, manual: [] },
    'agents.settings': { status: 'agent_settings', document: { schema: 'airk.agent.settings/1', path: 'agent-settings.json',
      exists: true, digest: 'fe'.repeat(32), revision: '12'.repeat(8), section: '', sections: [], problems: [],
      entries: [{ key: 'workbench.records.conversation.capture', kind: 'choice', value: 'outline' },
        { key: 'workbench.records.conversation.retention', kind: 'choice', value: 'days_90' }] } },
    'events.page': { status: 'events', page: { namespace, oldest_sequence: 1, snapshot_through: 1,
      events: [{ kind: 'job_running', job, job_kind: 'index', project: binding, sequence: 1, observed_unix_ms: date }] } },
    'indexes.list': { status: 'projects', page: { revision: 1, projects: [], after: null } },
    'indexes.status': { status: 'tool_result', result: { isError: false, structuredContent: {
      index_state: 'available', health: 'ok', files: 248, semantic_readiness: { state: 'ready' }, freshness: { state: 'idle' },
    } } },
    'requests.list': { status: 'requests', pending: [] },
    'logs.recent': { status: 'logs', page: { records: [{ kind: 'service_started', observed_unix_ms: date }], tail_truncated: false } },
    'scope.defaults': { status: 'workspace_scope_defaults', entries: [
      { folder, index_ids: [indexId], index_set_ids: [], applied_unix_ms: date },
    ] },
    'storage.inventory': { status: 'storage_inventory', inventory: { locations: [{ path: 'C:/Fixture AIRK storage', bytes: 2048, complete: true }] } },
    'workbench.client_inventory': { clients: [{ adapter_id: 'codex', executable: 'C:/Fixture/Codex.exe' }] },
    'workbench.scoring_status': { scoring: { ...scoring, search_enabled: true, verification: 'verified', availability: 'verified' } },
  };
  const calls = [];
  let scenario = 'accepted';
  let observedUnavailable = false;
  let inventoryReads = 0;
  const prefix = '/admin/api/v1/call/';
  const server = createServer(async (request, response) => {
    const path = request.url;
    if (path.startsWith(manage)) {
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
    if (operation === 'workbench.client_inventory') {
      const attempt = ++inventoryReads;
      const clients = attempt > 2 ? [] : [...replies[operation].clients];
      if (attempt === 2) clients.push({ adapter_id: 'claude', executable: 'C:/Fixture/Claude.exe' });
      ok({ clients });
      return;
    }
    if (operation === 'catalog.page') {
      const kind = body.catalog_page.request.kind;
      ok({ status: 'catalog_page', page: { namespace, revision: 1, items: kind === 'indexes' ? [indexRow] : [], continuation: null } });
      return;
    }
    if (operation === 'catalog.detail') {
      ok({ status: 'catalog_detail', detail: { namespace, revision: 1, item: indexRow } });
      return;
    }
    if (operation !== 'service.stop' && operation !== 'service.restart') { ok(replies[operation] ?? {}); return; }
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
  t.after(() => closeFixtureServer(server));
  const browser = await browserHarness();
  t.after(async () => {
    try { await browser.close(); }
    finally { t.diagnostic(JSON.stringify({ browser_ownership: browser.observation })); }
  });
  const origin = 'http://127.0.0.1:' + server.address().port;
  if (directory) t.diagnostic(JSON.stringify({ compiled: Object.fromEntries([...assets].map(([name, value]) =>
    [name, createHash('sha256').update(value).digest('hex')])) }));
  const button = (label, selector = 'main button') => '[...document.querySelectorAll(' + JSON.stringify(selector)
    + ')].find(button => !button.closest("[hidden]") && button.textContent.trim() === ' + JSON.stringify(label) + ')';
  async function click(label, selector) {
    const target = button(label, selector);
    await browser.observed(target + ' && !' + target + '.disabled');
    await browser.evaluate(target + '.click()');
  }
  async function contains(label) {
    const main = 'document.querySelector("main")?.innerText';
    try { await browser.observed(main + '.includes(' + JSON.stringify(label) + ')'); }
    catch (error) { assert.fail('Expected ' + label + ' in the Management page. ' + await browser.evaluate(main) + '\\n' + error.message); }
  }
  async function capture(scene) {
    assert.equal(await browser.evaluate('document.querySelectorAll(".wk-title-bar [role=switch]").length'), 1);
    assert.equal(await browser.evaluate('!!document.querySelector("nav[aria-label]")'), true);
    const contrast = await browser.evaluate(`[...document.querySelectorAll('main [role=group]')].every(group => {
      const selected = group.querySelector('button[aria-pressed=true]');
      const other = group.querySelector('button[aria-pressed=false]');
      if (!selected || !other || !group.getClientRects().length) return true;
      const style = button => {
        const state = getComputedStyle(button);
        return [state.backgroundColor, state.borderColor, state.color, state.fontWeight].join();
      };
      return style(selected) !== style(other);
    })`);
    assert.equal(contrast, true, 'the chosen view remains visually marked after focus moves');
    if (directory && (!scenes || scenes.includes(scene))) t.diagnostic(JSON.stringify({ screenshots: await captureFixturePage(browser, { origin, directory, scene }) }));
  }

  if (parity) {
    for (const [view, text, scene] of [
      ['index-library', 'Coastal Atlas', 'browser-indexes'],
      ['activity', 'Coastal Atlas', 'browser-jobs'],
      ['logs', 'Check recent service logs', 'browser-logs'],
      ['usage', 'Show usage', 'browser-usage'],
      ['agents', 'Agent connections', 'browser-agents'],
      ['agents#agents?view=workspaces', 'Saved folder defaults', 'browser-workspace-saved-defaults'],
      ['records', 'Conversation records', 'browser-records'],
      ['scoring', 'Local scoring is ready', 'browser-scoring'],
      ['storage', 'Storage inventory', 'browser-storage'],
      ['recovery', 'Verification', 'browser-verification'],
    ]) {
      await browser.call('Page.navigate', { url: origin + manage + view });
      await contains(text);
      if (view === 'index-library') await contains('248');
      if (view === 'logs') {
        await click('Check recent service logs');
        await contains('Service started');
      }
      if (view === 'storage') {
        await click('Check storage');
        await contains('C:/Fixture AIRK storage');
      }
      if (view === 'records') assert.equal(await browser.evaluate('document.querySelector("main").innerText.includes("Access by other local programs")'), false);
      if (view.startsWith('agents#')) {
        await contains('Edit ' + folder);
        assert.equal(await browser.evaluate('document.querySelector("nav [aria-current=page]").textContent.trim()'), 'Workspace switching');
      }
      if (view === 'agents') {
        await click('Find installed agents');
        await contains('1 installed agent found.');
      }
      await capture(scene);
      if (view === 'agents') {
        await click('Find installed agents');
        const table = 'document.querySelector(\'table[aria-label="Detected agents"]\')';
        await browser.observed(table + '?.innerText.includes("Claude Code")');
        await contains('2 installed agents found.');
        assert.equal(inventoryReads, 2);
        assert.match(await browser.evaluate(table + '.innerText'), /Not found/);
        assert.doesNotMatch(await browser.evaluate(table + '.innerText'), /Not checked/);
        await capture('browser-agents-installed');
        await click('Find installed agents');
        await contains('No supported agents found');
        assert.equal(inventoryReads, 3);
        await capture('browser-agents-no-installation');
      }
      if (view === 'index-library') {
        await click('Open details');
        await contains('Files: 248');
        await capture('browser-indexes-selected');
      }
      if (view === 'activity') {
        const tabs = '[aria-label="Jobs and logs views"]';
        assert.equal(await browser.evaluate('document.querySelectorAll(' + JSON.stringify(tabs) + ').length'), 1);
        await click('Events');
        await contains('1 event shown');
        await capture('browser-jobs-events');
        await click('Requests');
        await contains('No requests are waiting.');
        await capture('browser-jobs-requests');
      }
    }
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
    if (action === 'restart' && state === 'accepted') {
      await contains('airk service start locally and reload this bookmark');
      await contains('If the endpoint changed, run airk open to reconnect.');
      assert.doesNotMatch(await browser.evaluate('document.querySelector("main").innerText'), /When it is back|service is restarting/);
    }
    if (parity && state === 'unavailable') {
      await contains('Last seen running');
      assert.equal(await browser.evaluate('document.querySelector("main").innerText.includes("The service is running")'), false);
    }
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
