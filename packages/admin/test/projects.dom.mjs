// SPDX-License-Identifier: Apache-2.0
// What a user sees of projects: a new folder's project, where an index can be
// searched, and what to do without one. It is not named .test.mjs because
// WP-05 stage 2 still has to make it pass; run it with
// `node --test packages/admin/test/projects.dom.mjs`.
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserAvailable, browserHarness } from '../../ui/test/browserHarness.mjs';
import { adminBundle } from './adminBundle.mjs';
import { catalogControls } from './catalogSetup.mjs';
import { picker, projectShellFixture } from './projectShellFixture.mjs';

const files = await adminBundle();
const options = { skip: browserAvailable ? false : 'Chromium unavailable.', timeout: 60_000 };
const namespace = '13'.repeat(16);
const indexId = 'idx_' + '47'.repeat(16);
const sourceId = 'src_' + '18'.repeat(16);
const notes = 'prj_' + '2a'.repeat(16);
const source = 'C:\\Projects\\Field Notes';

const button = name => `[...document.querySelectorAll('main button')].find(node => node.checkVisibility() && node.textContent.trim() === ${JSON.stringify(name)})`;
const control = name => `[...document.querySelectorAll('main button, main a')].find(node => node.checkVisibility() && node.textContent.trim() === ${JSON.stringify(name)})`;
const shows = text => `document.querySelector('main')?.innerText.includes(${JSON.stringify(text)})`;

/** A catalog that holds one index, and the projects that contain it. */
function catalogOf(projects, revision) {
  const index = { id: indexId, name: 'Field Notes', tombstone: false, source_import: 'complete',
    backing: { root: source, data_root: 'C:\\AIRK\\Indexes', collection: 'field-notes', binding: 'c7'.repeat(32) } };
  const items = {
    projects: projects.map(([id, name]) => ({ kind: 'project', value: { id, name } })),
    indexes: [{ kind: 'index', value: index }],
    memberships: projects.map(([id]) => ({ kind: 'membership', value: { project_id: id, index_id: indexId,
      scope: [{ source_root_id: sourceId, kind: 'subtree', path: '' }] } })),
    sources: [{ kind: 'source', value: { id: sourceId, index_id: indexId, canonical_path: source, enabled: true, owner: true, aliases: [] } }],
  };
  return {
    page: kind => ({ status: 'catalog_page', page: { namespace, revision, items: items[kind] ?? [], continuation: null } }),
    detail: { detail: { namespace, revision, item: { kind: 'index', value: index } } },
  };
}
const noFolders = { page: () => ({ status: 'catalog_page', page: { namespace, revision: 12, items: [], continuation: null } }), detail: { detail: null } };

/** Serves the catalog that `state.catalog` holds when each request arrives. */
async function withCatalog(catalog, exercise) {
  const state = { catalog };
  const fixture = await projectShellFixture(files, { exchange: ({ operation, body }) => state.respond?.(operation, body), scopedResult: ({ operation, body }) => {
    if (operation === 'catalog.page') return state.catalog.page(body.catalog_page.request.kind);
    if (operation === 'catalog.detail') return state.catalog.detail;
    if (operation === 'files.browse') return { status: 'folders', listing: { schema: 1, breadcrumb: [], truncated: false, marks_complete: true,
      entries: [{ name: 'Indexes', path: 'C:\\AIRK\\Indexes', kind: 'folder', start: 'airk_location', airk_location: 'data' }] } };
    return undefined;
  } });
  let browser;
  try {
    browser = await browserHarness();
    const ui = catalogControls(browser, button);
    const see = expression => browser.observed(expression).catch(async () => assert.fail(`Waiting for ${expression}; the page shows: `
      + (await browser.evaluate(`document.querySelector('main')?.innerText ?? ''`)).slice(0, 1500)));
    await browser.call('Page.navigate', { url: fixture.origin + picker });
    await see(`document.querySelector('main h1')?.textContent === 'Indexes and sources'`);
    await exercise({ browser, fixture, state, see, ...ui });
  } finally {
    try { await browser?.close(); } finally { await fixture.close(); }
  }
}

/** Opens the index's details and gives its Overview time to read the projects. */
async function openIndex({ see, click }) {
  await see(shows('Field Notes'));
  await click('Field Notes');
  await see(shows('Selected index · Field Notes'));
}

