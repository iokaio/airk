// SPDX-License-Identifier: Apache-2.0
// What a user sees of projects: the Projects page, a new folder's project,
// where an index can be searched, and what to do without a project.
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserSkip, browserHarness } from '../../ui/test/browserHarness.mjs';
import { adminBundle } from './adminBundle.mjs';
import { catalogControls } from './catalogSetup.mjs';
import { person } from './person.mjs';
import { captureFixturePage } from '../../../scripts/ui-review/capture-fixture.mjs';
import { project as fixtureProject } from '../../ui/test/fixtures/workbenchSearch.mjs';
import { indexLibrary, projectsPage, projectShellFixture } from './projectShellFixture.mjs';

const files = await adminBundle();
const options = { skip: browserSkip, timeout: 60_000 };
const namespace = '13'.repeat(16);
const indexId = 'idx_' + '47'.repeat(16);
const sourceId = 'src_' + '18'.repeat(16);
const notes = 'prj_' + '2a'.repeat(16);
const payments = 'prj_' + '2b'.repeat(16);
const source = 'C:\\Projects\\Field Notes';
const workbenchOf = id => '/admin/spaces/' + id + '/workbench/search';

const named = (scope, name) => `[...document.querySelectorAll(${JSON.stringify(scope)})].find(node => node.checkVisibility() && (node.getAttribute('aria-label') ?? node.textContent.trim()) === ${JSON.stringify(name)})`;
const button = name => named('main button', name);
const control = name => named('main button, main a', name);
const menu = name => named('nav button', name);
const otherSearch = `window.otherTab.document.querySelector('input[type="search"][aria-label="Search this project"]')`;
const otherTabText = 'window.otherTab.document.body.innerText';

async function enterOtherQuery(browser, query) {
  await browser.evaluate(`(() => {
    const field = ${otherSearch};
    field.value = ${JSON.stringify(query)};
    field.dispatchEvent(new window.otherTab.Event('input', { bubbles: true }));
  })()`);
}

test('browser sign-out stays open after lost or refused replies and ends only after confirmation', options, async t => {
  const seen = [];
  let dropReply = false;
  let received;
  const fixture = await projectShellFixture(files, { logout: (request, reply) => {
    seen.push(request);
    if (dropReply) reply.destroy();
    else received(reply);
  } });
  let browser;
  try {
    browser = await browserHarness();
    const { see, press } = person(browser);
    await browser.call('Page.navigate', { url: fixture.origin + indexLibrary });
    const signOut = 'document.querySelector(".sign-out")';
    const opened = await browser.call('Runtime.evaluate', {
      expression: 'window.otherTab = window.open(' + JSON.stringify(workbenchOf(fixtureProject)) + '); Boolean(window.otherTab)',
      userGesture: true, returnByValue: true,
    });
    assert.equal(opened.result.value, true);
    const query = 'payout date';
    await see(otherSearch + ' && !' + otherSearch + '.disabled');
    await enterOtherQuery(browser, query);
    await see(otherSearch + '?.value === ' + JSON.stringify(query));
    await browser.evaluate('window.oldSignOut = Date.now()');
    assert.equal(await browser.evaluate('document.querySelector("#browser-sign-out-note").innerText'),
      'Signing out ends access in every AIRK tab in this browser. Run airk open to open AIRK again.');
    const unconfirmed = () => see('document.querySelector("#browser-sign-out-note [role=alert]")?.innerText.includes("could not confirm sign-out")');
    dropReply = true;
    await press(signOut);
    await unconfirmed();
    // Chromium can repeat a request when the connection closes before headers.
    // The handler is idempotent. Count the next two explicitly held requests.
    const lostAttempts = seen.length;
    assert.ok(lostAttempts >= 1);
    assert.equal(await browser.evaluate(otherSearch + '?.value'), query);
    dropReply = false;
    for (const status of [403, 204]) {
      if (status === 204) {
        await press(menu('Help'));
        await see('location.pathname.endsWith("/manage/help")');
        // This tab's monotonic clock stopped during sleep. The newly opened tab's did not.
        await browser.evaluate(`(() => {
          const time = performance.now.bind(performance);
          Object.defineProperty(performance, 'now', { value: () => time() - 600_000 });
        })()`);
      }
      const arrived = new Promise(resolve => { received = resolve; });
      await press(signOut);
      const reply = await arrived;
      await see(signOut + '?.disabled && ' + signOut + '?.innerText.includes("Signing out")');
      assert.equal(await browser.evaluate('!!document.querySelector(\'main[aria-label="Admin workspace"]\')'), true);
      reply.writeHead(status).end();
      if (status === 403) {
        await unconfirmed();
        assert.equal(await browser.evaluate(otherSearch + '?.value'), query);
      }
    }
    await see(shows('You signed out'));
    await see(otherTabText + '.includes("You signed out")');
    assert.equal(await browser.evaluate(otherSearch + ' === null'), true);
    assert.equal(await browser.evaluate(otherTabText + '.includes("Payout demo")'), false);
    // Reload stands in for a freshly authenticated tab. The fixture starts it with a valid session.
    await browser.evaluate('window.otherTab.location.reload(); true');
    await see(otherTabText + '.includes("Payout demo") && ' + otherSearch + '?.value === ""');
    const newQuery = 'export settings';
    await enterOtherQuery(browser, newQuery);
    await see(otherSearch + '?.value === ' + JSON.stringify(newQuery));
    await browser.evaluate(`new Promise(resolve => {
      const name = 'airk-browser-sign-out';
      const sender = new BroadcastChannel(name);
      const delivered = new window.otherTab.BroadcastChannel(name);
      delivered.onmessage = () => { delivered.close(); sender.close(); resolve(true); };
      sender.postMessage({ kind: 'signed_out', startedAt: window.oldSignOut });
    })`);
    assert.equal(await browser.evaluate(otherTabText + '.includes("Payout demo")'), true);
    assert.equal(await browser.evaluate(otherSearch + '?.value'), newQuery);
    const directory = process.env.AIRK_UI_REVIEW_DIRECTORY;
    const scenes = process.env.AIRK_UI_REVIEW_SCENES?.split(',');
    if (directory && (!scenes || scenes.includes('gate-signout'))) {
      const paths = await captureFixturePage(browser, { origin: fixture.origin, directory, scene: 'gate-signout' });
      paths.forEach(path => t.diagnostic(path));
    }
    assert.equal(await browser.evaluate('!!document.querySelector(".sign-out")'), false);
    assert.deepEqual(seen.map(({ method, path, headers, body }) => [method, path, headers['x-airk-request'], headers.origin, body]),
      Array.from({ length: lostAttempts + 2 }, () => ['POST', '/admin/api/v1/session/logout', '1', fixture.origin, '']));
  } finally {
    try { await browser?.close(); } finally { await fixture.close(); }
  }
});

