// SPDX-License-Identifier: Apache-2.0
// Decision 155 in the VS Code Workbench. Management changes another project while the window is open, which gives the
// whole catalog a new revision. The window reads its own folders again: when they are the same, the work goes on by
// itself, and when they are not, the page says what changed.
import assert from 'node:assert/strict';
import test from 'node:test';
import { captureScene } from '../../../../scripts/ui-review/capture-fixture.mjs';
import { browserSkip } from '../../../ui/test/browserHarness.mjs';
import { indexes, query, workspace } from '../../../ui/test/fixtures/workbenchSearch.mjs';
import { livingWindow, ownerChannel, withEditor, withEditorTurns } from './editorFixture.mjs';
import { addPassages, CONTEXT_COUNT, IN_ROW, MENU_ENTRY, MESSAGE_BOX, NAME_OF, PANE_ALERTS, PANE_BUTTON, PANE_SAYS, REVIEW, ROW, ROWS, SEARCH_BOX, searchFor,
  waitUntil, WORK_ALERTS, WORK_BUTTON, WORK_SAYS } from './editorPerson.mjs';

const options = { skip: browserSkip, timeout: 120_000 };
const importer = indexes[1], message = 'Which row writes the date?';
const FOLDERS_SAID = `document.body.innerText.includes("The window's folders changed") || document.body.innerText.includes('The folders of this window changed')`;
const FIELD = name => `[...document.querySelectorAll('main :is(input, select, textarea)')].find(el => el.checkVisibility() && ${NAME_OF}(el) === ${JSON.stringify(name)})`;
const CHECK = `document.querySelector('main section[aria-label="Check citation"] button[type=submit]')`;
const TITLE = match => `${ROW(match)}.querySelector('.wk-result-title')`;
const quiet = async browser => {
  assert.equal(await browser.evaluate(FOLDERS_SAID), false, 'the page does not say that the folders of this window changed');
  assert.deepEqual(await browser.evaluate(`${WORK_ALERTS}.map(node => node.innerText)`), [], 'no alert');
};
/** The agent helper refuses a message that was prepared under an earlier scope, as AIRK does. */
const strictOwner = world => ownerChannel({ override: (method, body) => {
  const scope = method === 'prepare_turn' ? body.captured_scope : method === 'workbench_admission_claim' ? body.prepared.current_scope : undefined;
  return scope && scope.selection.scope_identity !== world.identity(world.revision) ? { status: 'refused', code: 'workbench_scope_changed', retryable: false } : undefined;
} });

test('after a change to another project, search, open and add go on by themselves', options, async () => {
  const world = livingWindow();
  await withEditor(async ({ browser, user, scope }) => {
    await addPassages(user, query, ['Exporter']);
    world.otherProjectChanges();
    await user.press(TITLE('Importer'));
    await user.see(`!!${IN_ROW('Importer', 'Close')}`);
    await quiet(browser);
    world.otherProjectChanges();
    await user.press(IN_ROW('Importer', '+ Add to context'));
    await user.see(CONTEXT_COUNT(2));
    world.otherProjectChanges();
    await searchFor(user, query + ' again');
    await user.see(`${ROWS}.length === 3 && ${SEARCH_BOX}.value === ${JSON.stringify(query + ' again')}`);
    await quiet(browser);
    assert.equal(await browser.evaluate(CONTEXT_COUNT(2)), true, 'the context stayed');
    assert.equal(scope.searchScopeSummary().catalogRevision, world.revision);
    assert.equal(scope.searchScopeSummary().outOfDate, false);
  }, world.options);
});

test('a search that waits while another project changes goes out once more and shows its results', options, async () => {
  const held = Promise.withResolvers(), reached = Promise.withResolvers(), world = livingWindow();
  try {
    await withEditor(async ({ browser, user, reads }) => {
      await user.see(`!!${SEARCH_BOX}`);
      world.hold = { tool: 'airk_search', until: held.promise, reached: reached.resolve };
      await user.type(SEARCH_BOX, query);
      await user.key('Enter');
      await reached.promise;
      world.otherProjectChanges();
      held.resolve();
      await user.see(`${ROWS}.length === 3`);
      await quiet(browser);
      assert.equal(reads.filter(read => read.tool === 'airk_search').length, 2, 'one repeat');
    }, world.options);
  } finally { held.resolve(); }
});

