// SPDX-License-Identifier: Apache-2.0
// The Context page of the VS Code Workbench: its limits, what each control does to the next message, and what
// leaves when the window's folders change. The extension host keeps the list and the page shows it.
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserSkip } from '../../../ui/test/browserHarness.mjs';
import { captureScene } from '../../../../scripts/ui-review/capture-fixture.mjs';
import { exporterText, indexes, namespace, project, query, revision, scopeIdentity } from '../../../ui/test/fixtures/workbenchSearch.mjs';
import { readReply, refused, toolResult, withEditor } from './editorFixture.mjs';
import {
  addPassages, CONTEXT_COUNT, IN_ROW, MAIN_HEADING, MENU_ENTRY, NAME_OF,
  ROW_TEXT, ROWS, SEARCH_BOX, searchFor, waitUntil, WORK_BUTTON, WORK_SAYS,
} from './editorPerson.mjs';

const options = { skip: browserSkip, timeout: 180_000 };
const [exporter, importer] = indexes;
const ENTRIES = '[...document.querySelectorAll("main .wk-context-entry")].filter(el => el.checkVisibility())';
const IN_ENTRY = (index, label) => `[...(${ENTRIES})[${index}].querySelectorAll('button')].find(el => ${NAME_OF}(el) === ${JSON.stringify(label)})`;
const ENTRY_TEXT = index => `(${ENTRIES})[${index}].querySelector('pre').textContent`;
const FILTER = label => `[...document.querySelectorAll('main [aria-label="Context filter"] button')].find(el => el.textContent === ${JSON.stringify(label)})`;
const openContext = async user => {
  await user.press(MENU_ENTRY('Context'));
  await user.see(`${MAIN_HEADING} === 'Context'`);
};
/** Selects the word under the pointer with a double click, and returns what is selected. */
async function selectWord(browser, user, area) {
  const { x, y } = await user.see(`(() => { const box = (${area}).getBoundingClientRect(); return { x: box.left + 60, y: box.top + 14 }; })()`);
  for (const clickCount of [1, 2]) {
    for (const type of ['mousePressed', 'mouseReleased']) await browser.call('Input.dispatchMouseEvent', { type, x, y, button: 'left', clickCount });
  }
  return user.see(`(() => { const { value, selectionStart, selectionEnd } = (${area}); return value.slice(selectionStart, selectionEnd); })()`);
}

test('excerpt editing, trimming, pinning and restore stay local to Context', options, async () => {
   await withEditor(async ({ browser, user, reads }) => {
    await addPassages(user, query, ['Exporter']);
    await openContext(user);
    await user.see(`${MAIN_HEADING} === 'Context' && ${WORK_SAYS('1 in context · 0 removed · 0 pinned')} && ${WORK_SAYS('1 from search')}`);
    await captureScene(browser, 'editor-context');
    assert.equal(await browser.evaluate(WORK_SAYS('Compare sources')), false);
    const area = `(${ENTRIES})[0].querySelector('textarea')`, passages = () => reads.filter(row => row.tool === 'airk_read_file').length, before = passages();
    await user.press(IN_ENTRY(0, 'Edit excerpt'));
    await user.type(area, 'not this');
    await user.press(IN_ENTRY(0, 'Cancel'));
    assert.equal(await user.see(ENTRY_TEXT(0)), exporterText);
    await user.press(IN_ENTRY(0, 'Edit excerpt'));
    await user.type(area, 'The date comes last.');
    await captureScene(browser, 'editor-edit');
    await user.press(IN_ENTRY(0, 'Save excerpt'));
    await user.see(`${WORK_SAYS('Excerpt saved in this draft.')} && ${ENTRY_TEXT(0)} === 'The date comes last.'`);
    await captureScene(browser, 'editor-edited');
    for (const label of ['Restore original excerpt', 'Open file', 'Pin', 'Remove item', 'Trim excerpt', 'Edit excerpt']) {
      assert.equal(await browser.evaluate(`Boolean(${IN_ENTRY(0, label)})`), true, label + ' stays on an edited item');
    }
    await user.press(IN_ENTRY(0, 'Pin'));
    await user.see(WORK_SAYS('Pinned in context.'));
    await captureScene(browser, 'editor-pinned');
    await user.press(IN_ENTRY(0, 'Restore original excerpt'));
    await user.see(`${WORK_SAYS('Original excerpt restored.')} && ${ENTRY_TEXT(0)} === ${JSON.stringify(exporterText)}`);
    await captureScene(browser, 'editor-restored-text');
    await user.press(IN_ENTRY(0, 'Trim excerpt'));
    await user.press(IN_ENTRY(0, 'Keep selection'));
    await user.see(WORK_SAYS('Select text in the original excerpt.'));
    await captureScene(browser, 'editor-trim');
    const first = await selectWord(browser, user, area);
    assert.ok(first && first !== exporterText && exporterText.includes(first), 'a part of the excerpt is selected');
    await user.press(IN_ENTRY(0, 'Keep selection'));
    await user.see(`${WORK_SAYS('Selection kept in this draft.')} && ${ENTRY_TEXT(0)} === ${JSON.stringify(first)}`);
    await captureScene(browser, 'editor-trimmed');
    await user.press(IN_ENTRY(0, 'Unpin'));
    await user.see(`${WORK_SAYS('Unpinned. The passage is still in context.')} && ${WORK_SAYS('1 in context · 0 removed · 0 pinned')}`);
    await captureScene(browser, 'editor-unpinned');
    assert.equal(passages(), before, 'no excerpt control reads anything');
  });
});

