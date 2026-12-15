// SPDX-License-Identifier: Apache-2.0
// The Context page of the VS Code Workbench: its limits, what each control does to the next message, and what
// leaves when the window's folders change. The extension host keeps the list and the page shows it.
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserSkip } from '../../../ui/test/browserHarness.mjs';
import { captureScene } from '../../../../scripts/ui-review/capture-fixture.mjs';
import { exporterText, indexes, namespace, project, query, revision, scopeIdentity } from '../../../ui/test/fixtures/workbenchSearch.mjs';
import { ownerChannel, readReply, refused, toolResult, withEditor, withEditorTurns } from './editorFixture.mjs';
import {
  addPassages, CONTEXT_COUNT, IN_ROW, MAIN_HEADING, MENU_ENTRY, MESSAGE_BOX, NAME_OF, PANE_BUTTON, PANE_SAYS, REVIEW,
  ROW_TEXT, ROWS, SEARCH_BOX, searchFor, waitUntil, WORK_BUTTON, WORK_SAYS,
} from './editorPerson.mjs';

const options = { skip: browserSkip, timeout: 180_000 };
const [exporter, importer] = indexes;
const ENTRIES = '[...document.querySelectorAll("main .wk-context-entry")].filter(el => el.checkVisibility())';
const IN_ENTRY = (index, label) => `[...(${ENTRIES})[${index}].querySelectorAll('button')].find(el => ${NAME_OF}(el) === ${JSON.stringify(label)})`;
const ENTRY_TEXT = index => `(${ENTRIES})[${index}].querySelector('pre').textContent`;
const FILTER = label => `[...document.querySelectorAll('main [aria-label="Context filter"] button')].find(el => el.textContent === ${JSON.stringify(label)})`;
const LIMIT = `document.querySelector('main .wk-context-limit input')`;
const PREVIEW = PANE_BUTTON('Preview outgoing turn');
const readyChat = user => user.see(`(${PANE_SAYS('Type a message.')} || ${PANE_SAYS('Preview')}) && !${PANE_SAYS('Checking agents…')}`);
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

test('each excerpt control changes only the draft, and the preview carries exactly what the page shows', options, async () => {
  const owner = ownerChannel();
  await withEditorTurns(owner, async ({ browser, user, reads }) => {
    await readyChat(user);
    await addPassages(user, query, ['Exporter']);
    await user.press(PANE_BUTTON('View selected evidence'));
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
    await user.type(MESSAGE_BOX, 'Check it.');
    await user.press(PREVIEW);
    await user.see(`!!${REVIEW} && ${WORK_SAYS('The date comes last.')}`);
    await captureScene(browser, 'editor-attachment');
    assert.deepEqual(owner.of('prepare_turn')[0].draft.evidence.map(({ edit, pinned, removed }) => ({ edit, pinned, removed })),
      [{ edit: { replace: 'The date comes last.' }, pinned: true, removed: false }]);
    await user.press(WORK_BUTTON('Edit selection'));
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
    await user.press(PREVIEW);
    await waitUntil(() => owner.of('prepare_turn').length === 2, 'the trimmed excerpt is prepared');
    const [item] = owner.of('prepare_turn')[1].draft.evidence;
    assert.equal(Buffer.from(item.original_text).subarray(item.edit.trim.start, item.edit.trim.end).toString(), first);
    assert.equal(item.pinned, false);
    assert.equal(passages(), before, 'no excerpt control reads anything');
  });
});

