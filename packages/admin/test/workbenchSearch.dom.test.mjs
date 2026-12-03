// SPDX-License-Identifier: Apache-2.0
// The bundled Admin host, served over loopback under the I3 CSP with synthetic native replies.
import assert from 'node:assert/strict';
import test from 'node:test';
import { createHash } from 'node:crypto';
import { createServer } from 'node:http';
import { once } from 'node:events';
import { readFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import { build } from 'esbuild';
import { browserAvailable, browserHarness } from '../../ui/test/browserHarness.mjs';
import { describe, indexes, project, query, respond, settlement, workspace, worksheet } from '../../ui/test/fixtures/workbenchSearch.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));
const cspFixture = JSON.parse(await readFile(new URL('../../../fixtures/split/i3/headers.json', import.meta.url)));
const digest = bytes => 'sha256-' + createHash('sha256').update(bytes).digest('base64');
const app = (await build({ absWorkingDir: root, entryPoints: ['src/main.tsx'], bundle: true, write: false,
  platform: 'browser', format: 'esm', jsx: 'automatic', jsxImportSource: 'preact' })).outputFiles[0].contents;
const instrument = 'window.violations=[];window.detailResponses=0;addEventListener("securitypolicyviolation",e=>window.violations.push(e.violatedDirective));const original=window.fetch;window.fetch=async (...args)=>{const reply=await original(...args);if(String(args[0]).endsWith("workbench.record.details")){await reply.clone().text();window.detailResponses++;}return reply;};\n';
const javascript = Buffer.concat([Buffer.from(instrument), app]);
const stylesheet = (await build({ absWorkingDir: root, entryPoints: ['src/app.css'], bundle: true, write: false })).outputFiles[0].contents;
const shell = (await readFile(new URL('../src/index.html', import.meta.url), 'utf8'))
  .replace('{{APP_CSS}}', '/admin/assets/test.css').replace('{{APP_CSS_SRI}}', digest(stylesheet))
  .replace('{{APP_JS}}', '/admin/assets/test.js').replace('{{APP_JS_SRI}}', digest(javascript));
const envelope = (operation, result) => JSON.stringify({ schema: 'airk-admin/1', operation, ok: true, result });

const projectBase = '/admin/spaces/' + project;
const records = projectBase + '/workbench/records';
const transferGuidance = 'Export and import records from the CLI (airkctl records export or import) or VS Code.';
const missing = 'prj_' + 'bb'.repeat(16);
const unindexed = 'prj_' + 'cc'.repeat(16);
const record = { class: 'decision', id: '77'.repeat(16) };
const expected = { index_id: indexes[0].id, ref: record };
const policyKey = 'workbench.records.decision.retention';
const role = await readFile(new URL('../../../fixtures/workbench-v2/architect/steps.md', import.meta.url), 'utf8');
const prose = role.split(/\r?\n/).find(line => line.startsWith('3. Save the recommendation.'))
  + ' <img src=x onerror="window.untrusted=true">';

test('browser Workbench retains search through explicit indexing, opens the indexed cell, and curates locally', {
  skip: browserAvailable ? false : 'Edge is unavailable.',
}, async t => {
  let indexed = false;
  const path = '/admin/spaces/' + project + '/workbench/search';
  const calls = [];
  const server = createServer(async (req, res) => {
    if (req.url === path) {
      res.writeHead(200, Object.fromEntries(cspFixture.kinds.shell)).end(shell);
      return;
    }
    if (req.url === '/admin/assets/test.js' || req.url === '/admin/assets/test.css') {
      const js = req.url.endsWith('.js');
      res.writeHead(200, { 'Content-Type': js ? 'application/javascript' : 'text/css' }).end(js ? javascript : stylesheet);
      return;
    }
    if (req.method !== 'POST') { res.writeHead(404).end(); return; }
    const chunks = [];
    for await (const chunk of req) chunks.push(chunk);
    const request = JSON.parse(Buffer.concat(chunks).toString());
    const operation = req.url.split('/').at(-1);
    calls.push({ operation, request, url: req.url, csrf: req.headers['x-airk-csrf'], cookie: req.headers.cookie, origin: req.headers.origin });
    const data = respond(operation, request, indexed);
    res.writeHead(200, Object.fromEntries(cspFixture.kinds.api)).end(envelope(operation, data));
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  t.after(() => new Promise(resolve => server.close(resolve)));
  const browser = await browserHarness();
  t.after(async () => {
    try { await browser.close(); }
    finally { t.diagnostic(JSON.stringify({ browser_ownership: browser.observation })); }
  });
  await browser.call('Emulation.setDeviceMetricsOverride', { width: 320, height: 730, deviceScaleFactor: 1, mobile: false });
  await browser.call('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: 'dark' }] });
  const origin = 'http://127.0.0.1:' + server.address().port;
  await browser.call('Network.setCookie', { name: 'test-ambient-cookie', value: 'fixture-only', url: origin });
  await browser.call('Page.navigate', { url: origin + path });
  await browser.observed('document.querySelector(".wb-search h1")?.textContent==="AIRK Workbench"');
  assert.equal(await browser.evaluate('location.pathname'), path);
  assert.equal(await browser.evaluate('location.hash'), '');
  assert.deepEqual(calls.map(call => call.operation), ['project.describe']);
  assert.deepEqual(calls[0].request, {});
  const buttons = (label, scope = 'document') => '[...' + scope + '.querySelectorAll("button")].filter(b=>b.textContent.trim()===' + JSON.stringify(label) + ')';
  const click = async label => browser.evaluate(buttons(label) + '.find(b=>b.getBoundingClientRect().width).click()');
  const key = async (name, code) => {
    await browser.call('Input.dispatchKeyEvent', { type: name === 'Enter' ? 'keyDown' : 'rawKeyDown',
      key: name, code: name, windowsVirtualKeyCode: code, ...(name === 'Enter' ? { text: '\r' } : {}) });
    await browser.call('Input.dispatchKeyEvent', { type: 'keyUp', key: name, code: name, windowsVirtualKeyCode: code });
  };

  await browser.evaluate('document.querySelector(".wb-guides summary").focus()');
  await key('Enter', 13);
  await browser.observed('document.querySelector(".wb-guides").open');
  await click('Use Developer search');
  assert.equal(await browser.evaluate('document.activeElement.id'), 'wb-query');
  assert.equal(await browser.evaluate('document.querySelector("#wb-query").value'), query);
  await click('Choose workspace folder');
  await browser.observed(buttons('Home: Fixture workspace') + '.length');
  await click('Home: Fixture workspace');
  await browser.observed('document.querySelector(".picker input[type=text]").value===' + JSON.stringify(workspace));
  assert.equal(await browser.evaluate(buttons('escape', 'document.querySelector(".picker")') + '.length'), 0);
  assert.equal(await browser.evaluate(buttons('foreign', 'document.querySelector(".picker")') + '.length'), 0);
  await click('Use this folder');
  await browser.observed('!document.querySelector(".picker")');
  await browser.evaluate('document.querySelector("#wb-query").focus()');
  await key('Tab', 9);
  assert.equal(await browser.evaluate('document.activeElement.type'), 'submit');
  assert.equal(await browser.evaluate('getComputedStyle(document.activeElement).outlineStyle'), 'solid');
  await key('Enter', 13);
  await browser.observed('document.querySelector(".wb-status").textContent.includes("Partial coverage")');
  assert.deepEqual(await browser.evaluate('[...document.querySelectorAll("#wb-missing+ul strong")].map(e=>e.textContent)'), ['payments']);
  assert.match(await browser.evaluate('document.querySelector(".wb-citations").textContent'), /write_payout_row[\s\S]*reads_v1_payout/);
  assert.match(await browser.evaluate('document.querySelector(".wb-citations").textContent'), /<img src=x/);
  assert.equal(await browser.evaluate('document.querySelector(".wb-citations img")'), null);
  const firstReads = calls.filter(call => call.operation === 'search.call').map(call => call.request.method.tools_call);
  assert.deepEqual(firstReads.map(read => read.tool), ['find_code', 'document_facts']);
  assert.equal(firstReads[0].arguments.query, query);
  assert.equal(firstReads[1].arguments.name, query);
  assert.ok(firstReads.every(read => read.selection === 'admin' && read.response_mode === 'full'));
  assert.deepEqual(firstReads[0].arguments.index_ids, indexes.slice(0, 2).map(index => index.id));

  await click('Index this folder');
  await browser.observed('[...document.querySelectorAll("label")].some(l=>l.textContent.includes("Primary root (the folder to index)")&&l.querySelector("input")?.value===' + JSON.stringify(indexes[2].root) + ')');
  assert.equal(await browser.evaluate('location.pathname'), path);
  assert.equal(calls.some(call => call.operation.endsWith('_apply') || call.operation === 'jobs.enqueue'), false);
  // The explicit Index Library review is intentionally outside this route.
  // The synthetic service now reports the third index as having been created.
  indexed = true;
  await click('Return to project');
  await browser.observed('document.querySelector(".wb-project-coverage").textContent.includes("Payments")');
  await browser.observed('document.querySelector("#wb-query")?.value===' + JSON.stringify(query));
  await browser.evaluate('document.querySelector("#wb-query").focus()');
  await key('Enter', 13);
  await browser.observed('document.querySelector(".wb-status").textContent.includes("Complete coverage")');
  assert.equal(await browser.evaluate('document.querySelector("#wb-missing")'), null);
  await browser.evaluate('[...document.querySelectorAll(".wb-citation")].find(card=>card.textContent.includes("Payouts!D18")).querySelector("button").focus()');
  await key('Enter', 13);
  await browser.observed('document.querySelector(".wb-viewer pre")?.textContent===' + JSON.stringify(settlement));
  assert.equal(await browser.evaluate('document.activeElement?.id'), 'wb-viewer-title');
  const lastRead = calls.filter(call => call.operation === 'search.call').at(-1).request.method.tools_call;
  assert.equal(lastRead.tool, 'read_file');
  assert.deepEqual(lastRead.arguments, { path: 'Payments.xlsx', revision: indexes[2].publication.token,
    start_line: 2, end_line: 2, follow_moves: false, max_bytes: 8192, known_hash: worksheet.citation.content_hash,
    project_ids: [project], index_ids: [indexes[2].id] });
  await key('Escape', 27);
  await browser.observed('!document.querySelector(".wb-viewer") && document.activeElement.textContent==="Open citation"');
  const beforeCuration = calls.length;
  for (const label of ['Add to context', 'Pin to brief']) {
    await browser.evaluate('[...document.querySelectorAll(".wb-citation")].find(card=>card.textContent.includes("Payouts!D18")).querySelectorAll("button")[' + (label === 'Add to context' ? 1 : 2) + '].click()');
  }
  await click('Context');
  await browser.observed('document.querySelector(".wb-citations").textContent.includes("Payouts!D18")');
  await click('Brief');
  await browser.observed('document.querySelector(".wb-citations").textContent.includes("Payouts!D18")');
  assert.equal(calls.length, beforeCuration);
  await browser.evaluate(buttons('Records', 'document.querySelector(".wb-activities")') + '[0].click()');
  await browser.observed('document.querySelector(\'[aria-label="Record transfer"]\')?.textContent.includes(' + JSON.stringify(transferGuidance) + ')');
  assert.equal(await browser.evaluate('document.querySelector(\'[aria-label="Record transfer"]\').querySelector("button, form, input, a[download]")'), null);
  assert.equal(calls.length, beforeCuration);
  assert.equal(await browser.evaluate('innerWidth === 320 && document.documentElement.scrollWidth === document.documentElement.clientWidth'), true);
  assert.equal(await browser.evaluate('getComputedStyle(document.body).backgroundColor'), 'rgb(22, 24, 29)');
  await browser.call('Emulation.setEmulatedMedia', { features: [{ name: 'forced-colors', value: 'active' }] });
  assert.equal(await browser.evaluate('matchMedia("(forced-colors: active)").matches'), true);
  await browser.evaluate('document.querySelector(".wb-activities [aria-current]").focus()');
  assert.equal(await browser.evaluate('getComputedStyle(document.activeElement).outlineStyle'), 'solid');
  assert.deepEqual(await browser.evaluate('window.violations'), []);
  assert.ok(calls.every(call => call.csrf === undefined && call.cookie === undefined && call.origin === origin));
  assert.ok(calls.every(call => !call.url.includes('Payments.xlsx') && !call.url.includes('session') && !call.url.includes('select_scope')));
  assert.ok(calls.filter(call => call.operation === 'search.call').every(call =>
    call.url === '/admin/api/v1/spaces/' + project + '/call/search.call' && call.request.selection.project_ids[0] === project));
  assert.ok(calls.every(call => !call.operation.includes('agent')));
});

const page = disclosure => ({
  schema: 'airk.workbench.read-work/1',
  result: {
    status: 'found', view: 'detail', disclosure, ref: record, references: [], next_cursor: null,
    record: { title: 'Decision', decision_owner: 'Maya', citations: [], locator: null,
      full_text: disclosure === 'full_text' ? { body: { class: 'decision', text: prose } } : null },
  },
});

test('direct project bookmarks show approved metadata and fetch one record only on explicit expansion', {
  skip: browserAvailable ? false : 'Edge is unavailable.',
}, async t => {
  const calls = [];
  let moved = false, holdDetail, detailArrived;
  let origin;
  const server = createServer(async (req, res) => {
    if (req.method === 'GET' && req.url.startsWith('/admin/spaces/')) {
      res.writeHead(200, Object.fromEntries(cspFixture.kinds.shell)).end(shell);
      return;
    }
    if (req.url === '/admin/assets/test.js' || req.url === '/admin/assets/test.css') {
      const js = req.url.endsWith('.js');
      res.writeHead(200, { 'Content-Type': js ? 'application/javascript' : 'text/css' }).end(js ? javascript : stylesheet);
      return;
    }
    if (req.method !== 'POST') { res.writeHead(404).end(); return; }
    const packets = [];
    for await (const chunk of req) packets.push(chunk);
    const request = JSON.parse(Buffer.concat(packets).toString());
    const operation = req.url.split('/').at(-1);
    calls.push({ operation, request, url: req.url, origin: req.headers.origin,
      cookie: req.headers.cookie, csrf: req.headers['x-airk-csrf'] });
    const ok = result => res.writeHead(200, Object.fromEntries(cspFixture.kinds.api))
      .end(JSON.stringify({ schema: 'airk-admin/1', ok: true, operation, result }));
    if (operation === 'project.describe') {
      if (req.url.includes(missing)) return ok({ state: 'not_found', project_id: missing });
      if (req.url.includes(unindexed)) return ok(describe([], { state: 'unindexed', project_id: unindexed, name: 'Unindexed fixture' }));
      return ok(moved ? describe([{ ...indexes[0], root: 'C:\\Moved\\Exporter' }, indexes[1]], { name: 'Moved developer fixtures' }) : describe());
    }
    if (operation === 'search.call') {
      const packet = page('titles_only');
      return ok({ status: 'tool_result', result: { content: [{ type: 'text', text: JSON.stringify(packet) }],
        structuredContent: packet, isError: false } });
    }
    if (operation === 'workbench.record.details') {
      if (detailArrived) {
        await new Promise(resolve => { holdDetail = resolve; detailArrived(); detailArrived = undefined; });
      }
      return ok(page('full_text'));
    }
    if (operation === 'workbench.capabilities') {
      return res.writeHead(409, Object.fromEntries(cspFixture.kinds.api)).end(JSON.stringify({ schema: 'airk-admin/1', ok: false,
        error: { code: 'workbench_helper_unavailable', class: 'refused', retryable: false } }));
    }
    if (operation === 'agents.settings') return ok({ status: 'agent_settings', document: {
      schema: 'airk.agent.settings/1', path: 'C:\\fixture\\settings', exists: true, section: '', revision: '1234',
      digest: '5678', sections: [], problems: [], entries: [{ key: policyKey, group: 'Workbench', kind: 'choice',
        choices: ['days_90', 'until_removed'], default: 'days_90', value: 'days_90', stored: false,
        global_only: true, description: 'Decision retention.' }],
    } });
    return ok(respond(operation, request));
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  origin = 'http://127.0.0.1:' + server.address().port;
  t.after(() => { holdDetail?.(); return new Promise(resolve => server.close(resolve)); });
  const browser = await browserHarness();
  t.after(async () => {
    try { await browser.close(); }
    finally { t.diagnostic(JSON.stringify({ browser_ownership: browser.observation })); }
  });
  const go = path => browser.call('Page.navigate', { url: origin + path });
  const noProse = async () => assert.equal(await browser.evaluate('document.body.textContent.includes("Save the recommendation.")'), false);
  const click = label => browser.evaluate('[...document.querySelectorAll("button")].find(node=>node.textContent.trim()===' + JSON.stringify(label) + ').click()');
  const details = () => calls.filter(call => call.operation === 'workbench.record.details');
  const space = async () => {
    await browser.call('Input.dispatchKeyEvent', { type: 'keyDown', key: ' ', code: 'Space', windowsVirtualKeyCode: 32, text: ' ' });
    await browser.call('Input.dispatchKeyEvent', { type: 'keyUp', key: ' ', code: 'Space', windowsVirtualKeyCode: 32 });
  };

  await browser.call('Emulation.setDeviceMetricsOverride', { width: 320, height: 730, deviceScaleFactor: 1, mobile: false });
  await browser.call('Emulation.setEmulatedMedia', { features: [{ name: 'forced-colors', value: 'active' }] });
  const bookmark = records + '/' + record.id;
  await go(bookmark);
  await browser.observed('document.body.textContent.includes("Record list not available yet.")');
  assert.equal(await browser.evaluate('location.pathname'), bookmark);
  assert.equal(await browser.evaluate('document.querySelector(".wb-lookup")'), null);
  assert.deepEqual(calls.map(call => call.operation), ['project.describe']);

  await go(records);
  await browser.observed('document.querySelector("#project-records")');
  assert.match(await browser.evaluate('document.body.textContent'), /Recently opened/);
  assert.ok((await browser.evaluate('document.body.textContent')).includes(transferGuidance));
  assert.deepEqual(calls.map(call => call.operation), ['project.describe', 'project.describe']);
  await browser.evaluate('[...document.querySelectorAll("summary")].find(node=>node.textContent==="Look up a known record ID").click()');
  await browser.evaluate('const id=document.querySelector(".wb-lookup input");id.value=' + JSON.stringify(record.id)
    + ';id.dispatchEvent(new Event("input",{bubbles:true}));');
  await browser.observed('!document.querySelector(".wb-lookup button").disabled');
  await click('Find record');
  await browser.observed('document.querySelector(".wb-citation h3")?.textContent==="Decision"');
  await noProse();
  assert.equal(details().length, 0);
  assert.deepEqual(calls.at(-1).request.method.tools_call.arguments, { ref: record, view: 'detail' });
  assert.equal(calls.at(-1).url, '/admin/api/v1/spaces/' + project + '/call/search.call');
  await browser.evaluate('document.querySelector(".wb-citation h3 a").click()');
  await browser.observed('location.pathname.endsWith(' + JSON.stringify(record.id) + ') && document.querySelector(".wb-disclosure input")');
  await noProse();
  assert.equal(details().length, 0);

  await browser.evaluate('[...document.querySelectorAll("button")].find(node=>node.textContent==="Refresh project").focus()');
  await browser.call('Input.dispatchKeyEvent', { type: 'rawKeyDown', key: 'Tab', code: 'Tab', windowsVirtualKeyCode: 9 });
  await browser.call('Input.dispatchKeyEvent', { type: 'keyUp', key: 'Tab', code: 'Tab', windowsVirtualKeyCode: 9 });
  assert.equal(await browser.evaluate('document.activeElement === document.querySelector(".wb-disclosure input")'), true);
  assert.equal(await browser.evaluate('getComputedStyle(document.activeElement).outlineStyle'), 'solid');
  assert.equal(await browser.evaluate('innerWidth === 320 && document.documentElement.scrollWidth === document.documentElement.clientWidth'), true);
  const arrived = new Promise(resolve => { detailArrived = resolve; });
  await space();
  await Promise.race([arrived, once(server, 'close', { signal: AbortSignal.timeout(5000) })]);
  assert.equal(details().length, 1);
  assert.deepEqual(details()[0].request, expected);
  await space();
  holdDetail();
  await browser.observed('window.detailResponses===1 && !document.querySelector(".wb-disclosure input").checked');
  await noProse();

  await space();
  await browser.observed('document.querySelector(".wb-record-text")?.textContent.includes("Save the recommendation.")');
  assert.equal(details().length, 2);
  assert.ok(details().every(call => call.url === '/admin/api/v1/spaces/' + project + '/call/workbench.record.details'));
  assert.equal(await browser.evaluate('document.querySelector(".wb-record-text img")'), null);
  assert.equal(await browser.evaluate('[...Object.values(localStorage),...Object.values(sessionStorage)].some(value=>String(value).includes("Save the recommendation."))'), false);
  assert.deepEqual(await browser.evaluate('window.violations'), []);

  await browser.call('Page.reload');
  await browser.observed('document.querySelector(".wb-disclosure input")');
  assert.equal(details().length, 2);
  await noProse();
  await browser.observed('localStorage.getItem("airk.browser.locations.' + project + '") !== null');
  moved = true;
  await browser.call('Page.reload');
  await browser.observed('document.querySelector(".wb-project-coverage")?.textContent.includes("A project folder moved")');
  assert.equal(await browser.evaluate('location.pathname'), records + '/' + record.id);
  assert.match(await browser.evaluate('document.querySelector(".wb-project-coverage").textContent'), /Moved developer fixtures/);
  assert.equal(details().length, 2);

  await go(projectBase + '/manage/agent-settings');
  await browser.observed('document.body.textContent.includes(' + JSON.stringify(policyKey) + ')');
  assert.match(await browser.evaluate('document.body.textContent'), /Change this in the CLI or VS Code/);
  assert.equal(await browser.evaluate('[...document.querySelectorAll("button")].some(button=>button.textContent.includes("Apply"))'), false);
  await go(projectBase + '/workbench/compose');
  await browser.observed('document.body.textContent.includes("airkctl workbench open --project")');
  assert.equal(calls.at(-1).operation, 'workbench.capabilities');

  const start = calls.length;
  const missingPath = '/admin/spaces/' + missing + '/manage/overview';
  await go(missingPath);
  await browser.observed('document.body.textContent.includes("Project space not found")');
  assert.equal(await browser.evaluate('location.pathname'), missingPath);
  assert.deepEqual(calls.slice(start).map(call => call.operation), ['project.describe']);
  await go('/admin/spaces/' + unindexed + '/workbench/search');
  await browser.observed('document.body.textContent.includes("This project is unindexed.")');
  assert.equal(await browser.evaluate('document.querySelector("#wb-query")'), null);
  assert.ok(calls.every(call => call.cookie === undefined && call.csrf === undefined && call.origin === origin));
  assert.ok(calls.every(call => !call.operation.includes('_apply') && !call.operation.includes('prepare_turn')));
  assert.deepEqual(await browser.evaluate('window.violations'), []);
});
