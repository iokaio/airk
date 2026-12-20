// SPDX-License-Identifier: Apache-2.0
// Browser Context limits, excerpt controls and evidence removed after project scope changes.
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserSkip } from '../../ui/test/browserHarness.mjs';
import { captureScene } from '../../../scripts/ui-review/capture-fixture.mjs';
import { describe, exporterText, indexes, respond } from '../../ui/test/fixtures/workbenchSearch.mjs';
import { MENU_ENTRY, NAME_OF, SEARCH_BOX, passages, withWorkbench } from './workbenchFixture.mjs';
import { indexedFile } from './workbenchFileFixture.mjs';
import { addPassages, MAIN_BUTTON, searchPage, turnService, withTurns } from './workbenchTurnFixture.mjs';

const options = { skip: browserSkip, timeout: 180_000 };
const MAIN_HAS = text => `document.querySelector('main').innerText.includes(${JSON.stringify(text)})`;
const MAIN_LACKS = text => `!document.querySelector('main').innerText.includes(${JSON.stringify(text)})`;
const COUNT = count => `/\\b${count}$/.test(${MENU_ENTRY('Context')}?.innerText.trim() ?? '')`;
const EMPTY = `!/\\d$/.test(${MENU_ENTRY('Context')}?.innerText.trim() ?? '')`;
const ROWS = '[...document.querySelectorAll("main ul[aria-label=\'Search results\'] > li")].filter(el => el.checkVisibility())';
const ADD = index => `(${ROWS})[${index}]?.querySelector('.wk-result-add')`;
const ENTRIES = '[...document.querySelectorAll("main .wk-context-entry")].filter(el => el.checkVisibility())';
const IN_ENTRY = (index, label) => `[...(${ENTRIES})[${index}].querySelectorAll('button')].find(el => ${NAME_OF}(el) === ${JSON.stringify(label)})`;
const FILTER = label => `[...document.querySelectorAll('main [aria-label="Context filter"] button')].find(el => el.textContent === ${JSON.stringify(label)})`;
const ENTRY_TEXT = index => `(${ENTRIES})[${index}].querySelector('pre').textContent`;
const exporter = indexes[0];

async function search(user, words) {
  await user.type(SEARCH_BOX, words);
  await user.key('Enter');
  await user.see(`(${ROWS}).length >= 2`);
}
/** Selects the word under the pointer with a double click, and returns what is selected. */
async function selectWord(browser, user, area) {
  const { x, y } = await user.see(`(() => { const box = (${area}).getBoundingClientRect(); return { x: box.left + 60, y: box.top + 14 }; })()`);
  for (const clickCount of [1, 2]) {
    for (const type of ['mousePressed', 'mouseReleased']) await browser.call('Input.dispatchMouseEvent', { type, x, y, button: 'left', clickCount });
  }
  return user.see(`(() => { const { value, selectionStart, selectionEnd } = (${area}); return value.slice(selectionStart, selectionEnd); })()`);
}
/** Holds each read of a passage until the test lets its answer go. */
function holdReads() {
  const read = [], wait = new Map();
  return {
    entered(n) {
      if (read[n]) return Promise.resolve(read[n]);
      if (!wait.has(n)) wait.set(n, Promise.withResolvers());
      return wait.get(n).promise;
    },
    async answer(op, body) {
      if (op !== 'search.call' || body.method.tools_call.tool !== 'airk_read_file') return undefined;
      const gate = Promise.withResolvers();
      read.push({ args: body.method.tools_call.arguments, release: gate.resolve });
      wait.get(read.length - 1)?.resolve(read.at(-1));
      await gate.promise;
      return respond(op, body);
    },
    finish() { read.forEach(row => row.release()); },
  };
}
/** The project as it is after its Exporter folder shrank to `path`. Importer stays whole. */
function narrowed(path, op, body, revision = 8) {
  if (op === 'project.describe') return describe(undefined, { name: 'Narrowed project', catalog_revision: revision });
  if (op !== 'catalog.page') return undefined;
  const current = respond(op, body);
  current.page.revision = revision;
  if (body.catalog_page.request.kind === 'memberships') {
    current.page.items.find(row => row.value.index_id === exporter.id).value.rules = [{
      at: { index_id: exporter.id, source_root_id: exporter.rootId, path }, mode: 'subtree' }];
  }
  return current;
}
async function refreshNarrowed(user) {
  await user.press(MENU_ENTRY('Management'));
  await user.press(MAIN_BUTTON('Refresh project'));
  await user.see('document.querySelector("aside").innerText.includes("Narrowed project")');
}
const scopeMenu = `[...document.querySelectorAll('main select')].find(el => ${NAME_OF}(el) === 'Scope')`;

