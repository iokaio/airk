// SPDX-License-Identifier: Apache-2.0
// Independent heading expectations through the shipped browser entry.
import assert from 'node:assert/strict';
import test from 'node:test';
import { adminBundle } from '../../admin/test/adminBundle.mjs';
import { person } from '../../admin/test/person.mjs';
import { projectShellFixture } from '../../admin/test/projectShellFixture.mjs';
import { browserSkip, browserHarness } from './browserHarness.mjs';

const base = '/admin/spaces/service/manage/';
const pages = [
  ['Overview', 'Overview'], ['Projects', 'Projects'], ['Indexes and sources', 'Indexes and sources'],
  ['Jobs and logs', 'Jobs and logs'], ['Service and recovery', 'Service and recovery'], ['Agents', 'Agents'],
  ['Settings', 'Settings'], ['Help', 'Search Help'],
];
const headings = '[...document.querySelectorAll("main h1")].filter(node => node.checkVisibility()).map(node => node.textContent)';
const nav = label => 'document.querySelector(' + JSON.stringify('nav button[aria-label="' + label + '"]') + ')';

test('browser Management rail and deep links show one visible heading and the selected subview',
  { skip: browserSkip, timeout: 45_000 }, async () => {
    const fixture = await projectShellFixture(await adminBundle());
    let browser;
    try {
      browser = await browserHarness();
      const user = person(browser);
      await browser.call('Page.navigate', { url: fixture.origin + base + 'overview' });
      for (const [label, title] of pages) {
        await user.press(nav(label));
        await user.see(nav(label) + '.getAttribute("aria-current") === "page" && (' + headings + ').includes(' + JSON.stringify(title) + ')');
        assert.deepEqual(await browser.evaluate(headings), [title]);
      }
      for (const [route, title, group, tab] of [
        ['storage', 'Service and recovery', 'Service and recovery views', 'Storage'],
        ['recovery', 'Service and recovery', 'Service and recovery views', 'Verification'],
        ['logs', 'Jobs and logs', 'Jobs and logs views', 'Logs'],
        ['usage', 'Jobs and logs', 'Jobs and logs views', 'Usage'],
      ]) {
        await browser.call('Page.navigate', { url: fixture.origin + base + route });
        const selector = '[aria-label="' + group + '"] button[aria-pressed="true"]';
        const active = '[...document.querySelectorAll(' + JSON.stringify(selector) + ')].filter(node => node.checkVisibility()).map(node => node.textContent)';
        await user.see('(' + active + ').includes(' + JSON.stringify(tab) + ')');
        assert.deepEqual(await browser.evaluate(headings), [title]);
        assert.deepEqual(await browser.evaluate(active), [tab]);
      }
    } finally {
      try { await browser?.close(); } finally { await fixture.close(); }
    }
  });
