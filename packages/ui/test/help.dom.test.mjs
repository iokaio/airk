// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { after, before, test } from 'node:test';
import { readFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
import { createServer } from 'node:http';
import { once } from 'node:events';
import { browserAvailable, browserHarness } from './browserHarness.mjs';
import { captureFixturePage } from '../../../scripts/ui-review/capture-fixture.mjs';

const { build } = createRequire(new URL('../../vscode/package.json', import.meta.url))('esbuild');
const source = fileURLToPath(new URL('../../admin/src/', import.meta.url));
const manifest = JSON.parse(await readFile(new URL('../generated/help-manifest.json', import.meta.url), 'utf8'));
const noProject = JSON.parse(await readFile(new URL('../../../fixtures/split/workbench_help/no-project.json', import.meta.url), 'utf8'));
const fixtureGuide = manifest.native.topics.find(topic => topic.id === noProject.topic);
const question = 'How do I make a folder searchable?';
const trail = [];
let browser;

before(async () => {
  if (browserAvailable) browser = await browserHarness((method, params) => {
    if (method === 'Network.requestWillBeSent' || method === 'Network.responseReceived') trail.push({ method, params });
  });
});
after(async t => { try { await browser?.close(); } finally { t.diagnostic(JSON.stringify({ browser_ownership: browser?.observation })); } });

const click = label => browser.evaluate(`{
  const button = [...document.querySelectorAll('button')].find(item => item.textContent.trim() === ${JSON.stringify(label)});
  if (!button) throw Error('Button unavailable: ' + ${JSON.stringify(label)});
  button.click();
}`);
const fill = (value, submit = false) => browser.evaluate(`{
  const input = document.querySelector('.help-search input');
  input.value = ${JSON.stringify(value)};
  input.dispatchEvent(new Event('input', { bubbles: true }));
  if (${submit}) input.form.requestSubmit();
}`);
const pageText = () => browser.evaluate('document.querySelector(".help-screen").textContent');
const resolves = body => browser.evaluate(`window.reply({ output: { content: [{ type: 'text', text: JSON.stringify(${JSON.stringify(body)}) }] } })`);
const awaitRequest = count => browser.observed(`window.requests.length === ${count} && typeof window.reply === 'function'`);
const assertNoDiagnostics = async () => {
  const text = await pageText();
  assert.doesNotMatch(text, /Technical details|Complete Help requests|native tool definition|workbench_help_/);
  assert.equal(await browser.evaluate('document.querySelectorAll(".help-screen select, .help-screen textarea, .help-screen .airk-technical-details, .help-screen details pre, .help-screen pre:not(.doc)").length'), 0);
};

async function fixture(run, app = false) {
  const script = await build({
    stdin: { resolveDir: source, sourcefile: 'help-dom.tsx', contents: app ? `
      import {h,render} from 'preact';
      import {App} from './app';
      window.requests = [];
      window.fetch = (...args) => { window.requests.push(args); return Promise.reject(Error('Fixture offline')); };
      window.mount = () => render(h(App,{initialGate:{kind:'none'}}),document.getElementById('app'));
      window.unmount = () => render(null,document.getElementById('app'));
      window.mount();
    ` : `
      import {h,render,Fragment} from 'preact';
      import {ServiceHelp} from './serviceHelp';
      import {browserHelpResponse} from './browserServiceHelp';
      import {parseEnvelope} from './envelope';
      window.replyBrowser = value => window.reply(browserHelpResponse(parseEnvelope(503, JSON.stringify(value))));
      import manifest from '../../ui/generated/help-manifest.json';
      import {appearanceTitleBar, bindAppearanceControl, browserAppearancePreference} from '../../ui/src/appearance';
      window.requests = [];
      const read = args => new Promise(resolve => { window.requests.push(args); window.reply = resolve; });
      window.mount = (available = true, bundled = manifest) => render(h(Fragment,null,
        appearanceTitleBar((tag, attrs, ...children) => h(tag, attrs, ...children), 'AIRK Help'),
        h(ServiceHelp, {key: window.generation = (window.generation ?? 0) + 1, read: available ? read : undefined,
          manifest: bundled, destinations: { indexes: {href: '/indexes'}, report: {href: '/report'} }})),document.getElementById('app'));
      window.mount();
      bindAppearanceControl(document.body, browserAppearancePreference(window));
    ` }, bundle: true, write: false, format: 'iife', platform: 'browser', jsx: 'automatic', jsxImportSource: 'preact',
  });
  const style = await build({ entryPoints: [new URL('../../admin/src/browser.css', import.meta.url)].map(fileURLToPath), bundle: true, write: false });
  const server = createServer((request, response) => {
    if (request.url === '/app.js') {
      response.setHeader('Content-Type', 'text/javascript');
      response.end(script.outputFiles[0].contents);
    } else if (request.url === '/app.css') {
      response.setHeader('Content-Type', 'text/css');
      response.end(style.outputFiles[0].contents);
    } else {
      response.setHeader('Content-Type', 'text/html');
      response.end('<!doctype html><html><head><meta charset="utf-8"><link rel="stylesheet" href="/app.css"></head><body class="airk-surface wk-theme"><div id="app"></div><script src="/app.js"></script></body></html>');
    }
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  const origin = 'http://127.0.0.1:' + server.address().port;
  try {
    await browser.call('Page.navigate', { url: origin + (app ? '/admin/#help' : '/') });
    await browser.observed('document.querySelector(".help-search input")');
    await run(origin);
  } finally {
    server.closeAllConnections();
    await new Promise(resolve => server.close(resolve));
  }
}

async function capture(origin, scene) {
  const directory = process.env.AIRK_HELP_SCREENSHOTS;
  const selected = process.env.AIRK_HELP_SCREENSHOT_SCENES?.split(',');
  if (!directory || (selected && !selected.includes(scene))) return;
  const viewport = process.env.AIRK_HELP_SCREENSHOT_VIEWPORT === '1';
  const screenshot = {
    ...browser,
    async call(method, parameters) {
      if (method !== 'Page.captureScreenshot') return browser.call(method, parameters);
      if (viewport && scene === 'browser-report-project-picker') {
        await browser.evaluate('document.querySelector("#help-report-draft").scrollIntoView({ block: "nearest" })');
        assert.equal(await browser.evaluate('document.querySelector(".help-rail button").getBoundingClientRect().top >= 42'), true);
      } else {
        await browser.evaluate('window.scrollTo(0, 0)');
      }
      await browser.evaluate('new Promise(resolve => requestAnimationFrame(() => resolve(true)))');
      if (viewport) return browser.call(method, parameters);
      const { cssContentSize } = await browser.call('Page.getLayoutMetrics');
      // Chrome's document width can exclude the viewport scrollbar gutter.
      const width = Math.max(cssContentSize.width, await browser.evaluate('window.innerWidth'));
      return browser.call(method, { ...parameters, captureBeyondViewport: true,
        clip: { x: 0, y: 0, width, height: cssContentSize.height, scale: 1 } });
    },
  };
  for (const path of await captureFixturePage(screenshot, { origin, directory, scene })) {
    if (viewport) {
      const png = await readFile(path);
      const expected = path.endsWith('-panel.png') ? [1280, 800] : [1520, 1000];
      assert.deepEqual([png.readUInt32BE(16), png.readUInt32BE(20)], expected, path);
    }
    console.log(path);
  }
}

function articleReply(topic, content, first, last, total, version = manifest.productVersion) {
  return { topic: topic.id, title: topic.title, content, version,
    start_line: first, end_line: last, total_lines: total,
    truncated: last < total, next_line: last < total ? last + 1 : null };
}

test('live Help home, pending request, ranked results and article use named controls with no diagnostics',
  { skip: !browserAvailable, timeout: 50_000 }, () => fixture(async origin => {
    const first = manifest.native.topics.find(topic => topic.id === 'index-folder');
    const second = manifest.native.topics.find(topic => topic.id === 'workbench-search');
    const third = manifest.native.topics.find(topic => topic.id === 'scope-which-index');
    assert.ok(first && second && third);
    assert.match(await pageText(), /Getting started.*Create your first index.*Find a passage.*Connect an agent/s);
    assert.match(await pageText(), /Common problems.*An index needs rebuilding.*A folder is missing from search/s);
    await capture(origin, 'help-home');

    await fill(question, true);
    await awaitRequest(1);
    assert.equal(await browser.evaluate('document.querySelector("[role=status]").textContent'), 'Searching guides…');
    assert.equal(await browser.evaluate('document.querySelector(".help-search input").value'), question);
    assert.deepEqual(await browser.evaluate('window.requests'), [{ question }]);
    await resolves({ version: manifest.productVersion, documents: [first, second, third], more: [], truncated: false,
      future_diagnostic: { sentinel: 'Raw transport sentinel' } });
    await browser.observed('document.querySelector(".help-results")');
    assert.deepEqual(await browser.evaluate('[...document.querySelectorAll(".help-results button")].map(node => node.textContent)'),
      [first.title, second.title, third.title]);
    assert.match(await pageText(), /Choose a folder|Opening a folder/);
    const snippets = await browser.evaluate('[...document.querySelectorAll(".help-results li p")].map(node => node.textContent).join("\\n")');
    assert.match(snippets, /Your agent reads the folders you selected/);
    assert.doesNotMatch(snippets, /idx_|prj_|scope_required|--for-folder|--name|\bFOLDER\b/);
    await capture(origin, 'help-results');

    await browser.evaluate('document.querySelector(".help-results button").click()');
    await awaitRequest(2);
    const text = first.text.trimEnd(), lines = text.split('\n').length;
    await resolves(articleReply(first, text, 1, lines, lines));
    await browser.observed('document.activeElement?.tagName === "ARTICLE"');
    assert.equal(await browser.evaluate('document.querySelector(".help-article h1").textContent'), first.title);
    assert.equal(await browser.evaluate('document.querySelector(".help-actions a").getAttribute("href")'), '/indexes');
    assert.match(await pageText(), /Related topics/);
    assert.match(await pageText(), new RegExp(manifest.productVersion.replaceAll('.', '\\.')));
    await assertNoDiagnostics();
    assert.doesNotMatch(await pageText(), /Raw transport sentinel/);
    await capture(origin, 'help-article');
    await click('← Back to search results');
    await browser.observed('document.activeElement?.dataset.guide === "index-folder"');
    assert.equal(await browser.evaluate('document.querySelector(".help-search input").value'), question);
  }));

test('an empty native search preserves the question and provides Browse topics',
  { skip: !browserAvailable, timeout: 25_000 }, () => fixture(async origin => {
    const query = 'blue beacon schedule';
    await fill(query, true);
    await awaitRequest(1);
    await resolves({ version: manifest.productVersion, documents: [], more: [], truncated: false });
    await browser.observed('document.querySelector(".help-empty")');
    assert.match(await pageText(), /No guides match this question/);
    assert.equal(await browser.evaluate('document.querySelector(".help-search input").value'), query);
    await capture(origin, 'help-empty');
    await click('Browse topics →');
    await browser.observed('document.querySelector(".help-start")');
    assert.equal(await browser.evaluate('document.querySelector(".help-search input").value'), query);
  }));

test('refused native Help suppresses code and raw response and offers installed guides or retry',
  { skip: !browserAvailable, timeout: 25_000 }, () => fixture(async origin => {
    await fill(noProject.question, true);
    await awaitRequest(1);
    await resolves({ error: { code: 'workbench_help_read_only_unavailable', message: 'Private diagnostic sentinel' } });
    await browser.observed('document.querySelector("[role=alert]")');
    assert.match(await pageText(), /We couldn’t search the release guides.*Search again.*Browse installed guides/s);
    assert.doesNotMatch(await pageText(), /Private diagnostic sentinel/);
    await assertNoDiagnostics();
    await capture(origin, 'help-search-error');
    await click('Browse installed guides');
    await browser.observed('document.querySelector(".help-search input")?.getAttribute("aria-label") === "Search installed guides"');
    assert.equal(await browser.evaluate('document.querySelector(".help-search input").value'), noProject.question);
    const matching = '.help-results button[data-guide="' + noProject.topic + '"]';
    await browser.observed(`document.querySelector(${JSON.stringify(matching)})`);
    const titles = await browser.evaluate('[...document.querySelectorAll(".help-results button")].slice(0,3).map(button => button.textContent)');
    assert.ok(titles.includes(fixtureGuide.title));
    // Keep the focused fallback scene alongside the browser and editor gallery scenes.
    await capture(origin, 'help-installed-guides');
    await fill('Which agent clients are available?');
    await browser.observed('document.querySelector(".help-results button[data-guide=workbench-manage-agents]")');
    const clientResult = await browser.evaluate('document.querySelector(".help-results button[data-guide=workbench-manage-agents]")?.closest("li")?.textContent');
    assert.match(clientResult, /How do I check which agent clients are available/);
    assert.doesNotMatch(clientResult, /workbench-agent-feedback|workbench-mcp/);
    await fill('how do I add an index');
    await browser.observed('document.querySelector(".help-results button[data-guide=index-folder]")');
    const installed = await browser.evaluate('[...document.querySelectorAll(".help-results button")].map(node => node.dataset.guide)');
    assert.ok(!installed.includes('about-ioka'));
    assert.ok(!installed.includes('license'));
    await fill(noProject.question);
    await browser.observed(`document.querySelector(${JSON.stringify(matching)})`);
    await browser.evaluate(`document.querySelector(${JSON.stringify(matching)}).click()`);
    await browser.observed('document.activeElement?.tagName === "ARTICLE"');
    assert.match(await pageText(), /The cited guide opens while no workspace is selected\./);
    assert.deepEqual(await browser.evaluate('window.requests'), [{ question: noProject.question }]);
  }));

test('browser Help preserves a native retry delay without exposing the failure code', { skip: !browserAvailable }, () =>
  fixture(async origin => {
    await fill('Create an index', true);
    await awaitRequest(1);
    await browser.evaluate(`window.replyBrowser({schema: 'airk-admin/1', ok: false, error: {
      code: 'workbench_help_read_only_unavailable', class: 'unavailable', retryable: true, retry_after_ms: 2501,
    }})`);
    await browser.observed('document.querySelector("[role=alert]")?.textContent.includes("Try again in 3 seconds.")');
    await assertNoDiagnostics();
    await capture(origin, 'help-retry');
  }));

test('missing installed Help offers installation instructions without making a native request',
  { skip: !browserAvailable }, () => fixture(async () => {
    await browser.evaluate('window.mount(false, null)');
    await browser.observed('document.querySelector("[role=alert]")');
    assert.match(await pageText(), /The installed guides couldn’t be opened/);
    assert.equal(await browser.evaluate('document.querySelector("[role=alert] a").textContent'), 'Installation instructions');
    assert.deepEqual(await browser.evaluate('window.requests'), []);
  }));

test('bounded article read keeps the prior text on failure and refuses a different publication',
  { skip: !browserAvailable }, () => fixture(async () => {
    const topic = { id: 'index-folder', title: 'Create your first index' };
    await browser.evaluate('document.querySelector(".help-start-grid button").click()');
    await awaitRequest(1);
    await resolves(articleReply(topic, 'Previously opened text.', 1, 1, 3));
    await browser.observed('document.querySelector(".help-article")');
    assert.match(await pageText(), /Read through line 1 of 3/);
    await click('Read next section');
    await awaitRequest(2);
    await resolves({ error: { code: 'help_start_line_out_of_range' } });
    await browser.observed('document.querySelector("[role=alert]")');
    assert.match(await pageText(), /Previously opened text/);
    assert.match(await pageText(), /The text you opened is still available/);
    assert.doesNotMatch(await pageText(), /help_start_line_out_of_range/);
    assert.deepEqual(await browser.evaluate('window.requests'), [{ topic: 'index-folder' }, { topic: 'index-folder', start_line: 2 }]);
    await click('Read next section');
    await awaitRequest(3);
    await resolves(articleReply(topic, 'Other version text.', 2, 3, 3, '0.0.1'));
    await browser.observed('document.querySelector("[role=alert]")?.textContent.includes("guide has changed")');
    assert.match(await pageText(), /Previously opened text/);
    assert.doesNotMatch(await pageText(), /Other version text/);
    await click('Read next section');
    await awaitRequest(4);
    await resolves(articleReply(topic, 'Second line.\nFinal line.', 2, 3, 3));
    await browser.observed('document.querySelector(".help-article").textContent.includes("Final line.")');
    assert.match(await pageText(), /Previously opened text/);
    assert.doesNotMatch(await pageText(), /Read next section/);
  }));

test('offline Help restores its search and article after Back, Forward and remount without a native read',
  { skip: !browserAvailable }, () => fixture(async () => {
    await browser.call('Emulation.setDeviceMetricsOverride', { width: 390, height: 760, deviceScaleFactor: 1, mobile: false });
    await fill(noProject.question);
    const result = '.help-results button[data-guide="workbench-open-help"]';
    await browser.observed(`document.querySelector(${JSON.stringify(result)})`);
    await browser.evaluate(`document.querySelector(${JSON.stringify(result)}).click()`);
    await browser.observed('location.hash.includes("guide=workbench-open-help") && document.querySelector("article")');
    await browser.evaluate('history.back()');
    await browser.observed('!location.hash.includes("guide=") && !document.querySelector("article")');
    assert.equal(await browser.evaluate('document.querySelector(".help-search input").value'), noProject.question);
    await browser.evaluate('history.forward()');
    await browser.observed('location.hash.includes("guide=workbench-open-help") && document.querySelector("article")');
    await browser.evaluate('window.unmount();window.mount();');
    await browser.observed(`document.querySelector('article')?.textContent.includes(${JSON.stringify(noProject.success)})`);
    assert.equal(await browser.evaluate('document.querySelector(".help-search input").value'), noProject.question);
    await browser.observed('document.querySelector(".help-article-nav details[open]")');
    await click(noProject.heading);
    assert.equal(await browser.evaluate('document.activeElement.dataset.helpSection'), noProject.anchor);
    assert.equal(await browser.evaluate('document.querySelector(".help-screen").scrollWidth <= innerWidth'), true);
    assert.deepEqual(await browser.evaluate('window.requests'), []);
    await browser.call('Emulation.clearDeviceMetricsOverride');
  }, true));


test('a complete guide without sections omits the section navigator', { skip: !browserAvailable }, () => fixture(async () => {
  const topic = manifest.native.topics.find(entry => entry.id === 'index-folder');
  assert.ok(topic);
  await browser.evaluate('document.querySelector(".help-start-grid button").click()');
  await awaitRequest(1);
  await resolves(articleReply(topic, 'Choose the folder you want to make searchable.', 1, 1, 1));
  await browser.observed('document.querySelector(".help-article")?.textContent.includes("Choose the folder you want to make searchable.")');
  assert.equal(await browser.evaluate('document.querySelector(".help-article-nav details, .help-article-nav nav") === null'), true);
  assert.equal(await browser.evaluate('document.querySelector(".help-article-nav aside h2")?.textContent'), 'Related topics');
}));

async function hostFixture(host, run) {
  const require = createRequire(import.meta.url);
  const editor = host === 'editor';
  const setup = editor ? `
    window.requests = [];
    window.sendToHelp = data => window.postMessage(data, location.origin);
    window.acquireVsCodeApi = () => ({ postMessage(message) {
      if (message?.type === 'appearance.ready' || message?.type === 'appearance.set') {
        window.sendToHelp({ type: 'appearance.state', mode: message.mode ?? 'dark' });
      } else if (message?.type === 'read') {
        window.requests.push(message.arguments);
        window.reply = (body, diagnostic) => window.sendToHelp({ type: 'reply', id: message.id, result: diagnostic
          ? { unavailable: true, diagnostic }
          : { output: { structuredContent: body } } });
      } else if (message === 'ready') window.helpReady = true;
      else if (message?.type === 'navigate') window.lastNavigation = message.action;
    } });
  ` : `
    window.requests = [];
    window.fetch = async (url, options) => {
      const address = String(url);
      const input = JSON.parse(options.body);
      if (address.endsWith('/search.call') && input.tools_call?.tool === 'help') {
        window.requests.push(input.tools_call.arguments);
        return new Promise(resolve => {
          window.reply = (body, diagnostic) => {
            const envelope = diagnostic
              ? { schema: 'airk-admin/1', ok: false, error: diagnostic }
              : { schema: 'airk-admin/1', ok: true, operation: 'search.call', result: { result: { structuredContent: body } } };
            resolve(new Response(JSON.stringify(envelope), { status: diagnostic ? 503 : 200 }));
          };
        });
      }
      if (address.endsWith('/catalog.page')) return new Response(JSON.stringify({
        schema: 'airk-admin/1', ok: true, operation: 'catalog.page', result: { page: {
          namespace: '90'.repeat(16), revision: 1, continuation: null,
          items: [{ kind: 'project', value: { id: 'prj_' + '10'.repeat(16), name: 'Sample project' } }],
        } },
      }), { status: 200 });
      throw Error('Unexpected fixture request ' + address);
    };
  `;
  let page, script, style;
  if (editor) {
    const Module = require('node:module');
    const load = Module._load;
    try {
      Module._load = function (name, ...args) {
        return name === 'vscode' ? {} : load.call(this, name, ...args);
      };
      const { workbenchHelpHtml } = require('../../vscode/out/management/helpPanel.js');
      page = workbenchHelpHtml('capture-help', '/host.js').replace('</head>', '<script nonce="capture-help" src="/setup.js"></script></head>');
    } finally {
      Module._load = load;
    }
    script = await readFile(new URL('../../vscode/out/workbenchHelpWebview.js', import.meta.url));
  } else {
    const built = await build({ entryPoints: [new URL('../../admin/src/main.tsx', import.meta.url)].map(fileURLToPath),
      bundle: true, write: false, format: 'iife', platform: 'browser', jsx: 'automatic', jsxImportSource: 'preact' });
    script = built.outputFiles[0].contents;
    const css = await build({ entryPoints: [new URL('../../admin/src/browser.css', import.meta.url)].map(fileURLToPath), bundle: true, write: false });
    style = css.outputFiles[0].contents;
    page = '<!doctype html><html lang="en"><head><meta charset="utf-8"><link rel="stylesheet" href="/host.css"></head>'
      + '<body><div id="app"></div><script src="/setup.js"></script><script src="/host.js"></script></body></html>';
  }
  const server = createServer((request, response) => {
    const paths = { '/setup.js': ['text/javascript', setup], '/host.js': ['text/javascript', script], '/host.css': ['text/css', style] };
    const [type, body] = paths[request.url] ?? ['text/html', page];
    response.setHeader('Content-Type', type);
    response.end(body);
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  const origin = 'http://127.0.0.1:' + server.address().port;
  try {
    const path = editor ? '/' : '/admin/spaces/service/manage/help';
    await browser.call('Page.navigate', { url: origin + path });
    await browser.observed('document.querySelector(".help-rail")');
    await run(origin);
  } finally {
    server.closeAllConnections();
    await new Promise(resolve => server.close(resolve));
  }
}

const sendBundle = (available, bundled = true) => browser.evaluate('window.sendToHelp(' + JSON.stringify({
  type: bundled ? 'manifest' : 'manifest-unavailable',
  manifest: bundled ? manifest : undefined,
  nativeAvailable: available,
}) + ')');
const hostReply = (body, diagnostic) => browser.evaluate('window.reply(' + JSON.stringify(body) + ',' + JSON.stringify(diagnostic) + ')');
const hostWait = selector => browser.observed('document.querySelector(' + JSON.stringify(selector) + ')');

async function captureHost(origin, host, state) {
  assert.equal(await browser.evaluate('document.querySelectorAll(".airk-appearance-toggle").length'), 1);
  assert.equal(await browser.evaluate('document.querySelector(".help-rail button")?.textContent'), 'Help home');
  assert.equal(await browser.evaluate('[...document.querySelectorAll(".help-rail a, .help-rail button")].some(node => node.textContent === "Workbench")'), true);
  await assertNoDiagnostics();
  await capture(origin, host + '-' + state);
}

for (const host of ['browser', 'editor']) {
  test(host + ' Help entry keeps navigation and a single appearance switch through the reader states', {
    skip: !browserAvailable || (host === 'editor' && !process.env.AIRK_HELP_EDITOR_ENTRY), timeout: 120_000,
  }, () => hostFixture(host, async origin => {
    const show = state => captureHost(origin, host, state);
    if (host === 'editor') {
      await browser.observed('document.querySelector("[role=status]")?.textContent.includes("Opening Help")');
      await show('opening');
      await sendBundle(true);
    }
    await hostWait('.help-search input');
    await show('home');
    await browser.evaluate('document.querySelector(".help-home-grid details").open = true');
    await show('browse-all');
    await browser.evaluate('document.querySelector(".help-home-grid details").open = false');

    const first = manifest.native.topics.find(topic => topic.id === 'index-folder');
    const second = manifest.native.topics.find(topic => topic.id === 'workbench-search');
    const text = first.text.trimEnd();
    const lines = text.split('\n');
    await fill(question, true);
    await awaitRequest(1);
    assert.deepEqual(await browser.evaluate('window.requests'), [{ question }]);
    await show('searching');
    await hostReply({ version: manifest.productVersion, documents: [first, second], more: [], truncated: true });
    await hostWait('.help-results');
    await show('ranked-results');

    await browser.evaluate('document.querySelector(".help-results button").click()');
    await awaitRequest(2);
    await show('opening-guide');
    await hostReply(articleReply(first, lines[0], 1, 1, lines.length));
    await hostWait('.help-article');
    await show('partial-guide');
    await click('Read next section');
    await awaitRequest(3);
    await show('reading-next-section');
    await hostReply(undefined, { class: 'unavailable', code: 'workbench_help_read_only_unavailable', retryable: false });
    await browser.observed('document.querySelector("[role=alert]")?.textContent.includes("next section")');
    await show('next-section-error');
    await click('Read next section');
    await awaitRequest(4);
    await hostReply(articleReply(first, lines.slice(1).join('\n'), 2, lines.length, lines.length, '0.0.1'));
    await browser.observed('document.querySelector("[role=alert]")?.textContent.includes("guide has changed")');
    await show('guide-changed');
    await click('Read next section');
    await awaitRequest(5);
    await hostReply(articleReply(first, lines.slice(1).join('\n'), 2, lines.length, lines.length));
    await browser.observed('!document.querySelector(".help-article .help-notice")');
    await browser.observed('document.querySelector(".help-article-nav details[open] button")?.textContent === "Command line"');
    await show('article');
    await click('← Back to search results');
    await hostWait('.help-results');

    await fill('blue beacon schedule', true);
    await awaitRequest(6);
    await hostReply({ version: manifest.productVersion, documents: [], more: [], truncated: false });
    await hostWait('.help-empty');
    await show('no-matches');

    const pastedQuestion = "How can I check that AIRK is searching the right folders in our shared workspace after we renamed a project? I can find the English notes, but searches for résumé, café, naïve and déjà vu miss the guides from Montréal. The team keeps French, German and Spanish docs alongside code. I want to verify which folders the index covers, check whether the last update finished, and find the original passages without changing any of the files or rebuilding the project. Which view should I open first?";
    assert.ok(pastedQuestion.length <= 500 && Buffer.byteLength(pastedQuestion, 'utf8') > 500);
    await fill(pastedQuestion, true);
    await browser.observed('document.querySelector("[role=alert]")?.textContent.includes("shorter question")');
    await show('query-too-long');

    await fill(noProject.question, true);
    await awaitRequest(7);
    await hostReply(undefined, { class: 'unavailable', code: 'workbench_help_read_only_unavailable', retryable: false });
    await browser.observed('document.querySelector("[role=alert]")?.textContent.includes("search the release guides")');
    assert.equal(await browser.evaluate('document.querySelector(".help-empty, .help-results") === null'), true);
    await show('search-error');
    await click('Search again');
    await awaitRequest(8);
    await hostReply(undefined, { class: 'unavailable', code: 'workbench_help_read_only_unavailable', retryable: true, retry_after_ms: 2501 });
    await browser.observed('document.querySelector("[role=alert]")?.textContent.includes("Try again in 3 seconds")');
    await show('retry-delay');
    await click('Browse installed guides');
    await hostWait('.help-results');
    await show('installed-results');
    await browser.evaluate('document.querySelector(".help-results button").click()');
    await hostWait('.help-article');
    await show('installed-article');
    await click('← Back to search results');
    await fill('blue beacon schedule');
    await hostWait('.help-empty');
    await show('no-installed-matches');

    await click('Search release guides');
    await awaitRequest(9);
    await hostReply({ version: manifest.productVersion, documents: [], more: [], truncated: false });
    await hostWait('.help-empty');
    await click('Help home');
    await hostWait('.help-start-grid button');
    await browser.evaluate('document.querySelector(".help-start-grid button").click()');
    await awaitRequest(10);
    await hostReply(undefined, { class: 'refused', code: 'help_topic_unknown', retryable: false });
    await browser.observed('document.querySelector("[role=alert]")?.textContent.includes("open this guide")');
    await show('missing-guide');
    await click('Browse installed guides');
    await browser.observed('document.querySelector(".help-search input")?.getAttribute("aria-label") === "Search installed guides"');
    await show('offline-home');
    if (host === 'editor') {
      await sendBundle(false);
      await browser.observed('!Array.from(document.querySelectorAll(".help-library button")).some(button => button.textContent === "Search release guides")');
      await show('installed-only-home');
      await click('Management');
      assert.equal(await browser.evaluate('window.lastNavigation'), 'management');
      await sendBundle(false, false);
      await browser.observed('document.querySelector("[role=alert]")?.textContent.includes("installed guides couldn’t be opened")');
      await show('missing-installed-library');
    } else {
      await click('Help home');
      await click('Report a problem');
      await hostWait('.help-body #help-report-draft li a');
      await show('report-project-picker');
    }
  }));
}

test('live project-free Workbench Help delivers the first query and opens its exact citation',
  { skip: !process.env.AIRK_HELP_TEST_ENTER_URL || !browserAvailable }, async () => {
    const entry = new URL(process.env.AIRK_HELP_TEST_ENTER_URL);
    assert.equal(entry.hostname, '127.0.0.1');
    await browser.call('Network.enable');
    trail.length = 0;
    await browser.call('Page.navigate', { url: entry.href });
    await browser.observed('document.querySelector(".help-search input")');
    await fill(noProject.question, true);
    const result = '.help-results button[data-guide="workbench-open-help"]';
    await browser.observed(`document.querySelector(${JSON.stringify(result)})`);
    const first = await browser.evaluate('[...document.querySelectorAll(".help-results button")].slice(0,3).map(button => button.textContent)');
    assert.ok(first.includes(fixtureGuide.title));
    await browser.evaluate(`document.querySelector(${JSON.stringify(result)}).click()`);
    const section = `.help-article [data-help-section="${noProject.anchor}"]`;
    await browser.observed(`document.querySelector(${JSON.stringify(section)})`);
    assert.equal(await browser.evaluate(`document.querySelector(${JSON.stringify(section)}).textContent`), noProject.heading);
    assert.match(await pageText(), /The cited guide opens while no workspace is selected\./);
    const reads = trail.filter(({ method, params }) => method === 'Network.requestWillBeSent' && params.request.url.endsWith('/search.call'));
    assert.deepEqual(reads.map(({ params }) => JSON.parse(params.request.postData).tools_call.arguments),
      [{ question: noProject.question }, { topic: noProject.topic }]);
    const native = await Promise.all(reads.map(async ({ params }) => {
      const captures = await browser.call('Network.getResponseBody', { requestId: params.requestId });
      const body = captures.base64Encoded ? Buffer.from(captures.body, 'base64').toString('utf8') : captures.body;
      const result = JSON.parse(body).result.result;
      return result.structuredContent ?? JSON.parse(result.content[0].text);
    }));
    assert.equal(native[0].version, native[1].version);
    assert.equal(native[1].version, manifest.productVersion);
    assert.equal(native[1].content, native[0].documents.find(topic => topic.id === noProject.topic).text);
    assert.equal(await browser.evaluate('window.location.origin'), entry.origin);
    assert.equal(await browser.evaluate('window.location.pathname'), '/admin/spaces/service/manage/help');
    await assertNoDiagnostics();
  });