test('Remove, Restore and Forget preserve Context filters and active items', options, async () => {
   await withEditor(async ({ browser, user, workbench, scope }) => {
    await addPassages(user, query, ['Exporter', 'Importer']);
    await workbench.addScreenEvidence({ operation: 'covering_tests', read_scope_id: scope.retryScope().scope_identity }, 'map', 'Session map');
    await openContext(user);
    await user.see(WORK_SAYS('2 from search · 1 from a screen'));
    assert.deepEqual(await browser.evaluate(`(${ENTRIES}).map(el => el.querySelector('.wb-locator').innerText.split('From this screen').length - 1)`), [0, 0, 1], 'a screen is named once');
    const title = await user.see(`(${ENTRIES})[0].getAttribute('aria-label')`);
    await user.press(IN_ENTRY(0, 'Pin'));
    await user.press(FILTER('Pinned'));
    await user.see(`(${ENTRIES}).length === 1`);
    await user.press(IN_ENTRY(0, 'Remove item'));
    await user.see(`${WORK_SAYS(title + ' removed.')} && ${WORK_SAYS('2 in context · 1 removed · 0 pinned')}`);
    await captureScene(browser, 'editor-removed');
    assert.equal(await browser.evaluate(`${FILTER('Pinned')}.getAttribute('aria-current')`), 'true', 'the filter stays after Remove');
    await user.press(FILTER('Removed'));
    await user.press(`document.querySelector('main .wk-context-removed button')`);
    await user.see(CONTEXT_COUNT(3));
    await user.press(FILTER('All'));
    await user.press(IN_ENTRY(2, 'Remove item'));
    await user.press(FILTER('Removed'));
    await user.press(`document.querySelector('main .wk-context-removed button')`);
    await user.see(`${WORK_SAYS(title + ' restored to context.')} && (${ENTRIES}).length === 3`);
    await captureScene(browser, 'editor-restored');
    await user.press(IN_ENTRY(2, 'Remove item'));
    await user.press(FILTER('Removed'));
    await user.press(WORK_BUTTON('Forget removed items'));
    await user.see(WORK_SAYS('Forget 1 removed item?'));
    await captureScene(browser, 'editor-forget');
    await user.press(WORK_BUTTON('Cancel'));
    await user.see(WORK_SAYS('2 in context · 1 removed'));
    await user.press(WORK_BUTTON('Forget removed items'));
    await user.press(WORK_BUTTON('Forget removed items'));
    await user.see(`${WORK_SAYS('Removed items forgotten.')} && ${WORK_SAYS('2 in context · 0 removed · 0 pinned')}`);
    await captureScene(browser, 'editor-forgot');
  });
});

