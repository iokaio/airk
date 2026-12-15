// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserSkip, browserHarness } from '../../ui/test/browserHarness.mjs';
import { adminBundle } from './adminBundle.mjs';
import { person } from './person.mjs';
import { projectBase, projectShellFixture } from './projectShellFixture.mjs';

const search = '/admin/spaces/service/manage/search';
const main = 'document.querySelector("main")';
const routes = [
  ['code/symbols', 'evidence'], ['code/references', 'evidence'], ['code/outline', 'evidence'],
  ['docs/facts', 'evidence'], ['evidence/inspector', 'evidence'], ['evidence/checker', 'evidence'],
  ['review/changes', 'search'], ['review/impact', 'activity'], ['review/tests', 'activity'],
];

test('Management Search hands off to a named project and each guided bookmark preserves its task',
  { skip: browserSkip, timeout: 90_000 }, async t => {
    const fixture = await projectShellFixture(await adminBundle());
    let browser;
    try {
      browser = await browserHarness();
      const user = person(browser);
      for (const [task, view] of [['', 'search'], ...routes]) {
        await t.test(task || 'Search opens the named project without granting a global scope', async () => {
          const after = fixture.requests.length;
          const address = task ? '#' + task : '';
          await browser.call('Page.navigate', { url: fixture.origin + search + address });
          const path = projectBase + '/workbench/' + view + address;
          const link = main + '.querySelector(' + JSON.stringify('a[href="' + path + '"]') + ')';
          await user.see(link + '?.checkVisibility()');
          await user.see(main + '.innerText.includes("Developer fixtures")');
          assert.equal(await browser.evaluate('document.querySelector("#console-navigation")?.checkVisibility()'), true);
          assert.deepEqual(fixture.requests.slice(after).filter(call => ['search.select_scope', 'search.call'].includes(call.operation)), []);
          await user.press(link);
          const opened = task === 'review/changes' ? projectBase + '/workbench/activity#review/changes' : path;
          await user.see('location.pathname + location.hash === ' + JSON.stringify(opened) + ' && document.querySelector(".wk-rail")');
        });
      }
    } finally {
      try { await browser?.close(); } finally { await fixture.close(); }
    }
  });
