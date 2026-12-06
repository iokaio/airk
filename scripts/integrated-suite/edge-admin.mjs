// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { once } from 'node:events';
import { readFile, writeFile } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { attachPageCdp, cdpCall } from '../../packages/ui/test/browserCdp.mjs';

const [mode, originArg, portArg, outputArg, cliReceipts, cancelRoot, smokeName = 'airk-smoke'] = process.argv.slice(2);
assert.ok(['parity', 'pages'].includes(mode), 'Expected parity or pages.');
const origin = new URL(originArg);
assert.match(origin.origin, /^http:\/\/127\.0\.0\.1:[1-9][0-9]*$/);
assert.equal(originArg, origin.origin);
assert.match(portArg, /^[1-9][0-9]{0,4}$/);
assert.ok(Number(portArg) <= 65535 && portArg !== origin.port);
const debug = 'http://127.0.0.1:' + portArg;
const queries = JSON.parse(await readFile(new URL('./munarium-queries.json', import.meta.url), 'utf8'));
const projectRoute = '/admin/spaces/service/manage/';
const output = outputArg && resolve(outputArg);
const connection = [];
const warnings = [];
const errors = [];
const resultRows = [];
const observation = {};

async function debugJson(path) {
  const reply = await fetch(debug + path, { redirect: 'error', signal: AbortSignal.timeout(5000) });
  assert.ok(reply.ok, 'Edge DevTools endpoint unavailable.');
  return reply.json();
}

async function socket(address, type) {
  const endpoint = new URL(address);
  assert.equal(endpoint.origin, 'ws://127.0.0.1:' + portArg);
  assert.match(endpoint.pathname, new RegExp('^/devtools/' + type + '/[A-Za-z0-9-]+$'));
  const ws = new WebSocket(endpoint.href);
  connection.push(ws);
  await once(ws, 'open', { signal: AbortSignal.timeout(5000) });
  return ws;
}

function onEvent(method, params) {
  if (method === 'Runtime.exceptionThrown') {
    errors.push(params.exceptionDetails?.text ?? 'Uncaught runtime exception');
  } else if (method === 'Runtime.consoleAPICalled' && params.type === 'error') {
    errors.push('Browser console.error (see Edge DevTools)');
  } else if (method === 'Log.entryAdded' && params.entry?.level === 'warning') {
    warnings.push(params.entry.source);
  }
}

const describe = value => JSON.stringify(value);
const route = page => origin.origin + projectRoute + page;
const tool = 'airk_find_code';
const args = { query: queries.symbols.find(row => row.id === 'function').name, response_mode: 'full' };

async function attach() {
  const info = await debugJson('/json/version');
  assert.match(info.Browser + ' ' + info['User-Agent'], /Edg(e)?\/|Microsoft Edge/i, 'DevTools must belong to Edge.');
  const browser = cdpCall(await socket(info.webSocketDebuggerUrl, 'browser'), observation);
  const targets = await debugJson('/json/list');
  const matching = targets.filter(row => row.type === 'page' && URL.parse(row.url)?.origin === origin.origin &&
    URL.parse(row.url).pathname.startsWith(projectRoute));
  const target = matching.find(row => row.url === route('overview')) ?? matching[0];
  assert.ok(target, 'Run airk open --page overview into this Edge profile first.');
  const call = await attachPageCdp(await socket(target.webSocketDebuggerUrl, 'page'), observation, browser, target, onEvent);
  await call('Runtime.enable');
  await call('Log.enable');
  return call;
}