test('a Workbench tab that misses sign-out clears its Search at the next refused request', options, async () => {
  let signedOut = false;
  let refused = 0;
  const fixture = await projectShellFixture(files, {
    logout: (_request, reply) => { signedOut = true; reply.writeHead(204).end(); },
    exchange: ({ path }) => {
      if (signedOut && path.includes('/' + fixtureProject + '/')) {
        refused++;
        return { status: 401, envelope: { ok: false, error: { class: 'unauthenticated', code: 'session_expired', retryable: false } } };
      }
    },
  });
  let browser;
  try {
    browser = await browserHarness();
    const { see, press } = person(browser);
    await browser.call('Page.navigate', { url: fixture.origin + indexLibrary });
    const opened = await browser.call('Runtime.evaluate', {
      expression: 'window.otherTab = window.open(' + JSON.stringify(workbenchOf(fixtureProject)) + '); Boolean(window.otherTab)',
      userGesture: true, returnByValue: true,
    });
    assert.equal(opened.result.value, true);
    const query = 'local receipt';
    await see(otherSearch + ' && !' + otherSearch + '.disabled');
    await enterOtherQuery(browser, query);
    await see(otherSearch + '?.value === ' + JSON.stringify(query));
    await browser.evaluate('BroadcastChannel.prototype.postMessage = () => {}');
    await press('document.querySelector(".sign-out")');
    await see(shows('You signed out'));
    assert.equal(await browser.evaluate(otherSearch + '?.value'), query);
    await browser.evaluate(`window.otherTab.dispatchEvent(
      new window.otherTab.PageTransitionEvent('pageshow', { persisted: true }))`);
    await see(otherSearch + ' === null');
    assert.ok(refused > 0);
    assert.equal(await browser.evaluate(otherTabText + '.includes("Payout demo")'), false);
  } finally {
    try { await browser?.close(); } finally { await fixture.close(); }
  }
});

const shows = text => `document.querySelector('main')?.innerText.includes(${JSON.stringify(text)})`;

/** One whole folder of an index, as a saved project names it. */
const folder = (index_id, source_root_id) => ({ at: { index_id, source_root_id, path: '' }, mode: 'subtree' });
/** A member as the service returns it: the rules of one index, with the witness of each reviewed folder. */
const memberOf = (project_id, index_id, rules) => ({ kind: 'membership', value: { project_id, index_id, revision: 4,
  rules: rules.map((rule, at) => ({ id: 'rule_' + String(at).padStart(32, '0'), ...rule, reviewed_root: 'e7'.repeat(32) })) } });
const projectOf = (id, name, rules) => ({ kind: 'project', value: { id, name, definition_revision: 1, scope_revision: 4, defaults_revision: 1,
  default_indexes: [], group: { rules, repositories: 0, exclusions: 0 } } });

/** A catalog that holds one index, and the projects that contain it. */
function catalogOf(projects, revision) {
  const index = { id: indexId, name: 'Field Notes', tombstone: false, source_import: 'complete',
    backing: { root: source, data_root: 'C:\\AIRK\\Indexes', collection: 'field-notes', binding: 'c7'.repeat(32) } };
  const items = {
    projects: projects.map(([id, name]) => projectOf(id, name, 1)),
    indexes: [{ kind: 'index', value: index }],
    memberships: projects.map(([id]) => memberOf(id, indexId, [folder(indexId, sourceId)])),
    sources: [{ kind: 'source', value: { id: sourceId, index_id: indexId, canonical_path: source, enabled: true, owner: true, aliases: [] } }],
  };
  return {
    page: kind => ({ status: 'catalog_page', page: { namespace, revision, items: items[kind] ?? [], continuation: null } }),
    detail: { detail: { namespace, revision, item: { kind: 'index', value: index } } },
  };
}
const noFolders = { page: () => ({ status: 'catalog_page', page: { namespace, revision: 12, items: [], continuation: null } }), detail: { detail: null } };

