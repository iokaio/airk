// SPDX-License-Identifier: Apache-2.0
// The release Help reader with the actual local Admin transport.
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import path from 'node:path';
import test from 'node:test';
import { browserSkip, browserHarness } from '../../packages/ui/test/browserHarness.mjs';

const helpPath = '/admin/spaces/service/manage/help';
const fixture = JSON.parse(await readFile(new URL('../../fixtures/split/workbench_help/no-project.json', import.meta.url)));
const knownTitle = 'How do I find a Workbench guide before setup?';
const form = '.help-search';
const q = JSON.stringify;
const node = selector => 'document.querySelector(' + q(selector) + ')';
const nodes = selector => 'Array.from(document.querySelectorAll(' + q(selector) + '))';
const elementByText = (selector, label) =>
  nodes(selector) + '.find(item => item.textContent.trim() === ' + q(label) + ')';

function nativeResult(value) {
  assert.equal(value.ok, true, JSON.stringify(value.error));
  const output = value.result.result;
  return output.structuredContent ?? JSON.parse(output.content[0].text);
}

function cleanHelp(text) {
  assert.doesNotMatch(text, /Complete Help requests|Technical details|Topic ID|workbench_help_|scope_required/);
}

test('browser Help controls use the isolated service and installed guides', {
  skip: browserSkip || !process.env.AIRK_HELP_TEST_ENTER_URL,
  timeout: 120_000,
}, async t => {
  const entry = new URL(process.env.AIRK_HELP_TEST_ENTER_URL);
  assert.equal(entry.protocol, 'http:');
  assert.equal(entry.hostname, '127.0.0.1');
  assert.ok(entry.port && entry.pathname.startsWith('/admin/'));
  const calls = [];
  const staticDirectory = process.env.AIRK_HELP_BROWSER_ASSETS;
  const assetIndex = staticDirectory && await readFile(path.join(staticDirectory, 'index.html'));
  const staticFiles = new Map();
  if (assetIndex) {
    for (const [, name] of assetIndex.toString().matchAll(/\/admin\/assets\/(app\.[a-f0-9]{8}\.(?:js|css))/g)) {
      staticFiles.set('/admin/assets/' + name, await readFile(path.join(staticDirectory, name)));
    }
    assert.equal(staticFiles.size, 2);
  }
  let staticFailure;
  let expireBeforeOverviewHealth = false;
  const overview = '/admin/spaces/service/manage/overview';
  const serve = async ({ requestId, request, responseStatusCode, responseHeaders }) => {
    const url = new URL(request.url);
    assert.equal(url.origin, entry.origin);
    if (url.pathname.startsWith('/admin/spaces/') && responseStatusCode === 200 &&
        responseHeaders.some(header => header.name.toLowerCase() === 'content-type' && header.value.startsWith('text/html'))) {
      if (url.pathname === overview && expireBeforeOverviewHealth) {
        expireBeforeOverviewHealth = false;
        await browser.call('Network.clearBrowserCookies');
      }
      await browser.call('Fetch.fulfillRequest', { requestId, responseCode: 200,
        responseHeaders: responseHeaders.filter(header => !['content-length', 'content-encoding', 'etag'].includes(header.name.toLowerCase())),
        body: assetIndex.toString('base64') });
    } else if (!responseStatusCode && staticFiles.has(url.pathname)) {
      await browser.call('Fetch.fulfillRequest', { requestId, responseCode: 200,
        responseHeaders: [{ name: 'Content-Type', value: url.pathname.endsWith('.js') ? 'text/javascript' : 'text/css' }],
        body: staticFiles.get(url.pathname).toString('base64') });
    } else await browser.call('Fetch.continueRequest', { requestId });
  };
  const browser = await browserHarness((method, params) => {
    if (method === 'Fetch.requestPaused') {
      void serve(params).catch(error => { staticFailure = error; });
      return;
    }
    if (method !== 'Network.requestWillBeSent') return;
    const url = new URL(params.request.url);
    if (url.origin !== entry.origin || !url.pathname.startsWith('/admin/api/v1/')) return;
    calls.push({ id: params.requestId, operation: url.pathname.split('/').at(-1),
      request: params.request.postData ? JSON.parse(params.request.postData) : undefined });
  });
  t.after(async () => {
    try { await browser.close(); }
    finally { t.diagnostic(JSON.stringify({ browser_ownership: browser.observation })); }
  });
  await browser.call('Network.enable');
  if (assetIndex) await browser.call('Fetch.enable', { patterns: [
    { urlPattern: entry.origin + '/admin/spaces/*', resourceType: 'Document', requestStage: 'Response' },
    ...Array.from(staticFiles.keys(), pathname => ({ urlPattern: entry.origin + pathname, requestStage: 'Request' })),
  ] });
  await browser.call('Page.navigate', { url: entry.href });
  await browser.observed('location.origin === ' + q(entry.origin) + ' && location.pathname.startsWith("/admin/spaces/")');
  if (await browser.evaluate('location.pathname') !== helpPath) {
    await browser.call('Page.navigate', { url: entry.origin + helpPath });
  }
  try {
    await browser.observed('location.pathname === ' + q(helpPath) + ' && ' + node('.help-start-grid'));
  } catch (error) {
    const state = await browser.evaluate('({ path: location.pathname, body: document.body?.innerText.slice(0,500) })');
    throw Error('Help did not mount: ' + JSON.stringify(state), { cause: staticFailure ?? error });
  }
  const click = async (selector, label) => {
    const target = label === undefined ? node(selector) : elementByText(selector, label);
    await browser.observed(target);
    await browser.evaluate(target + '.click()');
  };
  const text = selector => browser.evaluate(node(selector) + '?.innerText');
  const home = async () => {
    await click('.help-rail button', 'Help home');
    await browser.observed(node('.help-start-grid'));
  };
  const fill = (question, submit = true) => browser.evaluate(
    '(() => {const input = ' + node(form + ' input') + '; input.value = ' + q(question)
    + '; input.dispatchEvent(new Event("input", {bubbles:true})); if(' + submit + ') input.form.requestSubmit(); })()');
  const last = operation => calls.findLast(call => call.operation === operation);
  const reply = async call => {
    assert.ok(call, 'Expected a real native request');
    const result = await browser.call('Network.getResponseBody', { requestId: call.id });
    return JSON.parse(result.base64Encoded ? Buffer.from(result.body, 'base64').toString('utf8') : result.body);
  };
  const article = async id => {
    await browser.observed(node('.help-article h1') + ' && location.hash.startsWith("#help?")'
      + ' && new URLSearchParams(location.hash.slice("#help?".length)).get("guide") === ' + q(id));
    const call = last('search.call');
    assert.equal(call.request.tools_call.arguments.topic, id);
    const guide = nativeResult(await reply(call));
    assert.equal(guide.topic, id);
    assert.equal(await text('.help-article h1'), guide.title);
    assert.equal(await text('.help-footer span'), 'AIRK ' + guide.version);
    cleanHelp(await text('.help-screen'));
    return guide;
  };
  const offline = active => browser.call('Network.emulateNetworkConditions', {
    offline: active, latency: 0, downloadThroughput: -1, uploadThroughput: -1,
  });

  if (process.env.AIRK_HELP_SESSION_GATE === '1') {
    await t.test('expired browser session keeps Management and reads installed guides', async () => {
      assert.ok(assetIndex, 'The gate case needs branch static assets to expire between the document and health call');
      expireBeforeOverviewHealth = true;
      await browser.call('Page.navigate', { url: entry.origin + overview });
      await click('button', 'Read offline Help');
      const denied = await reply(last('service.health'));
      assert.equal(denied.ok, false);
      assert.equal(denied.error.class, 'unauthenticated');
      await browser.observed(node('.help-start-grid'));
      assert.equal(await browser.evaluate('!!' + node('#console-navigation')), true);
      const prior = calls.filter(call => call.operation === 'search.call').length;
      await fill(fixture.question, false);
      await click('.help-results button[data-guide="' + fixture.topic + '"]');
      await browser.observed(node('.help-article h1'));
      assert.equal(await text('.help-article h1'), knownTitle);
      await home();
      await click('.help-rail button', 'Management');
      await browser.observed('location.pathname === ' + q(overview));
      await browser.observed(elementByText('button', 'Read offline Help'));
      assert.equal(calls.filter(call => call.operation === 'search.call').length, prior);
    });
    return;
  }

  await t.test('appearance switch and Home, Getting started, Topics, Browse all and breadcrumb', async () => {
    const mode = 'document.body.dataset.airkAppearance';
    const initial = await browser.evaluate(mode);
    assert.ok(initial === 'light' || initial === 'dark');
    await click('.airk-appearance-toggle[role=switch]');
    await browser.observed(mode + ' !== ' + q(initial));
    await click('.airk-appearance-toggle[role=switch]');
    await browser.observed(mode + ' === ' + q(initial));
    const targets = [
      ['.help-rail button', 'Getting started', 'index-folder'],
      ['.help-rail button', 'Indexes and sources', 'index-folder'],
      ['.help-rail button', 'Search and evidence', 'workbench-search'],
      ['.help-rail button', 'Agent connections', 'connect-agent'],
      ['.help-start-grid button strong', 'Create your first index', 'index-folder'],
      ['.help-start-grid button strong', 'Find a passage', 'workbench-search'],
      ['.help-start-grid button strong', 'Connect an agent', 'connect-agent'],
      ['.help-home-grid .help-links button', 'Indexes and sources', 'index-folder'],
      ['.help-home-grid .help-links button', 'Search and evidence', 'workbench-search'],
      ['.help-home-grid .help-links button', 'Agent connections', 'connect-agent'],
      ['.help-home-grid .help-links button', 'Jobs and recovery', 'index-progress'],
      ['.help-home-grid .help-links button', 'Saved records and access', 'workbench-record-settings'],
      ['.help-home-grid .help-links button', 'An index needs rebuilding', 'index-rebuild'],
      ['.help-home-grid .help-links button', 'AIRK cannot connect to the service', 'service-check'],
      ['.help-home-grid .help-links button', 'An indexing job stopped', 'index-progress'],
      ['.help-home-grid .help-links button', 'A folder is missing from search', 'workbench-search'],
      ['.help-home-grid .help-links button', 'My agent cannot read a folder', 'scope-which-index'],
    ];
    for (const [selector, label, topic] of targets) {
      await home();
      await click(selector, label);
      await article(topic);
      await click('.help-breadcrumb button', 'Help');
      await browser.observed(node('.help-start-grid'));
    }
    await click('.help-home-grid summary', 'All guides');
    await browser.observed(node('.help-home-grid details[open]'));
    await click('.help-home-grid details button', knownTitle);
    await article(fixture.topic);
    await click('.help-article .help-back');
    await browser.observed(node('.help-start-grid'));
  });

  await t.test('live results, article, section anchors, related topics and return to results', async () => {
    await home();
    assert.equal(await browser.evaluate(node(form + ' button') + '.disabled'), true);
    await click('.help-rail button', 'Search guides');
    assert.equal(await browser.evaluate('document.activeElement === ' + node(form + ' input')), true);
    await fill(fixture.question, false);
    await click(form + ' button', 'Search');
    const result = '.help-results button[data-guide="' + fixture.topic + '"]';
    await browser.observed(node(result));
    const searchCall = last('search.call');
    assert.deepEqual(searchCall.request.tools_call.arguments, { question: fixture.question });
    const search = nativeResult(await reply(searchCall));
    const resultTitles = await browser.evaluate(nodes('.help-results button') + '.map(button=>button.textContent)');
    const published = [...search.documents, ...search.more].filter(topic => !['commands', 'tools', 'topics'].includes(topic.id));
    assert.deepEqual(resultTitles, published.map(topic => topic.title));
    assert.ok(resultTitles.slice(0, 3).includes(knownTitle));
    assert.equal(await text('.help-results h2'), resultTitles.length + (resultTitles.length === 1 ? ' matching guide' : ' matching guides')
      + (search.truncated ? ' shown' : ''));
    await click(result);
    const guide = await article(fixture.topic);
    assert.equal(guide.content, published.find(topic => topic.id === fixture.topic).text);
    assert.match(await text('.help-article'), /The cited guide opens while no workspace is selected/);
    await click('.help-article-nav summary', 'In this guide');
    assert.equal(await browser.evaluate(node('.help-article-nav details') + '.open'), false);
    await click('.help-article-nav summary', 'In this guide');
    await click('.help-article-nav nav button', fixture.heading);
    assert.equal(await browser.evaluate('document.activeElement.dataset.helpSection'), fixture.anchor);
    await click('.help-article .help-back', '← Back to search results');
    await browser.observed(node(result));
    assert.equal(await browser.evaluate('document.activeElement === ' + node(result)), true);
    assert.equal(await browser.evaluate(node(form + ' input') + '.value'), fixture.question);
    await click('.help-rail button', 'Getting started');
    const initial = await article('index-folder');
    const related = await browser.evaluate(nodes('.help-article-nav aside button') + '.map(button=>button.textContent)');
    assert.ok(related.includes('How do I rebuild or repair an index?'));
    await click('.help-article-nav aside button', 'How do I rebuild or repair an index?');
    assert.equal((await article('index-rebuild')).version, initial.version);
    await home();
    await fill(fixture.question);
    await browser.observed(node('.help-results'));
    await click('.help-back', 'Browse all topics →');
    await browser.observed(node('.help-home-grid details[open]'));
  });

  await t.test('unknown guide refusals and index, Workbench and Management destinations', async () => {
    await home();
    await browser.call('Page.navigate', { url: entry.origin + helpPath + '#help?guide=fixture-missing-help-topic' });
    await browser.observed(node('.help-screen [role=alert]'));
    assert.match(await text('.help-screen [role=alert]'), /We couldn’t open this guide/);
    cleanHelp(await text('.help-screen'));
    const refused = await reply(last('search.call'));
    assert.match(JSON.stringify(refused), /unknown_help_topic/);
    await home();

    for (const [selector, label, route, topic] of [
      ['.help-rail a', 'Workbench', 'projects'], ['.help-rail a', 'Management', 'overview'],
      ['.help-actions a', 'Open Indexes', 'index-library', 'index-folder'],
      ['.help-actions a', 'Open Workbench', 'projects', 'workbench-search'],
      ['.help-actions a', 'Open Agents', 'agents', 'connect-agent'],
      ['.help-actions a', 'Open Jobs and logs', 'activity', 'index-progress'],
      ['.help-actions a', 'Open Service and recovery', 'service', 'service-check'],
      ['.help-actions a', 'Open Projects', 'agents#agents?view=workspaces', 'scope-which-index'],
      ['.help-actions a', 'Open Record settings', 'records', 'workbench-record-settings'],
    ]) {
      if (topic) {
        await browser.call('Page.navigate', { url: entry.origin + helpPath + '#help?guide=' + encodeURIComponent(topic) });
        await article(topic);
      }
      const destination = elementByText(selector, label);
      const targetPath = '/admin/spaces/service/manage/' + route;
      await browser.observed(destination);
      assert.equal(await browser.evaluate('(' + destination + ').pathname + (' + destination + ').hash'), targetPath, label);
      await click(selector, label);
      await browser.observed('location.pathname + location.hash === ' + q(targetPath));
      if (topic === 'scope-which-index') await browser.observed(node('#workspace-defaults-heading'));
      await browser.call('Page.navigate', { url: entry.origin + helpPath });
      await browser.observed(node('.help-start-grid'));
    }
  });

  await t.test('question length and related results follow the native release limits', async () => {
    await home();
    const before = calls.length;
    const tooLong = 'Comment vérifier ce qui était déjà indexé après avoir déplacé un dossier et modifié les réglages de recherche ? '.repeat(4) + 'Après ce déplacement ?';
    assert.ok(tooLong.length < 500 && Buffer.byteLength(tooLong) > 500);
    await fill(tooLong);
    await browser.observed(node('.help-screen [role=alert]'));
    assert.match(await text('.help-screen [role=alert]'), /Use a shorter question/);
    assert.equal(calls.length, before);
    await home();
    await fill('index');
    await browser.observed(node('.help-results button'));
    const result = nativeResult(await reply(last('search.call')));
    assert.ok(result.more.length > 0);
    const expected = result.more.find(topic => topic.id !== 'tools' && topic.id !== 'commands' && topic.id !== 'topics');
    assert.ok(expected);
    assert.equal(await text('.help-results button[data-guide="' + expected.id + '"]'), expected.title);
  });

  await t.test('no-results Browse topics, offline recovery, Retry and installed search', async () => {
    await home();
    await fill('blorptangled quixnvops zimmu33');
    await browser.observed(node('.help-empty'));
    const empty = nativeResult(await reply(last('search.call')));
    assert.deepEqual([empty.documents, empty.more], [[], []]);
    await click('.help-empty button', 'Browse topics →');
    await browser.observed(node('.help-home-grid details[open]'));
    try {
      await offline(true);
      await fill(fixture.question);
      await browser.observed(node('.help-screen [role=alert]'));
      assert.match(await text('.help-screen [role=alert]'), /We couldn’t search the release guides/);
      cleanHelp(await text('.help-screen'));
      await offline(false);
      await click('.help-screen [role=alert] button', 'Search again');
      await browser.observed(node('.help-results button'));
      assert.deepEqual(last('search.call').request.tools_call.arguments, { question: fixture.question });
      assert.ok(nativeResult(await reply(last('search.call'))).documents.some(guide => guide.id === fixture.topic));
      await offline(true);
      await fill(fixture.question);
      await browser.observed(node('.help-screen [role=alert]'));
      await click('.help-screen [role=alert] button', 'Browse installed guides');
      await browser.observed(node('.help-library'));
      const beforeInstalled = calls.length;
      await click('.help-results button[data-guide="' + fixture.topic + '"]');
      await browser.observed(node('.help-article h1'));
      assert.equal(await text('.help-article h1'), knownTitle);
      await click('.help-article .help-back');
      await fill('blorptangled quixnvops zimmu33', false);
      await browser.observed(node('.help-empty'));
      assert.match(await text('.help-empty'), /No installed guides match/);
      assert.equal(calls.length, beforeInstalled, 'Installed reads must stay local');
      await fill(fixture.question, false);
      await offline(false);
      await click('.help-library button', 'Search release guides');
      await browser.observed(node('.help-results button'));
      assert.ok(nativeResult(await reply(last('search.call'))).documents.some(guide => guide.id === fixture.topic));
    } finally {
      await offline(false);
    }
  });

  await t.test('Report a problem reads the actual project picker and opens the selected project', async () => {
    await home();
    try {
      await offline(true);
      await click('.help-footer button', 'Report a problem');
      await browser.observed(elementByText('#help-report-draft button', 'Reload projects'));
    } finally {
      await offline(false);
    }
    await click('#help-report-draft button', 'Reload projects');
    const projectLinks = '#help-report-draft a[aria-label^="Continue with this project, "]';
    await browser.observed(node(projectLinks));
    const page = await reply(last('catalog.page'));
    assert.equal(page.ok, true);
    const projects = page.result.page.items.filter(item => item.kind === 'project').map(item => item.value);
    assert.ok(projects.length, 'Seed a fictional project in the private instance first');
    assert.deepEqual(await browser.evaluate(nodes('#help-report-draft li > strong') + '.map(project=>project.textContent)'),
      projects.map(project => project.name));
    const reportBookmark = '/admin/spaces/' + projects[0].id + '/manage/help#help?report=1';
    assert.equal(await browser.evaluate(node(projectLinks) + '.getAttribute("href")'), reportBookmark);
    await click(projectLinks);
    await browser.observed('location.pathname + location.hash === ' + q(reportBookmark)
      + ' && ' + node('#project-help-report'));
    assert.ok(!last('workbench.feedback'), 'Choosing a project must not submit feedback');
  });
});