test('an add that ends after its part of the folder left the project is refused with the reason', options, async () => {
  const hold = holdReads();
  let small = false;
  await withWorkbench(searchPage, async ({ browser, user }) => {
    try {
      await user.choose(scopeMenu, exporter.id);
      await user.type(SEARCH_BOX, 'payout date');
      await user.key('Enter');
      await user.press(ADD(0));
      const pending = await hold.entered(0);
      assert.equal(pending.args.path, 'src/csv.rs');
      small = true;
      await refreshNarrowed(user);
      pending.release();
      await user.see(MAIN_HAS('Not added to context: src/csv.rs, lines 88–89. Its file is no longer in this project.'));
      await captureScene(browser, 'browser-add-left-project');
      assert.equal(await browser.evaluate(EMPTY), true);
    } finally { hold.finish(); }
  }, (op, body) => (small ? narrowed('docs', op, body) : undefined) ?? hold.answer(op, body));
});

test('an add that ends after the project shrank to the part with its file is kept', options, async () => {
  const hold = holdReads();
  let small = false;
  await withWorkbench(searchPage, async ({ user }) => {
    try {
      await user.choose(scopeMenu, exporter.id);
      await user.type(SEARCH_BOX, 'payout date');
      await user.key('Enter');
      await user.press(ADD(0));
      const pending = await hold.entered(0);
      small = true;
      await refreshNarrowed(user);
      pending.release();
      await user.see(COUNT(1));
    } finally { hold.finish(); }
  }, (op, body) => (small ? narrowed('src', op, body) : undefined) ?? hold.answer(op, body));
});

test('an item whose part of the folder left the project leaves Context, and the page says why', options, async () => {
  const service = turnService();
  let small = false;
  const answer = service.answer;
  service.answer = (op, body) => (small ? narrowed('docs', op, body) : undefined) ?? answer(op, body);
  await withTurns(service, async ({ browser, user }) => {
    await addPassages(user, ['Exporter', 'Importer']);
    small = true;
    await refreshNarrowed(user);
    await user.see(MAIN_HAS('The folders of this project changed. Changed: Exporter. 1 context item was removed because the project no longer includes its file. Search again.'));
    await captureScene(browser, 'browser-scope-changed');
    await user.press(MENU_ENTRY('Context'));
    await user.see(`(${ENTRIES}).length === 1 && (${ENTRIES})[0].innerText.includes('Importer')`);
    await user.press(FILTER('Removed'));
    await user.see(MAIN_HAS('No removed items.'));
  });
});

/** Where a page can draw the excerpt of an item: its Context entry and an open review. */
const DRAWN = text => `[...document.querySelectorAll('main .wk-context-entry, main .wk-review-work')].some(el => el.textContent.includes(${JSON.stringify(text)}))`;
const HIDDEN = 'Excerpt hidden until AIRK confirms the folders of this project.';
/** Lets a test hold or fail the next reads of the project. The page reads it again as it does after it was restored. */
function projectReads(service) {
  const answer = service.answer, state = { hold: undefined, fail: false, failFolders: false, refusedFolders: 0, reads: 0 };
  service.answer = async (op, body) => {
    if (op === 'project.describe') { state.reads++; await state.hold?.promise; }
    return answer(op, body);
  };
  const exchange = service.exchange;
  const unavailable = { status: 503, envelope: { ok: false, error: { code: 'admin_service_unavailable', class: 'unavailable', retryable: true } } };
  service.exchange = async request => {
    if (request.operation === 'project.describe' && state.fail) {
      await state.hold?.promise;
      return unavailable;
    }
    if (state.failFolders && request.operation === 'catalog.page' && request.body?.catalog_page?.request?.kind === 'memberships') {
      state.refusedFolders++;
      return unavailable;
    }
    return exchange?.(request);
  };
  state.again = browser => browser.evaluate('window.dispatchEvent(new PageTransitionEvent("pageshow", { persisted: true }))');
  return state;
}

