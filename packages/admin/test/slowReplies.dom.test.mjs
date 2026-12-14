// SPDX-License-Identifier: Apache-2.0
// A read can take seconds. While one is slow, its page says what it is waiting
// for, the rest of the page still works, and the page settles when the reply comes.
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';
import { browserSkip, browserHarness } from '../../ui/test/browserHarness.mjs';
import { adminBundle } from './adminBundle.mjs';
import { captureFixturePage } from '../../../scripts/ui-review/capture-fixture.mjs';
import { catalogControls } from './catalogSetup.mjs';
import { indexLibrary, projectsPage, projectShellFixture } from './projectShellFixture.mjs';

const files = await adminBundle();
const options = { skip: browserSkip, timeout: 60_000 };
const scoring = JSON.parse(await readFile(new URL('../../../fixtures/split/i3/cpu-scoring.json', import.meta.url), 'utf8')).status;
const namespace = '13'.repeat(16), binding = 'c7'.repeat(32);
const otherVerificationFolder = 'c8'.repeat(32);
const indexId = 'idx_' + '47'.repeat(16), sourceId = 'src_' + '18'.repeat(16), projectId = 'prj_' + '2a'.repeat(16);
const source = 'C:\\Projects\\Field Notes';
const indexPage = indexLibrary + '#index-library?index=' + indexId;
const folderDefaults = '/admin/spaces/service/manage/agents#agents?view=workspaces';

const index = { id: indexId, name: 'Field Notes', tombstone: false, source_import: 'complete', definition_revision: 1,
  backing: { root: source, data_root: 'C:\\AIRK\\Indexes', collection: 'field-notes', binding } };
const catalog = {
  projects: [{ kind: 'project', value: { id: projectId, name: 'Field work' } }],
  indexes: [{ kind: 'index', value: index }],
  memberships: [{ kind: 'membership', value: { project_id: projectId, index_id: indexId, scope: [{ source_root_id: sourceId, kind: 'subtree', path: '' }] } }],
  sources: [{ kind: 'source', value: { id: sourceId, index_id: indexId, canonical_path: source, enabled: true, owner: true, aliases: [] } }],
};
const status = { version: '1.9.1', health: 'unknown', index_state: 'available', publication: { token: 'p-4' }, files: 12, chunks: 40, indexed_vectors: 40,
  semantic_readiness: { state: 'ready', completed_artifacts: 12, selected_artifacts: 12 }, freshness: { state: 'unavailable', live_source_verified: false } };

