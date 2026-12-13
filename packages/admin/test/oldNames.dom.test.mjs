// SPDX-License-Identifier: Apache-2.0
// Lint the browser's rendered text for the names "project" replaced.
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserAvailable, browserHarness } from '../../ui/test/browserHarness.mjs';
import { renderedText, report } from '../../ui/test/oldNames.mjs';
import { adminBundle } from './adminBundle.mjs';
import { projectBase, projectShellFixture } from './projectShellFixture.mjs';

const manage = '/admin/spaces/service/manage/';
const press = name => `(() => { const button = [...document.querySelectorAll('button')].find(node => node.textContent.trim() === ${JSON.stringify(name)} && node.checkVisibility()); if (!button) throw Error('No button ${name}'); button.click(); })()`;
const shows = text => `document.body.innerText.includes(${JSON.stringify(text)})`;

// [screen, fixture, path, text that shows it has loaded, then clicks and their loaded text]
const screens = [
  ...['overview', 'activity', 'agents', 'agent-settings', 'storage', 'recovery', 'service', 'logs', 'usage', 'search', 'records', 'scoring']
    .map(view => ['Management ' + view, 'ready', manage + view, 'Management']),
  ['Indexes and sources', 'ready', manage + 'index-library', 'Exporter'],
  ['Indexes and sources, no folders', 'empty', manage + 'index-library', 'Add your first folder'],
  ['Add a folder', 'ready', manage + 'index-library', 'Exporter', ['Add a folder', 'Folder to index']],
  ['Projects', 'ready', manage + 'projects', 'Member indexes'],
  ['Create a project', 'ready', manage + 'projects', 'Member indexes', ['Create project', 'Project name']],
  ['Add an index to a project', 'ready', manage + 'projects', 'Member indexes', ['Add index', 'Every index is already in this project.']],
  ['Project settings', 'ready', manage + 'projects', 'Member indexes', ['Project settings', 'Rename']],
  ['Projects, none yet', 'empty', manage + 'projects', 'No projects yet'],
  ['Selected index', 'ready', manage + 'index-library?index=', 'Projects using this index'],
  ['Folder defaults', 'ready', manage + 'agents#agents?view=workspaces', 'Management'],
  ...['manage/overview', 'manage/agents', 'manage/logs', 'manage/agent-settings', 'manage/index-library',
    'workbench/search', 'workbench/records', 'workbench/compose']
    .map(view => ['Project ' + view, 'ready', projectBase + '/' + view, 'Payout demo']),
  ['Project not found', 'missing', projectBase + '/workbench/search', 'not found'],
  ['Project with no readable index', 'unindexed', projectBase + '/workbench/search', 'Payout demo'],
];

// What is still shown, with the 1.9.1 screen that replaces it. Remove a line here
// when that screen lands.
const waiting = {
  'SCR-02': ['"workspaces" in "Workspaces"', '"read scope" in "Read scope"', '"index set" in "Entire index set"'],
  'SCR-06': ['"workspaces" in "Use Workspaces to review the folders AIRK makes available."'],
};

const emptyCatalog = ({ operation }) => operation === 'catalog.page'
  ? { status: 'catalog_page', page: { namespace: '13'.repeat(16), revision: 1, items: [], continuation: null } } : undefined;

test('browser screens show no name that "project" replaced, except the listed ones',
  { skip: browserAvailable ? false : 'Chromium unavailable.', timeout: 180_000 }, async () => {
    const files = await adminBundle();
    const fixtures = {
      ready: await projectShellFixture(files),
      empty: await projectShellFixture(files, { scopedResult: emptyCatalog }),
      missing: await projectShellFixture(files, { state: 'not_found' }),
      unindexed: await projectShellFixture(files, { state: 'unindexed' }),
    };
    let browser;
    const found = [];
    try {
      browser = await browserHarness();
      for (const [screen, fixture, path, ready, ...steps] of screens) {
        const see = text => browser.observed(shows(text)).catch(async () => assert.fail(`${screen} did not show "${text}": `
          + (await browser.evaluate('document.body.innerText')).slice(-900)));
        await browser.call('Page.navigate', { url: 'about:blank' });
        await browser.call('Page.navigate', { url: fixtures[fixture].origin + path.replace('?index=', '') });
        if (path.startsWith(manage)) await browser.observed(`document.querySelector('main[aria-label="Admin workspace"]')`);
        await see(path.endsWith('?index=') ? 'Exporter' : ready);
        if (path.endsWith('?index=')) {
          await browser.evaluate(press('Exporter'));
          await see(ready);
        }
        for (const [name, next] of steps) {
          await browser.evaluate(press(name));
          await see(next);
        }
        found.push([screen, await browser.evaluate(`(${renderedText})()`)]);
      }
    } finally {
      try { await browser?.close(); } finally { await Promise.all(Object.values(fixtures).map(fixture => fixture.close())); }
    }
    assert.equal(found.length, screens.length);
    assert.deepEqual(report(found).map(line => line.split(' \u2014 ')[0]).sort(), Object.values(waiting).flat().sort());
  });
