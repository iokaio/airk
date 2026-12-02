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
import { csrf, indexes, launch, project, query, respond, settlement, workspace, worksheet } from '../../ui/test/fixtures/workbenchSearch.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));
const cspFixture = JSON.parse(await readFile(new URL('../../../fixtures/split/i3/headers.json', import.meta.url)));
const digest = bytes => 'sha256-' + createHash('sha256').update(bytes).digest('base64');
const app = (await build({ absWorkingDir: root, entryPoints: ['src/main.tsx'], bundle: true, write: false,
  platform: 'browser', format: 'esm', jsx: 'automatic', jsxImportSource: 'preact' })).outputFiles[0].contents;
const javascript = Buffer.concat([Buffer.from('window.violations=[];addEventListener("securitypolicyviolation",event=>window.violations.push(event.violatedDirective));\n'), app]);
const stylesheet = (await build({ absWorkingDir: root, entryPoints: ['src/app.css'], bundle: true, write: false })).outputFiles[0].contents;
const shell = (await readFile(new URL('../src/index.html', import.meta.url), 'utf8'))
  .replace('{{APP_CSS}}', '/admin/assets/test.css').replace('{{APP_CSS_SRI}}', digest(stylesheet))
  .replace('{{APP_JS}}', '/admin/assets/test.js').replace('{{APP_JS_SRI}}', digest(javascript));
const envelope = (operation, result) => JSON.stringify({ schema: 'airk-admin/1', operation, ok: true, result });

test('browser Workbench retains search through explicit indexing, opens the indexed cell, and curates locally', {
  skip: browserAvailable ? false : 'Edge is unavailable.',
}, async t => {
  let indexed = false;
  const calls = [];
  const server = createServer(async (req, res) => {
    if (req.url === '/admin/') {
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
    calls.push({ operation, request, url: req.url, csrf: req.headers['x-airk-csrf'] });
    const data = operation === 'session' ? {
      csrf, service_instance: 'aa'.repeat(16), idle_expires_in_ms: 100000, absolute_expires_in_ms: 100000,
    } : respond(operation, request, indexed);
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
  await browser.call('Page.navigate', { url: 'http://127.0.0.1:' + server.address().port + '/admin/#c=' + launch + '&route=workbench' });
  await browser.observed('document.querySelector(".wb-search h1")?.textContent==="AIRK Workbench"');
  assert.equal(await browser.evaluate('location.hash'), '#workbench');
  assert.deepEqual(calls.map(call => call.operation), ['session']);
  assert.deepEqual(calls[0].request, { code: launch });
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
  const firstReads = calls.filter(call => call.operation === 'search.call').map(call => call.request.tools_call);
  assert.deepEqual(firstReads.map(read => read.tool), ['find_code', 'document_facts']);
  assert.equal(firstReads[0].arguments.query, query);
  assert.equal(firstReads[1].arguments.name, query);
  assert.ok(firstReads.every(read => read.selection === 'admin' && read.response_mode === 'full'));
  assert.deepEqual(firstReads[0].arguments.index_ids, indexes.slice(0, 2).map(index => index.id));

  await click('Index this folder');
  await browser.observed('[...document.querySelectorAll("label")].some(l=>l.textContent.includes("Primary root (the folder to index)")&&l.querySelector("input")?.value===' + JSON.stringify(indexes[2].root) + ')');
  assert.equal(await browser.evaluate('location.hash'), '#index-library');
  assert.equal(calls.some(call => call.operation.endsWith('_apply') || call.operation === 'jobs.enqueue'), false);
  // The explicit Index Library review is intentionally outside this route.
  // The synthetic service now reports the third index as having been created.
  indexed = true;
  await click('Return to Workbench');
  await browser.observed('document.querySelector("#wb-query")?.value===' + JSON.stringify(query));
  await browser.evaluate('document.querySelector("#wb-query").focus()');
  await key('Enter', 13);
  await browser.observed('document.querySelector(".wb-status").textContent.includes("Complete coverage")');
  assert.equal(await browser.evaluate('document.querySelector("#wb-missing")'), null);
  await browser.evaluate('[...document.querySelectorAll(".wb-citation")].find(card=>card.textContent.includes("Payouts!D18")).querySelector("button").focus()');
  await key('Enter', 13);
  await browser.observed('document.querySelector(".wb-viewer pre")?.textContent===' + JSON.stringify(settlement));
  assert.equal(await browser.evaluate('document.activeElement?.id'), 'wb-viewer-title');
  const lastRead = calls.filter(call => call.operation === 'search.call').at(-1).request.tools_call;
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
  assert.equal(await browser.evaluate('document.documentElement.scrollWidth'), 320);
  assert.equal(await browser.evaluate('getComputedStyle(document.body).backgroundColor'), 'rgb(22, 24, 29)');
  await browser.call('Emulation.setEmulatedMedia', { features: [{ name: 'forced-colors', value: 'active' }] });
  assert.equal(await browser.evaluate('matchMedia("(forced-colors: active)").matches'), true);
  await browser.evaluate('document.querySelector(".wb-activities [aria-current]").focus()');
  assert.equal(await browser.evaluate('getComputedStyle(document.activeElement).outlineStyle'), 'solid');
  assert.deepEqual(await browser.evaluate('window.violations'), []);
  assert.deepEqual([...new Set(calls.filter(call => call.operation !== 'session').map(call => call.csrf))], [csrf]);
  assert.ok(calls.every(call => !call.url.includes(launch) && !call.url.includes(csrf) && !call.url.includes('Payments.xlsx')));
  assert.ok(calls.every(call => !call.operation.includes('agent')));
});