test('128 active and 32 removed items: an add and a restore are refused, and one removal makes room', options, async () => {
  await withEditor(async ({ browser, user, workbench, scope }) => {
    const screen = label => workbench.addScreenEvidence({ operation: 'covering_tests', read_scope_id: scope.retryScope().scope_identity }, label, label);
    const name = n => 'Screen ' + String(n).padStart(3, '0');
    for (let n = 1; n <= 33; n++) await screen(name(n));
    await openContext(user);
    // The first 32 go to the removed list, and then 127 others fill the active one.
    for (let left = 32; left >= 1; left--) {
      await user.press(IN_ENTRY(0, 'Remove item'));
      await user.see(WORK_SAYS(`${left} in context · ${33 - left} removed · 0 pinned`));
    }
    for (let n = 101; n <= 227; n++) await screen(name(n));
    await user.see(CONTEXT_COUNT(128));
    await assert.rejects(screen('One too many'), /^Error: Context is full\. Remove one active item before restoring or adding another\. Nothing was removed\.$/);
    await user.press(MENU_ENTRY('Search'));
    await searchFor(user, query);
    await user.press(IN_ROW('Exporter', '+ Add to context'));
    await user.see(`${ROW_TEXT('Exporter')}.includes('Context is full. Remove one active item before restoring or adding another. Nothing was removed.')`);
    assert.equal(await browser.evaluate(CONTEXT_COUNT(128)), true);
    await openContext(user);
    await user.press(FILTER('Removed'));
    await user.see(WORK_SAYS('128 in context · 32 removed · 0 pinned'));
    await captureScene(browser, 'editor-cap');
    assert.equal(await browser.evaluate(`document.querySelectorAll('main .wk-context-removed button:disabled').length`), 32);
    assert.match(await browser.evaluate(`document.querySelector('main .wk-context-removed li').innerText`), /Screen 001/);
    await user.press(WORK_BUTTON('View active items'));
    await captureScene(browser, 'editor-cap-active');
    await user.press(IN_ENTRY(0, 'Remove item'));
    await user.see(`${WORK_SAYS('The oldest removed item was forgotten.')} && ${WORK_SAYS('127 in context · 32 removed · 0 pinned')}`);
    await captureScene(browser, 'editor-slot');
    await user.press(FILTER('Removed'));
    assert.equal(await browser.evaluate(`document.querySelector('main .wk-context-removed').innerText.includes('Screen 001')`), false);
    await user.press(`document.querySelector('main .wk-context-removed button')`);
    await user.see(WORK_SAYS('128 in context · 31 removed · 0 pinned'));
    await user.press(FILTER('Removed'));
    await user.press(WORK_BUTTON('Forget removed items'));
    await user.see(`${WORK_SAYS('Forget 31 removed items?')} && ${WORK_SAYS('Your 128 active items stay attached.')}`);
    await captureScene(browser, 'editor-forget-cap');
    await user.press(WORK_BUTTON('Forget removed items'));
    await user.see(`${WORK_SAYS('31 removed items forgotten.')} && ${WORK_SAYS('128 in context · 0 removed · 0 pinned')}`);
    await captureScene(browser, 'editor-forgot-cap');
  });
});

