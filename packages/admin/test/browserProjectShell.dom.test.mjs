// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import test from 'node:test';
import { captureFixturePage } from '../../../scripts/ui-review/capture-fixture.mjs';
import { build } from 'esbuild';
import { browserAvailable, browserHarness } from '../../ui/test/browserHarness.mjs';
import { logBinding, picker, projectBase, projectName, projectRoot, projectShellFixture } from './projectShellFixture.mjs';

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

test('every project bookmark uses the Workbench shell and retains its destination and page content',
  { skip: !browserAvailable, timeout: 60_000 }, async () => {
    const record = '77'.repeat(16);
    const cases = [
      ['manage/overview', 'Workspaces', projectRoot],
      ['manage/agents', 'Agents', 'List trail sessions'],
      ['manage/logs', 'Jobs and logs', 'Load project logs'],
      ['manage/agent-settings', 'Policy settings', 'Refresh policy'],
      ['manage/help', 'Help', 'Feedback and issue reporting'],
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
        assert.equal(rendered.picker, picker, path);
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
      const logField = `[...document.querySelectorAll('label')].find(node => node.textContent === 'Project binding (optional)')?.querySelector('input')`;
      await browser.observed('!!(' + logField + ')');
      await browser.evaluate('new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(() => resolve(true))))');
      await browser.evaluate(logField + '.focus()');
      await browser.call('Input.insertText', { text: logBinding });
      const loadLogs = `[...document.querySelectorAll('button')].find(node => node.textContent === 'Load project logs')`;
      assert.equal(await browser.evaluate(logField + '.value'), logBinding, 'scoped Logs retains the typed binding');
      await browser.observed(loadLogs + '?.disabled === false');
      await browser.evaluate(loadLogs + '.click()');
      await browser.observed('document.querySelector(".wk-main").innerText.includes("0 of 0 loaded records shown")');
      const project = projectBase.split('/').at(-1);
      assert.deepEqual(fixture.requests.find(request => request.operation === 'logs.project_recent'), {
        path: '/admin/api/v1/spaces/' + project + '/call/logs.project_recent', operation: 'logs.project_recent',
        body: { scoped_logs: { request: { project: logBinding, limit: 32 } } },
      });
      await browser.evaluate('history.back()');
      await browser.observed('location.pathname.endsWith("/manage/overview") && document.querySelector(".wk-header h1")?.textContent === "Project overview"');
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
        assert.equal(await browser.evaluate(indexes + '.getAttribute("href")'), picker);
        await browser.evaluate(indexes + '.click()');
        const library = `document.querySelector('.wk-main [aria-label="Index setup"] [aria-label="Index library views"]')`;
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
    let browser;
    try {
      browser = await browserHarness();
      for (const view of views) {
        const url = '/admin/spaces/service/manage/' + view;
        await browser.call('Page.navigate', { url: fixture.origin + url });
        await browser.observed('document.querySelector(".admin-console .wk-navigation") && document.querySelector(".admin-console main")');
        assert.equal(await browser.evaluate('document.querySelector(".wk-title-bar .wk-brand").textContent'), view === 'help' ? 'AIRK Help' : 'AIRK Management');
        assert.equal(await browser.evaluate('location.pathname'), url);
      }
    } finally {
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
        assert.equal(await browser.evaluate('document.querySelector(".wk-switch a").getAttribute("href")'), picker);
        if (directory) {
          const paths = await captureFixturePage(browser, { origin: fixture.origin, directory, scene: 'project-' + view + '-loading' });
          paths.forEach(path => t.diagnostic(path));
        }
        ready.resolve();
        await browser.observed('document.querySelector(".wk-shell .wk-main h1")?.textContent === "Project space not found"');
        assert.equal(await browser.evaluate(breadcrumb + '.querySelector("strong").textContent'), unavailable);
        assert.equal(await browser.evaluate(breadcrumb + '.innerText.includes(' + JSON.stringify(projectId) + ')'), false);
        if (directory) {
          const paths = await captureFixturePage(browser, { origin: fixture.origin, directory, scene: 'project-' + view + '-unavailable' });
          paths.forEach(path => t.diagnostic(path));
        }
        await browser.evaluate('document.querySelector(".wk-switch a").click()');
        await browser.observed('location.pathname === ' + JSON.stringify(picker) + ' && !!document.querySelector("#console-navigation")');
      }
    } finally {
      ready.resolve();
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
      await browser.observed('document.querySelector(".wk-shell .wk-main h1")?.textContent === "Project space not found"');
      assert.equal(await browser.evaluate('document.querySelector(".wk-main section a").getAttribute("href")'), picker);
    } finally {
      try { await browser?.close(); } finally { await fixture.close(); }
    }
  });