test('excerpts are hidden while the project is read again, and everything is as it was when its folders are the same', options, async () => {
  const service = turnService(), reads = projectReads(service), edited = 'The date comes last in this row.';
  await withTurns(service, async ({ browser, user }) => {
    await addPassages(user, ['Exporter', 'Importer']);
    await user.press(MENU_ENTRY('Context'));
    await user.press(IN_ENTRY(0, 'Edit excerpt'));
    await user.type(`(${ENTRIES})[0].querySelector('textarea')`, edited);
    await user.press(IN_ENTRY(0, 'Save excerpt'));
    await user.press(IN_ENTRY(1, 'Pin'));
    const other = await browser.evaluate(ENTRY_TEXT(1));

    // An unsaved edit stays hidden during revalidation and returns with the excerpt.
    await user.press(IN_ENTRY(1, 'Edit excerpt'));
    await user.type(`(${ENTRIES})[1].querySelector('textarea')`, 'Not saved yet.');
    reads.hold = Promise.withResolvers();
    await reads.again(browser);
    await user.see(`${MAIN_HAS('Checking the folders of this project…')} && (${ENTRIES}).every(el => el.innerText.includes(${JSON.stringify(HIDDEN)}))`);
    assert.equal(await browser.evaluate(`[${JSON.stringify(edited)}, ${JSON.stringify(other)}, 'Not saved yet.'].some(text => [...document.querySelectorAll('main .wk-context-entry')].some(el => el.textContent.includes(text) || [...el.querySelectorAll('textarea')].some(field => field.value === text)))`), false);
    await captureScene(browser, 'browser-excerpts-checking');
    assert.deepEqual(await browser.evaluate(`(${ENTRIES}).map(el => [...el.querySelectorAll('button')].map(button => button.textContent))`),
      [['Pin', 'Remove item'], ['Unpin', 'Remove item']]);
    assert.equal(await browser.evaluate(`(${ENTRIES})[0].innerText.includes('src/csv.rs')`), true, 'the name and the place stay');
    reads.hold.resolve();
    await user.see(`(${ENTRIES})[1].querySelector('textarea')?.value === 'Not saved yet.' && ${ENTRY_TEXT(0)} === ${JSON.stringify(edited)}`);
    await user.press(IN_ENTRY(1, 'Cancel'));
    assert.equal(await user.see(ENTRY_TEXT(1)), other);
    assert.equal(await browser.evaluate(`(${ENTRIES})[1].innerText.includes('Pinned')`), true);
  });
});

test('after a failed read of the project its excerpts stay hidden, Remove works, and Check again brings the rest back', options, async () => {
  const service = turnService(), reads = projectReads(service);
  await withTurns(service, async ({ browser, user }) => {
    await addPassages(user, ['Exporter', 'Importer']);
    await user.press(MENU_ENTRY('Context'));
    const [, second] = await browser.evaluate(`(${ENTRIES}).map(el => el.querySelector('pre').textContent)`);
    reads.fail = true;
    await reads.again(browser);
    await user.see(`${MAIN_BUTTON('Check again')} && ${MAIN_HAS('Excerpts are hidden until AIRK confirms the folders of this project.')}`);
    await captureScene(browser, 'browser-excerpts-unconfirmed');
    assert.equal(await browser.evaluate(`${DRAWN(exporterText)} || ${DRAWN(second)}`), false);
    await user.press(IN_ENTRY(0, 'Remove item'));
    await user.see(`(${ENTRIES}).length === 1 && ${COUNT(1)}`);

    // Another page keeps the excerpt hidden as well.
    await user.press(MENU_ENTRY('Records'));
    assert.equal(await browser.evaluate(DRAWN(second)), false);
    await user.press(MENU_ENTRY('Context'));
    reads.hold = Promise.withResolvers();
    await user.press(MAIN_BUTTON('Check again'));
    await user.see(`!${MAIN_BUTTON('Check again')} && ${MAIN_HAS('Checking the folders of this project…')}`);
    reads.hold.resolve();
    await user.see(`${MAIN_BUTTON('Check again')} && (${ENTRIES})[0].innerText.includes(${JSON.stringify(HIDDEN)})`);

    reads.fail = false;
    await user.press(MAIN_BUTTON('Check again'));
    await user.see(`${ENTRY_TEXT(0)} === ${JSON.stringify(second)} && !${MAIN_BUTTON('Check again')}`);
  });
});

