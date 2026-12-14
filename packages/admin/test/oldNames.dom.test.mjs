// SPDX-License-Identifier: Apache-2.0
// Lint the browser's rendered text for the names "project" replaced.
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserSkip, browserHarness } from '../../ui/test/browserHarness.mjs';
import { renderedText, report } from '../../ui/test/oldNames.mjs';
import { adminBundle } from './adminBundle.mjs';
import { person } from './person.mjs';
import { projectBase, projectShellFixture } from './projectShellFixture.mjs';

const manage = '/admin/spaces/service/manage/';
const buttonNamed = name => `[...document.querySelectorAll('button')].find(node => node.checkVisibility() && node.textContent.trim() === ${JSON.stringify(name)})`;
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

// What is still shown, with the 1.9.1 screen or package that replaces it. Remove a line
// here when that one lands.
const waiting = {
  // The instructions list of a message names each activity after its Help topic, here workbench-workspaces.
  'WP-21': ['"workspaces" in "Workspaces"'],
};

const emptyCatalog = ({ operation }) => operation === 'catalog.page'
  ? { status: 'catalog_page', page: { namespace: '13'.repeat(16), revision: 1, items: [], continuation: null } } : undefined;

test('browser screens show no name that "project" replaced, except the listed ones',
  { skip: browserSkip, timeout: 180_000 }, async () => {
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
          await person(browser).press(buttonNamed('Exporter'));
          await see(ready);
        }
        for (const [name, next] of steps) {
          await person(browser).press(buttonNamed(name));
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
