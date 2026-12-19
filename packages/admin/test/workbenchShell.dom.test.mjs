// SPDX-License-Identifier: Apache-2.0
// One Workbench page for every project address: its seven entries, what it keeps
// while another page is on view, the links to AIRK Management, and Ctrl+K.
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserSkip } from '../../ui/test/browserHarness.mjs';
import { query } from '../../ui/test/fixtures/workbenchSearch.mjs';
import { projectBase } from './projectShellFixture.mjs';
import { NAME_OF, TITLE_BAR, NAV_ITEMS, MENU_ENTRY, CURRENT_ENTRIES, MAIN_HEADING, DARK_SWITCH, SEARCH_BOXES, SEARCH_BOX, MAIN_BUTTON, withWorkbench } from './workbenchFixture.mjs';

const options = { skip: browserSkip, timeout: 60_000 };

const MENU_ENTRIES = ['Search', 'Evidence', 'Context', 'Activity', 'Records', 'Management', 'Help'];
const PROJECT_PAGES = [
  ['Evidence', projectBase + '/workbench/evidence', 'Evidence'],
  ['Context', projectBase + '/workbench/context', 'Context'],
  ['Activity', projectBase + '/workbench/activity', 'Activity'],
  ['Records', projectBase + '/workbench/records', 'Records'],
  ['Management', projectBase + '/manage/overview', 'Management'],
  ['Help', projectBase + '/manage/help', 'Help'],
];
const MANAGEMENT_LINKS = [
  ['Overview', '/admin/spaces/service/manage/overview'],
  ['Projects', '/admin/spaces/service/manage/projects'],
  ['Indexes and sources', '/admin/spaces/service/manage/index-library'],
  ['Jobs and logs', '/admin/spaces/service/manage/activity'],
  ['Service and recovery', '/admin/spaces/service/manage/service'],
  ['Agents', '/admin/spaces/service/manage/agents'],
  ['Settings', '/admin/spaces/service/manage/agents#agents?view=workspaces'],
];

test('the Workbench shell keeps the seven destinations, state and Back without reloading', options, () =>
  withWorkbench(projectBase + '/workbench/search', async ({ browser, fixture, user }) => {
    await user.see(`${MAIN_HEADING} === 'Search'`);

    // 1. Title bar has the brand and the Dark switch; side menu has the seven entries with Search marked.
    const titleBarText = await browser.evaluate(`${TITLE_BAR}?.innerText?.replace(/\\s+/g, ' ').trim() ?? ''`);
    assert.ok(titleBarText.includes('AIRK Workbench'), `Title bar should show AIRK Workbench, saw: ${titleBarText}`);
    const darkSwitch = await browser.evaluate(`(() => { const node = ${DARK_SWITCH}; return node ? { role: node.getAttribute('role'), text: node.innerText.trim(), checked: node.getAttribute('aria-checked') } : null; })()`);
    assert.ok(darkSwitch && darkSwitch.text === 'Dark' && (darkSwitch.checked === 'true' || darkSwitch.checked === 'false'),
      `Title bar should include a Dark switch, saw: ${JSON.stringify(darkSwitch)}`);

    const entries = await browser.evaluate(`${NAV_ITEMS}.map(node => (node.innerText || '').replace(/\\s+/g, ' ').trim())`);
    assert.deepEqual(entries, MENU_ENTRIES);
    assert.deepEqual(await browser.evaluate(CURRENT_ENTRIES), ['Search']);
    // In half a screen every entry keeps its name.
    const width = value => browser.call('Emulation.setDeviceMetricsOverride', { width: value, height: 800, deviceScaleFactor: 1, mobile: false });
    await width(840);
    await user.see('innerWidth === 840');
    assert.deepEqual(await browser.evaluate(`${NAV_ITEMS}.map(node => node.innerText.trim())`), MENU_ENTRIES);
    await width(1280);

    // 2. Type a search, run it, add one result (Context shows its count),.
    await browser.evaluate('window.sameDocument = true');
    assert.equal(await browser.evaluate(`${SEARCH_BOXES}.length`), 1, 'Search page has one visible search box');
    await user.type(SEARCH_BOX, query);
    await user.press(MAIN_BUTTON('Search'));
    await user.see(`document.querySelector('main')?.innerText.includes('src/csv.rs')`);
    await user.press(MAIN_BUTTON('+ Add to context'));
    await user.see(`/^Context\\s*1$/.test(${MENU_ENTRY('Context')}?.innerText?.replace(/\\s+/g, ' ').trim() ?? '')`);

    const describesBefore = fixture.requests.filter(call => call.operation === 'project.describe').length;

    // Visit every other destination from the side menu without reloading.
    for (const [name, expectedPath, expectedHeading] of PROJECT_PAGES) {
      await user.press(MENU_ENTRY(name));
      await user.see(`location.pathname === ${JSON.stringify(expectedPath)} && ${MAIN_HEADING} === ${JSON.stringify(expectedHeading)}`);
      assert.deepEqual(await browser.evaluate(CURRENT_ENTRIES), [name], `${name} is marked current`);
      assert.equal(await browser.evaluate('window.sameDocument'), true, `${name} did not reload the page`);
      assert.equal(fixture.requests.filter(call => call.operation === 'project.describe').length, describesBefore,
        `${name} did not re-read the project`);
    }

    // Use browser Back all the way back to Search.
    const backSteps = [
      ...PROJECT_PAGES.slice(0, -1).reverse(),
      ['Search', projectBase + '/workbench/search', 'Search'],
    ];
    for (const [name, expectedPath, expectedHeading] of backSteps) {
      await browser.evaluate('history.back()');
      await user.see(`location.pathname === ${JSON.stringify(expectedPath)} && ${MAIN_HEADING} === ${JSON.stringify(expectedHeading)}`);
      assert.deepEqual(await browser.evaluate(CURRENT_ENTRIES), [name], `Back restored ${name} as current`);
      assert.equal(await browser.evaluate('window.sameDocument'), true, `Back to ${name} did not reload`);
    }

    // On return to Search, the search text, result list, and Context count are all still there.
    assert.equal(await browser.evaluate(`${SEARCH_BOX}.value`), query);
    assert.equal(await browser.evaluate(`document.querySelector('main')?.innerText.includes('src/csv.rs')`), true);
    assert.match(await browser.evaluate(`${MENU_ENTRY('Context')}.innerText.replace(/\\s+/g, ' ').trim()`), /^Context\s*1$/);
    assert.equal(fixture.requests.filter(call => call.operation === 'project.describe').length, describesBefore);
    assert.ok(fixture.requests.some(call => call.operation === 'project.describe'));
    assert.ok(fixture.requests.some(call => call.operation === 'search.call' && call.path.includes('/spaces/')));
    const turnOperations = /^workbench\.(?:capabilities|prepare_turn|admission\.claim|turn\.|permission\.|feedback|skills\.)/;
    assert.deepEqual(fixture.requests.filter(call => turnOperations.test(call.operation)
      || /^\/admin\/api\/v1\/spaces\/prj_[0-9a-f]{32}\/events$/.test(call.path)), []);
    assert.equal(await browser.evaluate('document.querySelector("#project-chat") === null'), true);
  }));