/** What the service answers when it is not slow. */
function answer(operation, body, state) {
  switch (operation) {
    case 'catalog.page': return { status: 'catalog_page', page: { namespace, revision: 13, items: catalog[body.catalog_page.request.kind] ?? [], continuation: null } };
    case 'catalog.detail': return { detail: { namespace, revision: 13, item: { kind: 'index', value: index } } };
    case 'indexes.status': return { status: 'tool_result', result: { structuredContent: status, isError: false } };
    case 'indexes.progress': return { status: 'progress', project: binding, project_paused: false, pending_job: null, queued_jobs: [],
      observation: { job: { id: '9e'.repeat(32), kind: 'verify', state: 'succeeded' }, progress: { phase: 'finished', captured_files: 12, total_files: null } } };
    case 'indexes.watch_state': return { status: 'watch', project: binding, observation: { enabled: true } };
    case 'usage.document': return { status: 'usage_document', document: { enabled: true, primary_root: source, configured: {}, indexed: {}, generation: 8, pending_index: false } };
    case 'indexes.list': return { status: 'projects', page: { revision: 13, after: null,
      projects: [
        { registration: { binding, root: source, collection: 'field-notes' }, paused: false },
        ...(state.withAnotherFolder ? [{ registration: { binding: otherVerificationFolder, root: source + ' Archive', collection: 'archive' }, paused: false }] : []),
      ] } };
    case 'service.resources': return { status: 'resources', observation: { running_jobs: 3 } };
    case 'workbench.scoring_status': return { scoring: { ...scoring, screen_context_enabled: false, availability: 'verified' } };
    case 'models.catalog': return { status: 'model_catalog', document: { bundled_model: { manifest: { name: 'Fixture embedding model' } } } };
    case 'agents.settings': return { status: 'agent_settings', document: { schema: 'airk.agent.settings/1',
      path: 'agent-settings.json', exists: true, revision: '0123456789abcdef', digest: 'e1'.repeat(32), section: '',
      sections: [], problems: [], entries: [
        { key: 'workbench.records.conversation.capture', kind: 'choice', value: 'outline' },
        { key: 'workbench.records.conversation.retention', kind: 'choice', value: 'days_90' },
      ] } };
    case 'recovery.plan_create':
      if (body.acknowledged) return { acknowledged: planPreparation };
      return body.prepared ? { status: 'plan', plan: planResult } : { preparation: planPreparation, receipt_operation: null };
    case 'recovery.plan': return { status: 'plan', plan: planResult };
    case 'recovery.plan_items': {
      const finished = ++state.verificationItemReplies === state.finishVerificationOnReply;
      const phase = finished ? 'finished' : state.verificationRunning ? 'running' : 'ready';
      return { status: 'plan_items', page: { plan: { ...planResult, phase },
        items: [{ project: binding, explicit_fallback_required: false, phase: finished ? 'succeeded' : 'ready', action: 'verify', availability: 'read_only' }],
        after: null } };
    }
    case 'recovery.plan_execute':
      state.verificationRunning = true;
      return { status: 'plan', plan: { ...planResult, phase: 'running' } };
    case 'files.browse': if (body.folder_browse.path !== undefined) return { status: 'folders', listing: { schema: 1, path: body.folder_browse.path, parent: 'C:\\Projects',
      breadcrumb: [{ name: 'C:', path: 'C:\\' }, { name: 'Projects', path: 'C:\\Projects' }], truncated: false, marks_complete: true,
      entries: Array.from({ length: 30 }, (_, at) => ({ name: 'Folder ' + at, path: body.folder_browse.path + '\\Folder ' + at, kind: 'folder' })) } };
      return { status: 'folders', listing: { schema: 1, breadcrumb: [], truncated: false, marks_complete: true,
      entries: [{ name: 'Indexes', path: 'C:\\AIRK\\Indexes', kind: 'folder', start: 'airk_location', airk_location: 'data' }] } };
    case 'scope.defaults': return { status: 'workspace_scope_defaults', entries: [{ folder: source, index_ids: [indexId], index_set_ids: [], applied_unix_ms: 1700000000123 }] };
    default: return undefined;
  }
}

const button = name => `[...document.querySelectorAll('main button')].find(node => node.checkVisibility() && node.textContent.trim() === ${JSON.stringify(name)})`;
const menu = name => `[...document.querySelectorAll('nav button')].find(node => node.checkVisibility() && node.textContent.trim() === ${JSON.stringify(name)})`;
const shows = text => `document.querySelector('main')?.innerText.includes(${JSON.stringify(text)})`;
const heading = text => `[...document.querySelectorAll('main h1')].some(node => node.checkVisibility() && node.textContent === ${JSON.stringify(text)})`;
const setting = name => `(() => { const row = [...document.querySelectorAll('.setting')].find(node => node.checkVisibility() && node.querySelector('strong').textContent === ${JSON.stringify(name)});
  return row && [row.children[1].textContent, ...[...row.querySelectorAll('button')].map(node => node.textContent)].join(' | '); })()`;

/** Opens a page on which every reply that `slow` names is held until `reply` is called. */
async function slowly(page, slow, exercise, heldResponse, withAnotherFolder = false) {
  let reply, held = 0;
  const gate = new Promise(resolve => { reply = resolve; });
  const state = { verificationRunning: false, withAnotherFolder, verificationItemReplies: 0, finishVerificationOnReply: null };
  const fixture = await projectShellFixture(files, {
    async exchange({ operation, body }) {
      if (slow(operation, body)) {
        held++;
        await gate;
        return typeof heldResponse === 'function' ? heldResponse(operation, body, state) : heldResponse;
      }
    },
    scopedResult: ({ operation, body }) => answer(operation, body, state),
  });
  let browser;
  try {
    browser = await browserHarness();
    const ui = catalogControls(browser, button);
    const navigation = await browser.call('Page.navigate', { url: fixture.origin + page });
    assert.equal(navigation.errorText, undefined, 'the private Management page must load');
    const capture = async scene => {
      const directory = process.env.AIRK_SCR08_BUILT_CAPTURES;
      if (directory) await captureFixturePage(browser, { origin: fixture.origin, directory, scene, fullPage: true });
    };
    const finishVerificationOnReply = count => { state.finishVerificationOnReply = count; };
    await exercise({ ...ui, fixture, reply, capture, finishVerificationOnReply, asked: () => held });
    assert.ok(held > 0, 'the slow read was asked');
  } catch (error) {
    const documentState = await browser?.evaluate('({ path: location.pathname, ready: document.readyState, main: document.querySelector("main") !== null })');
    throw new Error(`Private page state ${JSON.stringify(documentState)}, reads ${fixture.requests.map(call => call.operation).join(', ')}`, { cause: error });
  } finally {
    reply();
    try { await browser?.close(); } finally { await fixture.close(); }
  }
}
const pageOf = kind => (operation, body) => operation === 'catalog.page' && body.catalog_page.request.kind === kind;
const read = name => operation => operation === name;

