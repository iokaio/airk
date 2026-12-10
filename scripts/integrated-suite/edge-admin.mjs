// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { once } from 'node:events';
import { readFile } from 'node:fs/promises';
import { attachPageCdp, cdpCall } from '../../packages/ui/test/browserCdp.mjs';

const [mode, originArg, portArg] = process.argv.slice(2);
assert.equal(mode,'parity','Expected parity');
const origin = new URL(originArg);
assert.match(origin.origin, /^http:\/\/127\.0\.0\.1:[1-9][0-9]*$/);
assert.equal(originArg, origin.origin);
assert.match(portArg, /^[1-9][0-9]{0,4}$/);
assert.ok(Number(portArg) <= 65535 && portArg !== origin.port);
const debug = 'http://127.0.0.1:' + portArg;
const queries = JSON.parse(await readFile(new URL('./munarium-queries.json', import.meta.url), 'utf8'));
const projectRoute = '/admin/spaces/service/manage/';
const connection = [];
const warnings = [];
const errors = [];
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

try {
  call = await attach();
  await collectParity();
  assert.deepEqual(errors, [], 'Admin console reported an error during read parity');
} finally {
  for (const ws of connection) ws.close();
}