test('Remove, Restore and Forget keep the filter, and only active items go to the agent helper', options, async () => {
  const owner = ownerChannel();
  await withEditorTurns(owner, async ({ browser, user, workbench, scope }) => {
    await readyChat(user);
    await addPassages(user, query, ['Exporter', 'Importer']);
    await workbench.addScreenEvidence({ operation: 'session_map', read_scope_id: scope.retryScope().scope_identity }, 'map', 'Session map');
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
    await user.type(MESSAGE_BOX, 'Check it.');
    await user.press(PREVIEW);
    await user.see(WORK_SAYS('You removed it'));
    assert.equal(owner.of('prepare_turn')[0].draft.evidence.length, 2, 'a removed item takes no place in the packet');
    await user.press(`[...document.querySelectorAll('main .review button')].find(el => el.textContent === 'Restore')`);
    await user.see(CONTEXT_COUNT(3));
    await openContext(user);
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
  await withEditorTurns(ownerChannel(), async ({ browser, user, workbench, scope }) => {
    await readyChat(user);
    const screen = label => workbench.addScreenEvidence({ operation: 'session_map', read_scope_id: scope.retryScope().scope_identity }, label, label);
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

test('the evidence limit marks its own field when the number is not allowed, and a valid one goes with the turn', options, async () => {
  const owner = ownerChannel();
  await withEditorTurns(owner, async ({ browser, user }) => {
    await readyChat(user);
    await addPassages(user, query, ['Exporter']);
    await openContext(user);
    assert.equal(await browser.evaluate(`${LIMIT}.value`), '4');
    await user.see(WORK_SAYS('4 to 32 KB'));
    assert.match(await browser.evaluate(`${LIMIT}.closest('label').textContent`), /\(KB\)/);
    assert.equal(await browser.evaluate(`document.querySelector('main').textContent.includes('KiB')`), false, 'the page has one unit');
    assert.equal(await browser.evaluate(`${LIMIT}.getBoundingClientRect().width >= 64`), true, 'the number fits in its field');
    await user.type(MESSAGE_BOX, 'Check it.');
    for (const value of ['3', '33']) {
      await user.type(LIMIT, value);
      await user.key('Tab');
      await user.see(`${LIMIT}.getAttribute('aria-invalid') === 'true' && ${WORK_SAYS('Enter a number from 4 to 32.')}`);
    }
    await user.see(`${PREVIEW}.disabled && ${PANE_SAYS('Correct the evidence attachment limit on the Context page.')}`);
    await captureScene(browser, 'editor-limit-invalid');
    assert.equal(await browser.evaluate(WORK_SAYS('The Workbench request is invalid or exceeds its byte limit.')), false);
    // The field keeps what was typed through a visit to another page.
    await user.press(MENU_ENTRY('Search'));
    await openContext(user);
    assert.equal(await browser.evaluate(`${LIMIT}.value`), '33');
    await user.type(LIMIT, '8.5');
    await user.key('Tab');
    await user.see(`${LIMIT}.getAttribute('aria-invalid') === null && !${PREVIEW}.disabled`);
    await user.press(PREVIEW);
    await user.see(`!!${REVIEW}`);
    assert.deepEqual(owner.of('prepare_turn').map(row => row.draft.attachment_budget_bytes), [8704]);
  });
});

test('pinned evidence over the limit opens Context with the size of each item, and a higher limit makes it fit', options, async () => {
  let over = true;
  const owner = ownerChannel({ override: (method, body, reply) => {
    if (method !== 'prepare_turn' || !over) return undefined;
    const ready = reply(), { binding: _binding, preview_binding: _preview, ...rest } = ready;
    return { ...rest, result: { ...ready.result, outcome: { status: 'blocked', reason: 'oversized_pins', pin_ids: body.draft.evidence.map(row => row.id),
      required_bytes: 4318, attachment_budget_bytes: 4096, omissions: [] } } };
  } });
  await withEditorTurns(owner, async ({ browser, user }) => {
    await readyChat(user);
    await addPassages(user, query, ['Exporter']);
    await user.type(MESSAGE_BOX, 'Check it.');
    await user.press(PREVIEW);
    await user.see(`${MAIN_HEADING} === 'Context' && ${WORK_SAYS('Pinned evidence needs 4,318 bytes. This turn allows 4,096 bytes.')} && ${WORK_SAYS('You can also raise the limit above.')}`);
    await captureScene(browser, 'editor-over-limit');
    const [evidence] = owner.of('prepare_turn')[0].draft.evidence;
    const size = Buffer.byteLength(JSON.stringify({ origin: evidence.origin, lines: evidence.lines, state: 'original', text: evidence.original_text }));
    await user.see(WORK_SAYS(size.toLocaleString('en-US') + ' bytes in the attachment'));
    assert.equal(await browser.evaluate(`!!${PANE_BUTTON('Send')} && !${PANE_BUTTON('Send')}.disabled`), false);
    await user.press(WORK_BUTTON('Back to Context'));
    await user.see(`!${WORK_SAYS('Outgoing evidence')} && ${WORK_SAYS('1 in context')}`);
    await user.press(PREVIEW);
    await user.see(WORK_SAYS('Pinned evidence needs 4,318 bytes.'));
    over = false;
    await user.type(LIMIT, '8');
    await user.see(WORK_SAYS('The evidence changed. Preview the turn again to check its size.'));
    await user.press(PREVIEW);
    await user.see(`!!${REVIEW}`);
    assert.equal(owner.of('prepare_turn').at(-1).draft.attachment_budget_bytes, 8192);
    await openContext(user);
    assert.equal(await browser.evaluate(WORK_SAYS('Outgoing evidence')), false);
  });
});

test('a turn that is too large for one request to AIRK stays here, says which limit it is and goes out after Remove item', options, async () => {
  const owner = ownerChannel();
  const answer = (tool, args) => {
    if (tool !== 'airk_read_file') return undefined;
    const { structuredContent: body } = readReply(tool, args);
    body.members[0].result.structuredContent.hits[0].text = 'x'.repeat(100_000);
    return toolResult(body);
  };
  await withEditorTurns(owner, async ({ browser, user }) => {
    await readyChat(user);
    await addPassages(user, query, ['Exporter', 'Importer']);
    await user.type(MESSAGE_BOX, 'Check both.');
    await user.press(PREVIEW);
    await user.see(`${MAIN_HEADING} === 'Context' && ${WORK_SAYS('VS Code can send 192 KB at once.')} && ${PANE_SAYS('VS Code can send 192 KB at once.')}`);
    await captureScene(browser, 'editor-request-limit');
    const said = await browser.evaluate('document.querySelector("main section[aria-label=\'Outgoing evidence\'] [role=status]").innerText');
    const size = Number(/^This turn needs ([\d.]+) KB to prepare\./.exec(said)?.[1]);
    assert.ok(size > 195 && size < 199, said);
    for (const part of ['The evidence, your message and the instructions all count.', 'This limit cannot be changed.', 'It is not the evidence size limit, which sets how much of the evidence the agent receives.',
      'Remove an item, then preview again.']) assert.ok(said.includes(part), part + ' / ' + said);
    assert.doesNotMatch(await browser.evaluate('document.body.innerText'), /session_request_oversize|owner channel/i);
    assert.equal(owner.of('prepare_turn').length, 0, 'nothing left the window');
    assert.equal(await browser.evaluate(`(${ENTRIES}).length === 2 && (${ENTRIES}).every(row => /9\\d(\\.\\d)? KB in the request/.test(row.innerText))`), true);
    assert.equal(await browser.evaluate(`(${MESSAGE_BOX}).value`), 'Check both.');
    await user.press(IN_ENTRY(1, 'Remove item'));
    await user.see(WORK_SAYS('The evidence changed. Preview the turn again to check its size.'));
    await user.press(PREVIEW);
    await user.see(`!!${REVIEW}`);
    assert.equal(owner.of('prepare_turn')[0].draft.evidence.length, 1);
  }, { answer });
});

test('a window that searches one folder previews a message before any search', options, async () => {
  const owner = ownerChannel();
  // In such a window AIRK names the folders only in the answer that also says whether they are watched.
  const answer = (tool, args) => tool !== 'airk_query_scope' || args.include_watch ? undefined
    : toolResult({ schema: 'airk.query-scope/1', mode: 'frozen_single_index', status: 'configuration_required', projects: [], indexes: [], sources: [],
      observed_selection: { project_ids: [project], index_ids: [exporter.id] }, selection: { owner: 'window', scope_identity: scopeIdentity, catalog_revision: revision } });
  await withEditorTurns(owner, async ({ user }) => {
    await readyChat(user);
    await user.type(MESSAGE_BOX, 'What does this project do?');
    await user.press(PREVIEW);
    await user.see(`!!${REVIEW}`);
    assert.equal(owner.of('prepare_turn').length, 1);
  }, { answer });
});

test('with Attach evidence off, no excerpt goes to AIRK with the message', options, async () => {
  const owner = ownerChannel();
  await withEditorTurns(owner, async ({ browser, user }) => {
    await readyChat(user);
    await openContext(user);
    await user.press(WORK_BUTTON('Find evidence'));
    await user.see(`${MAIN_HEADING} === 'Evidence' && !!${WORK_BUTTON('Find passages')}`);
    await user.press(MENU_ENTRY('Search'));
    await addPassages(user, query, ['Exporter']);
    await openContext(user);
    await user.check(`document.querySelector('main .wk-context-summary input[type=checkbox]')`, false);
    await user.type(MESSAGE_BOX, 'Check it.');
    await user.press(PREVIEW);
    await user.see(`!!${REVIEW}`);
    assert.deepEqual(owner.of('prepare_turn')[0].draft.evidence, []);
    assert.equal(owner.of('prepare_turn')[0].draft.context_enabled, false);
  });
});

test('Open file opens the source editor at the cited line of a held item after another search, and a failure stays on its item', options, async () => {
  let changed;
  await withEditorTurns(ownerChannel(), async ({ browser, user, opened, reads }) => {
    await readyChat(user);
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
      owner: ownerChannel(),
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
  await withEditorTurns(ownerChannel(), async ({ user }) => {
    await readyChat(user);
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

test('earlier messages are offered only after a finished turn, and the kept ones go with the next', options, async () => {
  const owner = ownerChannel();
  await withEditorTurns(owner, async ({ browser, user }) => {
    await readyChat(user);
    assert.equal(await browser.evaluate(`Boolean(${PANE_BUTTON('Curate messages')})`), false);
    await user.type(MESSAGE_BOX, 'Which pages use it?');
    await user.press(PREVIEW);
    await user.see(`${PANE_BUTTON('Send')}?.disabled === false`);
    await user.press(PANE_BUTTON('Send'));
    await waitUntil(() => owner.of('send').length === 1, 'the message was sent');
    owner.pushEvent({ kind: 'output', text: 'Two of them.' });
    Object.assign(owner.state, { phase: 'terminal', terminal: 'completed', stop: 'finished' });
    await user.press(PANE_BUTTON('Curate messages'));
    const row = text => `[...document.querySelectorAll('#project-chat .earlier label')].find(el => el.textContent.includes(${JSON.stringify(text)}))?.querySelector('input')`;
    await user.see(row('previous answer'));
    await user.check(row('Keep my previous question'));
    await user.see(`document.querySelector('#project-chat .earlier').innerText.includes('Which pages use it?')`);
    await captureScene(browser, 'editor-curate');
    await user.press(PANE_BUTTON('Done'));
    await user.see(`!document.querySelector('#project-chat .earlier')`);
    await user.type(MESSAGE_BOX, 'And now?');
    await user.press(PREVIEW);
    await waitUntil(() => owner.of('prepare_turn').length === 2, 'the next turn is prepared');
    assert.deepEqual(owner.of('prepare_turn')[1].draft.history.filter(item => item.choice === 'keep').map(item => [item.entry.role, item.entry.text]),
      [['user', 'Which pages use it?']]);
  });
});

test('the source card of a review shows its item in Context, also after it was removed', options, async () => {
  await withEditorTurns(ownerChannel(), async ({ browser, user }) => {
    await readyChat(user);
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

test('a change of the window’s folders keeps the message, takes the old items with one notice, and ends the old preview', options, async () => {
  const owner = ownerChannel();
  await withEditorTurns(owner, async ({ browser, user, scope, session }) => {
    await readyChat(user);
    await addPassages(user, query, ['Exporter', 'Importer']);
    await user.type(MESSAGE_BOX, 'Which row writes the date?');
    await user.press(PREVIEW);
    await user.see(`!!${REVIEW} && ${PANE_BUTTON('Send')}?.disabled === false`);
    await regrant(scope, session, { project_ids: [project], index_ids: [importer.id] }, '84');
    await user.see(WORK_SAYS("The window's folders changed. Your message was kept; 1 context item from the old folders was removed."));
    await captureScene(browser, 'editor-scope-changed');
    assert.equal(await browser.evaluate(`${MESSAGE_BOX}.value`), 'Which row writes the date?');
    assert.equal(await browser.evaluate(`!${REVIEW} && ${PANE_BUTTON('Send')}?.disabled !== false`), true, 'the old preview cannot be sent');
    assert.equal(owner.of('send').length, 0);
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
      owner: ownerChannel(),
      answer: async tool => {
        if (tool !== 'airk_read_file') return undefined;
        const gate = Promise.withResolvers();
        gates.push(gate);
        return await gate.promise;
      },
    });
  } finally { for (const gate of gates) gate.resolve(); }
});