test('Projects: a slow list says it is loading, and the menu still works', options, () =>
  slowly(projectsPage, pageOf('projects'), async ({ see, press, reply }) => {
    await see(shows('Loading projects…'));
    await see(`document.querySelector('main select[aria-label="Project"]')?.disabled`);
    await press(menu('Indexes and sources'));
    await see(heading('Indexes and sources'));
    await press(menu('Projects'));
    await see(`${heading('Projects')} && ${shows('Loading projects…')}`);
    reply();
    await see(`document.querySelector('main select[aria-label="Project"]')?.selectedOptions[0].textContent === 'Field work · 1 index'`
      + ` || document.querySelector('main select[aria-label="Project"]')?.selectedOptions[0].textContent === 'Field work'`);
    await see(`!${shows('Loading projects…')}`);
  }));

test('Projects: a slow index status leaves the project usable', options, () =>
  slowly(projectsPage, read('indexes.status'), async ({ see, press, click, reply }) => {
    await see(shows('Checking 1 index…'));
    await click('Project settings');
    await see(shows('Project settings · Field work'));
    await press(`document.querySelector('main .back-link button')`);
    await see(shows('Checking 1 index…'));
    reply();
    await see(`!${shows('Checking')} && ${shows('Ready')}`);
  }));

test('Indexes and sources: a slow list says it is loading, and a folder can be added meanwhile', options, () =>
  slowly(indexLibrary, pageOf('indexes'), async ({ see, click, fill, reply, browser }) => {
    await see(shows('Loading indexes…'));
    await click('Add a folder');
    await fill('Folder to index', 'C:\\Projects\\Ledger');
    await see(shows('Waiting for the list of indexes.'));
    assert.equal(await browser.evaluate(`(${button('Review setup')}).disabled`), true);
    reply();
    await see(`!(${button('Review setup')}).disabled`);
    assert.equal(await browser.evaluate(`[...document.querySelectorAll('label.field')].find(node => node.checkVisibility() && node.textContent.trim() === 'Folder to index').querySelector('input').value`), 'C:\\Projects\\Ledger');
    await click('Cancel');
    await see(button('Field Notes'));
    await see(`!${shows('Loading indexes…')}`);
  }));

test('Indexes and sources: a slow status leaves the list usable', options, () =>
  slowly(indexLibrary, read('indexes.status'), async ({ see, click, type, reply }) => {
    await see(shows('Checking…'));
    await type(`document.querySelector('main input[type="search"]')`, 'ledger');
    await see(shows('No index has a name like that'));
    await click('Clear filter');
    await see(button('Field Notes'));
    reply();
    await see(`!${shows('Checking…')} && ${shows('Ready')}`);
  }));

test('An index: slow details say so and can be left', options, () =>
  slowly(indexPage, read('catalog.detail'), async ({ see, press, reply }) => {
    await see(`${heading('Loading index…')} && ${shows('Loading this index…')}`);
    await press(`document.querySelector('main .back-link button')`);
    await see(heading('Indexes and sources'));
    await press(button('Field Notes'));
    // The list already holds the index, so its page opens while the details are read again.
    reply();
    await see(`${heading('Field Notes')} && !${shows('Loading this index…')}`);
  }));

test('An index: a slow list of projects holds back only its own facts', options, () =>
  slowly(indexPage, pageOf('memberships'), async ({ see, click, reply }) => {
    await see(shows('Reading the projects that use this index…'));
    await see(`(${button('Open Workbench')}).disabled`);
    await click('Settings');
    await see(shows('Index settings'));
    await click('Overview');
    reply();
    await see(shows('Searchable in: Field work'));
    await see(`document.querySelector('main .page-head a')?.textContent === 'Open Workbench' || !!(${button('Open Workbench')})`);
  }));

