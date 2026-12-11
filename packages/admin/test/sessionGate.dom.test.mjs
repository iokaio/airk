// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { fileURLToPath } from 'node:url';
import test from 'node:test';
import { build } from 'esbuild';
import { browserAvailable, browserHarness } from '../../ui/test/browserHarness.mjs';
import { projectShellFixture } from './projectShellFixture.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));
const application = (await build({
  absWorkingDir: root, bundle: true, write: false, format: 'iife',
  jsx: 'automatic', jsxImportSource: 'preact',
  stdin: { resolveDir: root, loader: 'tsx', contents: `
    import { render } from 'preact';
    import { App } from './src/app';
    const kind = new URL(location.href).searchParams.get('gate');
    render(<App initialGate={{kind}} browserView="service" />, document.querySelector('#app'));
  ` },
})).outputFiles[0].contents;

const cases = [
  ['restarted', 'The service accepted stop for restart', 'After it exits, run airk service start in a terminal, then reopen AIRK Management.'],
  ['stopped', 'The service is stopping', 'Start the service again with airk service start or Start in VS Code, then reload this bookmark.'],
  ['logged_out', 'You signed out', 'Run airk open in a terminal to open a new session.'],
  ['expired', 'Your session expired', 'Run airk open in a terminal to open a new session.'],
];

test('the Management shell keeps the four session-end notices and their recovery links', { skip: !browserAvailable }, async t => {
  const fixture = await projectShellFixture({
    'index.html': { bytes: '<!doctype html><div id="app"></div><script src="/admin/assets/gates.js"></script>' },
    'gates.js': { bytes: application, type: 'text/javascript' },
  });
  let browser;
  try {
    browser = await browserHarness();
    for (const [kind, title, instruction] of cases) {
      await t.test(kind, async () => {
        const path = '/admin/spaces/service/manage/service?gate=' + kind;
        await browser.call('Page.navigate', { url: fixture.origin + path });
        const notice = 'document.querySelector(".admin-session-gate")';
        await browser.observed(notice + '?.querySelector("h1").textContent === ' + JSON.stringify(title));
        assert.equal(await browser.evaluate(notice + '.querySelector("p").textContent'), instruction);
        assert.equal(await browser.evaluate('document.querySelector(".wk-title-bar .wk-brand").textContent'), 'AIRK Management');
        assert.equal(await browser.evaluate('document.querySelector(\'#console-navigation [aria-label="Overview"]\').disabled'), false);
        assert.equal(await browser.evaluate('document.querySelector(\'#console-navigation [aria-label="Indexes and sources"]\').disabled'), true);
        const help = '[...' + notice + '.querySelectorAll("button")].find(button => button.textContent === "Read offline Help")';
        await browser.evaluate(help + '.click()');
        await browser.observed('document.querySelector("main [aria-label=Help]") && location.pathname.endsWith("/help")');
        const rail = 'document.querySelector("#console-navigation")';
        assert.equal(await browser.evaluate(rail + '.querySelector(\'[aria-label="Help"]\').getAttribute("aria-current")'), 'page');
        assert.equal(await browser.evaluate(rail + '.querySelector(\'[aria-label="Overview"]\').disabled'), false);
        const returnToManagement = '[...document.querySelectorAll("main nav button")].find(button => button.textContent.trim() === "Management")';
        await browser.observed(returnToManagement);
        await browser.evaluate(returnToManagement + '.click()');
        await browser.observed('location.pathname.endsWith("/overview") && !!' + notice);
        assert.equal(await browser.evaluate(rail + '.querySelector(\'[aria-label="Overview"]\').getAttribute("aria-current")'), 'page');
        assert.deepEqual(fixture.requests, []);
      });
    }
  } finally {
    try { await browser?.close(); } finally { await fixture.close(); }
  }
});