/** Serves the catalog that `state.catalog` holds when each request arrives. */
async function withCatalog(catalog, exercise, page = indexLibrary) {
  const state = { catalog };
  const fixture = await projectShellFixture(files, { exchange: ({ operation, body }) => state.respond?.(operation, body), scopedResult: ({ operation, body }) => {
    if (operation === 'catalog.page') return state.catalog.page(body.catalog_page.request.kind, body.catalog_page.request);
    if (operation === 'catalog.detail') return state.catalog.detail;
    if (operation === 'files.browse') return { status: 'folders', listing: { schema: 1, breadcrumb: [], truncated: false, marks_complete: true,
      entries: [{ name: 'Indexes', path: 'C:\\AIRK\\Indexes', kind: 'folder', start: 'airk_location', airk_location: 'data' }] } };
    return undefined;
  } });
  let browser;
  try {
    browser = await browserHarness();
    const ui = catalogControls(browser, button);
    await browser.call('Page.navigate', { url: fixture.origin + page });
    await ui.see(`document.querySelector('main h1')?.textContent === ${JSON.stringify(page === projectsPage ? 'Projects' : 'Indexes and sources')}`);
    await exercise({ fixture, state, ...ui });
  } finally {
    try { await browser?.close(); } finally { await fixture.close(); }
  }
}

/** Waits for another document, whose arrival ends any observation of this one. */
async function arrives(browser, path) {
  const until = Date.now() + 5000;
  for (;;) {
    const at = await browser.evaluate('location.pathname').catch(() => null);
    if (at === path) return;
    assert.ok(Date.now() < until, `${at} is open instead of ${path}`);
  }
}

/** Opens the index's details and gives its Overview time to read the projects. */
async function openIndex({ see, click }) {
  await see(shows('Field Notes'));
  await click('Field Notes');
  await see(`[...document.querySelectorAll('main h1')].some(node => node.checkVisibility() && node.textContent === 'Field Notes')`);
}

test('adding a folder shows its project without a reload and leads to the Workbench', options, () =>
  withCatalog(noFolders, async ({ browser, fixture, state, see, press, click, fill }) => {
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
    await see(shows('Add your first folder'));
    await browser.evaluate('window.sameDocument = true');
    await click('Add a folder');
    await fill('Folder to index', source);
    await click('Review setup');
    await click('Add folder');
    await see(shows('was added to the project “Field Notes”'));
    assert.equal(await browser.evaluate('window.sameDocument'), true, 'the page did not reload');
    assert.equal(await browser.evaluate(`!!(${control('Follow progress')})`), true);
    assert.equal(fixture.requests.filter(call => call.operation === 'catalog.index_setup_apply').length, 1);
    assert.equal(await browser.evaluate(`(${control('Open in Workbench')}).getAttribute('href')`), '/admin/spaces/prj_2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a/workbench/search');
    // The next folder starts with an empty form, and the list has the new index.
    await click('Back to Indexes and sources');
    await see(button('Field Notes'));
    await click('Add a folder');
    const folder = `[...document.querySelectorAll('label.field')].find(node => node.checkVisibility() && node.textContent.trim() === 'Folder to index').querySelector('input').value`;
    assert.equal(await browser.evaluate(folder), '');
    assert.equal(await browser.evaluate(shows('Folder added')), false);
    await press(menu('Projects'));
    await see(`document.querySelector('main select[aria-label="Project"]')?.selectedOptions[0].textContent === 'Field Notes'`);
  }));

test('an index in a project names the project and offers no second way to make it readable', options, () =>
  withCatalog(catalogOf([[notes, 'Field Notes']], 13), async ui => {
    await openIndex(ui);
    await ui.see(shows('Searchable in: Field Notes'));
    assert.equal(await ui.browser.evaluate(`(${control('Open Workbench')}).getAttribute('href')`), workbenchOf(notes));
    assert.equal(await ui.browser.evaluate(shows('Make this folder searchable')), false);
    assert.equal(await ui.browser.evaluate(shows('Make readable')), false);
  }));

test('an index in two projects names both', options, () =>
  withCatalog(catalogOf([[notes, 'Field Notes'], [payments, 'Payments']], 13), async ui => {
    await openIndex(ui);
    await ui.see(shows('Searchable in: Field Notes, Payments'));
  }));

test('an index in no project offers to make its folder searchable', options, () =>
  withCatalog(catalogOf([], 13), async ui => {
    await openIndex(ui);
    await ui.see(shows('Not in a project'));
    await ui.see(shows('Make this folder searchable'));
    assert.equal(await ui.browser.evaluate(shows('Searchable in:')), false);
    assert.equal(await ui.browser.evaluate(`(${button('Open Workbench')}).disabled`), true);
    await ui.see(shows('Not in a project yet'));
  }));

test('without a project, the Projects page gives the step that creates one', options, () =>
  withCatalog(noFolders, async ({ browser, see, click }) => {
    await see(shows('No projects yet'));
    await see(shows('A project is created when you add a folder.'));
    await click('Add a folder');
    await see(`location.pathname === '${indexLibrary}' && [...document.querySelectorAll('label.field')].some(node => node.checkVisibility() && node.textContent.trim().startsWith('Folder to index'))`);
    await browser.evaluate('history.back()');
    await see(`location.pathname === '${projectsPage}'`);
    await see(shows('No projects yet'));
  }, projectsPage));

test('a project list that could not be read is not called empty and can be read again', options, () => {
  const unreadable = { page: kind => kind === 'projects' ? { status: 'catalog_page', page: null } : noFolders.page(kind), detail: noFolders.detail };
  return withCatalog(unreadable, async ({ browser, state, see, click }) => {
    await see(`document.querySelector('main [role="alert"]')?.innerText.includes('Could not load your projects')`);
    assert.equal(await browser.evaluate(shows('No projects yet')), false);
    state.catalog = catalogOf([[notes, 'Field Notes']], 13);
    await click('Try again');
    await see(`document.querySelector('main select[aria-label="Project"]')?.selectedOptions[0].textContent === 'Field Notes'`);
  }, projectsPage);
});