test('An index: a slow list of sources leaves its other views usable', options, () =>
  slowly(indexPage, pageOf('sources'), async ({ see, click, reply }) => {
    await see(heading('Field Notes'));
    await click('Sources');
    await see(shows('Reading sources…'));
    await click('Overview');
    await see(shows('Searchable in: Field work'));
    await click('Sources');
    reply();
    await see(`!${shows('Reading sources…')} && [...document.querySelectorAll('main section:not([hidden]) table')].some(node => node.checkVisibility() && node.innerText.includes(${JSON.stringify(source)}))`);
  }));

test('An index: a slow indexing status says so and leaves the index usable', options, () =>
  slowly(indexPage, read('indexes.progress'), async ({ see, click, reply }) => {
    await see(shows('Reading indexing status…'));
    await click('Settings');
    await see(`${setting('Indexing')} === 'Checking…'`);
    await see(`${setting('Watch for file changes')} === 'On | Stop watching…'`);
    reply();
    await see(`${setting('Indexing')} === 'On | Pause indexing…'`);
    await click('Overview');
    await see(shows('Idle. No indexing work is waiting.'));
  }));

for (const [name, operation, settled, other] of [
  ['Watch for file changes', 'indexes.watch_state', 'On | Stop watching…', ['Meaning-based search', 'On | Turn off…']],
  ['Meaning-based search', 'usage.document', 'On | Turn off…', ['Watch for file changes', 'On | Stop watching…']],
]) test(`An index: a slow reading of "${name}" holds back only its own row`, options, () =>
  slowly(indexPage, read(operation), async ({ see, click, reply }) => {
    await see(heading('Field Notes'));
    await click('Settings');
    await see(`${setting(name)} === 'Checking…'`);
    await see(`${setting(other[0])} === ${JSON.stringify(other[1])}`);
    await click('Pause indexing…');
    await see(shows('Pause indexing'));
    await click('Cancel');
    reply();
    await see(`${setting(name)} === ${JSON.stringify(settled)}`);
  }));

test('Add a folder: a slow review says so, keeps what was typed and cannot be sent twice', options, () =>
  slowly(indexLibrary, read('catalog.index_setup_draft'), async ({ see, press, click, fill, reply, browser, fixture }) => {
    await click('Add a folder');
    await fill('Folder to index', source);
    await click('Review setup');
    await see(shows('Checking the folder…'));
    assert.equal(await browser.evaluate(`(${button('Review setup')}).disabled`), true);
    assert.equal(await browser.evaluate(`[...document.querySelectorAll('label.field')].find(node => node.checkVisibility() && node.textContent.trim() === 'Folder to index').querySelector('input').value`), source);
    // Another page can be used while the folder is checked.
    await press(menu('Projects'));
    await see(heading('Projects'));
    await press(menu('Indexes and sources'));
    reply();
    await see(`${heading('Indexes and sources')} || ${heading('Add a folder')}`);
    assert.equal(fixture.requests.filter(call => call.operation === 'catalog.index_setup_draft').length, 1);
  }));

test('Add a folder: a storage folder can be cleared and typed again, and an empty field returns to the default', options, () =>
  slowly(indexLibrary, read('catalog.index_setup_draft'), async ({ see, press, click, fill, reply }) => {
    const storage = `[...document.querySelectorAll('label.field')].find(node => node.checkVisibility() && node.textContent.trim() === 'Index storage folder').querySelector('input')`;
    const usual = 'C:\\\\AIRK\\\\Indexes\\\\field-notes';
    await click('Add a folder');
    await fill('Folder to index', source);
    await press(`[...document.querySelectorAll('main summary')].find(node => node.checkVisibility() && node.textContent === 'Advanced')`);
    await see(`(${storage}).value === '${usual}'`);
    // Each of these clears the field before it types.
    await fill('Index storage folder', 'C:\\First');
    await fill('Index storage folder', 'C:\\Second');
    await fill('Index storage folder', '');
    await fill('Name', 'Notes');
    await see(`(${storage}).value === '${usual}'`);
    await click('Review setup');
    await see(shows('Checking the folder…'));
    reply();
  }));