test('Open file opens the source editor at the cited line of a held item after another search, and a failure stays on its item', options, async () => {
  let changed;
  await withEditor(async ({ browser, user, opened, reads }) => {
    await addPassages(user, query, ['Exporter']);
    // The next search finds only the other folder, so the passage is no longer in the list.
    await user.type(SEARCH_BOX, 'settlement');
    await user.key('Enter');
    await user.see(`${ROWS}.length === 1 && ${ROW_TEXT(0)}.includes('Importer')`);
    await openContext(user);
    await user.press(IN_ENTRY(0, 'Open file'));
    await waitUntil(() => opened.length === 1, 'the file opened');
    assert.match(opened[0].path.replaceAll('\\', '/'), /src\/csv\.rs$/);
    assert.equal(opened[0].line, 88);
    const { args } = reads.filter(row => row.tool === 'airk_read_file').at(-1);
    assert.deepEqual([args.index_ids, args.path], [[exporter.id], 'src/csv.rs'], 'the read names the source of the item');
    changed = () => refused('busy', 'publication worker is busy');
    await user.press(IN_ENTRY(0, 'Open file'));
    await user.see(`(${ENTRIES})[0].innerText.includes('AIRK is busy. Wait a moment, then try again.') && !${IN_ENTRY(0, 'Open file')}.disabled`);
    assert.equal(await browser.evaluate(`(${ENTRIES})[0].innerText.includes('publication worker')`), false, 'the words of the service are in Details');

    // The index has a newer version than the one that the item names.
    changed = () => refused('revision_unavailable', 'the originating publication is not retained');
    await user.press(IN_ENTRY(0, 'Open file'));
    await user.see(`(${ENTRIES})[0].innerText.includes('AIRK no longer has this version of the file. Search again, then use the new result.')`);
    await captureScene(browser, 'editor-open-failed');
    const FAILURE = `(${ENTRIES})[0].querySelector('.airk-failure-details')`;
    assert.equal(await browser.evaluate(`(${ENTRIES})[0].innerText.includes('originating')`), false);
    await user.press(`${FAILURE}.querySelector('summary')`);
    await user.see(`${FAILURE}.open && ${FAILURE}.innerText.includes('revision_unavailable: the originating publication is not retained')`);
    assert.equal(opened.length, 1);
    assert.equal(await browser.evaluate(ENTRY_TEXT(0)), exporterText, 'the excerpt stays');
  }, {
    answer: (tool, args) => {
      if (tool === 'airk_search' && args.query === 'settlement') {
        const reply = readReply(tool, args);
        const body = reply.structuredContent;
        body.members[0].result.structuredContent.hits = [];
        body.ranking = body.ranking.filter(row => row.index_id === importer.id);
        return { ...reply, content: [{ type: 'text', text: JSON.stringify(body) }] };
      }
      return tool === 'airk_read_file' ? changed?.() : undefined;
    },
  });
});

test('a pin during a slow add makes one pinned item from one read, and an add that fails says so on its row', options, async () => {
  const gates = [];
  try {
    await withEditor(async ({ user, panel, workbench, reads }) => {
      await searchFor(user, query);
      await user.press(IN_ROW('Exporter', '+ Add to context'));
      await waitUntil(() => gates.length === 1, 'the add reads its passage');
      const [row] = workbench.snapshot?.().results ?? panel.posted.at(-1).state.results;
      panel.received.fire({ type: 'pin', id: row.id, on: true });
      gates[0].resolve();
      await user.see(CONTEXT_COUNT(1));
      const { items } = panel.posted.at(-1).state.composer;
      assert.deepEqual(items.map(item => [item.pinned, item.removed]), [[true, false]]);
      assert.equal(reads.filter(read => read.tool === 'airk_read_file').length, 1, 'one native read');
      await user.press(IN_ROW('Importer', '+ Add to context'));
      await waitUntil(() => gates.length === 2, 'the second add reads its passage');
      gates[1].resolve(refused('not_found', 'Passage gone.'));
      await user.see(`${ROW_TEXT('Importer')}.includes('Could not add this passage.') && ${ROW_TEXT('Importer')}.includes('AIRK did not find this in the index.')`);
      await user.see(CONTEXT_COUNT(1));
    }, {
      answer: async tool => {
        if (tool !== 'airk_read_file') return undefined;
        const gate = Promise.withResolvers();
        gates.push(gate);
        return await gate.promise;
      },
    });
  } finally { for (const gate of gates) gate.resolve(); }
});

test('an excerpt that is being edited is still there after a visit to another page', options, async () => {
  await withEditor(async ({ user }) => {
    await addPassages(user, query, ['Exporter']);
    await openContext(user);
    await user.press(IN_ENTRY(0, 'Edit excerpt'));
    const area = `(${ENTRIES})[0].querySelector('textarea')`;
    await user.type(area, 'Half a sentence');
    await user.press(MENU_ENTRY('Search'));
    await openContext(user);
    await user.see(`${area}.value === 'Half a sentence'`);
  });
});