const twoProjects = catalogOf([[notes, 'Field Notes'], [payments, 'Payments']], 13);
const chosen = id => `document.querySelector('main select[aria-label="Project"]')?.value === '${id}'`;

test('a project list of several pages is read to its end', options, () => {
  const all = Array.from({ length: 70 }, (_, at) => ({ kind: 'project', value: { id: 'prj_' + String(at).padStart(32, '0'), name: 'Project ' + String(at).padStart(2, '0') } }));
  const many = { ...noFolders, page: (kind, request) => {
    if (kind !== 'projects') return noFolders.page(kind);
    const from = Number(request.after?.after ?? 0), next = from + 32;
    return { status: 'catalog_page', page: { namespace, revision: 12, items: all.slice(from, next),
      continuation: next < all.length ? { namespace, revision: 12, after: String(next) } : null } };
  } };
  return withCatalog(many, async ({ browser, fixture, see, click }) => {
    const listed = `document.querySelectorAll('main select[aria-label="Project"] option').length`;
    const pages = () => fixture.requests.filter(call => call.operation === 'catalog.page' && call.body.catalog_page.request.kind === 'projects')
      .map(call => call.body.catalog_page.request.after?.after ?? null);
    // The order of a reply and a redraw varies, so the list is read many times.
    for (let round = 1; round <= 12; round++) {
      await see(`${listed} === 70`);
      assert.deepEqual(pages(), Array.from({ length: round }, () => [null, '32', '64']).flat());
      assert.equal(await browser.evaluate("document.querySelectorAll('main [role=alert]').length"), 0);
      const before = pages().length;
      await click('Refresh');
      const until = Date.now() + 5000;
      while (pages().length < before + 3) { assert.ok(Date.now() < until, 'pages read: ' + JSON.stringify(pages().slice(before))); await browser.evaluate('true'); }
    }
  }, projectsPage);
});

test('the project selector changes what the page shows and which Workbench opens', options, () =>
  withCatalog(twoProjects, async ({ browser, see, choose, click }) => {
    await see(chosen(notes));
    assert.deepEqual(await browser.evaluate(`[...document.querySelector('main select[aria-label="Project"]').options].map(node => node.textContent)`),
      ['Field Notes · 1 index', 'Payments · 1 index']);
    await choose(`document.querySelector('main select[aria-label="Project"]')`, payments);
    await see(`(${control('Open Workbench')})?.getAttribute('href') === '${workbenchOf(payments)}'`);
    await see(`document.querySelector('table[aria-label="Member indexes"]')?.innerText.includes(${JSON.stringify(source)})`);
    await click('Field Notes');
    await see(`location.pathname === '${indexLibrary}' && document.querySelector('main h1:not([hidden] *)')?.textContent === 'Field Notes'`);
  }, projectsPage));

test('Open Workbench in the menu opens the last project, the only project, or the Projects page', options, async () => {
  const opened = async (catalog, last, expected) => withCatalog(catalog, async ({ browser, press }) => {
    if (last) await browser.evaluate(`localStorage.setItem('airk.browser.project', '${last}')`);
    await press(menu('Open Workbench'));
    await arrives(browser, expected);
  });
  await opened(twoProjects, payments, workbenchOf(payments));
  await opened(twoProjects, null, projectsPage);
  // A project that was deleted since is not opened.
  await opened(twoProjects, 'prj_' + '77'.repeat(16), projectsPage);
  await opened(catalogOf([[payments, 'Payments']], 13), null, workbenchOf(payments));
  await opened(noFolders, null, projectsPage);
});

test('a link names one project or one index, opens it and leaves the address', options, () =>
  withCatalog(twoProjects, async ({ browser, fixture, see }) => {
    const open = async path => {
      await browser.call('Page.navigate', { url: 'about:blank' });
      await browser.call('Page.navigate', { url: fixture.origin + path });
    };
    await open(projectsPage + '#projects?project=' + payments);
    await see(chosen(payments) + " && location.hash === ''");
    await open(indexLibrary + '#index-library?index=Field%20Notes');
    await see(shows('Searchable in: Field Notes, Payments') + " && location.hash === ''");
    await open(indexLibrary + '#index-library?index=' + indexId);
    await see(shows('Searchable in: Field Notes, Payments') + " && location.hash === ''");
    await open(indexLibrary + '#index-library?index=ledger-old');
    await see(shows('No index is named ledger-old') + " && location.hash === ''");
    for (const dropped of ['#projects?project=Payments', `#projects?project=${payments}&index=${indexId}`]) {
      await open(projectsPage + dropped);
      await see(chosen(notes) + " && location.hash === ''");
    }
    // The same addresses, put into the tab that already shows their page.
    const change = path => browser.call('Page.navigate', { url: fixture.origin + path });
    await change(projectsPage + '#projects?project=' + payments);
    await see(chosen(payments) + " && location.hash === ''");
    await open(indexLibrary);
    await see("[...document.querySelectorAll('main h1')].some(node => node.checkVisibility() && node.textContent === 'Indexes and sources')");
    await change(indexLibrary + '#index-library?index=Field%20Notes');
    await see(shows('Searchable in: Field Notes, Payments') + " && location.hash === ''");
    await change(indexLibrary + '#index-library?root=C%3A%5Cwork%5CMy%20Docs');
    await see(`[...document.querySelectorAll('main input')].some(node => node.checkVisibility() && node.value === 'C:\\\\work\\\\My Docs') && location.hash === ''`);
    await change(indexLibrary + '#index-library?index=Field%20Notes&root=notes');
    await see("location.hash === ''");
    assert.equal(await browser.evaluate("[...document.querySelectorAll('main h1')].find(node => node.checkVisibility()).textContent"), 'Add a folder');
  }));