test('Choose a folder: a slow folder list moves no button, and the picker can be closed meanwhile', options, () =>
  slowly(indexLibrary, (operation, body) => operation === 'files.browse' && body.folder_browse.path !== undefined, async ({ see, press, click, fill, reply, browser }) => {
    const inPicker = name => `[...document.querySelectorAll('main [role=dialog] button')].find(node => node.checkVisibility() && node.textContent.trim() === ${JSON.stringify(name)})`;
    const top = name => browser.evaluate(`(${inPicker(name)}).getBoundingClientRect().top`);
    await click('Add a folder');
    await fill('Folder to index', source);
    await click('Browse…');
    await see(inPicker('AIRK data: Indexes'));
    const before = [await top('Cancel'), await top('Use this folder')];
    await press(inPicker('Cancel'));
    await see(`!document.querySelector('main [role=dialog]')`);
    await click('Browse…');
    await see(inPicker('AIRK data: Indexes'));
    reply();
    await see(`document.querySelectorAll('main [role=dialog] .folders li').length === 30`);
    assert.deepEqual([await top('Cancel'), await top('Use this folder')], before);
  }));

test('Folder defaults: a slow reading says so, and the menu still works', options, () =>
  slowly(folderDefaults, read('scope.defaults'), async ({ see, press, reply }) => {
    await see(shows('Reading saved folder defaults…'));
    await press(menu('Overview'));
    await see(heading('Overview'));
    await press(menu('Settings'));
    reply();
    await see(`!${shows('Reading saved folder defaults…')} && ${shows(source)}`);
  }));

const manage = '/admin/spaces/service/manage/';
const planId = 'a9'.repeat(32), planPreview = '4b'.repeat(32), planPreparation = 'b2'.repeat(16);
const planResult = { id: planId, preview_digest: planPreview, phase: 'ready', operation: 'verify', paused: false };
const verificationFolder = `[...document.querySelectorAll('main label.field')].find(node => node.textContent.startsWith('Folder'))?.querySelector('select')`;
const verificationConfirm = `[...document.querySelectorAll('main form.confirm')].find(node => node.innerText.includes('${planId.slice(0, 12)}'))`;


test('Service: slow resources leave the stop review usable', options, () =>
  slowly(manage + 'service', read('service.resources'), async ({ see, click, reply, fixture, capture }) => {
    await see(shows('Reading resources…'));
    await click('Stop the service…');
    await see(shows('This page will disconnect.') + ' && ' + shows('airk service start') + ' && ' + shows('airk open'));
    await click('Cancel');
    assert.equal(fixture.requests.filter(call => call.operation === 'service.stop').length, 0);
    reply();
    await see(shows('Running jobs') + ' && !' + shows('Reading resources…'));
    await capture('service-resources');
  }));

test('Verification: waits for the plan items and runs only after the exact prefix', options, () =>
  slowly(manage + 'recovery', read('recovery.plan_items'), async ({ see, press, choose, type, click, reply, fixture, capture }) => {
    await choose(verificationFolder, binding);
    await click('Review verification plan');
    await click('Prepare plan');
    await click('View planned checks');
    await see(shows('Reading planned checks…'));
    assert.equal(await see(`!${button('Run verification')}`), true);
    await click('Check plan');
    await see(shows('The verification plan is available.'));
    reply();
    await see(shows('Verify index'));
    await click('Run verification');
    const confirm = verificationConfirm;
    await see(`(${confirm})?.querySelector('button[type=submit]').disabled`);
    await capture('verification-confirmation');
    await type(`(${confirm}).querySelector('input')`, 'a9a9a9a9a9a0');
    await see(`(${confirm})?.querySelector('button[type=submit]').disabled`);
    assert.equal(fixture.requests.filter(call => call.operation === 'recovery.plan_execute').length, 0);
    await type(`(${confirm}).querySelector('input')`, planId.slice(0, 12));
    await press(`(${confirm}).querySelector('button[type=submit]')`);
    await see(shows('Running verification…'));
    const writes = fixture.requests.filter(call => call.operation === 'recovery.plan_execute');
    assert.deepEqual(writes.map(call => call.body), [{
      method: { plan_execute: { id: planId, preview: planPreview, allow_fallback: false } },
      confirm_text: planId.slice(0, 12),
    }]);
  }));

