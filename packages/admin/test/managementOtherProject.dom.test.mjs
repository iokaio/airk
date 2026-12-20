// SPDX-License-Identifier: Apache-2.0
// Management pages whose catalog somebody else changes (decision 155). A review names the revision of the whole
// catalog, so a change to anything refuses it. It stops the person only when their own item is different.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { captureScene } from '../../../scripts/ui-review/capture-fixture.mjs';
import { browserSkip, browserHarness } from '../../ui/test/browserHarness.mjs';
import { adminBundle } from './adminBundle.mjs';
import { catalogControls } from './catalogSetup.mjs';
import { indexLibrary, projectsPage, projectShellFixture } from './projectShellFixture.mjs';

const files = await adminBundle();
const options = { skip: browserSkip, timeout: 60_000 };
const namespace = '13'.repeat(16), indexId = 'idx_' + '47'.repeat(16), sourceId = 'src_' + '18'.repeat(16);
const research = 'prj_' + '2a'.repeat(16), payments = 'prj_' + '2b'.repeat(16);
const source = 'C:\\Projects\\Field Notes', token = '02'.repeat(16), digest = 'd4'.repeat(32);
const shows = text => `document.querySelector('main')?.innerText.includes(${JSON.stringify(text)})`;
const button = name => `[...document.querySelectorAll('main button')].find(node => node.checkVisibility() && (node.getAttribute('aria-label') ?? node.textContent.trim()) === ${JSON.stringify(name)})`;
const confirm = `[...document.querySelectorAll('form.confirm input')].find(node => node.checkVisibility())`;
const alerts = `[...document.querySelectorAll('main [role=alert], main .error')].filter(node => node.checkVisibility()).map(node => node.innerText).join('\\n')`;
/** What a running service answers to an outdated review (crates/airk-cli/tests/catalog_management/stale_reviews.rs). */
const { answers } = JSON.parse(readFileSync(
  new URL('../../../fixtures/split/i3/stale_review_answers.json', import.meta.url), 'utf8'));
const outdated = (operation, review) => {
  const { status, error } = answers.find(row => row.operation === operation && row.review === review) ?? answers.find(row => row.operation === operation);
  return { status, envelope: { ok: false, error } };
};
const failed = (status, code) => ({ status, envelope: { ok: false, error: { class: 'refused', code, retryable: false } } });