test('a Send after another project changed sends nothing, shows the new preview and asks again', options, async () => {
  const world = livingWindow(), owner = strictOwner(world);
  await withEditorTurns(owner, async ({ browser, user }) => {
    await user.see(`${PANE_SAYS('Type a message.')} && !${PANE_SAYS('Checking agents…')}`);
    await addPassages(user, query, ['Exporter']);
    await user.type(MESSAGE_BOX, message);
    await user.press(PANE_BUTTON('Preview outgoing turn'));
    await user.see(`!!${REVIEW} && ${PANE_BUTTON('Send')}?.disabled === false`);
    world.otherProjectChanges();
    await user.press(PANE_BUTTON('Send'));
    const asked = 'Nothing was sent. The list of projects in AIRK changed after the preview, and the folders of this window are the same. Check the new preview, then press Send.';
    await user.see(`${PANE_ALERTS}.includes(${JSON.stringify(asked)}) && ${PANE_BUTTON('Send')}?.disabled === false`);
    assert.equal(owner.of('send').length, 0, 'the agent got nothing');
    assert.equal(owner.of('prepare_turn').at(-1).draft.prompt, message);
    assert.equal(owner.of('prepare_turn').at(-1).draft.evidence.length, 1);
    await user.press(PANE_BUTTON('Send'));
    await waitUntil(() => owner.of('send').length === 1, 'the person sent it');
    assert.equal(owner.of('send')[0].packet.read_scope_id, world.identity(world.revision));
  }, world.options);
});

test('a folder that left the project is named once, and the message, the search words and the other evidence stay', options, async () => {
  const world = livingWindow();
  await withEditorTurns(strictOwner(world), async ({ browser, user }) => {
    await user.see(`${PANE_SAYS('Type a message.')} && !${PANE_SAYS('Checking agents…')}`);
    await addPassages(user, query, ['Exporter', 'Importer']);
    await user.type(MESSAGE_BOX, message);
    world.left.add(importer.id);
    world.otherProjectChanges();
    await user.press(TITLE('Exporter'));
    const notice = "The window's folders changed. Removed: Importer. Your message was kept; 1 context item from the old folders was removed. Search again.";
    await user.see(WORK_SAYS(notice));
    await user.see(CONTEXT_COUNT(1));
    await captureScene(browser, 'editor-window-changed');
    assert.equal(await browser.evaluate(`document.body.innerText.split("The window's folders changed").length - 1`), 1, 'one notice');
    assert.equal(await browser.evaluate(`${MESSAGE_BOX}.value`), message);
    assert.equal(await browser.evaluate(`${SEARCH_BOX}.value`), query);
    await user.press(SEARCH_BOX);
    await user.key('Enter');
    await user.see(`${ROWS}.length === 2`);
  }, world.options);
});

/** What was read, without the list of the folders themselves. */
const contents = reads => reads.map(read => read.tool).filter(tool => tool !== 'airk_query_scope');
const ADDED = "The window's folders changed. Added: Importer. Search again.";
/** The window has two folders, and Importer joins the project when a test says so. */
function joining(options) {
  const world = livingWindow(options);
  world.left.add(importer.id);
  return Object.assign(world, { importerJoins() { world.left.delete(importer.id); world.otherProjectChanges(); } });
}

test('a search press that finds an added folder names it and searches nothing, and the next press finds results in it', options, async () => {
  const world = joining();
  await withEditor(async ({ browser, user, reads }) => {
    await searchFor(user, query);
    await user.see(`${ROWS}.length === 2`);
    const before = contents(reads).length;
    world.importerJoins();
    await searchFor(user, query + ' again');
    await user.see(WORK_SAYS(ADDED));
    await captureScene(browser, 'editor-search-folder-added');
    assert.equal(contents(reads).length, before, 'nothing was read in the new folders');
    assert.equal(await browser.evaluate(`${SEARCH_BOX}.value`), query + ' again', 'the words stay');
    assert.equal(await browser.evaluate(`${ROWS}.length === 0 && !${WORK_SAYS('Searching')}`), true, 'nothing is busy');
    await user.press(SEARCH_BOX);
    await user.key('Enter');
    await user.see(`${ROWS}.length === 3 && !!${ROW('Importer')}`);
    assert.ok(contents(reads).length > before);
  }, world.options);
});

