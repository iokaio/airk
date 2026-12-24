// SPDX-License-Identifier: Apache-2.0
// Help as a person uses it: without a service, an index or a sign-in, with the
// text that the terminal shows, and with the way back to the search.
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserSkip } from '../../ui/test/browserHarness.mjs';
import { workbenchSteps } from '../../../scripts/ui-review/workbench-steps.mjs';
import { installManual, none, shellPage } from './shellPageTest.mjs';

const options = { skip: browserSkip, timeout: 90_000, concurrency: false };
const INDEXING = `AIRK reads a folder only after you **approve** it.

Follow these steps:

1. Open Admin and choose **Add folder**.
2. Check the exclusions. Read \`airk help ignore-files\` for patterns.

\`\`\`
airk folder add D:\\work\\ledger --name Ledger
airk status
\`\`\`

| Setting | At the start |
| --- | --- |
| Watching | On |

AIRK removes no <file> of yours.`;
const STATUS = 'Show what AIRK holds and does now\n\nUsage: airk status [OPTIONS]\n\nOptions:\n      --in <WHERE>  Only <WHERE>\n  -h, --help        Print help\n';
await installManual([
  { id: 'indexing', title: 'Index a folder', text: INDEXING },
  { id: 'ignore-files', title: 'Ignore files', text: 'Hide patterns such as `*.md` with an ignore file.' },
  { id: 'searching', title: 'Search your folders', text: 'Search by words, by exact text or by meaning.' },
  { id: 'troubleshooting', title: 'Troubleshooting', text: 'Find out why AIRK does not answer. See `airk help report-a-problem`.' },
  { id: 'report-a-problem', title: 'Report a problem', text: 'Open https://github.com/iokaio/airk-feedback/issues/new. See `airk help join-the-community`.' },
  { id: 'join-the-community', title: 'Join the community', text: 'Join https://discord.gg/hZXq6HgdYx. See `airk help report-a-problem`.' },
  { id: 'not-in-a-section', title: 'Left over', text: 'A topic that no section names.' },
], { 'ignore-files': ['hide markdown files', 'exclude pdf'] }, { status: STATUS, 'folder add': 'Approve a folder and show its status' });
const words = text => text.match(/[\p{L}\p{N}]+/gu);
const ARTICLE = `document.querySelector('.help-main article')`;

test('Help needs no service, index or sign-in, and a search asks nobody', options, async t => {
  const page = await shellPage(t, { path: '/admin/help', state: none(), stopped: true });
  await page.see('Common questions');
  await page.see('Local service stopped');
  await page.searchHelp('hide markdown files');
  await page.press('Indexing Ignore files Hide patterns such as *.md with an ignore file.');
  await page.user.see(`location.pathname === '/admin/help/ignore-files'`);
  await page.see('In a terminal');
  await page.press('Search results');
  await page.see('for “hide markdown files”');
  await page.press('Clear search');
  await page.see('Common questions');
  assert.deepEqual(page.requests, []);
  page.state.stopped = false;
  page.state.signedOut = true;
  await page.see('Signed out');
  await page.see('Common questions');
  assert.ok(page.requests.every(call => call.operation === 'service.health'));
});

test('Help home opens both support guides without visiting their external links', options, async t => {
  const page = await shellPage(t, { path: '/admin/help', state: none(), stopped: true });
  const links = () => page.browser.evaluate(`[...${ARTICLE}.querySelectorAll('a[target]')].map(link =>
    [link.getAttribute('href'), link.target, link.rel])`);

  await page.see('Join the community');
  await page.press('Report a problem');
  await page.user.see(`location.pathname === '/admin/help/report-a-problem'`);
  assert.deepEqual(await links(), [['https://github.com/iokaio/airk-feedback/issues/new', '_blank', 'noopener noreferrer']]);
  await page.press('airk help join-the-community');
  await page.user.see(`location.pathname === '/admin/help/join-the-community'`);
  assert.deepEqual(await links(), [['https://discord.gg/hZXq6HgdYx', '_blank', 'noopener noreferrer']]);
  await page.press('airk help report-a-problem');
  await page.see('Report a problem');

  await page.press('Help home', 'Help sections');
  await page.press('Join the community');
  await page.user.see(`location.pathname === '/admin/help/join-the-community'`);
  assert.deepEqual(page.requests, []);
});

