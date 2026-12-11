// SPDX-License-Identifier: Apache-2.0
// Use the actual sealed Admin and compiled editor modules.
import assert from 'node:assert/strict';
import test from 'node:test';
import { createServer } from 'node:http';
import { once } from 'node:events';
import { readFile } from 'node:fs/promises';
import { browserAvailable, browserHarness } from './browserHarness.mjs';

const noProject = JSON.parse(await readFile(new URL('../../../fixtures/split/workbench_help/no-project.json', import.meta.url), 'utf8'));

async function enter(browser, query, submit = false) {
  await browser.evaluate(`{
    const input = document.querySelector('.help-search input');
    input.value = ${JSON.stringify(query)};
    input.dispatchEvent(new Event('input', {bubbles:true}));
    if (${submit}) input.form.requestSubmit();
  }`);
}

async function checkWorkbenchGuide(browser, native) {
  const guide = native.topics.find(topic => topic.id === noProject.topic);
  assert.ok(guide);
  await enter(browser, noProject.question);
  const matches = '[...document.querySelectorAll(".help-results button")].slice(0,3)';
  const match = matches + `.find(button => button.textContent.trim() === ${JSON.stringify(guide.title)})`;
  try {
    await browser.observed(match);
  } catch (error) {
    const visible = await browser.evaluate('({ query: document.querySelector(".help-search input")?.value, titles: [...document.querySelectorAll(".help-results button")].slice(0,3).map(button => button.textContent) })');
    throw new Error('Installed Help did not return the expected guide in its first three results: ' + JSON.stringify(visible), { cause: error });
  }
  await browser.evaluate(match + '.click()');
  await browser.observed(`document.querySelector('article')?.textContent.includes(${JSON.stringify(noProject.success)}) &&
    document.querySelector('.help-footer')?.textContent.includes(${JSON.stringify(native.version)})`);
  await browser.evaluate('document.querySelector(".help-article-nav summary").click()');
  await browser.evaluate(`[...document.querySelectorAll('nav[aria-label="Guide sections"] button')]
    .find(button => button.textContent === ${JSON.stringify(noProject.heading)}).click()`);
  assert.equal(await browser.evaluate('document.activeElement.dataset.helpSection'), noProject.anchor);
  const text = await browser.evaluate('document.querySelector(".help-screen").textContent');
  assert.doesNotMatch(text, /Technical details|Complete native tool definition|Complete Help requests/);
  assert.equal(await browser.evaluate('document.querySelectorAll(".help-screen select, .help-screen textarea, .help-screen .airk-technical-details, .help-screen details pre, .help-screen pre:not(.doc)").length'), 0);
}

test('actual generated Admin module offers installed guides after a failed native question search',
  { skip: !browserAvailable }, async () => {
    const assets = new URL('../../../crates/airk-cli/admin-assets/', import.meta.url);
    const seal = JSON.parse(await readFile(new URL('manifest.json', assets), 'utf8'));
    const native = JSON.parse(await readFile(new URL('../../../crates/airk-mcp/src/help/content.json', import.meta.url), 'utf8'));
    const files = new Map(await Promise.all(Object.keys(seal.files).map(async name => [name, await readFile(new URL(name, assets))])));
    const requests = [];
    const helpPath = '/admin/spaces/service/manage/help';
    const pickerPath = '/admin/spaces/service/manage/index-library';
    const callPath = '/admin/api/v1/call/search.call';
    const server = createServer((request, response) => {
      const path = new URL(request.url, 'http://localhost').pathname;
      if (request.method === 'GET' && path === '/admin/') {
        response.writeHead(308, { Location: pickerPath }).end();
        return;
      }
      const name = path === helpPath || path === pickerPath ? 'index.html'
        : path.startsWith('/admin/assets/') ? path.slice('/admin/assets/'.length) : null;
      if (request.method === 'GET' && files.has(name)) {
        response.setHeader('Content-Type', seal.files[name].content_type);
        response.end(files.get(name));
        return;
      }
      if (path !== '/favicon.ico') requests.push(path);
      response.writeHead(503).end();
    });
    server.listen(0, '127.0.0.1');
    await once(server, 'listening');
    let browser;
    try {
      browser = await browserHarness();
      const origin = 'http://127.0.0.1:' + server.address().port;
      await browser.call('Page.navigate', { url: origin + helpPath });
      await browser.observed('document.querySelector(".help-search input")');
      await enter(browser, noProject.question, true);
      const browse = '[...document.querySelectorAll("[role=alert] button")].find(button => button.textContent === "Browse installed guides")';
      await browser.observed(browse);
      await browser.evaluate(browse + '.click()');
      await checkWorkbenchGuide(browser, native);
      await browser.call('Page.navigate', { url: origin + '/admin/#help' });
      await browser.observed(`location.pathname === ${JSON.stringify(helpPath)} && !location.hash && document.querySelector('.help-search input')`);
      assert.deepEqual(requests, [callPath]);
    } finally {
      try { await browser?.close(); } finally { server.closeAllConnections(); await new Promise(resolve => server.close(resolve)); }
    }
  });

test('actual packaged Workbench Help reads installed guides without native execution or a tool reference',
  { skip: !browserAvailable }, async () => {
    const source = await readFile(new URL('../../vscode/out/workbenchHelpWebview.js', import.meta.url), 'utf8');
    const native = JSON.parse(await readFile(new URL('../../../crates/airk-mcp/src/help/content.json', import.meta.url), 'utf8'));
    const manifest = JSON.parse(await readFile(new URL('../../vscode/out/help-manifest.json', import.meta.url), 'utf8'));
    assert.deepEqual(manifest.native, native);
    const browser = await browserHarness();
    try {
      await browser.evaluate(`{
        const root=document.createElement('main');root.id='help';document.body.append(root);
        window.requests=[];window.initializeAirkAppearance=()=>{};
        window.acquireVsCodeApi=()=>({postMessage(message){window.requests.push(message);}});
      }`);
      await browser.evaluate(source);
      await browser.observed('window.requests.includes("ready")');
      await browser.evaluate(`window.dispatchEvent(new MessageEvent('message',{data:{type:'manifest',
        manifest:${JSON.stringify(manifest)},nativeAvailable:false}}))`);
      await browser.observed('document.querySelector(".help-search input")');
      await checkWorkbenchGuide(browser, native);
      assert.deepEqual(await browser.evaluate('window.requests'), ['ready']);
    } finally { await browser.close(); }
  });