test('when the project answers and its folders cannot be read, Check again appears and brings the excerpt back', options, async () => {
  const service = turnService(), reads = projectReads(service);
  await withTurns(service, async ({ browser, user }) => {
    await addPassages(user);
    await user.press(MENU_ENTRY('Context'));
    await user.see(`${ENTRY_TEXT(0)} === ${JSON.stringify(exporterText)}`);
    await browser.evaluate(`window.unhandled = []; addEventListener('unhandledrejection', event => window.unhandled.push(String(event.reason?.message ?? event.reason))); true`);
    reads.failFolders = true;
    await reads.again(browser);
    await user.see(`${MAIN_BUTTON('Check again')} && ${MAIN_HAS('The project folders could not be read. Excerpts are hidden until AIRK confirms the folders of this project.')}`);
    assert.equal(reads.refusedFolders, 2, 'the project answered, and both reads of its folders failed');
    assert.equal(await browser.evaluate(MAIN_HAS('Checking the folders of this project…')), false);
    assert.equal(await browser.evaluate(`(${ENTRIES})[0].innerText.includes(${JSON.stringify(HIDDEN)})`), true);
    assert.equal(await browser.evaluate(DRAWN(exporterText)), false);

    reads.failFolders = false;
    await user.press(MAIN_BUTTON('Check again'));
    await user.see(`${ENTRY_TEXT(0)} === ${JSON.stringify(exporterText)} && !${MAIN_BUTTON('Check again')}`);
    assert.deepEqual(await browser.evaluate('window.unhandled'), []);
  });
});

test('the source card of a review hides its excerpt while the project is read again', options, async () => {
  const service = turnService(), reads = projectReads(service);
  await withTurns(service, async ({ browser, user }) => {
    await addPassages(user);
    await user.press(MENU_ENTRY('Records'));
    await user.press(`[...document.querySelectorAll('main summary')].find(el => el.textContent === 'New review')`);
    await user.press(MAIN_BUTTON('Compare two options and record a decision'));
    const source = `document.querySelector('main [data-review-field="source"]')`;
    await user.choose(source, await user.see(`[...${source}.options].map(option => option.value).find(Boolean)`));
    await user.press(MAIN_BUTTON('Inspect source →'));
    await user.see(DRAWN(exporterText));
    reads.fail = true;
    await reads.again(browser);
    await user.see(`${MAIN_BUTTON('Check again')} && document.querySelector('main .wk-review-work').innerText.includes(${JSON.stringify(HIDDEN)})`);
    assert.equal(await browser.evaluate(DRAWN(exporterText)), false);
    await captureScene(browser, 'browser-review-source-unconfirmed');
    reads.fail = false;
    await user.press(MAIN_BUTTON('Check again'));
    await user.see(DRAWN(exporterText));
    assert.equal(await browser.evaluate(`!!${source}.value`), true, 'the review keeps its choice');
  });
});

