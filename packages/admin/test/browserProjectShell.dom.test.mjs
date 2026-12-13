// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { EventEmitter, once } from 'node:events';
import { readFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import test from 'node:test';
import { captureFixturePage } from '../../../scripts/ui-review/capture-fixture.mjs';
import { describe, indexes, scopeIdentity } from '../../ui/test/fixtures/workbenchSearch.mjs';
import { build } from 'esbuild';
import { browserAvailable, browserHarness } from '../../ui/test/browserHarness.mjs';
import { indexLibrary, logBinding, projectBase, projectName, projectRoot, projectsPage, projectShellFixture } from './projectShellFixture.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));
const [script, style] = await Promise.all([
  build({ absWorkingDir: root, entryPoints: ['src/main.tsx'], bundle: true, write: false,
    platform: 'browser', format: 'esm', jsx: 'automatic', jsxImportSource: 'preact' }),
  build({ absWorkingDir: root, entryPoints: ['src/browser.css'], bundle: true, write: false }),
]).then(outputs => outputs.map(output => output.outputFiles[0].contents));
const digest = bytes => 'sha256-' + createHash('sha256').update(bytes).digest('base64');
const html = (await readFile(new URL('../src/index.html', import.meta.url), 'utf8'))
  .replace('{{APP_CSS}}', '/admin/assets/test.css').replace('{{APP_CSS_SRI}}', digest(style))
  .replace('{{APP_JS}}', '/admin/assets/test.js').replace('{{APP_JS_SRI}}', digest(script));
const files = {
  'index.html': { bytes: html },
  'test.js': { bytes: script, type: 'text/javascript' },
  'test.css': { bytes: style, type: 'text/css' },
};

test('browser policy locates ignored settings and keeps the observed defaults and exact diagnostics', { skip: !browserAvailable }, async t => {
  const problems = [
    { section: '[profile:small]', key: 'hooks.deadlineMs.start', code: 'invalid_value', detail: 'must be from 50 to 60000' },
    { section: '[repository:C:/Reports]', key: 'hooks.events.sessionStart', code: 'global_only', detail: 'setting applies globally' },
  ];
  const entries = [
    { key: problems[0].key, group: 'Hooks', description: 'Session start deadline', kind: 'integer', default: 5000, value: 5000, stored: false, global_only: false, minimum: 50, maximum: 60000 },
    { key: problems[1].key, group: 'Hooks', description: 'Record session start', kind: 'boolean', default: true, value: true, stored: false, global_only: true },
  ];
  const settings = { status: 'agent_settings', document: {
    schema: 'airk.agent.settings/1', path: 'C:/Fictional/agent-settings.json', exists: true,
    revision: '0123456789abcdef', digest: 'fedcba9876543210', section: '', entries, sections: [], problems,
  } };
  const fixture = await projectShellFixture(files, { scopedResult: ({ operation }) => operation === 'agents.settings' ? settings : undefined });
  let browser;
  try {
    browser = await browserHarness();
    await browser.call('Page.navigate', { url: fixture.origin + projectBase + '/manage/agent-settings' });
    const alert = 'document.querySelector(".au-problems")';
    await browser.observed(alert + '?.innerText.includes("Profile small")');
    const visible = await browser.evaluate(alert + '.innerText');
    assert.match(visible, /Session start deadline.*Profile small.*outside the allowed range.*50–60,000 ms/);
    assert.match(visible, /Record session start.*Repository C:\/Reports.*applies to the whole service/);
    assert.doesNotMatch(visible, /hooks\.deadlineMs|invalid_value|global_only/);
    const card = alert + '.parentElement';
    const details = card + '.querySelector("details.airk-technical-details")';
    assert.equal(await browser.evaluate(details + '.open'), false);
    const directory = process.env.AIRK_MANAGEMENT_BROWSER_AUDIT_CAPTURE;
    if (directory) t.diagnostic(JSON.stringify({ screenshots: await captureFixturePage(browser, {
      origin: fixture.origin, directory, scene: 'browser-audit-ignored-policy',
    }) }));
    await browser.evaluate(details + '.querySelector("summary").click()');
    for (const problem of problems) assert.ok((await browser.evaluate(details + '.innerText')).includes(problem.code));
    const scope = fixture.requests.find(call => call.operation === 'agents.settings');
    assert.deepEqual(scope.body, { agent_settings: { section: '' } });
    assert.deepEqual(await browser.evaluate('[...document.querySelectorAll(".au-setting output")].map(node => node.textContent)'),
      ['5,000 ms', 'On']);
  } finally {
    await browser?.close();
    await fixture.close();
  }
});

test('every project bookmark uses the Workbench shell and retains its destination and page content',
  { skip: !browserAvailable, timeout: 60_000 }, async () => {
    const record = '77'.repeat(16);
    const cases = [
      ['manage/overview', 'Workspaces', 'payout'],
      ['manage/agents', 'Agents', 'Check saved sessions'],
      ['manage/logs', 'Jobs and logs', 'Check folder logs'],
      ['manage/agent-settings', 'Policy settings', 'Refresh policy'],
      ['manage/help', 'Help', 'Report a problem'],
      ['manage/index-library', null, 'Open the installation-wide index library page'],
      ['manage/activity', null, 'Open the installation-wide activity page'],
      ['manage/storage', null, 'Open the installation-wide storage page'],
      ['manage/recovery', null, 'Open the installation-wide recovery page'],
      ['manage/service', null, 'Open the installation-wide service page'],
      ['manage/usage', null, 'Open the installation-wide usage page'],
      ['manage/search', 'Search', 'Project coverage'],
      ['workbench/search', 'Search', 'Search the project'],
      ['workbench/records', 'Local records', 'Reopen project records'],
      ['workbench/records/' + record, 'Local records', 'Reopen project records'],
      ['workbench/compose', 'Conversation', 'Review the next turn'],
      ['workbench/compose/' + record, 'Conversation', 'Review the next turn'],
    ];
    const fixture = await projectShellFixture(files);
    let browser;
    try {
      browser = await browserHarness();
      for (const [path, active, content] of cases) {
        const url = projectBase + '/' + path;
        await browser.call('Page.navigate', { url: fixture.origin + url });
        await browser.observed('document.querySelector(".wk-breadcrumb strong")?.textContent === ' + JSON.stringify(projectName));
        const rendered = await browser.evaluate(`({
          url: location.pathname,
          brand: document.querySelector(".wk-title-bar .wk-brand")?.textContent,
          titleBarLogo: document.querySelector(".wk-title-bar .wk-brand i")?.getAttribute("aria-hidden"),
          railBrand: document.querySelector(".wk-rail .wk-brand")?.textContent ?? null,
          groups: [...document.querySelectorAll('.wk-shell .wk-rail nav section > .wk-eyebrow')].map(node => node.textContent),
          active: document.querySelector('.wk-shell .wk-rail [aria-current=page]')?.textContent ?? null,
          picker: document.querySelector('.wk-shell .wk-header .wk-switch a')?.getAttribute('href'),
          main: document.querySelector('.wk-shell .wk-main')?.innerText,
          coverage: document.querySelector('.wb-project-coverage')?.getAttribute('aria-label'),
        })`);
        assert.equal(rendered.url, url);
        assert.equal(rendered.brand, path === 'manage/help' ? 'AIRK Help' : path.startsWith('manage/') ? 'AIRK Management' : 'AIRK Workbench');
        assert.equal(rendered.titleBarLogo, 'true');
        assert.equal(rendered.railBrand, null);
        assert.deepEqual(rendered.groups, ['Workspace', 'Supervision', 'Manage', 'Settings', 'Help'], path);
        assert.equal(rendered.active, active, path);
        assert.equal(rendered.picker, projectsPage, path);
        if (content === 'Project coverage') assert.equal(rendered.coverage, content);
        else assert.ok(rendered.main.includes(content), path + '\n' + rendered.main);
      }
      await browser.call('Page.navigate', { url: fixture.origin + projectBase + '/manage/overview' });
      await browser.observed('document.querySelector(".wk-breadcrumb strong")?.textContent === ' + JSON.stringify(projectName));
      assert.equal(await browser.evaluate('document.querySelector(".wk-switch [data-help-action=help]").getAttribute("href")'), '/admin/spaces/service/manage/help');
      const start = fixture.requests.filter(request => request.operation === 'project.describe').length;
      await browser.evaluate(`[...document.querySelectorAll('.wk-rail a')].find(node => node.textContent === 'Jobs and logs').click()`);
      await browser.observed('location.pathname.endsWith("/manage/logs") && document.activeElement.matches(".wk-main")');
      assert.equal(fixture.requests.filter(request => request.operation === 'project.describe').length, start);
      const logField = 'document.querySelector(".wk-main select")';
      const loadLogs = '[...document.querySelectorAll(".wk-main button")].find(node => node.textContent.trim() === "Check folder logs")';
      await browser.observed(logField + ' && ' + loadLogs + '?.disabled === true');
      assert.deepEqual(await browser.evaluate('[...(' + logField + ').options].map(option => option.textContent)'), ['Choose a folder', 'Payout export']);
      await browser.evaluate('{ const picker = ' + logField + '; picker.selectedIndex = 1; picker.dispatchEvent(new Event("change", { bubbles: true })); }');
      await browser.observed(loadLogs + '?.disabled === false');
      assert.equal(await browser.evaluate(logField + '.selectedOptions[0].textContent'), 'Payout export');
      assert.equal(await browser.evaluate('document.querySelector(".wk-main").innerText.includes(' + JSON.stringify(logBinding) + ')'), false);
      const detail = fixture.requests.find(request => request.operation === 'catalog.detail');
      assert.equal(detail?.body?.catalog_detail?.entity?.id, await browser.evaluate(logField + '.value'));
      await browser.evaluate(loadLogs + '.click()');
      await browser.observed('document.querySelector(".wk-main").innerText.includes("No recent log entries for Payout export.")');
      const projectPanel = 'document.querySelector(".wb-project-coverage")';
      assert.equal(await browser.evaluate(projectPanel + '.innerText.includes(' + JSON.stringify(projectRoot) + ')'), false);
      assert.equal(await browser.evaluate('document.querySelector(".wk-main").innerText.includes("0 of 0 loaded entries shown")'), false);
      const pathDisclosure = projectPanel + '.querySelector(".airk-source-path")';
      assert.equal(await browser.evaluate(pathDisclosure + '.open'), false);
      assert.equal(await browser.evaluate(pathDisclosure + '.querySelector("summary").innerText'), 'Show folder path');
      await browser.evaluate(pathDisclosure + '.querySelector("summary").click()');
      assert.equal(await browser.evaluate(pathDisclosure + '.querySelector("p").innerText'), projectRoot);
      await browser.evaluate(pathDisclosure + '.querySelector("summary").click()');
      const project = projectBase.split('/').at(-1);
      assert.deepEqual(fixture.requests.find(request => request.operation === 'logs.project_recent'), {
        path: '/admin/api/v1/spaces/' + project + '/call/logs.project_recent', operation: 'logs.project_recent',
        body: { scoped_logs: { request: { project: logBinding, limit: 32 } } },
      });
      const directory = process.env.AIRK_UI_REVIEW_DIRECTORY;
      if (directory && process.env.AIRK_UI_REVIEW_SCENES?.split(',').includes('project-folder-logs')) {
        for (const path of await captureFixturePage(browser, { origin: fixture.origin, directory, scene: 'project-folder-logs' })) console.log(path);
      }
      await browser.evaluate('history.back()');
      await browser.observed('location.pathname.endsWith("/manage/overview") && document.querySelector(".wk-header h1")?.textContent === "Project overview"');
    } finally {
      try { await browser?.close(); } finally { await fixture.close(); }
    }
  });

test('Management Review opens the chosen project directly on changed-file evidence', { skip: !browserAvailable }, async () => {
  const lookup = Promise.withResolvers();
  const fixture = await projectShellFixture(files, { beforeDescribe: () => lookup.promise });
  let browser;
  const reviewPath = '/admin/spaces/service/manage/search#review/changes';
  const bookmark = projectBase + '/workbench/search#review/changes';
  const current = name => 'document.querySelector(' + JSON.stringify('.wk-rail nav [aria-label="' + name + '"]') + ')';
  try {
    browser = await browserHarness();
    await browser.call('Page.navigate', { url: fixture.origin + reviewPath });
    const link = 'document.querySelector(' + JSON.stringify('main a[href="' + bookmark + '"]') + ')';
    await browser.observed(link);
    await browser.evaluate(link + '.click()');
    await browser.observed('location.pathname+location.hash===' + JSON.stringify(bookmark) + ' && !!document.querySelector(".wk-header h1")');
    assert.equal(await browser.evaluate('document.querySelector(".wk-header h1").textContent'), 'Evidence desk');
    assert.equal(await browser.evaluate(current('Search') + '.getAttribute("aria-current")'), null);
    assert.equal(await browser.evaluate(current('Evidence desk') + '.getAttribute("aria-current")'), 'page');
    lookup.resolve();
    const task = 'document.querySelector(".project-impact fieldset select")';
    await browser.observed(task + '?.value === "changes"');
    assert.equal(await browser.evaluate('document.querySelector(".wk-breadcrumb strong").textContent'), projectName);
    assert.equal(await browser.evaluate('document.querySelector(".project-impact fieldset label:nth-of-type(2) option:nth-of-type(2)").textContent'), 'Payout export');
    assert.ok(fixture.requests.some(call => call.operation === 'project.describe' && call.path.includes(projectBase.split('/').at(-1))));
    assert.equal(fixture.requests.some(call => call.operation === 'search.call'), false);
    await browser.evaluate(current('Search') + '.click()');
    await browser.observed(current('Search') + '?.getAttribute("aria-current") === "page" && location.hash === ""');
    await browser.evaluate('history.back()');
    await browser.observed(current('Evidence desk') + '?.getAttribute("aria-current") === "page" && ' + task + '?.value === "changes"');
    assert.equal(await browser.evaluate('location.pathname+location.hash'), bookmark);
  } finally {
    lookup.resolve();
    try { await browser?.close(); } finally { await fixture.close(); }
  }
});

test('a Review bookmark cannot switch the active browser project', { skip: !browserAvailable, timeout: 30_000 }, async () => {
  const fixture = await projectShellFixture(files);
  const searchPath = projectBase + '/workbench/search';
  const otherProject = 'prj_' + '9e'.repeat(16);
  const otherSearchPath = '/admin/spaces/' + otherProject + '/workbench/search';
  assert.notEqual(otherSearchPath, searchPath);
  const current = name => 'document.querySelector(' + JSON.stringify('.wk-rail nav [aria-label="' + name + '"]') + ')';
  // Keep the original project's browser session mounted while changing the URL.
  const openReview = path => `new Promise(resolve => {
    addEventListener('hashchange', () => requestAnimationFrame(() => resolve(location.pathname + location.hash)), { once: true });
    history.pushState(null, '', ${JSON.stringify(path)});
    location.hash = 'review/changes';
  })`;
  let browser;
  try {
    browser = await browserHarness();
    await browser.call('Page.navigate', { url: fixture.origin + searchPath });
    await browser.observed(current('Search') + '?.getAttribute("aria-current") === "page" && !!document.querySelector("#wb-query")');
    assert.equal(await browser.evaluate(openReview(otherSearchPath)), otherSearchPath + '#review/changes');
    assert.equal(await browser.evaluate(current('Search') + '.getAttribute("aria-current")'), 'page');
    assert.equal(await browser.evaluate('document.querySelector(".project-impact")'), null);
    assert.equal(await browser.evaluate('document.querySelector(".wk-breadcrumb strong").textContent'), projectName);
    assert.equal(fixture.requests.some(call => call.path.includes('/' + otherProject + '/') || call.operation === 'search.call'), false);

    assert.equal(await browser.evaluate(openReview(searchPath)), searchPath + '#review/changes');
    await browser.observed(current('Evidence desk') + '?.getAttribute("aria-current") === "page" && ' +
      'document.querySelector(".project-impact fieldset select")?.value === "changes"');
  } finally {
    try { await browser?.close(); } finally { await fixture.close(); }
  }
});

test('the Indexes sidebar link opens the in-page Index Library from project management and Workbench',
  { skip: !browserAvailable, timeout: 30_000 }, async () => {
    const fixture = await projectShellFixture(files);
    let browser;
    try {
      browser = await browserHarness();
      for (const route of ['workbench/search', 'manage/overview']) {
        const url = projectBase + '/' + route;
        await browser.call('Page.navigate', { url: fixture.origin + url });
        await browser.observed('document.querySelector(".wk-breadcrumb strong")?.textContent === ' + JSON.stringify(projectName));
        const indexes = `[...document.querySelectorAll('.wk-rail a')].find(link => link.textContent === 'Indexes')`;
        assert.equal(await browser.evaluate(indexes + '.getAttribute("href")'), indexLibrary);
        await browser.evaluate(indexes + '.click()');
        const library = `[...document.querySelectorAll('.wk-main [aria-label="Index setup"] h2')].find(heading => heading.checkVisibility() && heading.textContent === 'Indexes and sources')`;
        await browser.observed('location.pathname !== ' + JSON.stringify(url) + ' || !!(' + library + ')');
        assert.equal(await browser.evaluate('location.pathname'), url, route);
        assert.ok(await browser.evaluate('!!(' + library + ')'), route);
        await browser.evaluate('document.querySelector("[data-help-action=return-to-project]").click()');
        await browser.observed(`!document.querySelector('.wk-main [aria-label="Index setup"]')`);
        assert.equal(await browser.evaluate('location.pathname'), url, route);
      }
    } finally {
      try { await browser?.close(); } finally { await fixture.close(); }
    }
  });

test('every installation-wide Admin page uses the Management shell',
  { skip: !browserAvailable, timeout: 60_000 }, async () => {
    const views = ['overview', 'index-library', 'activity', 'agents', 'agent-settings', 'storage', 'recovery',
      'service', 'logs', 'usage', 'search', 'help', 'records', 'scoring'];
    const fixture = await projectShellFixture(files);
    const transitions = new EventEmitter();
    let browser;
    try {
      browser = await browserHarness((method, params) => {
        if (method === 'Page.frameNavigated' && !params.frame.parentId) transitions.emit(params.frame.url);
      });
      for (const view of views) {
        const url = '/admin/spaces/service/manage/' + view;
        const target = fixture.origin + url;
        await Promise.all([
          once(transitions, target, { signal: AbortSignal.timeout(5_000) }),
          browser.call('Page.navigate', { url: target }),
        ]);
        const brand = view === 'help' ? 'AIRK Help' : 'AIRK Management';
        await browser.observed('location.pathname === ' + JSON.stringify(url)
          + ' && document.querySelector(".admin-console .wk-navigation") && document.querySelector(".admin-console main")'
          + ' && document.querySelector(".wk-title-bar .wk-brand")?.textContent === ' + JSON.stringify(brand));
        assert.equal(await browser.evaluate('document.querySelector(".wk-title-bar .wk-brand").textContent'), brand);
        assert.equal(await browser.evaluate('location.pathname'), url);
      }
    } finally {
      try { await browser?.close(); } finally { await fixture.close(); }
    }
  });

test('Folder defaults keeps its saved link and opens in Settings',
  { skip: !browserAvailable, timeout: 30_000 }, async () => {
    const fixture = await projectShellFixture(files);
    const agents = '/admin/spaces/service/manage/agents';
    const bookmark = agents + '#agents?view=workspaces';
    const entry = name => 'document.querySelector(' + JSON.stringify('#console-navigation [aria-label="' + name + '"]') + ')';
    const selected = entry('Settings') + '?.getAttribute("aria-current") === "page" && '
      + '[...document.querySelectorAll(\'main [aria-label="Settings views"] [aria-pressed=true]\')].map(tab => tab.textContent).join() === "Folder defaults"';
    let browser;
    try {
      browser = await browserHarness();
      await browser.call('Page.navigate', { url: fixture.origin + bookmark });
      await browser.observed(selected);
      await browser.observed('document.querySelector("main h1")?.textContent === "Settings"');
      await browser.observed('document.querySelector("#workspace-defaults-heading")');
      assert.equal(await browser.evaluate('location.pathname + location.hash'), bookmark);
      await browser.evaluate(entry('Agents') + '.click()');
      await browser.observed('document.querySelector("main h1")?.textContent === "Agents" && !location.hash');
      assert.equal(await browser.evaluate('!!document.querySelector("#workspace-defaults-heading").closest("[hidden]")'), true);
      await browser.evaluate('history.back()');
      await browser.observed(selected + ' && location.pathname + location.hash === ' + JSON.stringify(bookmark));
      await browser.evaluate(entry('Overview') + '.click()');
      await browser.observed('document.querySelector(".admin-overview")');
    } finally {
      try { await browser?.close(); } finally { await fixture.close(); }
    }
  });

test('Management subviews keep one shared toolbar and retain bookmark selection',
  { skip: !browserAvailable, timeout: 30_000 }, async () => {
    const fixture = await projectShellFixture(files);
    const base = '/admin/spaces/service/manage/';
    const toolbar = label => 'document.querySelector(' + JSON.stringify('main [role=group][aria-label="' + label + '"]') + ')';
    const tab = (label, button) => '[...' + toolbar(label) + '.querySelectorAll("button")].find(node => node.textContent.trim() === ' + JSON.stringify(button) + ')';
    const active = (label, button) => tab(label, button) + '?.getAttribute("aria-pressed") === "true"';
    const jobs = 'Jobs and logs views';
    const service = 'Service and recovery views';
    let browser;
    try {
      browser = await browserHarness();
      await browser.call('Page.navigate', { url: fixture.origin + base + 'activity#activity?tab=requests' });
      await browser.observed(toolbar(jobs) + ' && ' + active(jobs, 'Requests'));
      assert.equal(await browser.evaluate('location.hash'), '#activity?tab=requests');
      assert.equal(await browser.evaluate('document.querySelector(\'[aria-label="Activity views"]\')'), null);
      await browser.evaluate(tab(jobs, 'Events') + '.click()');
      await browser.observed(active(jobs, 'Events') + ' && location.hash === "#activity?tab=events"');
      await browser.evaluate(tab(jobs, 'Usage') + '.click()');
      await browser.observed(active(jobs, 'Usage') + ' && location.pathname.endsWith("/usage")');
      await browser.observed('document.querySelector(".admin-usage")');
      await browser.evaluate('history.back()');
      await browser.observed(active(jobs, 'Events') + ' && location.hash === "#activity?tab=events"');
      await browser.call('Page.navigate', { url: fixture.origin + base + 'logs#logs?job=' + '63'.repeat(32) });
      await browser.observed(toolbar(jobs) + ' && ' + active(jobs, 'Logs'));
      await browser.observed('document.querySelector("main").innerText.includes("Selected job")');
      assert.equal(await browser.evaluate('document.querySelector("main").innerText.includes(' + JSON.stringify('63'.repeat(32)) + ')'), false);

      await browser.call('Page.navigate', { url: fixture.origin + base + 'storage' });
      await browser.observed(toolbar(service) + ' && ' + active(service, 'Storage'));
      assert.equal(await browser.evaluate('document.querySelector(\'[aria-label="Service views"]\')'), null);
      await browser.evaluate(tab(service, 'Verification') + '.click()');
      await browser.observed(active(service, 'Verification') + ' && location.pathname.endsWith("/recovery")');
      assert.equal(await browser.evaluate('document.querySelector("main h1").textContent'), 'Service and recovery');
      await browser.evaluate('history.back()');
      await browser.observed(active(service, 'Storage') + ' && location.pathname.endsWith("/storage")');
      await browser.evaluate('document.querySelector(\'#console-navigation button[aria-label="Overview"]\').click()');
      await browser.observed('document.querySelector(".admin-overview")');
    } finally {
      try { await browser?.close(); } finally { await fixture.close(); }
    }
  });

test('Record settings provides read-only policy beside the same scoped project picker',
  { skip: !browserAvailable, timeout: 30_000 }, async () => {
    const policy = Promise.withResolvers();
    const revision = 'c7'.repeat(8);
    const setting = (name, value) => ({
      key: 'workbench.records.conversation.' + name, value, kind: 'choice', group: 'Records', default: value,
      description: '', global_only: true, stored: true,
    });
    const result = { document: { schema: 'airk.agent-settings/1', revision, section: '', digest: 'ab'.repeat(32),
      path: 'C:/Example/settings.conf', exists: true, sections: [], problems: [],
      entries: [setting('capture', 'outline'), setting('retention', 'days_90')],
    } };
    const fixture = await projectShellFixture(files, { exchange: async ({ operation }) => {
      if (operation === 'agents.settings') {
        await policy.promise;
        return { envelope: { result } };
      }
    } });
    const policyView = 'document.querySelector(\'main section[aria-label="Record settings"]\')';
    let browser;
    try {
      browser = await browserHarness();
      await browser.call('Page.navigate', { url: fixture.origin + '/admin/spaces/service/manage/records' });
      await browser.observed(policyView + '?.innerText.includes("Reading saved settings")');
      await browser.observed('document.querySelector(\'#console-navigation [aria-label="Settings"][aria-current=page]\')');
      assert.deepEqual(await browser.evaluate('[...document.querySelectorAll(\'main [aria-label="Settings views"] button\')].map(tab => [tab.textContent, tab.getAttribute("aria-pressed")])'),
        [['Folder defaults', 'false'], ['Record settings', 'true'], ['Local scoring status', 'false']]);
      policy.resolve();
      await browser.observed(policyView + '?.innerText.includes("The policy applies to this AIRK installation.")');
      const selects = await browser.evaluate('[...' + policyView + '.querySelectorAll("select")].map(node=>[node.selectedOptions[0].textContent,node.disabled])');
      assert.deepEqual(selects, [['Conversation records', false], ['Outline only', true], ['90 days', true]]);
      assert.equal(await browser.evaluate(policyView + '.querySelector(".airk-technical-details").open'), false);
      assert.equal(await browser.evaluate(policyView + '.innerText.includes(' + JSON.stringify(revision) + ')'), false);
      assert.deepEqual(fixture.requests.find(request => request.operation === 'agents.settings')?.body, { agent_settings: { section: '' } });
      const picker = 'document.querySelector(' + JSON.stringify('a[href="' + projectBase + '/workbench/records"]') + ')';
      await browser.observed(picker);
      assert.deepEqual(fixture.requests.map(request => request.operation).sort(), ['agents.settings', 'catalog.page', 'service.health']);
      await browser.evaluate(picker + '.click()');
      await browser.observed('document.getElementById("project-records")');
      assert.ok(fixture.requests.some(request => request.operation === 'project.describe'));
    } finally {
      policy.resolve();
      try { await browser?.close(); } finally { await fixture.close(); }
    }
  });

test('project Management and Help keep named breadcrumbs while the project loads or is unavailable',
  { skip: !browserAvailable, timeout: 30_000 }, async t => {
    let ready = Promise.withResolvers();
    const fixture = await projectShellFixture(files, { state: 'not_found', beforeDescribe: () => ready.promise });
    const directory = process.env.AIRK_UI_REVIEW_DIRECTORY;
    let browser;
    try {
      browser = await browserHarness();
      const projectId = projectBase.split('/').at(-1);
      for (const [view, loading, unavailable] of [
        ['overview', 'Project loading', 'Project unavailable'],
        ['help', 'Help', 'Help'],
      ]) {
        ready = Promise.withResolvers();
        await browser.call('Page.navigate', { url: fixture.origin + projectBase + '/manage/' + view });
        const breadcrumb = 'document.querySelector(".wk-breadcrumb")';
        await browser.observed(breadcrumb + '?.querySelector("strong")?.textContent === ' + JSON.stringify(loading));
        assert.equal(await browser.evaluate(breadcrumb + '.innerText.includes(' + JSON.stringify(projectId) + ')'), false);
        assert.equal(await browser.evaluate('document.querySelector(".wk-switch a").getAttribute("href")'), projectsPage);
        if (directory) {
          const paths = await captureFixturePage(browser, { origin: fixture.origin, directory, scene: 'project-' + view + '-loading' });
          paths.forEach(path => t.diagnostic(path));
        }
        ready.resolve();
        await browser.observed('document.querySelector(".wk-shell .wk-main h1")?.textContent === "Project not found"');
        assert.equal(await browser.evaluate(breadcrumb + '.querySelector("strong").textContent'), unavailable);
        assert.equal(await browser.evaluate(breadcrumb + '.innerText.includes(' + JSON.stringify(projectId) + ')'), false);
        if (directory) {
          const paths = await captureFixturePage(browser, { origin: fixture.origin, directory, scene: 'project-' + view + '-unavailable' });
          paths.forEach(path => t.diagnostic(path));
        }
        await browser.evaluate('document.querySelector(".wk-switch a").click()');
        await browser.observed('location.pathname === ' + JSON.stringify(projectsPage) + ' && !!document.querySelector("#console-navigation")');
      }
    } finally {
      ready.resolve();
      try { await browser?.close(); } finally { await fixture.close(); }
    }
  });

test('project Evidence desk retains scoped results and the Workbench navigation',
  { skip: !browserAvailable, timeout: 80_000 }, async t => {
    let hold, crossed = false;
    let relatedDisabled = false;
    const sourcePath = 'src/csv.rs';
    const savedSession = 'b5'.repeat(16);
    const observedAt = 1796659200000;
    const testPath = 'tests/payout.rs';
    const scope = selection => ({ owner: 'admin', scope_identity: scopeIdentity, catalog_revision: selection.expected_catalog_revision });
    const fixture = await projectShellFixture(files, { scopedResult: async ({ operation, body }) => {
      if (operation === 'workbench.scope') return { ...body, identity: '78'.repeat(32), selection: scope(body) };
      const tool = body.method?.tools_call;
      if (operation !== 'search.call' || !tool) return undefined;
      if (hold) {
        const current = hold;
        hold = undefined;
        await current.promise;
      }
      const selection = body.selection;
      const observation = { selection: scope(selection), members: [{
        index_id: crossed ? indexes[1].id : selection.index_ids[0], memberships: selection.project_ids.map(project_id => ({ project_id })),
      }] };
      const native = value => ({ status: 'tool_result', result: { isError: false, structuredContent: value } });
      if (tool.tool === 'workbench_trail_sessions') return native({
        schema: 'airk.workbench.trail-sessions/1', index_id: selection.index_ids[0],
        sessions: [savedSession], next_after: null, scan_limited: false,
      });
      if (tool.tool === 'trail_query') return native({
        schema: 'airk.workbench.trail-query/1', result: {
          index_id: selection.index_ids[0], session_id: savedSession, status: 'found',
          events: tool.arguments.cursor ? [{
            row: { id: '73'.repeat(16), observed_at_ms: observedAt + 4000, status: 'observed',
              event: { kind: 'mcp_read', outcome: { kind: 'completed' } } },
          }] : [{
            row: { id: '71'.repeat(16), sequence: 1, observed_at_ms: observedAt, status: 'observed',
              event: { kind: 'command_launch', execution_id: 'exec_' + '73'.repeat(16), command_text: 'cargo test payout::quotes_csv_amount' } },
          }, {
            row: { id: '72'.repeat(16), sequence: 2, observed_at_ms: observedAt + 3000, status: 'observed',
              event: { kind: 'test_receipt', runner: 'cargo', completion: 'finished_tests', counts: { passed: 2, failed: 1, ignored: 0 },
                failing_names: ['payout::quotes_csv_amount'] } },
          }],
          next_cursor: tool.arguments.cursor ? null : 'private-activity-continuation',
          gaps: tool.arguments.cursor ? [] : [{ kind: 'completion_unknown', count: 1 }],
        },
      });
      if (tool.tool === 'review_changes' && tool.arguments.input.text === 'missing-review-file.rs') return native({
        files: [{ path: 'missing-review-file.rs', change: { change: 'modified' }, reads: [
          { response: { isError: false, structuredContent: { scope_observation: observation,
            read: { status: 'unknown', requested_path: 'missing-review-file.rs', resolved_path: null } } } },
        ] }], total: 1, read_errors: false,
      });
      if (tool.tool === 'review_changes') return native({
        files: [{ path: sourcePath, change: { change: 'modified' }, reads: [
          { response: { isError: false, structuredContent: { scope_observation: observation } } },
          { response: { isError: true, structuredContent: { error: { code: 'fixture_file_read_failed' } } } },
        ] }, { path: testPath, change: { change: 'modified' }, test_candidate: true, reads: [
          { response: { isError: false, structuredContent: { scope_observation: observation } } },
        ] }],
        total: 2, read_errors: true, candidate_basis: 'static_candidates',
      });
      if (tool.tool === 'airk_related_code' && relatedDisabled) return {
        status: 'tool_result', result: { isError: true, structuredContent: { error: { code: 'tool_disabled' } } },
      };
      if (tool.tool === 'airk_related_code') return native({
        scope_observation: observation, schema: 'airk.agent.related/1', purpose: tool.arguments.purpose, limit_reached: 'time',
        target: { path: sourcePath, range: { start: 88, end: 90 }, name: 'write_payout_row' },
        locations: [{ path: sourcePath, name: 'write_payout_row', range: { start: 88, end: 90 }, why: 'Indexed definition of the requested symbol.' }],
      });
      if (tool.tool === 'airk_session_map') return native({
        scope_observation: observation, schema: 'airk.agent.map/1', focus: tool.arguments.focus,
        publication: indexes[0].publication.token, files: 12, budget_tokens: 1000, approximate_tokens: 32,
        cuts: ['test folders'], text: 'Main components\nPayout export writes CSV rows.\nTests cover the expected payout columns.',
      });
      if (tool.tool === 'airk_covering_tests') return native({
        scope_observation: observation, schema: 'airk.agent.tests/1', target: { path: sourcePath },
        links: [{ path: testPath, tests: ['reads_v1_payout'], uses: ['write_payout_row'] }], examination_truncated: true,
      });
      return undefined;
    } });
    const directory = process.env.AIRK_UI_REVIEW_DIRECTORY;
    const area = 'document.querySelector(\'[aria-label="Workbench impact and agent facts"]\')';
    const activity = name => '[...document.querySelectorAll(".wb-activities button")].find(button => button.textContent.trim() === ' + JSON.stringify(name) + ')';
    const rail = name => '[...document.querySelectorAll(".wk-rail :is(a,button)")].find(item => item.textContent.trim() === ' + JSON.stringify(name) + ')';
    let browser, pending;
    try {
      browser = await browserHarness();
      await browser.call('Page.navigate', { url: fixture.origin + projectBase + '/workbench/search' });
      await browser.observed('document.querySelector(".wk-breadcrumb strong")?.textContent === ' + JSON.stringify(projectName));
      const joined = await browser.evaluate('!!' + rail('Evidence desk'));
      assert.ok(joined || !directory, 'Capture only after joining the Workbench destinations');
      const go = async (destination, fallback) => {
        const entry = joined ? rail(destination) : activity(fallback);
        await browser.observed(entry);
        await browser.evaluate(entry + '.click()');
        if (joined) await browser.observed(rail(destination) + '?.getAttribute("aria-current") === "page"');
      };
      await go('Evidence desk', 'Evidence');
      const impactButton = '[...document.querySelectorAll(".wb-search button")].find(button => button.textContent.trim() === "Impact and agent facts")';
      await browser.observed(impactButton);
      await browser.evaluate(impactButton + '.click()');
      await browser.observed(area);
      const capture = async (scene, focus) => {
        assert.equal(await browser.evaluate('document.querySelector(".wk-title-bar .wk-brand")?.textContent'), 'AIRK Workbench');
        const selected = process.env.AIRK_UI_REVIEW_SCENES?.split(',');
        if (!directory || selected && !selected.includes(scene)) return;
        const destination = scene.startsWith('project-run-activity') ? 'Run activity' : 'Evidence desk';
        assert.equal(await browser.evaluate(rail(destination) + '?.getAttribute("aria-current")'), 'page');
        assert.equal(await browser.evaluate('document.querySelector(".wk-header h1")?.innerText'), destination);
        if (destination === 'Run activity') {
          assert.match(await browser.evaluate('document.querySelector(".wk-header")?.innerText'), /See what happened during this run\./);
        }
        const repeatedHeading = '[...' + area + '.querySelectorAll("h2")].some(heading => heading.textContent.trim() === ' + JSON.stringify(destination) + ')';
        assert.equal(await browser.evaluate(repeatedHeading), false);
        assert.equal(await browser.evaluate('document.querySelector(".wb-activities")'), null);
        await browser.evaluate('document.querySelector(".wk-main")?.scrollTo(0, 0); window.scrollTo(0, 0);');
        if (focus) await browser.evaluate(focus + '?.scrollIntoView({ block: "nearest" })');
        const paths = await captureFixturePage(browser, { origin: fixture.origin, directory, scene });
        paths.forEach(path => t.diagnostic(path));
      };
      const enter = (selector, value, event) => browser.evaluate(`(() => {
        const field = ${area}.querySelector(${JSON.stringify(selector)});
        field.value = ${JSON.stringify(value)};
        field.dispatchEvent(new Event(${JSON.stringify(event)}, { bubbles: true }));
      })()`);
      const select = (order, value) => enter('fieldset > label:nth-of-type(' + order + ') select', value, 'change');
      const seen = value => browser.observed(area + '?.innerText.includes(' + JSON.stringify(value) + ')');
      const run = () => browser.evaluate(area + '.querySelector("fieldset button").click()');
      const details = area + '.querySelector(".airk-technical-details")';
      for (const [mode, title, toolName, expected] of [
        ['changes', 'Changed files', 'review_changes', 'Some checks unavailable'],
        ['impact', 'Impact candidates', 'review_changes', 'Some checks unavailable'],
        ['tests', 'Test candidates', 'review_changes', 'Test candidate · Not run'],
        ['related', 'Related code', 'airk_related_code', 'Indexed definition of the requested symbol.'],
        ['map', 'Session map', 'airk_session_map', 'Payout export writes CSV rows.'],
        ['covering', 'Covering tests', 'airk_covering_tests', 'reads_v1_payout'],
      ]) {
        await select(1, mode);
        await browser.observed(area + '.querySelector("select").selectedOptions[0].textContent === ' + JSON.stringify(title));
        assert.equal(await browser.evaluate(area + '.querySelector("fieldset > label").firstChild.textContent.trim()'), 'Task');
        if (mode === 'related') await seen('Enter a file, symbol or change to find related code');
        await capture('project-evidence-' + mode + '-ready');
        await select(2, indexes[0].id);
        if (toolName === 'review_changes') await enter('textarea', [sourcePath, testPath].join('\n'), 'input');
        if (mode === 'related' || mode === 'covering') await enter('input', sourcePath, 'input');
        if (mode === 'related') {
          assert.equal(await browser.evaluate(area + '.innerText.includes("Deadline in milliseconds")'), false);
          assert.equal(await browser.evaluate(area + '.innerText.includes("Investigate a change")'), true);
        }
        if (mode === 'map') assert.equal(await browser.evaluate(area + '.innerText.includes("All observed relationships")'), true);
        if (mode === 'changes') {
          pending = hold = Promise.withResolvers();
          await run();
          await seen('Reading indexed evidence');
          await capture('project-evidence-changes-loading', area + '.querySelector("[role=status]")');
          pending.resolve();
        } else {
          await run();
        }
        await seen(expected);
        await seen('Payout export');
        assert.equal(await browser.evaluate(details + '.open'), false);
        const read = fixture.requests.findLast(frame => frame.operation === 'search.call' && frame.body.method.tools_call.tool === toolName);
        assert.deepEqual(read.body.selection.index_ids, [indexes[0].id]);
        assert.equal(Object.hasOwn(read.body.method.tools_call.arguments, 'deadline_ms'), false);
        if (toolName === 'review_changes') assert.deepEqual(read.body.method.tools_call.arguments.input, {
          format: 'paths', text: [sourcePath, testPath].join('\n'), change: 'modified',
        });
        await capture('project-evidence-' + mode + '-partial', area + '.querySelector(' + JSON.stringify('table, [aria-label="Related evidence"]') + ')');
        if (mode === 'changes' || mode === 'related' || mode === 'map') {
          await browser.evaluate(details + '.querySelector("summary").click()');
          await capture('project-evidence-' + mode + '-technical-details', details + '.querySelector("summary")');
          await browser.evaluate(details + '.querySelector("summary").click()');
        }
      }
      await select(1, 'related');
      await select(2, indexes[0].id);
      await enter('input', sourcePath, 'input');
      relatedDisabled = true;
      await run();
      await seen('This evidence tool is off. Turn it on in Agent settings, then try again.');
      assert.equal(await browser.evaluate(area + '.innerText.includes("tool_disabled")'), false);
      assert.equal(await browser.evaluate(details + '.open'), false);

      await select(1, 'changes');
      await select(2, indexes[0].id);
      await enter('textarea', 'missing-review-file.rs', 'input');
      await run();
      await seen('Some checks unavailable');
      const changed = area + '.querySelector(\'[aria-label="Changed files"] tbody tr\')';
      assert.deepEqual(await browser.evaluate('[...(' + changed + ').cells].map(cell => cell.innerText)'),
        ['missing-review-file.rs', 'Modified', 'Some checks unavailable']);
      await seen('Some files could not be read in Payout export.');
      assert.equal(await browser.evaluate(details + '.open'), false);
      await enter('textarea', sourcePath, 'input');
      crossed = true;
      await run();
      await seen('AIRK couldn’t finish the review');
      assert.equal(await browser.evaluate(area + '.querySelector(' + JSON.stringify('[aria-label="Changed files"]') + ') === null'), true);
      assert.equal(await browser.evaluate(details + '.open'), false);
      assert.equal(await browser.evaluate(area + '.innerText.includes(' + JSON.stringify(indexes[1].id) + ')'), false);
      await capture('project-evidence-changes-error', area + '.querySelector("[role=alert]")');
      await go('Search', 'Search');
      await browser.observed('!!document.querySelector("#wb-query")');
      await go('Run activity', 'Run activity');
      await seen('Choose an index to see its recorded sessions');
      await capture('project-run-activity-ready');
      await select(2, indexes[0].id);
      const checkSessions = '[...' + area + '.querySelectorAll("button")].find(button => button.textContent.trim() === "Check saved sessions")';
      if (await browser.evaluate('!!' + checkSessions)) {
        await browser.evaluate(checkSessions + '.click()');
        const sessionChoice = area + '.querySelector(".airk-compact-list button")';
        await browser.observed(sessionChoice);
        const date = await browser.evaluate('new Date(' + observedAt + ').toLocaleString()');
        assert.equal(await browser.evaluate(sessionChoice + '.textContent'), date);
        await browser.evaluate(sessionChoice + '.click()');
        await browser.observed(sessionChoice + '?.getAttribute("aria-pressed") === "true"');
        await capture('project-run-activity-selected', sessionChoice);
        assert.equal(await browser.evaluate(area + '.querySelector("fieldset button").textContent.trim()'), 'Load activity');
        assert.equal(await browser.evaluate(area + '.innerText.includes("See what happened during this run.")'), false);
        await run();
        await seen('2 recorded events in this view.');
        const timeline = area + '.querySelector(\'table[aria-label="Activity events"]\')';
        const rows = await browser.evaluate('[...' + timeline + '.tBodies[0].rows].map(row => ({ time: row.querySelector("time").dateTime, text: [...row.cells].slice(1).map(cell => cell.innerText) }))');
        assert.deepEqual(rows, [
          { time: new Date(observedAt).toISOString(), text: ['1 · Command started', 'cargo test payout::quotes_csv_amount', 'Outcome not recorded.'] },
          { time: new Date(observedAt + 3000).toISOString(), text: ['2 · Test results', 'Cargo', '2 passed, 1 failed, 0 ignored · payout::quotes_csv_amount'] },
        ]);
        await seen('Some activity could not be recorded.');
        assert.equal(await browser.evaluate(sessionChoice + '?.getAttribute("aria-pressed")'), 'true');
        assert.equal(await browser.evaluate(details + '.open'), false);
        assert.equal(await browser.evaluate(area + '.innerText.includes(' + JSON.stringify(savedSession) + ')'), false);
        const read = fixture.requests.findLast(frame => frame.body.method?.tools_call?.tool === 'trail_query');
        assert.deepEqual(read.body.selection.index_ids, [indexes[0].id]);
        assert.deepEqual(read.body.method.tools_call.arguments, { session: savedSession });
        await capture('project-run-activity-result', timeline);
        const more = '[...' + area + '.querySelectorAll("button")].find(button => button.textContent === "Load more activity")';
        await browser.evaluate(more + '.click()');
        await seen('Read completed');
        const continued = fixture.requests.findLast(frame => frame.body.method?.tools_call?.tool === 'trail_query');
        assert.deepEqual(continued.body.selection, read.body.selection);
        assert.deepEqual(continued.body.method.tools_call.arguments, { session: savedSession, cursor: 'private-activity-continuation' });
        assert.equal(await browser.evaluate('!!' + more), false);
      } else {
        assert.ok(!process.env.AIRK_UI_REVIEW_SCENES?.includes('project-run-activity-result'),
          'Join the named activity selector before capturing the selected activity');
      }
      await go('Search', 'Search');
      await browser.observed('!!document.querySelector("#wb-query")');
    } finally {
      pending?.resolve();
      try { await browser?.close(); } finally { await fixture.close(); }
    }
  });

test('unavailable project keeps the shared shell and a picker recovery link',
  { skip: !browserAvailable, timeout: 30_000 }, async () => {
    const fixture = await projectShellFixture(files, { state: 'not_found' });
    let browser;
    try {
      browser = await browserHarness();
      await browser.call('Page.navigate', { url: fixture.origin + projectBase + '/workbench/search' });
      await browser.observed('document.querySelector(".wk-shell .wk-main h1")?.textContent === "Project not found"');
      assert.equal(await browser.evaluate('document.querySelector(".wk-main section a").getAttribute("href")'), projectsPage);
    } finally {
      try { await browser?.close(); } finally { await fixture.close(); }
    }
  });

test('project Overview and Workbench project actions keep named missing folders and reveal their exact paths',
  { skip: !browserAvailable, timeout: 30_000 }, async () => {
    const observation = describe([{ ...indexes[0], root: projectRoot, name: 'Payout export' }], { state: 'partial', name: projectName });
    observation.members[0].roots[0].state = 'missing';
    const fixture = await projectShellFixture(files, {
      exchange: ({ operation }) => operation === 'project.describe' ? { envelope: { result: observation } } : undefined,
    });
    let browser;
    try {
      browser = await browserHarness();
      for (const [route, workbench, scene] of [
        ['/manage/overview', false, 'project-overview-folder'],
        ['/workbench/search', true, 'project-workbench-folder'],
      ]) {
        await browser.call('Page.navigate', { url: fixture.origin + projectBase + route });
        const area = 'document.querySelector(".wb-project-coverage")';
        await browser.observed(area + '?.textContent.includes("payout · Folder missing")');
        if (workbench) {
          await browser.evaluate('document.querySelector(".wk-project-actions > summary").click()');
        }
        assert.equal(await browser.evaluate(area + '.checkVisibility()'), true);
        assert.equal(await browser.evaluate(area + '.innerText.includes(' + JSON.stringify(projectRoot) + ')'), false);
        assert.match(await browser.evaluate(area + '.innerText'), /payout · Folder missing/);
        const path = area + '.querySelector(".airk-source-path")';
        assert.equal(await browser.evaluate(path + '.open'), false);
        assert.equal(await browser.evaluate(path + '.querySelector("summary").innerText'), 'Show folder path');
        await browser.evaluate(path + '.querySelector("summary").click()');
        assert.equal(await browser.evaluate(path + '.querySelector("p").innerText'), projectRoot);
        assert.match(await browser.evaluate(area + '.innerText'), /payout · Folder missing/);
        await browser.evaluate(path + '.querySelector("summary").click()');
        const directory = process.env.AIRK_UI_REVIEW_DIRECTORY;
        const selected = process.env.AIRK_UI_REVIEW_SCENES?.split(',');
        if (workbench) {
          assert.equal(await browser.evaluate('getComputedStyle(' + path + '.querySelector("summary")).display'), 'list-item');
        }
        if (directory && selected?.includes(scene)) {
          const scrolled = workbench ? {
            ...browser,
            async call(method, parameters) {
              if (method === 'Page.captureScreenshot') {
                const contrast = await browser.evaluate(`(() => {
                  const summary = (${path}).querySelector("summary");
                  const text = getComputedStyle(summary).color;
                  const card = getComputedStyle(${area}).backgroundColor;
                  const luminance = color => color.match(/\\d+/g).slice(0, 3).map(Number)
                    .map(byte => byte / 255).map(channel => channel <= .04045 ? channel / 12.92 : ((channel + .055) / 1.055) ** 2.4)
                    .reduce((sum, channel, index) => sum + channel * [.2126, .7152, .0722][index], 0);
                  const tones = [luminance(text), luminance(card)].sort((a, b) => a - b);
                  return { mode: document.body.dataset.airkAppearance, text, card, marker: getComputedStyle(summary, "::marker").color,
                    ratio: (tones[1] + .05) / (tones[0] + .05) };
                })()`);
                assert.ok(contrast.ratio >= 4.5, JSON.stringify(contrast));
                assert.equal(contrast.marker, contrast.text);
                console.log('Folder disclosure contrast', JSON.stringify(contrast));
              }
              const result = await browser.call(method, parameters);
              if (method === 'Emulation.setDeviceMetricsOverride') {
                await browser.evaluate(`(() => {
                  const rail = document.querySelector(".wk-rail");
                  const bottom = (${path}).getBoundingClientRect().bottom;
                  rail.scrollTop += Math.max(0, bottom - Math.min(rail.getBoundingClientRect().bottom, innerHeight) + 12);
                })()`);
                const placement = await browser.evaluate(`(() => {
                  const {top, bottom} = (${path}).getBoundingClientRect();
                  return { top, bottom, viewport: innerHeight, railScroll: document.querySelector(".wk-rail").scrollTop };
                })()`);
                assert.ok(placement.top >= 42 && placement.bottom <= placement.viewport, JSON.stringify(placement));
                assert.equal(await browser.evaluate('!!document.querySelector(".wk-title-bar [role=switch]") && !!document.querySelector(".wk-switch a[href]")'), true);
              }
              return result;
            },
          } : browser;
          for (const capture of await captureFixturePage(scrolled, { origin: fixture.origin, directory, scene })) console.log(capture);
        }
      }
    } finally {
      try { await browser?.close(); } finally { await fixture.close(); }
    }
  });