test('Verification: a failed progress read offers another check without executing again', options, () => {
  let readCount = 0;
  return slowly(manage + 'recovery', operation => operation === 'recovery.plan_items' && ++readCount === 3,
    async ({ browser, see, press, choose, type, click, reply, fixture, capture }) => {
      await choose(verificationFolder, binding);
      await click('Review verification plan');
      await click('Prepare plan');
      await click('View planned checks');
      await see(shows('Verify index'));
      await click('Run verification');
      await see(shows('Verification checks the saved index without changing source files and may take time.'));
      await type(verificationConfirm + '?.querySelector("input")', 'a9a9a9a9a9a9');
      await press(verificationConfirm + '?.querySelector("button[type=submit]")');
      await see(shows('Running verification…'));
      await see(shows('Reading planned checks…'));
      await see(button('Check plan'));
      reply();
      await see(`document.querySelector('main .error[role=alert]')?.innerText === 'AIRK could not check verification progress. Verification may still be running. Choose Check planned items again.'`);
      await see(shows('Showing the last planned checks AIRK read.'));
      await see(`!${shows('The verification plan is available. Check the planned items before taking action.')}`);
      await capture('verification-progress-unavailable');
      const visibleDetails = `[...document.querySelectorAll('main .airk-technical-details')].filter(node => node.checkVisibility())`;
      await see(visibleDetails + '.length === 1');
      await press(visibleDetails + '[0]?.querySelector("summary")');
      await see(visibleDetails + '[0]?.open');
      const details = await browser.evaluate(`JSON.parse((${visibleDetails})[0].querySelector('pre').textContent)`);
      assert.equal(details.preparation[0].envelope.result.plan.id, planId);
      assert.equal(details.plan.result.envelope.result.plan.id, planId);
      assert.equal(details.plannedItems[0].response.envelope.result.page.items[0].project, binding);
      assert.equal(details.execution.result.envelope.result.plan.phase, 'running');
      assert.equal(details.lastItemsRead.operation, 'recovery.plan_items');
      await click('Check planned items again');
      await see(shows('Running verification…') + ' && !' + shows('AIRK could not check verification progress.'));
      assert.equal(fixture.requests.filter(call => call.operation === 'recovery.plan_execute').length, 1);
      assert.ok(readCount >= 4);
    }, { status: 503, envelope: { ok: false, error: { class: 'temporary', code: 'service_unavailable', retryable: true } } });
});

const verificationPanel = `[...document.querySelectorAll('main h3')].find(node => node.checkVisibility() && node.textContent === 'Field Notes')?.parentElement`;
const blockedVerification = 'A verification for this folder is already active. Check its progress before starting another.';
const countExecutions = fixture => fixture.requests.filter(call => call.operation === 'recovery.plan_execute').length;

function runningVerification(exercise, withAnotherFolder = false) {
  let reads = 0;
  return slowly(manage + 'recovery', operation => operation === 'recovery.plan_items' && ++reads === 3,
    async ui => {
      const { choose, type, press, click, see, fixture } = ui;
      await choose(verificationFolder, binding);
      await click('Review verification plan');
      await click('Prepare plan');
      await click('View planned checks');
      await see(shows('Verify index'));
      await click('Run verification');
      await type(verificationConfirm + '?.querySelector("input")', 'a9a9a9a9a9a9');
      await press(verificationConfirm + '?.querySelector("button[type=submit]")');
      await see(shows('Running verification…'));
      await see(shows('Reading planned checks…'));
      await exercise(ui, () => reads);
      assert.equal(countExecutions(fixture), 1);
    }, undefined, withAnotherFolder);
}

test('Verification: canceling a second review keeps the running check', options, () =>
  runningVerification(async ({ see, click, reply }) => {
    await click('Review verification plan');
    await see(shows(blockedVerification) + ' && !' + button('Prepare plan'));
    await click('Cancel');
    await see(verificationPanel + ' && ' + shows('Reading planned checks…'));
    reply();
    await see(shows('Running verification…') + ' && ' + verificationPanel);
  }));

test('Verification: changing Service tabs and rail pages keeps the running check', options, () =>
  runningVerification(async ({ see, click, press, reply, finishVerificationOnReply }, readCount) => {
    await click('Storage');
    await see(button('Storage') + '?.getAttribute("aria-pressed") === "true"');
    finishVerificationOnReply(4);
    reply();
    await press(menu('Projects'));
    await see(heading('Projects'));
    assert.equal(readCount(), 3, 'hidden verification must not poll again');
    await press(menu('Service and recovery'));
    await see(heading('Service and recovery'));
    await click('Verification');
    await see(verificationPanel + ' && ' + shows('Verification finished. Check the result for each index.'));
    assert.equal(readCount(), 4, 'returning rereads the same plan');
  }));