test('excerpt controls edit, trim and restore the selected text', options, async () => {
  const service = turnService();
  await withTurns(service, async ({ browser, user }) => {
    await addPassages(user);
    await user.press(MENU_ENTRY('Context'));
    await user.see(MAIN_HAS('1 in context · 0 removed · 0 pinned'));
    await captureScene(browser, 'browser-context');
    await user.see(MAIN_HAS('1 from search'));
    await user.see(MAIN_HAS('Evidence attachment limit: 4,096 bytes per turn.'));
    assert.equal(await browser.evaluate(MAIN_LACKS('Compare sources')), true);
    // Edit, then Cancel: the attached text is as it was.
    const area = `(${ENTRIES})[0].querySelector('textarea')`;
    await user.press(IN_ENTRY(0, 'Edit excerpt'));
    await user.type(area, 'not this');
    await user.press(IN_ENTRY(0, 'Cancel'));
    assert.equal(await user.see(ENTRY_TEXT(0)), exporterText);
    await user.press(IN_ENTRY(0, 'Edit excerpt'));
    await user.type(area, 'The date comes last.');
    await captureScene(browser, 'browser-edit');
    await user.press(IN_ENTRY(0, 'Save excerpt'));
    await user.see(MAIN_HAS('Excerpt saved in this draft.'));
    await captureScene(browser, 'browser-edited');
    await user.see(`(${ENTRIES})[0].querySelector('h2').innerText.includes('· Edited') && ${ENTRY_TEXT(0)} === 'The date comes last.'`);
    for (const label of ['Restore original excerpt', 'Open file', 'Pin', 'Remove item', 'Trim excerpt', 'Edit excerpt']) {
      assert.equal(await browser.evaluate(`Boolean(${IN_ENTRY(0, label)})`), true, label + ' stays on an edited item');
    }
    await user.press(IN_ENTRY(0, 'Pin'));
    await user.see(MAIN_HAS('Pinned in context.'));
    await captureScene(browser, 'browser-pinned');
    await user.press(IN_ENTRY(0, 'Restore original excerpt'));
    await user.see(MAIN_HAS('Original excerpt restored.'));
    await captureScene(browser, 'browser-restored-text');
    assert.equal(await user.see(ENTRY_TEXT(0)), exporterText);
    // Trim needs a selection, and keeps exactly that.
    await user.press(IN_ENTRY(0, 'Trim excerpt'));
    await user.press(IN_ENTRY(0, 'Keep selection'));
    await user.see(MAIN_HAS('Select text in the original excerpt.'));
    await captureScene(browser, 'browser-trim');
    const first = await selectWord(browser, user, area);
    assert.ok(first && first !== exporterText && exporterText.includes(first), 'a part of the excerpt is selected');
    await user.press(IN_ENTRY(0, 'Keep selection'));
    await user.see(MAIN_HAS('Selection kept in this draft.'));
    await captureScene(browser, 'browser-trimmed');
    assert.equal(await browser.evaluate(ENTRY_TEXT(0)), first);
    await user.press(IN_ENTRY(0, 'Unpin'));
    await user.see(MAIN_HAS('Unpinned. The passage is still in context.'));
    await captureScene(browser, 'browser-unpinned');
    await user.see(MAIN_HAS('1 in context · 0 removed · 0 pinned'));
  });
});

test('Trim takes a selection that was made with the keyboard, and its field keeps the original text', options, async () => {
  await withTurns(turnService(), async ({ browser, user }) => {
    await addPassages(user);
    await user.press(MENU_ENTRY('Context'));
    await user.press(IN_ENTRY(0, 'Trim excerpt'));
    const area = `(${ENTRIES})[0].querySelector('textarea')`;
    await user.press(area);
    await user.key('Home', { modifiers: 2 });
    for (let at = 0; at < 12; at++) await user.key('ArrowRight', { modifiers: 8 });
    const selected = `(node => node.value.slice(node.selectionStart, node.selectionEnd))(${area})`;
    assert.equal(await browser.evaluate(selected), exporterText.slice(0, 12));
    // Typing, Backspace and a paste leave the text and the selection as they are.
    await user.key('x');
    await user.key('Backspace');
    await browser.call('Input.insertText', { text: 'pasted' });
    assert.equal(await browser.evaluate(`${area}.value`), exporterText);
    assert.equal(await browser.evaluate(selected), exporterText.slice(0, 12));
    await user.press(IN_ENTRY(0, 'Keep selection'));
    await user.see(`${MAIN_HAS('Selection kept in this draft.')} && ${ENTRY_TEXT(0)} === ${JSON.stringify(exporterText.slice(0, 12))}`);
  });
});

