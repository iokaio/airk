// SPDX-License-Identifier: Apache-2.0
// The folder named by `airk open --for-folder` reaches the Add a folder form.
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserAvailable, browserHarness } from '../../ui/test/browserHarness.mjs';
import { person } from './person.mjs';
import { adminBundle } from './adminBundle.mjs';
import { indexLibrary, projectBase, projectShellFixture } from './projectShellFixture.mjs';

const files = await adminBundle();
const field = `document.querySelector('input[aria-label="Folder to index"]') ?? [...document.querySelectorAll('label')].find(label => label.textContent.startsWith('Folder to index'))?.querySelector('input')`;

async function withBrowser(exercise) {
  const fixture = await projectShellFixture(files);
  let browser;
  try {
    browser = await browserHarness();
    await exercise(browser, fixture);
  } finally {
    try { await browser?.close(); } finally { await fixture.close(); }
  }
}

async function open(browser, url) {
  await browser.call('Page.navigate', { url: 'about:blank' });
  await browser.call('Page.navigate', { url });
  await person(browser).see(`(${field}) && [...document.querySelectorAll('main h1')].some(heading => heading.checkVisibility())`);
}
// The page that is open, by its own heading.
const heading = `[...document.querySelectorAll('main h1')].find(node => node.checkVisibility())?.textContent`;

// The encoded text is what the CLI test in crates/airkctl/src/admin.rs expects.
const folders = [
  ['C%3A%5CUsers%5Cdemo%5CMy%20Docs', 'C:\\Users\\demo\\My Docs', 'My Docs'],
  ['C%3A%5Cwork%5Ca%23b', 'C:\\work\\a#b', 'a#b'],
  ['C%3A%5Cwork%5Ca%26b', 'C:\\work\\a&b', 'a&b'],
  ['C%3A%5Cwork%5Ca%2541b', 'C:\\work\\a%41b', 'a%41b'],
  ['C%3A%5Cwork%5Ca%2Bb', 'C:\\work\\a+b', 'a+b'],
  ['C%3A%5Cwork%5Ccaf%C3%A9%20%E6%96%87', 'C:\\work\\café 文', 'café 文'],
  ['%2Fhome%2Fdemo%2Fnotes', '/home/demo/notes', 'notes'],
];

test('a folder in the address fills in Add a folder, leaves the address and starts nothing',
  { skip: browserAvailable ? false : 'Chromium unavailable.', timeout: 60_000 }, () => withBrowser(async (browser, fixture) => {
    for (const [encoded, folder, name] of folders) {
      fixture.requests.length = 0;
      await open(browser, fixture.origin + indexLibrary + '#index-library?root=' + encoded);
      await person(browser).see(`(${field}).value === ${JSON.stringify(folder)}`);
      assert.equal(await browser.evaluate(heading), 'Add a folder');
      assert.equal(await browser.evaluate(`[...document.querySelectorAll('label')].find(label => label.textContent === 'Name').querySelector('input').value`), name);
      await person(browser).see('location.hash === ""');
      assert.equal(await browser.evaluate('location.href'), fixture.origin + indexLibrary);
      assert.equal(await browser.evaluate('JSON.stringify(history.state ?? null)'), 'null');
      const sent = fixture.requests.map(call => call.operation);
      assert.ok(sent.includes('catalog.page'));
      assert.deepEqual(sent.filter(operation => /setup|preview|apply/.test(operation)), []);
    }
  }));

test('a malformed, empty, repeated or accompanied folder is dropped',
  { skip: browserAvailable ? false : 'Chromium unavailable.', timeout: 60_000 }, () => withBrowser(async (browser, fixture) => {
    for (const fragment of [
      '#index-library?root=',
      '#index-library?root=%E0%A4%A',
      '#index-library?root=C%3A%5Cone&root=C%3A%5Ctwo',
      '#index-library?root=C%3A%5Cone&index=idx_' + '01'.repeat(16),
      '#index-library?root=notes',
      '#index-library?root=C%3A%5Cone%5C..%5Ctwo',
      '#index-library?set=prj_' + '01'.repeat(16),
      '#overview?root=C%3A%5Cone',
    ]) {
      await open(browser, fixture.origin + indexLibrary + fragment);
      assert.equal(await browser.evaluate('location.hash'), '', fragment);
      assert.equal(await browser.evaluate(`(${field}).value`), '', fragment);
      assert.equal(await browser.evaluate(heading), 'Indexes and sources', fragment);
    }
    for (const route of ['/admin/spaces/service/manage/overview', projectBase + '/manage/index-library']) {
      await browser.call('Page.navigate', { url: 'about:blank' });
      await browser.call('Page.navigate', { url: fixture.origin + route + '#index-library?root=C%3A%5Cone' });
      await person(browser).see(`location.pathname === ${JSON.stringify(route)} && document.querySelector('main') && location.hash === ''`);
    }
  }));

test('a page that could not reach the service keeps the folder for its reload',
  { skip: browserAvailable ? false : 'Chromium unavailable.', timeout: 60_000 }, () => withBrowser(async (browser, fixture) => {
    await browser.call('Network.enable');
    await browser.call('Network.setBlockedURLs', { urls: ['*service.health*'] });
    const url = fixture.origin + indexLibrary + '#index-library?root=C%3A%5Cwork%5CMy%20Docs';
    await browser.call('Page.navigate', { url });
    const retry = `[...document.querySelectorAll('button')].find(button => button.textContent === 'Check again')`;
    await person(browser).see(retry);
    assert.equal(await browser.evaluate('location.href'), url);
    await browser.call('Network.setBlockedURLs', { urls: [] });
    await person(browser).press(retry);
    await person(browser).see(`(${field})?.value === 'C:\\\\work\\\\My Docs' && location.hash === ''`);
  }));