test('a search press says that the folders changed when the window did not know the earlier ones', options, async () => {
  let unread = true;
  const world = joining({ control: method => unread && method.catalog_detail?.entity.kind === 'source'
    ? { status: 'failure', code: 'service_unavailable' } : undefined });
  await withEditor(async ({ browser, user, reads }) => {
    await user.see(`!!${SEARCH_BOX}`);
    await searchFor(user, query);
    await user.see(`${ROWS}.length === 2`);
    const before = contents(reads).length;
    unread = false;
    world.importerJoins();
    await searchFor(user, query + ' again');
    await user.see(WORK_SAYS("The window's folders changed. AIRK could not tell which ones. Search again."));
    assert.equal(contents(reads).length, before);
    assert.equal(await browser.evaluate(`${SEARCH_BOX}.value`), query + ' again');
    await user.press(SEARCH_BOX);
    await user.key('Enter');
    await user.see(`${ROWS}.length === 3`);
  }, world.options);
});

test('a search press that waits for the check of another press ends with it', options, async () => {
  const held = Promise.withResolvers();
  let hold = false;
  const world = joining({ control: async method => { if (hold && method.catalog_page?.request.kind === 'projects') await held.promise; } });
  try {
    await withEditor(async ({ browser, user, reads }) => {
      await searchFor(user, query);
      await user.see(`${ROWS}.length === 2`);
      const before = contents(reads).length;
      hold = true;
      world.importerJoins();
      await user.press(TITLE('Exporter'));
      await searchFor(user, query + ' again');
      held.resolve();
      await user.see(WORK_SAYS(ADDED));
      assert.deepEqual(contents(reads).slice(before).filter(tool => tool === 'airk_search'), []);
      assert.equal(await browser.evaluate(`${SEARCH_BOX}.value`), query + ' again');
    }, world.options);
  } finally { held.resolve(); }
});

for (const [name, button, prepare] of [
  ['an evidence read', 'Find passages', user => user.type(FIELD('Search query'), query)],
  ['an impact read', 'Review working tree', async user => {
    await user.press(WORK_BUTTON('Impact and agent facts'));
    await user.choose(FIELD('Folder'), indexes[0].id);
  }],
]) test(name + ' that finds an added folder names it and reads nothing, and its form can be used again', options, async () => {
  const world = joining();
  await withEditor(async ({ browser, user, reads }) => {
    await user.press(MENU_ENTRY('Evidence'));
    await prepare(user);
    const before = contents(reads).length;
    world.importerJoins();
    await user.press(WORK_BUTTON(button));
    await user.see(WORK_SAYS(ADDED));
    assert.deepEqual(contents(reads).slice(before), [], 'nothing was read in the new folders');
    await user.see(`${WORK_BUTTON(button)}?.disabled === false`);
    if (button === 'Find passages') assert.equal(await browser.evaluate(`(${FIELD('Search query')}).value`), query, 'the words stay');
    await user.press(WORK_BUTTON(button));
    await waitUntil(() => contents(reads).length > before, 'the next press reads');
  }, { ...world.options, git: () => [{ root: workspace, changed: ['exporter\\src\\csv.rs'] }] });
});

test('a citation check that finds an added folder names it and reads nothing', options, async () => {
  const world = joining();
  await withEditor(async ({ user, reads }) => {
    await user.press(MENU_ENTRY('Evidence'));
    await user.type(FIELD('Search query'), query);
    await user.press(WORK_BUTTON('Find passages'));
    await user.see(WORK_SAYS('2 matches'));
    await user.press(WORK_BUTTON('Check citation'));
    await user.see(`${CHECK}?.disabled === false`);
    const before = contents(reads).length;
    world.importerJoins();
    await user.press(CHECK);
    await user.see(WORK_SAYS(ADDED));
    assert.deepEqual(contents(reads).slice(before), []);
    await user.press(WORK_BUTTON('Back to Find evidence'));
    await user.see(`${WORK_BUTTON('Find passages')}?.disabled === false`);
  }, world.options);
});