test('the source card of a review shows its item in Context, also after it was removed', options, async () => {
  await withEditor(async ({ browser, user }) => {
    await addPassages(user, query, ['Exporter', 'Importer']);
    const openForm = async () => {
      await user.press(MENU_ENTRY('Records'));
      if (await browser.evaluate(`!!document.querySelector('main [data-run-field="source"]')?.checkVisibility()`)) return;
      await user.open(`[...document.querySelectorAll('main details')].find(node => node.querySelector('summary')?.textContent === 'New review')`);
      await user.press(WORK_BUTTON('Check a recorded run’s result'));
    };
    await openForm();
    const picker = `document.querySelector('main [data-run-field="source"]')`;
    await user.choose(picker, await user.see(`[...(${picker}).options].find(row => row.textContent.includes('Importer'))?.value`));
    await user.press(WORK_BUTTON('Show in context'));
    await user.see(`${MAIN_HEADING} === 'Context' && (${ENTRIES}).length === 2 && document.activeElement === (${ENTRIES})[1].querySelector('h2')`);
    await user.press(IN_ENTRY(1, 'Remove item'));
    await user.see(`(${ENTRIES}).length === 1`);
    await openForm();
    await user.see(WORK_SAYS('csv.rs was removed from context.'));
    await user.press(WORK_BUTTON('Restore to context'));
    await user.see(`${MAIN_HEADING} === 'Context' && (${ENTRIES}).length === 2 && ${WORK_SAYS('csv.rs restored to context.')} && document.activeElement === (${ENTRIES})[1].querySelector('h2')`);
  });
});

/** Chooses folders as Management does. */
const regrant = async (scope, session, selection, identity) => {
  session.scopeSelect = async asked => ({ status: 'scope', scope_identity: identity.repeat(32), catalog_revision: asked.expected_catalog_revision, expires_at_ms: Date.now() + 3_600_000 });
  await scope.applyManagementSelection(selection, { namespace, revision });
};

test('a folder change removes out-of-scope Context with one notice', options, async () => {
   await withEditor(async ({ browser, user, scope, session }) => {
    await addPassages(user, query, ['Exporter', 'Importer']);
    await regrant(scope, session, { project_ids: [project], index_ids: [importer.id] }, '84');
    await user.see(WORK_SAYS("The window's folders changed. 1 context item from the old folders was removed."));
    await captureScene(browser, 'editor-scope-changed');
    assert.equal(await browser.evaluate(`document.body.innerText.split("The window's folders changed").length - 1`), 1);
    await openContext(user);
    await user.see(`(${ENTRIES}).length === 1 && (${ENTRIES})[0].innerText.includes('Importer')`);
    await user.press(FILTER('Removed'));
    await user.see(WORK_SAYS('No removed items.'));
  });
});

test('an add whose folder leaves the window while it is read never enters Context, and the person is told why', options, async () => {
  const gates = [];
  try {
    await withEditor(async ({ browser, user, panel, scope, session }) => {
      await searchFor(user, query);
      await user.press(IN_ROW('Exporter', '+ Add to context'));
      await waitUntil(() => gates.length === 1, 'the add reads its passage');
      await regrant(scope, session, { project_ids: [project], index_ids: [importer.id] }, '85');
      await user.see(`${WORK_SAYS('Not added to context:')} && ${WORK_SAYS('The folders of this window changed.')}`);
      await captureScene(browser, 'editor-add-left-window');
      gates[0].resolve();
      await user.press(MENU_ENTRY('Context'));
      await user.see(WORK_SAYS('0 in context · 0 removed · 0 pinned'));
      assert.deepEqual(panel.posted.at(-1).state.composer.items, []);
      assert.equal(await browser.evaluate(`(${ENTRIES}).length`), 0);
    }, {
      answer: async tool => {
        if (tool !== 'airk_read_file') return undefined;
        const gate = Promise.withResolvers();
        gates.push(gate);
        return await gate.promise;
      },
    });
  } finally { for (const gate of gates) gate.resolve(); }
});