/** The index that a form offers. */
const offeredIndex = `document.querySelector('main select option[value="${indexId}"]').closest('select')`;

test('creating, renaming and deleting a project are each reviewed before they are sent', options, () =>
  withCatalog(twoProjects, async ({ browser, fixture, state, see, click, fill, type, choose }) => {
    const review = '02'.repeat(16), digest = 'd4'.repeat(32);
    state.respond = (operation, body) => operation === 'catalog.preview' ? { envelope: { review, result: { status: 'catalog_preview', preview_digest: digest,
        preview: { before: [], after: [] } } } }
      : operation === 'catalog.apply' ? { envelope: { request: { nonce: review, state: 'completed' }, result: { status: 'catalog_applied',
        receipt: { operation_id: review, entity: { kind: 'project', id: payments } } } } } : undefined;
    const sent = operation => fixture.requests.filter(call => call.operation === operation).map(call => call.body);
    await click('Create project');
    assert.equal(await browser.evaluate(`(${button('Review new project')}).disabled`), true);
    await see(shows('Enter a name first.'));
    await fill('Project name', 'Month-end close');
    // A project searches at least one index, so there is nothing to review until one is chosen.
    await see(shows('Choose an index first.'));
    assert.equal(await browser.evaluate(`(${button('Review new project')}).disabled`), true);
    await choose(offeredIndex, indexId);
    await see(shows('Month-end close will be able to search this folder and its contents:'));
    await click('Review new project');
    await see(shows('Create Month-end close'));
    const { operation: { id, ...operation }, ...request } = sent('catalog.preview').at(-1).catalog_preview.request;
    assert.match(id, /^prj_[0-9a-f]{32}$/);
    assert.deepEqual({ ...request, operation }, { expected_catalog_revision: 13, operation: { operation: 'create_group', name: 'Month-end close',
      rules: [folder(indexId, sourceId)] } });
    assert.equal(sent('catalog.apply').length, 0);
    await click('Cancel');
    await see(chosen(notes));

    await click('Project settings');
    await see(shows('Project settings · Field Notes'));
    await click('Review deletion');
    const confirm = `[...document.querySelectorAll('form.confirm input')].find(node => node.checkVisibility())`;
    await see(confirm);
    assert.equal(sent('catalog.preview').at(-1).catalog_preview.request.operation.operation, 'delete_project');
    assert.equal(await browser.evaluate(`(${button('Delete project')}).disabled`), true);
    await type(confirm, 'Field Notes');
    await click('Delete project');
    await see(shows('Field Notes was deleted.'));
    assert.deepEqual(sent('catalog.apply'), [{ review, confirm_text: 'Field Notes', method: { catalog_apply: {
      request: sent('catalog.preview').at(-1).catalog_preview.request, preview_digest: digest } } }]);
  }, projectsPage));

test('a change AIRK could not confirm can be checked, and leads on once it is confirmed', options, () =>
  withCatalog(twoProjects, async ({ browser, fixture, state, see, click, fill, choose }) => {
    const review = '02'.repeat(16), digest = 'd4'.repeat(32);
    let receipt = null, fence = null;
    state.respond = (operation, body) => {
      if (operation === 'catalog.preview') return { envelope: { review, result: { status: 'catalog_preview', preview_digest: digest,
        preview: { before: [], after: [] } } } };
      if (operation === 'catalog.apply') return { status: 409, envelope: { ok: false, operation: undefined, error: {
        code: 'registry_response_unknown_retry_with_key', class: 'refused', retryable: false,
        native: { status: 'failure', code: 'registry_response_unknown_retry_with_key' } } } };
      if (operation === 'catalog.receipt') return { envelope: { result: { status: 'catalog_receipt', receipt, fence } } };
      return undefined;
    };
    const sent = operation => fixture.requests.filter(call => call.operation === operation).map(call => call.body);
    await click('Create project');
    await fill('Project name', 'Month-end close');
    await choose(offeredIndex, indexId);
    await click('Review new project');
    await see(shows('Create Month-end close'));
    await click('Create project');
    await see(shows('Change could not be confirmed'));
    await see(button('Check original request'));
    assert.equal(await browser.evaluate(`Boolean(${button('Cancel')})`), false);
    // The change may have been made, so it can only be checked.
    assert.equal(await browser.evaluate(`Boolean(${named('main .apply button', 'Create project')})`), false);
    assert.equal(await browser.evaluate(`(${button('Review new project')}).disabled`), true);

    // While AIRK still works on it, the page can be left but no second change can start.
    fence = { state: 'pending' };
    await click('Check original request');
    await see(shows('AIRK recorded the request. The change is still pending.'));
    await see(button('Close'));
    assert.equal(await browser.evaluate(`(${button('Review new project')}).disabled`), true);
    fence = null;

    await click('Check original request');
    await see(shows('AIRK found no receipt that confirms this change.'));
    await see(`${button('Close')} && !(${button('Review new project')}).disabled`);
    await see(shows('Create Month-end close'));

    receipt = { operation_id: review, entity: { kind: 'project', id: payments } };
    await click('Check original request');
    await see(shows('Month-end close was created.'));
    assert.deepEqual(sent('catalog.receipt'), Array(3).fill({ review, method: { catalog_receipt: {} } }));
    assert.equal(sent('catalog.apply').length, 1);
  }, projectsPage));