test('Remove, Restore and Forget preserve the selected filter', options, async () => {
  const service = turnService();
  await withTurns(service, async ({ browser, user }) => {
    await addPassages(user, ['Exporter', 'Importer']);
    await user.press(MENU_ENTRY('Context'));
    const title = await user.see(`(${ENTRIES})[0].getAttribute('aria-label')`);
    await user.press(IN_ENTRY(0, 'Pin'));
    await user.press(FILTER('Pinned'));
    await user.see(`(${ENTRIES}).length === 1`);
    await user.press(IN_ENTRY(0, 'Remove item'));
    await user.see(MAIN_HAS(title + ' removed.'));
    await captureScene(browser, 'browser-removed');
    assert.equal(await browser.evaluate(`${FILTER('Pinned')}.getAttribute('aria-current')`), 'true', 'the filter stays after Remove');
    await user.see(MAIN_HAS('1 in context · 1 removed · 0 pinned'));
    await user.press(FILTER('Removed'));
    await user.press(`[...document.querySelectorAll('main .wk-context-removed button')][0]`);
    await user.see(MAIN_HAS(title + ' restored to context.'));
    await captureScene(browser, 'browser-restored');
    await user.see(`(${ENTRIES}).length === 2`);
    await user.press(IN_ENTRY(1, 'Remove item'));
    await user.press(FILTER('Removed'));
    await user.press(MAIN_BUTTON('Forget removed items'));
    await user.see(MAIN_HAS('Forget 1 removed item?'));
    await captureScene(browser, 'browser-forget');
    await user.press(MAIN_BUTTON('Cancel'));
    await user.see(MAIN_HAS('1 in context · 1 removed'));
    await user.press(MAIN_BUTTON('Forget removed items'));
    await user.press(MAIN_BUTTON('Forget removed items'));
    await user.see(MAIN_HAS('Removed items forgotten.'));
    await captureScene(browser, 'browser-forgot');
    await user.see(MAIN_HAS('1 in context · 0 removed · 0 pinned'));
  });
});

/** A page of 32 passages, each in a file of its own, from the number in the query. */
function resultPage(body) {
  const reply = passages('search.call', body), raw = reply.result.structuredContent;
  const start = Number(body.method.tools_call.arguments.query.split(' ').at(-1));
  const member = raw.members[0].result.structuredContent, template = member.hits[0], origin = raw.ranking[0].origin;
  for (const row of raw.members) row.result.structuredContent.hits = [];
  raw.ranking = [];
  for (let n = 0; n < 32; n++) {
    const path = 'src/item-' + String(start + n).padStart(3, '0') + '.rs';
    member.hits.push({ ...template, citation: { ...template.citation, path } });
    raw.ranking.push({ index_id: origin.index_id, origin: { ...origin, source_relative_path: path }, result_pointer: '/members/0/result/structuredContent/hits/' + n });
  }
  reply.result.content = [{ type: 'text', text: JSON.stringify(raw) }];
  return reply;
}