test('Verification: another folder stays usable while the first check runs', options, () =>
  runningVerification(async ({ see, click, choose, reply }) => {
    await choose(verificationFolder, otherVerificationFolder);
    await see(verificationPanel + ' && ' + shows('Reading planned checks…'));
    await click('Review verification plan');
    await see(button('Prepare plan') + ' && !' + shows(blockedVerification));
    await click('Cancel');
    await choose(verificationFolder, binding);
    await see(verificationPanel + ' && ' + shows('Reading planned checks…'));
    await click('Review verification plan');
    await see(shows(blockedVerification) + ' && !' + button('Prepare plan'));
    await click('Cancel');
    reply();
    await see(verificationPanel + ' && ' + shows('Running verification…'));
  }, true));

test('Verification: an unconfirmed start can only be reviewed again on the same ready plan', options, () => {
  let submitted = 0;
  return slowly(manage + 'recovery', read('recovery.plan_execute'), async ({ see, press, choose, type, click, reply, fixture, capture }) => {
    await choose(verificationFolder, binding);
    await click('Review verification plan');
    await click('Prepare plan');
    await click('View planned checks');
    await see(shows('Verify index'));

    async function run() {
      await click('Run verification');
      await type(verificationConfirm + '?.querySelector("input")', 'a9a9a9a9a9a9');
      await press(verificationConfirm + '?.querySelector("button[type=submit]")');
    }

    await run();
    await see(shows('Starting verification…'));
    reply();
    await see(shows('Verification had not started when AIRK last checked.') + ' && ' + button('Run verification'));
    await capture('verification-not-started');
    await click('Review verification plan');
    await see(shows('Review the existing verification plan below.') + ' && !' + button('Prepare plan'));
    await click('Cancel');

    await run();
    await see(shows('Running verification…') + ' && !' + button('Run verification'));
    await click('Review verification plan');
    await see(shows(blockedVerification) + ' && !' + button('Prepare plan'));
    const writes = fixture.requests.filter(call => call.operation === 'recovery.plan_execute');
    const samePlan = {
      method: { plan_execute: { id: planId, preview: planPreview, allow_fallback: false } },
      confirm_text: 'a9a9a9a9a9a9',
    };
    assert.deepEqual(writes.map(call => call.body), [samePlan, samePlan]);
  }, (_operation, _body, state) => {
    state.verificationRunning = ++submitted === 2;
    return { status: 503, envelope: { ok: false, error: { class: 'unavailable', code: 'service_request_outcome_unknown', retryable: false } } };
  });
});

test('Local scoring: a slow catalog read leaves the scoring check usable', options, () =>
  slowly(manage + 'scoring', read('models.catalog'), async ({ see, click, reply, fixture, capture }) => {
    await see(shows('Turn on scoring to select relevant excerpts'));
    await see(shows('airk scoring on --screen-context'));
    await click('Check local models');
    await see(shows('Checking local models…'));
    await click('Check again');
    await see(shows('Local scoring is ready'));
    reply();
    await see(shows('Bundled model: Fixture embedding model.'));
    await capture('local-model-catalog');
    assert.equal(fixture.requests.filter(call => call.operation === 'models.catalog').length, 1);
  }));

test('Record settings: a slow read reports progress and leaves the rail usable', options, () =>
  slowly(manage + 'records', read('agents.settings'), async ({ browser, fixture, see, press, reply, capture }) => {
    await see(shows('Reading saved settings…'));
    await see(shows('In VS Code, open AIRK Management, then Record settings'));
    await press(menu('Projects'));
    await see(heading('Projects'));
    await browser.call('Page.navigate', { url: fixture.origin + manage + 'records' });
    await see(shows('Reading saved settings…'));
    reply();
    const recordValues = `[...document.querySelectorAll('main section[aria-label="Record settings"] select')].map(node => node.selectedOptions[0]?.textContent)`;
    await see(`(${recordValues}).includes('Outline only') && (${recordValues}).includes('90 days')`);
    await see(shows('In VS Code, open AIRK Management, then Record settings'));
    await capture('record-settings-advice');
  }));