/** Field Notes together with a second index, so that one of them can be removed. */
function withLedger() {
  const ledger = { index: 'idx_' + '51'.repeat(16), source: 'src_' + '52'.repeat(16) };
  const items = {
    projects: [projectOf(notes, 'Field Notes', 2)],
    memberships: [memberOf(notes, indexId, [folder(indexId, sourceId)]), memberOf(notes, ledger.index, [folder(ledger.index, ledger.source)])],
  };
  return { ledger, catalog: { ...twoProjects, page: kind => items[kind]
    ? { status: 'catalog_page', page: { namespace, revision: 13, items: items[kind], continuation: null } } : twoProjects.page(kind) } };
}

test('removing an index sends every other rule back, and the last index cannot be removed', options, async () => {
  const { ledger, catalog } = withLedger(), review = '07'.repeat(16);
  await withCatalog(catalog, async ({ fixture, state, see, click }) => {
    state.respond = operation => operation === 'catalog.preview' ? { envelope: { review, result: { status: 'catalog_preview',
      preview_digest: 'd4'.repeat(32), preview: { before: [], after: [] } } } } : undefined;
    await click('Remove Field Notes…');
    await see(`[...document.querySelectorAll('form.confirm input')].some(node => node.checkVisibility())`);
    const { operation } = fixture.requests.find(call => call.operation === 'catalog.preview').body.catalog_preview.request;
    assert.deepEqual(operation, { operation: 'set_group_rules', id: notes, expected_scope_revision: 4, rules: [folder(ledger.index, ledger.source)] });
  }, projectsPage);
  await withCatalog(twoProjects, async ({ fixture, see, click }) => {
    await click('Remove Field Notes…');
    await see(shows('A project needs at least one index. To stop using Field Notes, delete it in Project settings.'));
    assert.equal(fixture.requests.some(call => call.operation === 'catalog.preview'), false);
  }, projectsPage);
});

test('a confirmed change is sent once, while it is slow and after its reply was lost', options, () =>
  withCatalog(withLedger().catalog, async ({ browser, fixture, state, see, click, press, type }) => {
    const review = '05'.repeat(16);
    let lose;
    const lost = new Promise(resolve => { lose = resolve; });
    state.respond = async (operation) => {
      if (operation === 'catalog.preview') return { envelope: { review, result: { status: 'catalog_preview', preview_digest: 'd4'.repeat(32),
        preview: { before: [], after: [] } } } };
      if (operation === 'catalog.apply') { await lost; return { status: 409, envelope: { ok: false, operation: undefined, error: {
        code: 'registry_response_unknown_retry_with_key', class: 'refused', retryable: false,
        native: { status: 'failure', code: 'registry_response_unknown_retry_with_key' } } } }; }
      if (operation === 'catalog.receipt') return { envelope: { result: { status: 'catalog_receipt', receipt: null } } };
      return undefined;
    };
    const phrase = `[...document.querySelectorAll('form.confirm input')].find(node => node.checkVisibility())`;
    await click('Remove Field Notes…');
    await see(phrase);
    const project = await browser.evaluate(`document.querySelector('form.confirm code').textContent`);
    await type(phrase, project);
    await click('Remove index');
    await see(shows('Submitting the reviewed change…'));
    // Typing the name again while the change is under way does not arm the button.
    await type(phrase, project);
    assert.equal(await browser.evaluate(`(${button('Remove index')}).disabled`), true);
    lose();
    await see(shows('Change could not be confirmed'));
    await see(`!${phrase} && !${button('Remove index')}`);
    await click('Check original request');
    await see(shows('AIRK found no receipt that confirms this change.'));
    // Nothing was recorded, so the change can be left and reviewed again.
    await click('Close');
    await see(`!${shows('Change could not be confirmed')}`);
    assert.equal(fixture.requests.filter(call => call.operation === 'catalog.apply').length, 1);
  }, projectsPage));

test('a folder that may have been added keeps its original request when the page is left', options, () =>
  withCatalog(noFolders, async ({ browser, fixture, state, see, press, click, fill }) => {
    const review = '06'.repeat(16);
    let receipt = null;
    state.respond = (operation, body) => {
      if (operation === 'catalog.index_setup_draft') {
        const { selection } = body.catalog_index_setup_draft;
        return { envelope: { review, result: { status: 'catalog_index_setup_draft', draft: { schema: 1, storage_action: 'create_missing_leaf',
          review_digest: 'b3'.repeat(32), request: { caller: '42'.repeat(16), key: { namespace, epoch: 1, nonce: review }, expected_catalog_revision: 12,
            name: selection.name, setup_watch: selection.setup_watch,
            registration: { root: source, data_root: selection.data_root, collection: selection.collection, binding: 'c7'.repeat(32) },
            sources: [{ canonical_path: source, aliases: [], owner: true }] } } } } };
      }
      if (operation === 'catalog.index_setup_apply') return { status: 409, envelope: { ok: false, operation: undefined, error: {
        code: 'registry_response_unknown_retry_with_key', class: 'refused', retryable: false,
        native: { status: 'failure', code: 'registry_response_unknown_retry_with_key' } } } };
      if (operation === 'catalog.index_setup_receipt' && receipt === 'forgotten') return { status: 400, envelope: { ok: false, operation: undefined,
        error: { code: 'admin_review_unknown', class: 'invalid', retryable: false } } };
      if (operation === 'catalog.index_setup_receipt') return { envelope: { result: { status: 'catalog_index_setup_receipt', receipt } } };
      return undefined;
    };
    const unknown = `${shows('Change could not be confirmed')} && ${button('Check original request')}`;
    await click('Add a folder');
    await fill('Folder to index', source);
    await click('Review setup');
    await click('Add folder');
    await see(unknown);
    await click('Back to Indexes and sources');
    await see(shows('Add your first folder'));
    // The list, and another page, can be read before the request is checked.
    await press(menu('Projects'));
    await see(shows('No projects yet'));
    await press(menu('Indexes and sources'));
    await click('Add a folder');
    await see(unknown);
    assert.equal(await browser.evaluate(`Boolean(${button('Review setup')} || ${button('Add folder')} || ${button('Change the setup')})`), false);
    receipt = { schema: 1, operation_id: review, stage: 'prepared' };
    await click('Check original request');
    await see(shows('AIRK prepared setup for Field Notes. The folder is not in the list yet.'));
    assert.equal(await browser.evaluate(`Boolean(${button('Change the setup')})`), false);
    receipt = null;
    await click('Check original request');
    await see(shows('AIRK found no record that Field Notes was added.'));
    await click('Change the setup');
    await see(button('Review setup'));
    assert.equal(await browser.evaluate(`[...document.querySelectorAll('label.field')].find(node => node.checkVisibility() && node.textContent.trim() === 'Folder to index').querySelector('input').value`), source);
    assert.equal(fixture.requests.filter(call => call.operation === 'catalog.index_setup_apply').length, 1);

    // A request that this session no longer holds proves nothing, so the page offers no change, only the way back.
    receipt = 'forgotten';
    await click('Review setup');
    await click('Add folder');
    await see(unknown);
    await click('Check original request');
    await see(shows('AIRK no longer holds the original request. Check Jobs and logs before you make this change again.'));
    assert.equal(await browser.evaluate(`Boolean(${button('Change the setup')} || ${button('Review setup')})`), false);
    await click('Back to Indexes and sources');
    await see(shows('Add your first folder'));
    await click('Add a folder');
    await see(button('Review setup'));
  }));

