// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { once } from 'node:events';
import { readFile } from 'node:fs/promises';
import { attachPageCdp, cdpCall, redactBrowserAddresses } from '../../packages/ui/test/browserCdp.mjs';
import { person } from '../../packages/admin/test/person.mjs';
import { workbenchExpressionJourney } from '../ui-review/workbench-steps.mjs';

const [mode, originArg, portArg] = process.argv.slice(2);
assert.ok(['evidence', 'expression'].includes(mode), 'Expected evidence or expression');
const origin = new URL(originArg);
assert.match(origin.origin, /^http:\/\/127\.0\.0\.1:[1-9][0-9]*$/);
assert.equal(originArg, origin.origin);
assert.match(portArg, /^[1-9][0-9]{0,4}$/);
assert.ok(Number(portArg) <= 65535 && portArg !== origin.port);
const debug = 'http://127.0.0.1:' + portArg;
const queries = JSON.parse(await readFile(new URL('./munarium-queries.json', import.meta.url), 'utf8'));
const pages = '/admin/';
const connection = [];
const warnings = [];
const errors = [];
const observation = {};

async function debugJson(path) {
  const reply = await fetch(debug + path, { redirect: 'error', signal: AbortSignal.timeout(5000) });
  assert.ok(reply.ok, 'Chromium DevTools endpoint unavailable.');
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
    errors.push(redactBrowserAddresses(params.exceptionDetails?.text ?? 'Uncaught runtime exception'));
  } else if (method === 'Runtime.consoleAPICalled' && params.type === 'error') {
    errors.push('Browser console.error (see Chromium DevTools)');
  } else if (method === 'Log.entryAdded' && params.entry?.level === 'warning') {
    warnings.push(params.entry.source);
  }
}

const describe = value => JSON.stringify(value);
// The requests that Invoke-IntegratedSuite.ps1 section 4.8 also sends with the CLI.
// The result limit leaves a search page token. The document phrase also exceeds the first page size.
const { source, markdown } = queries.files;
const reads = {
  search: { paged: true, operation: { op: 'search',
    input: { query: queries.symbols.find(row => row.id === 'function').name, limit: 1 } } },
  lines: { paged: false, operation: { op: 'read',
    input: { path: source.path, lines: { start: source.start, end: source.end } } } },
  document: { paged: true, operation: { op: 'read', input: { path: markdown.path, phrase: markdown.phrase } } },
};

async function attach() {
  const info = await debugJson('/json/version');
  assert.match(info.Browser, /^(?:HeadlessChrome|Chrome|Chromium)\/\d/, 'DevTools must belong to Playwright Chromium.');
  assert.doesNotMatch(info.Browser + ' ' + info['User-Agent'], /Edg(e)?\/|Microsoft Edge/i, 'Edge is outside this suite.');
  const browser = cdpCall(await socket(info.webSocketDebuggerUrl, 'browser'), observation);
  const targets = await debugJson('/json/list');
  const matching = targets.filter(row => row.type === 'page' && URL.parse(row.url)?.origin === origin.origin &&
    URL.parse(row.url).pathname.startsWith(pages));
  const target = matching[0];
  assert.ok(target, 'Sign in to the managed fixture in this private Chromium profile first.');
  const call = await attachPageCdp(await socket(target.webSocketDebuggerUrl, 'page'), observation, browser, target, onEvent);
  await call('Runtime.enable');
  await call('Log.enable');
  return call;
}

let call;
async function evaluate(expression) {
  const reply = await call('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true });
  assert.ok(!reply.exceptionDetails, redactBrowserAddresses(reply.exceptionDetails?.text ?? 'Browser action failed.'));
  return reply.result.value;
}

async function evidence(request) {
  const packet = await evaluate('(async () => {' +
    ' if(location.origin !== ' + describe(origin.origin) + ') throw new Error("AIRK origin changed");' +
    ' const reply=await fetch("/admin/api/v1/call/evidence.read", {' +
    ' method:"POST", redirect:"error", credentials:"same-origin", headers:{"Content-Type":"application/json","X-AIRK-Request":"1"},' +
    ' body:' + describe(describe(request)) + ', signal:AbortSignal.timeout(25000) });' +
    ' return {status:reply.status,body:await reply.json()}; })()');
  assert.equal(packet.status, 200, 'evidence.read HTTP status: ' + describe(packet.body.error ?? null));
  assert.equal(packet.body.ok, true, 'evidence.read result');
  return packet.body.result;
}

async function collectReads() {
  const observed = {};
  for (const [name, { paged, operation }] of Object.entries(reads)) {
    const request = { base: { kind: 'named', name: 'folder:munarium' }, operation };
    observed[name] = { paged, request, reply: await evidence(request) };
  }
  console.log(describe({ reads: observed }));
}

async function checkExpression() {
  const request = {
    base: { kind: 'named', name: 'folder:munarium' },
    operation: { op: 'search', input: {
      query: 'root', kind: 'text', limit: 4, filters: { languages: ['python'], exclude_extensions: ['.md'] },
    } },
  };
  const read = async request => {
    const result = await evidence(request);
    assert.equal(result.status, 'evidence_read');
    return result.reply;
  };
  const first = await read(request);
  assert.ok(first.continuation, 'The expression fixture needs a second page');
  const second = await read({ ...request, continuation: first.continuation });
  await call('Page.navigate', { url: origin.origin + '/admin/workbench' });
  const browser = { evaluate, call, observation };
  await workbenchExpressionJourney(person(browser), browser, 'munarium',
    first.result.output.results, second.result.output.results);
  assert.equal(errors.length, 0, 'Admin console reported an error during expression search');
  console.log(describe({ correction: true, cited_line: true, second_page: true }));
}

try {
  call = await attach();
  if (mode === 'expression') await checkExpression();
  else {
    await collectReads();
    assert.deepEqual(errors, [], 'Admin console reported an error during read parity');
  }
} finally {
  for (const ws of connection) ws.close();
}