test('a topic shows the words of the terminal, keeps its commands exact and copies them', options, async t => {
  const page = await shellPage(t, { path: '/admin/help/indexing' });
  await page.see('In a terminal');
  const shown = await page.browser.evaluate(`(() => { const all = [], walk = document.createTreeWalker(${ARTICLE}, NodeFilter.SHOW_TEXT);
    while (walk.nextNode()) if (!walk.currentNode.parentElement.closest('h2, footer, .copy')) all.push(walk.currentNode.data);
    return all.join(' '); })()`);
  assert.deepEqual(words(shown), words(INDEXING.replace(/^\d+\. /gm, '')));
  assert.ok(shown.includes('AIRK removes no <file> of yours.'));
  assert.equal(await page.browser.evaluate(`${ARTICLE}.querySelector('.command code').textContent`), 'airk folder add D:\\work\\ledger --name Ledger\nairk status');
  await page.user.press(`${ARTICLE}.querySelector('.command button')`);
  await page.user.press(`${ARTICLE}.querySelector('footer .command button')`);
  assert.deepEqual(await page.copied(), ['airk folder add D:\\work\\ledger --name Ledger\nairk status', 'airk help indexing']);
  await page.press('airk help ignore-files');
  await page.user.see(`location.pathname === '/admin/help/ignore-files'`);
  await page.browser.evaluate('history.back()');
  await page.user.see(`location.pathname === '/admin/help/indexing'`);
});

test('a command shows exactly the text of its --help, and an exact name comes first in a search', options, async t => {
  const page = await shellPage(t, { path: '/admin/help' });
  await page.see('Common questions');
  await page.searchHelp('airk status');
  assert.match(await page.browser.evaluate(`document.querySelector('.results a').innerText`), /airk status/);
  await page.visit('/admin/help/command.status');
  await page.see('In a terminal');
  assert.equal(await page.browser.evaluate(`document.querySelector('.terminal').textContent`), STATUS);
  assert.equal(await page.browser.evaluate(`${ARTICLE}.querySelector('footer .command code').textContent`), 'airk status --help');
});

test('each section of the menu opens, and lists what belongs to it', options, async t => {
  const page = await shellPage(t, { path: '/admin/help/indexing' });
  await page.see('More guides');
  assert.equal(await page.browser.evaluate(`[...document.querySelectorAll('nav[aria-label="Help sections"] a')].map(node => node.innerText).join()`),
    'Help home,Getting started,Indexing,Searching,Architecture,Requirements,CLI and scripting,MCP tools,Agent setup,Skills,Troubleshooting');
  assert.equal(await page.browser.evaluate(`document.querySelector('nav[aria-label="Help sections"] [aria-current]').innerText`), 'Indexing');
  assert.doesNotMatch(await page.browser.evaluate('document.body.innerText'), /Left over/);
  await page.press('Searching', 'Help sections');
  await page.see('Search by words, by exact text or by meaning.');
});

test('an address without a topic says so and offers a search for its words', options, async t => {
  const page = await shellPage(t, { path: '/admin/help/ignore_files' });
  await page.see('This version of AIRK has no Help topic with this address.');
  await page.press('Search for “ignore files”');
  await page.user.see(`document.querySelector('.results a')?.innerText.includes('Ignore files')`);
  assert.equal(await page.address(), '/admin/help');
});

test('a search with no result keeps the question and says what to try', options, async t => {
  const page = await shellPage(t, { path: '/admin/help' });
  await page.searchHelp('zebra crossing');
  await page.see('No results for “zebra crossing”');
  await page.see('Try fewer or other words, or choose a section.');
  assert.equal(await page.browser.evaluate(`document.querySelector('[aria-label="Search Help"]').value`), 'zebra crossing');
});

test('Help leads back to the search that was open', options, async t => {
  const page = await shellPage(t, { path: '/admin/workbench' }), workbench = workbenchSteps(page.user, page.browser);
  await workbench.choose('Payments');
  await workbench.find('settlement');
  await page.page('Help');
  await page.press('Troubleshooting', 'Help sections');
  await page.see('In a terminal');
  await page.press('Open Workbench');
  await workbench.settled();
  assert.equal(await page.browser.evaluate(`[...document.querySelectorAll('.ev input')].some(node => node.value === 'settlement')`), true);
});