test('the project Management page lists every installation Management page in a new tab', options, () =>
  withWorkbench(projectBase + '/manage/overview', async ({ browser, user }) => {
    await user.see(`${MAIN_HEADING} !== null`);
    assert.equal(await browser.evaluate(MAIN_HEADING), 'Management');
    assert.deepEqual(await browser.evaluate(CURRENT_ENTRIES), ['Management']);
    // The links come with the project, which is read after the heading is there.
    await user.see(`[...document.querySelectorAll('main a[href]')].some(node => node.checkVisibility() && ${NAME_OF}(node) === 'Overview')`);

    const links = await browser.evaluate(`[...document.querySelectorAll('main a[href]')].filter(node => node.checkVisibility()).map(node => ({
      name: ${NAME_OF}(node),
      href: node.getAttribute('href'),
      target: node.getAttribute('target'),
      rel: (node.getAttribute('rel') ?? '').trim().split(/\\s+/).filter(Boolean),
    }))`);

    for (const [label, expectedHref] of MANAGEMENT_LINKS) {
      const matches = links.filter(link => link.name === label);
      assert.equal(matches.length, 1, `Expected one link named ${label}, saw: ${JSON.stringify(links)}`);
      const [path, anchor = path.split('/').at(-1)] = expectedHref.split('#');
      const withOrigin = path + '#' + anchor + (anchor.includes('?') ? '&' : '?') + 'from=' + projectBase.split('/').at(-1);
      assert.equal(matches[0].href, withOrigin, `${label} preserves the originating project in ${expectedHref}`);
      assert.equal(matches[0].target, '_blank', `${label} opens in a new tab`);
      assert.ok(matches[0].rel.includes('noopener'), `${label} sets rel=noopener`);
    }
  }));

test('Ctrl+K returns to Search from other project pages and focuses the one search box', options, () =>
  withWorkbench(projectBase + '/workbench/search', async ({ browser, user }) => {
    await user.see(`${MAIN_HEADING} === 'Search'`);
    await browser.evaluate('window.sameDocument = true');
    await user.type(SEARCH_BOX, query);

    for (const [name, expectedPath, expectedHeading] of [
      ['Evidence', projectBase + '/workbench/evidence', 'Evidence'],
      ['Management', projectBase + '/manage/overview', 'Management'],
      ['Help', projectBase + '/manage/help', 'Help'],
    ]) {
      await user.press(MENU_ENTRY(name));
      await user.see(`location.pathname === ${JSON.stringify(expectedPath)} && ${MAIN_HEADING} === ${JSON.stringify(expectedHeading)}`);
      await user.key('k', { modifiers: 2 });
      await user.see(`location.pathname === ${JSON.stringify(projectBase + '/workbench/search')} && ${MAIN_HEADING} === 'Search'`);
      assert.deepEqual(await browser.evaluate(CURRENT_ENTRIES), ['Search'], `Ctrl+K from ${name} marks Search`);
      assert.equal(await browser.evaluate(`${SEARCH_BOXES}.length`), 1, `Ctrl+K from ${name} shows one search box`);
      await user.see(`document.activeElement === ${SEARCH_BOX}`);
      assert.equal(await browser.evaluate('window.sameDocument'), true, `Ctrl+K from ${name} did not reload`);
      assert.equal(await browser.evaluate(`${SEARCH_BOX}.value`), query);
    }
  }));