test('the empty index list opens the installed setup guide at a reloadable Management bookmark', options, () =>
  withCatalog(noFolders, async ({ browser, see, press }) => {
    await see(shows('Add your first folder'));
    const guide = '/admin/spaces/service/manage/help#help?guide=workbench-manage-indexes&library=installed';
    assert.equal(await browser.evaluate(control('Open the setup guide') + '.getAttribute("href")'), guide);
    await press(control('Open the setup guide'));
    await see('location.pathname + location.hash === ' + JSON.stringify(guide));
    const heading = '[...document.querySelectorAll("main h1, main h2, main h3")].some(node => node.textContent.trim() === "How do I set up and maintain indexes for Workbench?")';
    await see(heading);
    await browser.call('Page.reload');
    await see(heading);
    assert.equal(await browser.evaluate('location.search'), '');
    const origin = await browser.evaluate('location.origin');
    await browser.call('Page.navigate', { url: origin + '/admin/spaces/service/manage/index-library#help?guide=workbench-manage-indexes&library=installed' });
    await see(heading);
  }));

test('Sign out ends the browser session', options, () =>
  withCatalog(twoProjects, async ({ see, press }) => {
    await press(`[...document.querySelectorAll('.wk-title-bar button')].find(node => node.textContent === 'Sign out')`);
    await see(`!document.querySelector('.sign-out') && document.querySelector('main[aria-label="Management session"]')`);
  }, projectsPage));

/** The index's folders arrive in two pages, as they do when an index also remembers removed ones. */
function twoPagesOfFolders(catalog) {
  const second = 'src_' + '19'.repeat(16);
  return { ...catalog, page: (kind, request) => {
    if (kind !== 'sources') return catalog.page(kind, request);
    const first = catalog.page('sources');
    if (!request.after) return { ...first, page: { ...first.page, continuation: { namespace, revision: 13, after: 'second' } } };
    return { ...first, page: { ...first.page, items: [{ kind: 'source', value: { id: second, index_id: indexId, canonical_path: 'C:\\Projects\\Invoices', enabled: true, owner: false, aliases: ['invoices'] } }] } };
  } };
}
const bothFolders = [folder(indexId, sourceId), folder(indexId, 'src_' + '19'.repeat(16))];

test('an index whose folders take two pages is added to a project with all of them', options, () => {
  const held = folder('idx_' + '51'.repeat(16), 'src_' + '52'.repeat(16));
  const other = { ...catalogOf([[payments, 'Payments']], 13) };
  const page = other.page;
  other.page = (kind, request) => kind === 'memberships' ? { status: 'catalog_page', page: { namespace, revision: 13, continuation: null,
    items: [memberOf(payments, held.at.index_id, [held])] } } : page(kind, request);
  return withCatalog(twoPagesOfFolders(other), async ({ browser, fixture, see, click, choose }) => {
    await see(chosen(payments));
    await click('Add index');
    await choose(offeredIndex, indexId);
    await see(shows('Payments will be able to search these folders and their contents:'));
    assert.deepEqual(await browser.evaluate(`[...document.querySelectorAll('[aria-label="Folders this project can search"] li')].map(row => row.innerText.trim())`),
      ['C:\\Projects\\Field Notes', 'C:\\Projects\\Invoices']);
    assert.equal(await browser.evaluate(shows('airk command')), false);
    await click('Review adding this index');
    const until = Date.now() + 5000;
    while (!fixture.requests.some(call => call.operation === 'catalog.preview')) { assert.ok(Date.now() < until, 'the change was not reviewed'); await browser.evaluate('true'); }
    assert.deepEqual(fixture.requests.find(call => call.operation === 'catalog.preview').body.catalog_preview.request.operation,
      { operation: 'set_group_rules', id: payments, expected_scope_revision: 4, rules: [held, ...bothFolders] });
  }, projectsPage);
});