/** A catalog that changes under an open page, and refuses a review of an older revision as the service does. */
async function withLibrary(page, exercise) {
  const project = (id, name) => ({ id, name, definition_revision: 1, scope_revision: 2, defaults_revision: 1, default_indexes: [],
    group: { rules: 1, repositories: 0, exclusions: 0 } });
  const state = { revision: 13, projects: [project(research, 'Research'), project(payments, 'Payments')], deaf: false, delay: 0,
    index: { id: indexId, name: 'Field Notes', tombstone: false, definition_revision: 1, source_revision: 2, policy: null,
      backing: { root: source, data_root: 'C:\\AIRK\\Indexes', collection: 'field-notes', binding: 'c7'.repeat(32) } } };
  const items = kind => ({
    projects: state.projects.map(value => ({ kind: 'project', value })),
    indexes: [{ kind: 'index', value: state.index }],
    memberships: state.projects.map(({ id }) => ({ kind: 'membership', value: { project_id: id, index_id: indexId, revision: 2,
      rules: [{ at: { index_id: indexId, source_root_id: sourceId, path: '' }, mode: 'subtree' }] } })),
    sources: [{ kind: 'source', value: { id: sourceId, index_id: indexId, canonical_path: source, enabled: true, owner: true, aliases: [] } },
      ...state.more ?? []],
  })[kind] ?? [];
  const sent = operation => fixture.requests.filter(call => call.operation === operation).map(call => call.body);
  const answer = ({ operation, body }) => {
    const review = body.catalog_preview?.request ?? body.catalog_source_mutation_draft?.selection ?? body.catalog_index_setup_draft?.selection;
    if (review) {
      if (review.expected_catalog_revision !== state.revision) return outdated(operation, (review.operation ?? review.change)?.operation ?? 'index_setup');
      if (operation === 'catalog.preview') return { envelope: { review: token, result: { status: 'catalog_preview', preview_digest: digest, preview: { before: [], after: [] } } } };
      // An exclusion binds the folders of its index for good, also after the exclusion itself is removed.
      if (state.index.policy && ['add_root', 'remove_root'].includes(review.change?.operation)) return failed(409, 'source_folders_fixed_by_exclusion');
      if (operation === 'catalog.source_draft') return { envelope: { review: token, result: { status: 'catalog_source_mutation_draft',
        draft: { request: { operation: state.policy?.operation ?? review.change }, preview_digest: digest,
          preview: { before: [], after: [], ...(state.policy && { source_policy_impact: state.policy.impact }) } } } } };
      return { envelope: { review: token, result: { status: 'catalog_index_setup_draft', draft: { schema: 1, storage_action: 'create_missing_leaf', review_digest: digest,
        request: { name: review.name, setup_watch: review.setup_watch, registration: { root: review.primary_root, data_root: review.data_root, collection: review.collection, binding: 'c7'.repeat(32) },
          sources: [{ canonical_path: review.primary_root, aliases: [], owner: true }] } } } } };
    }
    if (operation === 'catalog.apply') {
      return body.method.catalog_apply.request.expected_catalog_revision === state.revision
        ? { envelope: { request: { nonce: token, state: 'completed' }, result: { status: 'catalog_applied', receipt: { operation_id: token } } } }
        : outdated(operation, body.method.catalog_apply.request.operation.operation);
    }
    if (state.deaf && operation === 'catalog.detail') return failed(503, 'service_unavailable');
    if (operation === 'catalog.page') return { envelope: { result: { status: 'catalog_page',
      page: { namespace, revision: state.revision, items: items(body.catalog_page.request.kind), continuation: null } } } };
    if (operation === 'catalog.detail') {
      const { kind, id } = body.catalog_detail.entity;
      const value = kind === 'project' ? state.projects.find(row => row.id === id) : kind === 'index' ? state.index : undefined;
      return { envelope: { result: { detail: { namespace, revision: state.revision, item: value ? { kind, value } : null } } } };
    }
    if (operation === 'catalog.policy_status' && state.policyStatus) return { envelope: { result: state.policyStatus } };
    if (operation === 'files.browse') return { envelope: { result: { status: 'folders', listing: { schema: 1, breadcrumb: [], truncated: false, marks_complete: true,
      entries: [{ name: 'Indexes', path: 'C:\\AIRK\\Indexes', kind: 'folder', start: 'airk_location', airk_location: 'data' }] } } } };
  };
  const fixture = await projectShellFixture(files, { exchange: async call => {
    // A person's computer does not answer at once.
    if (state.delay && /catalog\.(detail|preview|page)/.test(call.operation)) await new Promise(done => { setTimeout(done, state.delay); });
    return structuredClone(answer(call));
  } });
  let browser;
  try {
    browser = await browserHarness();
    const ui = catalogControls(browser, button);
    await browser.call('Page.navigate', { url: fixture.origin + page });
    await ui.see(`document.querySelector('main h1')?.textContent === ${JSON.stringify(page === projectsPage ? 'Projects' : 'Indexes and sources')}`);
    const own = id => state.projects.find(row => row.id === id);
    await exercise({ ...ui, browser, state, sent, own, said: () => browser.evaluate(alerts) });
  } finally {
    try { await browser?.close(); } finally { await fixture.close(); }
  }
}
const openSettings = async ({ see, click, choose }) => {
  const pick = `document.querySelector('main select[aria-label="Project"]')`;
  await see(`${pick}?.options.length === 2`);
  await choose(pick, research);
  await click('Project settings');
  await see(shows('Project settings · Research'));
};

test('a deletion review goes on by itself after a change to another project', options, () =>
  withLibrary(projectsPage, async ui => {
    const { state, sent, own, see, click, type, said } = ui;
    await openSettings(ui);
    Object.assign(own(payments), { defaults_revision: 2, name: 'Payouts' });
    Object.assign(state, { revision: 14, delay: 250 });
    await click('Review deletion');
    await see(confirm);
    assert.equal(await said(), '');
    assert.deepEqual(sent('catalog.preview').map(row => row.catalog_preview.request.expected_catalog_revision), [13, 14]);
    await type(confirm, 'Research');
    await click('Delete project');
    await see(shows('Research was deleted.'));
    assert.equal(sent('catalog.apply').length, 1);
  }));

test('a deletion review stops when this project changed, says what changed, and is right the second time', options, () =>
  withLibrary(projectsPage, async ui => {
    const { state, sent, own, see, click, browser } = ui;
    await openSettings(ui);
    Object.assign(own(research), { defaults_revision: 2, default_indexes: [indexId] });
    state.revision = 14;
    await click('Review deletion');
    await see(shows('Research was changed while this page was open: its default indexes. Nothing was prepared. This page now reads the current values. Check them, then review again.'));
    await captureScene(browser, 'browser-review-project-changed');
    assert.equal(await browser.evaluate(`!!(${confirm})`), false);
    assert.equal(sent('catalog.preview').length, 1);
    await click('Review again');
    await see(confirm);
    const { expected_catalog_revision, operation } = sent('catalog.preview').at(-1).catalog_preview.request;
    assert.deepEqual([expected_catalog_revision, operation.expected_defaults_revision], [14, 2]);
  }));

