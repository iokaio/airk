// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { once } from 'node:events';
import { createServer } from 'node:http';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { build } from 'esbuild';
import { browserAvailable, browserHarness } from '../../ui/test/browserHarness.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));
const projectId = 'prj_' + '12'.repeat(16);
const indexId = 'idx_' + '34'.repeat(16);
const sessionId = '56'.repeat(16);
const namespace = '78'.repeat(16);
const at = Date.UTC(2026, 11, 10, 20, 30);
const route = '/admin/api/v1/spaces/' + projectId + '/call/search.call';
const selection = { namespace, expected_catalog_revision: 9, index_ids: [indexId], project_ids: [projectId] };

test('saved activity presents a dated session and selects its exact folder and session', {
  skip: browserAvailable ? false : 'Chromium is unavailable.',
}, async t => {
  const project = { id: projectId, name: 'Fixture project', state: 'catalogued', namespace, revision: 9,
    truncated: false, members: [{ id: indexId, name: 'Field notes', state: 'catalogued',
      roots: [{ id: 'src_' + 'ab'.repeat(16), path: 'C:/Fixture/Field notes', missing: false }] }] };
  const bundle = await build({
    stdin: { resolveDir: root, sourcefile: 'trail-selector-fixture.tsx', loader: 'tsx', contents: `
      import { render } from 'preact';
      import { useState } from 'preact/hooks';
      import { AgentTrailSessions } from './src/AgentTrailSessions';
      import { adoptBrowserSpace } from './src/session';
      const project = ${JSON.stringify(project)};
      adoptBrowserSpace(project.id, 'fixture-instance');
      function Fixture() {
        const [selected, setSelected] = useState();
        return <AgentTrailSessions project={project} selectedSessionId={selected?.sessionId}
          onSelect={next => { window.selected = next; setSelected(next); }} />;
      }
      render(<Fixture />, document.getElementById('app'));
    ` },
    bundle: true, write: false, platform: 'browser', format: 'esm', jsx: 'automatic', jsxImportSource: 'preact',
  });
  const calls = [];
  const server = createServer(async (request, response) => {
    if (request.url === '/') {
      response.writeHead(200, { 'Content-Type': 'text/html' }).end('<!doctype html><main id="app"></main><script type="module" src="/fixture.js"></script>');
      return;
    }
    if (request.url === '/fixture.js') {
      response.writeHead(200, { 'Content-Type': 'text/javascript' }).end(bundle.outputFiles[0].contents);
      return;
    }
    if (request.url !== route || request.method !== 'POST') { response.writeHead(404).end(); return; }
    const chunks = [];
    for await (const chunk of request) chunks.push(chunk);
    const body = JSON.parse(Buffer.concat(chunks));
    calls.push(body);
    const packet = body.method.tools_call.tool === 'workbench_trail_sessions'
      ? { schema: 'airk.workbench.trail-sessions/1', index_id: indexId, sessions: [sessionId], next_after: null, scan_limited: false }
      : { schema: 'airk.workbench.trail-query/1', result: { events: [{ row: { observed_at_ms: at } }] } };
    response.writeHead(200, { 'Content-Type': 'application/json' }).end(JSON.stringify({
      schema: 'airk-admin/1', ok: true, operation: 'search.call', result: { status: 'tool_result', result: { structuredContent: packet } },
    }));
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  t.after(() => new Promise(resolve => server.close(resolve)));
  const browser = await browserHarness();
  t.after(async () => {
    try { await browser.close(); }
    finally { t.diagnostic(JSON.stringify({ browser_ownership: browser.observation })); }
  });
  await browser.call('Page.navigate', { url: 'http://127.0.0.1:' + server.address().port });
  await browser.observed('!!document.querySelector("select")');
  assert.equal(await browser.evaluate('document.querySelector("select").selectedOptions[0].textContent'), 'Field notes');
  const list = '[...document.querySelectorAll("button")].find(button => button.textContent === "Check saved sessions")';
  await browser.evaluate(list + '.click()');
  const row = 'document.querySelector(".airk-compact-list button")';
  await browser.observed(row + ' !== null');
  const localTime = await browser.evaluate('new Date(' + at + ').toLocaleString()');
  assert.equal(await browser.evaluate(row + '.textContent'), localTime);
  assert.equal(await browser.evaluate('document.querySelector("details.airk-technical-details").open'), false);
  assert.equal(await browser.evaluate('document.querySelector("main").innerText.includes(' + JSON.stringify(sessionId) + ')'), false);
  assert.equal(await browser.evaluate(row + '.getAttribute("aria-pressed")'), 'false');
  await browser.evaluate(row + '.click()');
  await browser.observed(row + '.getAttribute("aria-pressed") === "true"');
  assert.deepEqual(await browser.evaluate('window.selected'), { indexId, sessionId });
  assert.deepEqual(calls, [
    { selection, method: { tools_call: { tool: 'workbench_trail_sessions', arguments: {}, selection: 'admin', response_mode: 'full', usage_client: 'unknown' } } },
    { selection, method: { tools_call: { tool: 'trail_query', arguments: { session: sessionId, capture: 'outline', limit: 1 }, selection: 'admin', response_mode: 'full', usage_client: 'unknown' } } },
  ]);
});