let call;
async function evaluate(expression) {
  const reply = await call('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true });
  assert.ok(!reply.exceptionDetails, reply.exceptionDetails?.text ?? 'Browser action failed.');
  return reply.result.value;
}

async function observe(condition) {
  await evaluate('new Promise((done, fail) => { const deadline = performance.now()+7000;' +
    'const check=()=>{if (' + condition + ') done(true);else if(performance.now()>=deadline) ' +
    'fail(new Error("DOM observation deadline"));else requestAnimationFrame(check);};check(); })');
}

async function readI3(operation, request) {
  const packet = await evaluate('(async () => {' +
    ' if(location.origin !== ' + describe(origin.origin) + ') throw new Error("AIRK origin changed");' +
    ' const reply=await fetch(' + describe('/admin/api/v1/call/' + operation) + ', {' +
    ' method:"POST", redirect:"error", credentials:"same-origin", headers:{"Content-Type":"application/json","X-AIRK-Request":"1"},' +
    ' body:' + describe(describe(request)) + ', signal:AbortSignal.timeout(25000) });' +
    ' return {status:reply.status,body:await reply.json()}; })()');
  assert.equal(packet.status, 200, operation + ' HTTP status');
  assert.equal(packet.body.ok, true, operation + ' I3 result');
  return packet;
}

async function catalog(kind) {
  const request = { catalog_page: { request: {
    kind, index_id: null, project_id: null, after: null, expected_catalog_revision: null, limit: 32, max_bytes: 49152,
  } } };
  const page = (await readI3('catalog.page', request)).body.result.page;
  assert.ok(!page.continuation, 'Catalog has additional pages. Use the dedicated fresh installation.');
  return page;
}

async function scopeMunarium() {
  const indexes = await catalog('indexes');
  const match = indexes.items.filter(row => row.kind === 'index' && row.value.name === 'munarium');
  assert.equal(match.length, 1, 'Expected one munarium index.');
  const indexId = match[0].value.id;
  assert.match(indexId, /^idx_[a-f0-9]{32}$/);
  const grant = { admin_scope_grant: { selection: {
    namespace: indexes.namespace, expected_catalog_revision: indexes.revision,
    index_ids: [indexId], project_ids: [],
  } } };
  await readI3('search.select_scope', grant);
  return { indexId, grant };
}

function readRequest(name, arguments_) {
  return { tools_call: { tool: name, arguments: arguments_, selection: 'admin', response_mode: 'full', usage_client: 'unknown' } };
}

async function collectParity() {
  const { indexId, grant } = await scopeMunarium();
  const request = readRequest(tool, args);
  const i3 = await readI3('search.call', request);
  console.log(describe({ index_id: indexId, tool, arguments: args, grant, request, i3 }));
}

async function step(id, action) {
  const started = performance.now();
  const row = { id };
  try { Object.assign(row, { verdict: 'PASS', evidence: await action() }); }
  catch (error) { Object.assign(row, { verdict: 'FAIL', reason: String(error) }); }
  row.elapsed_ms = Math.round(performance.now() - started);
  resultRows.push(row);
}

async function screenshot(page, filename = page) {
  await call('Page.navigate', { url: route(page) });
  await observe('location.href === ' + describe(route(page)) + ' && !!document.querySelector("main h1, h1") && ' +
    '!!document.querySelector("a[href$=\\"/manage/service\\"]")');
  await evaluate('document.fonts.ready.then(() => true)');
  await snap(filename);
}

async function snap(filename) {
  const shot = await call('Page.captureScreenshot', { format: 'png' });
  await writeFile(join(output, filename + '.png'), Buffer.from(shot.data, 'base64'), { flag: 'wx' });
}

async function labelInput(name, value) {
  const node = '[...document.querySelectorAll("label")].find(el => el.textContent.trim().startsWith(' +
    describe(name) + '))?.querySelector("input")';
  await observe('!!(' + node + ')');
  await evaluate('(()=>{const input=' + node + ';input.value=' + describe(value) +
    ';input.dispatchEvent(new Event("input",{bubbles:true}));})()');
}

async function press(name) {
  const node = '[...document.querySelectorAll("button")].find(el => el.textContent.trim()===' + describe(name) + ')';
  await observe('!!(' + node + ') && !(' + node + ').disabled');
  await evaluate(node + '.click()');
}

async function validateDashboard() {
  const health = JSON.parse(await readFile(join(cliReceipts, '1.5-health.stdout.txt'), 'utf8'));
  const status = JSON.parse(await readFile(join(cliReceipts, '1.5-status.stdout.txt'), 'utf8'));
  const inventory = JSON.parse(await readFile(join(cliReceipts, '1.5-inventory.stdout.txt'), 'utf8'));
  const current = (await readI3('service.health', 'health')).body.result.observation;
  const locations = await readI3('storage.inventory', { storage_inventory: {} });
  assert.equal(status.service.state, 'running');
  for (const key of ['version', 'instance', 'process_id', 'executable_sha256']) assert.equal(current[key], health.observation[key], key);
  const stable = entries => entries.map(({ kind, path }) => [kind, path]).sort();
  assert.deepEqual(stable(locations.body.result.inventory.locations), stable(inventory.inventory.locations));
  return { health: current, inventory: locations.body.result.inventory, compared: 'installation, process, storage kinds and paths' };
}

async function reviewCancel() {
  const before = await catalog('indexes');
  for (const name of ['munarium', smokeName]) {
    assert.equal(before.items.filter(row => row.kind === 'index' && row.value.name === name).length, 1, name);
  }
  await labelInput('Primary root', cancelRoot);
  await labelInput('Name', 'integration-review-only');
  await press('Review setup');
  await observe('document.body.innerText.includes("Primary root") && [...document.querySelectorAll("button")].some(el=>el.textContent.trim()==="Create index")');
  await snap('index-library-review');
  // Navigating away drops the pending review; no Apply or Create is clicked.
  await call('Page.navigate', { url: route('overview') });
  await observe('location.href===' + describe(route('overview')) + ' && !!document.querySelector("h1")');
  const after = await catalog('indexes');
  assert.deepEqual(after, before);
  return { revision: after.revision, indexes: after.items.map(row => row.value.name) };
}

async function searchUI(query, filename) {
  await call('Page.navigate', { url: route('search') });
  const item = '[...document.querySelectorAll("fieldset label")].find(el => el.textContent.trim()==="munarium")?.querySelector("input")';
  await observe('!!(' + item + ') && !(' + item + ').disabled');
  await evaluate(item + '.click()');
  await press('Use selected sources');
  await observe('document.body.innerText.includes("Applied scope:")');
  await labelInput('Query', query.query);
  await press('Search');
  await observe('[...document.querySelectorAll("summary")].some(el=>el.textContent==="Complete original native response")');
  await snap(filename);
  const original = await evaluate('[...document.querySelectorAll("summary")].find(el=>el.textContent==="Complete original native response").parentElement.querySelector("pre").textContent');
  const envelope = JSON.parse(original);
  const body = envelope.structuredContent ?? JSON.parse(envelope.content[0].text);
  const packet = body.members?.[0]?.result ?? body;
  const hits = packet.structuredContent?.hits ?? packet.hits;
  assert.ok(hits?.some(row => row.citation.path === query.path), 'Expected cited source missing: ' + query.path);
  const cli = JSON.parse(await readFile(join(cliReceipts, filename + '.stdout.txt'), 'utf8'));
  const expected = cli.structuredContent ?? JSON.parse(cli.content[0].text);
  const key = ({ citation }) => [citation.path, citation.start_line, citation.end_line, citation.content_hash];
  assert.deepEqual(hits.map(key), expected.hits.map(key), 'CLI and Admin ordered citations differ.');
  const opener = '[...document.querySelectorAll("a,button")].find(el=>/open (source|citation|location)/i.test(el.textContent))';
  assert.ok(await evaluate('!!(' + opener + ')'), 'Search page exposes citation details but no citation opener.');
  await evaluate(opener + '.click()');
  return { query: query.query, citations: hits.map(key) };
}

async function visitPages() {
  assert.ok(output && cliReceipts && cancelRoot, 'pages requires OUTPUT CLI_RECEIPTS CANCEL_ROOT.');
  for (const page of ['overview','service','storage','logs','recovery']) {
    await step('5.1-' + page, () => screenshot(page));
  }
  await step('5.1-agreement', validateDashboard);
  await step('5.2-library', () => screenshot('index-library'));
  await step('5.2-cancel', reviewCancel);
  await step('5.3-search', () => screenshot('search'));
  for (const query of queries.search.filter(row => ['identifier', 'config'].includes(row.id))) {
    await step('5.3-' + query.id, () => searchUI(query, 'admin-search-' + query.id));
  }
  await step('5.4-status', async () => {
    await screenshot('scoring');
    await observe('document.body.innerText.includes("Search reranking")');
    const packet = await readI3('workbench.scoring_status', {});
    assert.equal(packet.body.result.scoring.search_enabled, true);
    return packet;
  });
  resultRows.push({ id: '5.4-toggle', verdict: 'SKIPPED', elapsed_ms: 0,
    reason: 'This Admin page displays status. The CLI and VS Code own the scoring changes.' });
  await step('5.5', async () => {
    await screenshot('help');
    await labelInput('Filter topics and tools', 'search');
    await observe('[...document.querySelectorAll(".help-list button")].some(el=>/search/i.test(el.textContent))');
    await snap('help-filter');
  });
  for (const page of ['records', 'usage', 'agents']) await step('5.6-' + page, () => screenshot(page));
  await step('5.6-console', () => assert.deepEqual(errors, []));
  console.log(JSON.stringify({ origin: origin.origin, results: resultRows, errors, warnings, cdp: observation }, null, 2));
  if (resultRows.some(row => row.verdict === 'FAIL')) process.exitCode = 1;
}

try {
  call = await attach();
  if (mode === 'parity') await collectParity();
  else await visitPages();
} finally {
  for (const ws of connection) ws.close();
}