test('adding a folder shows its project without a reload and leads to the Workbench', options, () =>
  withCatalog(noFolders, async ({ browser, fixture, state, see, click, fill }) => {
    const review = '01'.padStart(32, '0');
    let draft;
    state.respond = (operation, body) => {
      if (operation === 'catalog.index_setup_draft') {
        const { selection } = body.catalog_index_setup_draft;
        draft = { schema: 1, storage_action: 'create_missing_leaf', review_digest: 'b3'.repeat(32), request: {
          caller: '42'.repeat(16), key: { namespace, epoch: 1, nonce: review }, expected_catalog_revision: 12,
          name: selection.name, setup_watch: selection.setup_watch,
          registration: { root: source, data_root: selection.data_root, collection: selection.collection, binding: 'c7'.repeat(32) },
          sources: [{ canonical_path: source, aliases: [], owner: true }],
        } };
        return { envelope: { review, result: { status: 'catalog_index_setup_draft', draft } } };
      }
      if (operation === 'catalog.index_setup_apply') {
        // The service creates the folder's project in the same setup.
        state.catalog = catalogOf([[notes, 'Field Notes']], 13);
        return { envelope: { request: { nonce: review, state: 'completed' }, result: { status: 'catalog_index_setup_applied', receipt: {
          schema: 1, operation_id: review, request: draft.request, request_digest: '9b'.repeat(32),
          index_id: indexId, source_ids: [sourceId], stage: 'ready', catalog_revision: 13, source_revision: 1,
          preparation: null, completion: null,
        } } } };
      }
      return undefined;
    };
    await see(shows('No projects yet. A project is created when you add a folder.'));
    await browser.evaluate('window.sameDocument = true');
    await click('Add a folder');
    await fill('Folder to index', source);
    await click('Review setup');
    await click('Add folder');
    await see(shows('was added to the project "Field Notes"'));
    await see(`[...document.querySelectorAll('.admin-projects li strong')].some(node => node.textContent === 'Field Notes')`);
    assert.equal(await browser.evaluate('window.sameDocument'), true, 'the page did not reload');
    assert.equal(await browser.evaluate(shows('No projects yet')), false);
    assert.equal(await browser.evaluate(`!!(${control('Follow progress')})`), true);
    assert.equal(fixture.requests.filter(call => call.operation === 'catalog.index_setup_apply').length, 1);
    await browser.evaluate(`document.querySelector('.apply').scrollIntoView()`);
    await browser.evaluate(`[...document.querySelectorAll('.apply a, .apply button')].find(node => node.textContent.trim() === 'Open in Workbench').click()`);
    await browser.observed(`location.pathname === '/admin/spaces/prj_2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a/workbench/search'`);
  }));

test('an index in a project names the project and offers no second way to make it readable', options, () =>
  withCatalog(catalogOf([[notes, 'Field Notes']], 13), async ui => {
    await openIndex(ui);
    await ui.see(shows('Searchable in: Field Notes'));
    assert.equal(await ui.browser.evaluate(shows('Make this folder searchable')), false);
    assert.equal(await ui.browser.evaluate(shows('Make readable')), false);
  }));

test('an index in two projects names both', options, () =>
  withCatalog(catalogOf([[notes, 'Field Notes'], ['prj_' + '2b'.repeat(16), 'Payments']], 13), async ui => {
    await openIndex(ui);
    await ui.see(shows('Searchable in: Field Notes, Payments'));
  }));

test('an index in no project offers to make its folder searchable', options, () =>
  withCatalog(catalogOf([], 13), async ui => {
    await openIndex(ui);
    await ui.see(shows('Not in a project'));
    await ui.see(shows('Make this folder searchable'));
    assert.equal(await ui.browser.evaluate(shows('Searchable in:')), false);
  }));

test('the empty project list offers Add a folder, which opens the form', options, () =>
  withCatalog(noFolders, async ({ browser, see }) => {
    const panel = `document.querySelector('section[aria-labelledby="browser-projects"]')`;
    const add = `[...(${panel}?.querySelectorAll('button') ?? [])].find(node => node.textContent.trim() === 'Add a folder')`;
    await see(`${panel}?.innerText.includes('No projects yet. A project is created when you add a folder.')`);
    await see(add);
    await browser.evaluate(add + '.click()');
    await see(`[...document.querySelectorAll('label.field')].some(node => node.checkVisibility() && node.textContent.trim().startsWith('Folder to index'))`);
  }));

test('a project list that could not be read is not called empty and can be read again', options, () => {
  const unreadable = { page: kind => kind === 'projects' ? { status: 'catalog_page', page: null } : noFolders.page(kind), detail: noFolders.detail };
  return withCatalog(unreadable, async ({ browser, state, see }) => {
    const panel = `document.querySelector('section[aria-labelledby="browser-projects"]')`;
    await see(`${panel}?.querySelector('[role="alert"]')`);
    assert.equal(await browser.evaluate(shows('No projects yet')), false);
    state.catalog = catalogOf([[notes, 'Field Notes']], 13);
    await browser.evaluate(panel + `.querySelector('button').click()`);
    await see(`${panel}?.querySelector('li strong')?.textContent === 'Field Notes'`);
  });
});