test('Make this folder searchable reads every page of folders', options, () =>
  withCatalog(twoPagesOfFolders(catalogOf([], 13)), async ui => {
    const review = '02'.repeat(16);
    let project;
    ui.state.respond = (operation, body) => {
      if (operation === 'catalog.preview') {
        project ??= body.catalog_preview.request.operation.id;
        return { envelope: { review, result: { status: 'catalog_preview', preview_digest: 'd4'.repeat(32), preview: { before: [], after: [], request_digest: 'd5'.repeat(32) } } } };
      }
      if (operation === 'catalog.apply') return { envelope: { request: { nonce: review, state: 'completed' }, result: { status: 'catalog_applied',
        receipt: { operation_id: review, entity: { kind: 'project', id: project } } } } };
      return undefined;
    };
    await openIndex(ui);
    await ui.click('Make this folder searchable');
    await ui.see(shows('can search this folder in the project “Field Notes”'));
    const changes = ui.fixture.requests.filter(call => call.operation === 'catalog.preview').map(call => call.body.catalog_preview.request.operation);
    assert.deepEqual(changes, [{ operation: 'create_group', id: project, name: 'Field Notes', rules: bothFolders }]);
    const reads = ui.fixture.requests.filter(call => call.operation === 'catalog.page' && call.body.catalog_page.request.kind === 'sources').map(call => call.body.catalog_page.request.after);
    assert.ok(reads.some(after => after?.after === 'second'));
  }));

test('a source folder is chosen with Browse, and what is excluded is listed without another step', options, () =>
  withCatalog(catalogOf([[payments, 'Payments']], 13), async ui => {
    const { see, press, click, choose, browser, state } = ui;
    const field = label => `[...document.querySelectorAll('main label.field')].find(node => node.checkVisibility() && node.firstChild.textContent.trim() === ${JSON.stringify(label)})`;
    const rule = 'deny_' + '5d'.repeat(16);
    const browsed = { status: 'folders', listing: { schema: 1, path: 'C:\\AIRK\\Indexes', entries: [], truncated: false, marks_complete: true,
      breadcrumb: [{ name: 'C:', path: 'C:\\' }, { name: 'AIRK', path: 'C:\\AIRK' }, { name: 'Indexes', path: 'C:\\AIRK\\Indexes' }] } };
    state.respond = (operation, body) => operation === 'files.browse' && body.folder_browse.path ? { envelope: { result: browsed } }
      : operation === 'catalog.policy_status' ? { envelope: { result: { status: 'catalog_policy_status', index_id: indexId, snapshot: {
      operation_id: '06'.repeat(16), application: { state: 'applied' }, policy: { roots: [{ id: sourceId, canonical_path: source }], positive_includes: null,
        denies: [{ rule_id: rule, source_root_id: sourceId, path: 'drafts', kind: 'subtree' }] } } } } } : undefined;
    await openIndex(ui);
    await press(`[...document.querySelectorAll('[aria-label="Index views"] button')].find(node => node.textContent.trim() === 'Sources')`);
    await click('Edit sources');
    await click('Browse…');
    const inPicker = name => `[...document.querySelectorAll('main [role=dialog] button')].find(node => node.checkVisibility() && node.textContent.trim() === ${JSON.stringify(name)})`;
    await press(inPicker('AIRK data: Indexes'));
    await press(inPicker('Use this folder'));
    await see(`${field('Folder path')}.querySelector('input').value === 'C:\\\\AIRK\\\\Indexes'`);
    assert.equal(await browser.evaluate(`${field('Folder name in this index')}.querySelector('input').value`), 'indexes');
    await see(`!(${button('Review source change')}).disabled`);
    await choose(`${field('Change')}.querySelector('select')`, 'unblock_path');
    await see(`[...${field('Excluded path')}.querySelector('select').options].some(option => option.textContent === 'C:\\\\Projects\\\\Field Notes\\\\drafts')`);
  }));

test('Review setup names each thing that is still missing', options, () =>
  withCatalog(noFolders, async ({ browser, see, click, fill }) => {
    await click('Add a folder');
    const off = () => browser.evaluate(`(${button('Review setup')}).disabled`);
    await see(shows('To continue, choose a folder to index and enter a name.'));
    assert.equal(await off(), true);
    await fill('Name', 'Ledger');
    await see(shows('To continue, choose a folder to index.'));
    assert.equal(await off(), true);
    await fill('Folder to index', 'C:\\Projects\\Ledger');
    await see(`!(${button('Review setup')}).disabled && !${shows('To continue')}`);
    await fill('Name', '');
    await see(shows('To continue, enter a name.'));
    assert.equal(await off(), true);
  }));

test('Load more adds to the list of indexes', options, () => {
  const rows = Array.from({ length: 40 }, (_, at) => ({ kind: 'index', value: { id: 'idx_' + String(at).padStart(32, '0'), name: 'Archive ' + String(at).padStart(2, '0'),
    tombstone: true, source_import: 'complete', backing: { root: 'C:\\Archive\\' + at, data_root: 'C:\\AIRK', collection: 'a' + at, binding: 'c7'.repeat(32) } } }));
  const paged = { ...noFolders, page: (kind, request) => kind !== 'indexes' ? noFolders.page(kind) : request.after
    ? { status: 'catalog_page', page: { namespace, revision: 12, items: rows.slice(32), continuation: null } }
    : { status: 'catalog_page', page: { namespace, revision: 12, items: rows.slice(0, 32), continuation: { namespace, revision: 12, after: '32' } } } };
  return withCatalog(paged, async ({ browser, see, click }) => {
    await see(`${shows('Archive 31')} && !${shows('Archive 39')}`);
    await click('Load more');
    await see(`${shows('Archive 39')} && ${shows('Archive 00')}`);
    assert.equal(await browser.evaluate(`!!(${button('Load more')})`), false);
  });
});