test('128 active and 32 removed items: an add and a restore are refused, and one removal makes room', { skip: browserSkip, timeout: 420_000 }, async () => {
  const answer = (op, body) => {
    const tool = op === 'search.call' ? body.method.tools_call.tool : '';
    return tool === 'airk_search' ? resultPage(body) : tool === 'airk_read_file' ? respond(op, body) : undefined;
  };
  await withWorkbench(searchPage, async ({ browser, user }) => {
    const fill = async (start, from, to, counted) => {
      await search(user, 'batch ' + start);
      await user.see(`(${ROWS})[0]?.innerText.includes(${JSON.stringify('item-' + String(start).padStart(3, '0'))})`);
      for (let at = from; at < to; at++) {
        await user.press(ADD(at));
        await user.see(COUNT(counted + at - from + 1));
      }
    };
    await fill(1, 0, 32, 0);
    // The first 32 go to the removed list, and then 128 others fill the active one.
    await user.press(MENU_ENTRY('Context'));
    for (let left = 31; left >= 0; left--) {
      await user.press(IN_ENTRY(0, 'Remove item'));
      await user.see(MAIN_HAS(`${left} in context · ${32 - left} removed · 0 pinned`));
    }
    await user.press(MENU_ENTRY('Search'));
    for (const start of [101, 133, 165, 197]) await fill(start, 0, 32, start - 101);
    await search(user, 'batch 229');
    await user.see(`(${ROWS})[0]?.innerText.includes('item-229')`);
    await user.press(ADD(0));
    await user.see(MAIN_HAS('Context is full. Remove one active item before restoring or adding another. Nothing was removed.'));
    assert.equal(await browser.evaluate(COUNT(128)), true);
    await user.press(MENU_ENTRY('Context'));
    await user.press(FILTER('Removed'));
    await user.see(MAIN_HAS('128 in context · 32 removed · 0 pinned'));
    await captureScene(browser, 'browser-cap');
    await user.see(MAIN_HAS('Context is full. Remove one active item before restoring or adding another.'));
    assert.equal(await browser.evaluate(`document.querySelectorAll('main .wk-context-removed button:disabled').length`), 32);
    const oldest = await browser.evaluate(`document.querySelector('main .wk-context-removed li').innerText`);
    assert.match(oldest, /item-001/);
    await user.press(MAIN_BUTTON('View active items'));
    await captureScene(browser, 'browser-cap-active');
    await user.press(IN_ENTRY(0, 'Remove item'));
    await user.see(MAIN_HAS('The oldest removed item was forgotten.'));
    await user.see(MAIN_HAS('127 in context · 32 removed · 0 pinned'));
    await captureScene(browser, 'browser-slot');
    await user.press(FILTER('Removed'));
    assert.equal(await browser.evaluate(`document.querySelector('main .wk-context-removed').innerText.includes('item-001')`), false);
    await user.press(`[...document.querySelectorAll('main .wk-context-removed button')][0]`);
    await user.see(MAIN_HAS('128 in context · 31 removed · 0 pinned'));
    await user.press(FILTER('Removed'));
    await user.press(MAIN_BUTTON('Forget removed items'));
    await user.see(MAIN_HAS('Forget 31 removed items?'));
    await captureScene(browser, 'browser-forget-cap');
    await user.see(MAIN_HAS('Your 128 active items stay attached.'));
    await user.press(MAIN_BUTTON('Forget removed items'));
    await user.see(MAIN_HAS('31 removed items forgotten.'));
    await captureScene(browser, 'browser-forgot-cap');
    await user.see(MAIN_HAS('128 in context · 0 removed · 0 pinned'));
  }, answer);
});

test('Open file shows the cited lines of a held item after another search, and Back returns to Context', options, async () => {
  const file = indexedFile({ path: 'src/csv.rs', lines: Array.from({ length: 300 }, (_, at) => 'line ' + (at + 1)) });
  await withWorkbench(searchPage, async ({ browser, user }) => {
    await addPassages(user);
    await user.type(SEARCH_BOX, 'settlement');
    await user.key('Enter');
    await user.press(MENU_ENTRY('Context'));
    await user.press(IN_ENTRY(0, 'Open file'));
    await user.see(MAIN_BUTTON('Back to Context'));
    await user.see(`[...document.querySelectorAll('main .wk-file-line.cited .wk-file-num')].map(el => el.textContent).join() === '88,89'`);
    await captureScene(browser, 'browser-file-of-item');
    await user.press(MAIN_BUTTON('Show earlier lines'));
    await user.see(`document.querySelector('main .wk-file-num').textContent === '1'`);
    assert.deepEqual(await browser.evaluate(`[...document.querySelectorAll('main .wk-file-num')].map(el => Number(el.textContent)).every((n, at) => n === at + 1)`), true);
    await user.press(MAIN_BUTTON('Back to Context'));
    await user.see(`(${ENTRIES}).length === 1`);
  }, (op, body) => {
    const call = op === 'search.call' ? body.method.tools_call : undefined;
    return call?.tool === 'airk_read_file' && call.arguments.start_line === 88 && call.arguments.end_line === 89 ? undefined : file.answer(op, body);
  });
});