test('a project that somebody else deleted closes its settings, and no other project takes its place there', options, () =>
  withLibrary(projectsPage, async ui => {
    const { state, sent, see, click, browser } = ui;
    await openSettings(ui);
    state.projects = state.projects.filter(row => row.id !== research);
    state.revision = 14;
    await click('Review deletion');
    await see(shows('Research is no longer in AIRK. Nothing was changed.'));
    assert.equal(await browser.evaluate(shows('Project settings ·')), false);
    assert.equal(sent('catalog.preview').length, 1);
  }));

test('a typed name stays while the project cannot be read again, and Review works once it can', options, () =>
  withLibrary(projectsPage, async ui => {
    const { state, see, click, fill, browser } = ui;
    await openSettings(ui);
    await fill('New name', 'Field research');
    Object.assign(state, { revision: 14, deaf: true });
    await click('Review rename');
    await see(shows('the current values could not be read. Nothing was prepared.'));
    assert.equal(await browser.evaluate(`[...document.querySelectorAll('main input')].find(node => node.checkVisibility()).value`), 'Field research');
    state.deaf = false;
    await click('Review rename');
    await see(button('Rename project'));
  }));

test('a change that comes between the review and its confirmation applies nothing, and the review can be prepared again', options, () =>
  withLibrary(projectsPage, async ui => {
    const { state, sent, see, click, fill } = ui;
    await openSettings(ui);
    await fill('New name', 'Field research');
    await click('Review rename');
    await see(button('Rename project'));
    state.revision = 14;
    await click('Rename project');
    await see(shows('A project or an index was changed while this page was open.'));
    assert.equal(sent('catalog.apply').length, 1);
    await click('Run the review again');
    await see(`${button('Rename project')} && !${shows('A project or an index was changed')}`);
    assert.equal(sent('catalog.apply').length, 1, 'the page does not confirm for the person');
    await click('Rename project');
    await see(shows('The project is now named Field research.'));
  }));

test('a deletion whose name was typed right is not called a wrong name after a change elsewhere', options, () =>
  withLibrary(projectsPage, async ui => {
    const { state, sent, see, click, type, said } = ui;
    await openSettings(ui);
    await click('Review deletion');
    await see(confirm);
    await type(confirm, 'Research');
    Object.assign(state, { revision: 14, delay: 250 });
    await click('Delete project');
    await see(shows('A project or an index was changed while this page was open.'));
    assert.doesNotMatch(await said(), /display name|source change|could not confirm/u);
    await click('Run the review again');
    await see(`${confirm} && !${shows('A project or an index was changed')}`);
    await type(confirm, 'Research');
    await click('Delete project');
    await see(shows('Research was deleted.'));
    assert.equal(sent('catalog.apply').length, 2);
  }));

test('a new project and the removal of an index do not depend on a change elsewhere', options, () =>
  withLibrary(projectsPage, async ui => {
    const { state, see, click, fill, said } = ui;
    await see(shows('Member indexes'));
    state.revision = 14;
    await click('Create project');
    await fill('Project name', 'Month-end close');
    await click('Review new project');
    await see(shows('Create Month-end close'));
    assert.equal(await said(), '');
    await click('Cancel');
    state.revision = 15;
    await click('Remove Field Notes…');
    await see(confirm);
    assert.equal(await said(), '');
  }));

test('an index review goes on after a change elsewhere, and names a change of its own source folders', options, () =>
  withLibrary(indexLibrary, async ui => {
    const { state, sent, see, click, fill, said, press } = ui;
    await see(shows('Field Notes'));
    await click('Field Notes');
    await press(`[...document.querySelectorAll('main [role=tab], main nav button, main button')].find(node => node.checkVisibility() && node.textContent.trim() === 'Sources')`);
    await click('Edit sources');
    await fill('Folder name in this index', 'extra');
    await fill('Folder path', 'C:\\Projects\\Extra');
    state.revision = 14;
    await click('Review source change');
    await see(button('Apply source change'));
    assert.equal(await said(), '');
    assert.deepEqual(sent('catalog.source_draft').map(row => row.catalog_source_mutation_draft.selection.expected_catalog_revision), [13, 14]);
    state.index = { ...state.index, source_revision: 3 };
    state.revision = 15;
    await click('Review source change');
    await see(shows('Field Notes was changed while this page was open: its source folders.'));
    state.index = { ...state.index, policy: { epoch: 1, digest } };
    state.revision = 16;
    await click('Review source change');
    await see(shows('Field Notes was changed while this page was open: its excluded paths.'));
  }));

test('adding a folder is reviewed at the current revision, and keeps what was typed', options, () =>
  withLibrary(indexLibrary, async ({ state, sent, see, click, fill, said }) => {
    await see(shows('Field Notes'));
    await click('Add a folder');
    await fill('Folder to index', 'C:\\Projects\\Orders');
    state.revision = 14;
    await click('Review setup');
    await see(shows('Review Orders'));
    assert.equal(await said(), '');
    assert.equal(sent('catalog.index_setup_draft').length, 2);
  }));

test('an index that had an exclusion says why its source folders stay, and what to do instead', options, () =>
  withLibrary(indexLibrary, async ui => {
    const { state, sent, see, click, choose, press, said, browser } = ui;
    state.index = { ...state.index, policy: { epoch: 2, digest } };
    state.more = [{ kind: 'source', value: { id: 'src_' + '19'.repeat(16), index_id: indexId, canonical_path: 'C:\\Projects\\Extra', enabled: true, owner: false, aliases: ['extra'] } }];
    await see(shows('Field Notes'));
    await click('Field Notes');
    await press(`[...document.querySelectorAll('main [role=tab], main nav button, main button')].find(node => node.checkVisibility() && node.textContent.trim() === 'Sources')`);
    await click('Edit sources');
    const select = at => `[...document.querySelectorAll('main select')].filter(node => node.checkVisibility() && [...node.options].some(row => row.value === ${JSON.stringify(at)}))[0]`;
    await choose(select('remove_root'), 'remove_root');
    await choose(select('extra'), 'extra');
    await click('Review source change');
    await see(shows('The source folders of this index can no longer change, because one of its paths was excluded. Nothing was changed.'));
    await captureScene(browser, 'browser-source-folders-fixed');
    assert.match(await said(), /Retire this index under Settings, Advanced, then add the folder again with the source folders you want\. Your files stay in place\./u);
    assert.doesNotMatch(await said(), /does not accept|not valid/u);
    assert.deepEqual(sent('catalog.source_draft').map(row => row.catalog_source_mutation_draft.selection.change), [{ operation: 'remove_root', alias: 'extra' }]);
    assert.equal(sent('catalog.apply').length, 0);
  }));

test('the review of an exclusion says that the source folders then stay, and the review of its removal does not', options, () =>
  withLibrary(indexLibrary, async ui => {
    const { state, sent, see, click, choose, type, press, browser } = ui;
    const rule = 'deny_' + '5d'.repeat(16), target = { source_root_id: sourceId, kind: 'subtree', path: 'private' };
    const impact = { target, canonical_root: source };
    const sentence = 'An index with an excluded path keeps its source folders: you cannot add or remove one, even after you remove the exclusion.';
    state.policy = { impact, operation: { operation: 'change_index_policy', index_id: indexId, change: { operation: 'trim', rule_id: rule, selector: target } } };
    state.policyStatus = { status: 'catalog_policy_status', index_id: indexId, snapshot: { operation_id: '06'.repeat(16), application: { state: 'applied' },
      policy: { roots: [{ id: sourceId, canonical_path: source }], positive_includes: null, denies: [{ rule_id: rule, ...target }] } } };
    await see(shows('Field Notes'));
    await click('Field Notes');
    await press(`[...document.querySelectorAll('main [role=tab], main nav button, main button')].find(node => node.checkVisibility() && node.textContent.trim() === 'Sources')`);
    await click('Edit sources');
    const having = value => `[...document.querySelectorAll('main select')].find(node => node.checkVisibility() && [...node.options].some(row => row.value === ${JSON.stringify(value)}))`;
    await choose(having('trim_path'), 'trim_path');
    await choose(having(sourceId), sourceId);
    await type(`[...document.querySelectorAll('main label.field')].find(node => node.checkVisibility() && node.textContent.trim().startsWith('Path inside this folder')).querySelector('input')`, 'private');
    await click('Review source change');
    await see(shows('Exclude a path from Field Notes'));
    await see(shows('AIRK will exclude the folder and its contents from this index. Original files stay in place. ' + sentence));
    await captureScene(browser, 'browser-exclusion-review');
    await click('Cancel');
    state.policy = { impact, operation: { operation: 'change_index_policy', index_id: indexId, change: { operation: 'unblock', rule_id: rule } } };
    await press(`[...document.querySelectorAll('main button')].find(node => node.checkVisibility() && node.textContent.trim() === 'Remove exclusion…')`);
    await see(`${having(rule)}?.value === ${JSON.stringify(rule)}`);
    await click('Review source change');
    await see(shows('Remove an exclusion from Field Notes'));
    await see(shows('if the rest of the source policy allows it.'));
    assert.equal(await browser.evaluate(shows('keeps its source folders')), false);
    assert.equal(sent('catalog.apply').length, 0);
  }));
