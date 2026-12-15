// SPDX-License-Identifier: Apache-2.0
// The Context page of the browser Workbench: its limits, what each control does to the next message, and what
// leaves when a project loses a folder or a part of one.
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserSkip } from '../../ui/test/browserHarness.mjs';
import { captureScene } from '../../../scripts/ui-review/capture-fixture.mjs';
import { describe, exporterText, indexes, respond } from '../../ui/test/fixtures/workbenchSearch.mjs';
import { MENU_ENTRY, NAME_OF, SEARCH_BOX, passages, withWorkbench } from './workbenchFixture.mjs';
import { indexedFile } from './workbenchFileFixture.mjs';
import { addPassages, attachmentOf, MAIN_BUTTON, searchPage, turnService, withTurns } from './workbenchTurnFixture.mjs';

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
const CHAT = label => `[...document.querySelectorAll('#project-chat button')].find(el => el.checkVisibility() && ${NAME_OF}(el) === ${JSON.stringify(label)})`;
const MESSAGE = '[...document.querySelectorAll("#project-chat textarea")].find(el => el.checkVisibility())';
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
    current.page.items.find(row => row.value.index_id === exporter.id).value.scope = [{ source_root_id: exporter.rootId, kind: 'subtree', path }];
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

test('an item whose part of the folder left the project leaves Context, the message stays and the page says why', options, async () => {
  const service = turnService();
  let small = false;
  const answer = service.answer;
  service.answer = (op, body) => (small ? narrowed('docs', op, body) : undefined) ?? answer(op, body);
  await withTurns(service, async ({ browser, user }) => {
    await addPassages(user, ['Exporter', 'Importer']);
    await user.type(MESSAGE, 'Which row writes the date?');
    small = true;
    await refreshNarrowed(user);
    await user.see(MAIN_HAS('The folders of this project changed. Your message was kept; 1 context item was removed because the project no longer includes its file.'));
    await captureScene(browser, 'browser-scope-changed');
    await user.press(MENU_ENTRY('Context'));
    await user.see(`(${ENTRIES}).length === 1 && (${ENTRIES})[0].innerText.includes('Importer')`);
    assert.equal(await browser.evaluate(`${MESSAGE}.value`), 'Which row writes the date?');
    await user.press(FILTER('Removed'));
    await user.see(MAIN_HAS('No removed items.'));
  });
});

/** Where a page can draw the excerpt of an item: its entry, the conversation, an open review and the outgoing message. */
const DRAWN = text => `[...document.querySelectorAll('main .wk-context-entry, #project-chat, main .wk-review-work, main section[aria-label="Outgoing message"]')].some(el => el.textContent.includes(${JSON.stringify(text)}))`;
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
    await user.type(MESSAGE, 'Which row writes the date?');
    await user.press(CHAT('Preview outgoing turn'));
    await user.see(`${MAIN_HAS('Included evidence')} && ${MAIN_HAS(edited)} && !${CHAT('Send')}.disabled`);
    const other = await browser.evaluate(`document.querySelectorAll('main .review pre')[1].textContent`);

    // The outgoing message hides the excerpts and cannot go out until the folders are confirmed.
    reads.hold = Promise.withResolvers();
    await reads.again(browser);
    await user.see(`document.querySelector('main .review').innerText.includes(${JSON.stringify(HIDDEN)}) && ${CHAT('Send')}.disabled`);
    assert.equal(await browser.evaluate(`${DRAWN(edited)} || ${DRAWN(other)}`), false);
    await user.see(MAIN_HAS('Which row writes the date?'));
    reads.hold.resolve();
    await user.see(`${MAIN_HAS(edited)} && !${CHAT('Send')}.disabled`);
    assert.equal(service.of('workbench.prepare_turn').length, 1, 'the preview is still the one that was made');
    assert.equal(await browser.evaluate(MAIN_LACKS('The draft changed after this preview.')), true);

    // An edit that is not saved yet waits out of sight, and comes back.
    await user.press(MAIN_BUTTON('Edit selection'));
    await user.press(IN_ENTRY(1, 'Edit excerpt'));
    await user.type(`(${ENTRIES})[1].querySelector('textarea')`, 'Not saved yet.');
    reads.hold = Promise.withResolvers();
    await reads.again(browser);
    await user.see(`${MAIN_HAS('Checking the folders of this project…')} && (${ENTRIES}).every(el => el.innerText.includes(${JSON.stringify(HIDDEN)}))`);
    assert.equal(await browser.evaluate(`[${JSON.stringify(edited)}, ${JSON.stringify(other)}, 'Not saved yet.'].some(text => [...document.querySelectorAll('main .wk-context-entry, #project-chat')].some(el => el.textContent.includes(text) || [...el.querySelectorAll('textarea')].some(field => field.value === text)))`), false);
    await user.press(`[...document.querySelectorAll('#project-chat [role=tab], #project-chat button')].find(el => el.textContent.startsWith('Context (2)'))`);
    await user.see(`document.querySelector('#project-chat').innerText.includes(${JSON.stringify(HIDDEN)})`);
    await captureScene(browser, 'browser-excerpts-checking');
    assert.deepEqual(await browser.evaluate(`(${ENTRIES}).map(el => [...el.querySelectorAll('button')].map(button => button.textContent))`),
      [['Pin', 'Remove item'], ['Unpin', 'Remove item']]);
    assert.equal(await browser.evaluate(`(${ENTRIES})[0].innerText.includes('src/csv.rs')`), true, 'the name and the place stay');
    reads.hold.resolve();
    await user.see(`(${ENTRIES})[1].querySelector('textarea')?.value === 'Not saved yet.' && ${ENTRY_TEXT(0)} === ${JSON.stringify(edited)}`);
    await user.press(IN_ENTRY(1, 'Cancel'));
    assert.equal(await user.see(ENTRY_TEXT(1)), other);
    assert.equal(await browser.evaluate(`(${ENTRIES})[1].innerText.includes('Pinned')`), true);
    await user.press(`[...document.querySelectorAll('#project-chat [role=tab], #project-chat button')].find(el => el.textContent === 'Conversation')`);
    assert.equal(await user.see(`${MESSAGE}?.value`), 'Which row writes the date?');
  });
});

test('after a failed read of the project its excerpts stay hidden, Remove works, and Check again brings the rest back', options, async () => {
  const service = turnService(), reads = projectReads(service);
  await withTurns(service, async ({ browser, user }) => {
    await addPassages(user, ['Exporter', 'Importer']);
    await user.type(MESSAGE, 'Which row writes the date?');
    await user.press(MENU_ENTRY('Context'));
    const [, second] = await browser.evaluate(`(${ENTRIES}).map(el => el.querySelector('pre').textContent)`);
    reads.fail = true;
    await reads.again(browser);
    await user.see(`${MAIN_BUTTON('Check again')} && ${MAIN_HAS('Excerpts are hidden until AIRK confirms the folders of this project.')}`);
    await captureScene(browser, 'browser-excerpts-unconfirmed');
    assert.equal(await browser.evaluate(`${DRAWN(exporterText)} || ${DRAWN(second)}`), false);
    assert.equal(await browser.evaluate(`${CHAT('Preview outgoing turn')}.disabled`), true, 'nothing is prepared from folders that are not confirmed');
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
    assert.equal(await browser.evaluate(`${MESSAGE}.value`), 'Which row writes the date?');
    await user.see(`!${CHAT('Preview outgoing turn')}.disabled`);
  });
});

test('when the project answers and its folders cannot be read, Check again appears and brings the excerpt and the message back', options, async () => {
  const service = turnService(), reads = projectReads(service);
  await withTurns(service, async ({ browser, user }) => {
    await addPassages(user);
    await user.type(MESSAGE, 'Which row writes the date?');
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
    assert.equal(await browser.evaluate(`${CHAT('Preview outgoing turn')}.disabled`), true);

    reads.failFolders = false;
    await user.press(MAIN_BUTTON('Check again'));
    await user.see(`${ENTRY_TEXT(0)} === ${JSON.stringify(exporterText)} && !${MAIN_BUTTON('Check again')}`);
    assert.equal(await browser.evaluate(`${MESSAGE}.value`), 'Which row writes the date?');
    await user.see(`!${CHAT('Preview outgoing turn')}.disabled`);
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

test('a preview or a Send that the service refuses for changed folders reads the project again, and the next preview goes out', options, async () => {
  const refuse = {};
  const service = turnService({ refuse });
  let part, revision = 8;
  const answer = service.answer, asked = [];
  service.answer = (op, body) => { asked.push(op); return (part ? narrowed(part, op, body, revision) : undefined) ?? answer(op, body); };
  await withTurns(service, async ({ browser, user }) => {
    await addPassages(user, ['Exporter', 'Importer']);
    await user.type(MESSAGE, 'Which row writes the date?');
    await user.press(CHAT('Preview outgoing turn'));
    await user.see(MAIN_HAS('Included evidence'));
    part = 'docs';
    refuse['workbench.admission.claim'] = 'workbench_scope_changed';
    await user.press(CHAT('Send'));
    await user.see(MAIN_HAS('The folders of this project changed. Your message was kept; 1 context item was removed because the project no longer includes its file.'));
    await user.see(`!${CHAT('Send')} || ${CHAT('Send')}.disabled`);
    assert.equal(service.of('workbench.admission.claim').length, 1);
    await user.press(MENU_ENTRY('Context'));
    await user.see(`(${ENTRIES}).length === 1 && (${ENTRIES})[0].innerText.includes('Importer')`);
    assert.equal(await browser.evaluate(`${MESSAGE}.value`), 'Which row writes the date?');

    // The same for a preview, when the folders changed before it.
    asked.length = 0;
    refuse['workbench.prepare_turn'] = () => { delete refuse['workbench.prepare_turn']; revision = 9; return 'catalog_revision_changed'; };
    await user.press(CHAT('Preview outgoing turn'));
    for (const until = Date.now() + 15_000; !asked.includes('workbench.capabilities') && Date.now() < until;) await new Promise(resolve => setTimeout(resolve, 50));
    assert.ok(asked.indexOf('workbench.capabilities') > asked.indexOf('project.describe'), 'the project and its agents were read again');
    await user.see(`${CHAT('Preview outgoing turn')}?.disabled === false`);
    await user.see(`document.querySelector('#project-chat').innerText.includes('The folders of this project changed. Preview again before you send.')`, { patience: 3000 });
    await user.press(CHAT('Preview outgoing turn'));
    await user.see(MAIN_HAS('Included evidence'));
    const sent = service.of('workbench.prepare_turn').at(-1);
    assert.equal(sent.draft.evidence.length, 1);
    assert.equal(sent.selection.expected_catalog_revision, 9, 'the preview names the folders that the project has now');
  });
});

test('each excerpt control changes only the draft, and the preview carries exactly what the page shows', options, async () => {
  const service = turnService();
  await withTurns(service, async ({ browser, user }) => {
    await addPassages(user);
    await user.press(CHAT('View selected evidence'));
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
    await user.type(MESSAGE, 'Check it.');
    await user.press(CHAT('Preview outgoing turn'));
    await user.see(`${MAIN_HAS('Included evidence')} && ${MAIN_HAS('The date comes last.')}`);
    await captureScene(browser, 'browser-attachment');
    const sent = service.of('workbench.prepare_turn')[0].draft;
    assert.deepEqual(sent.evidence.map(({ edit, pinned, removed }) => ({ edit, pinned, removed })),
      [{ edit: { replace: 'The date comes last.' }, pinned: true, removed: false }]);
    await user.press(MAIN_BUTTON('Edit selection'));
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
    await user.press(CHAT('Preview outgoing turn'));
    await user.see(MAIN_HAS('Included evidence'));
    assert.deepEqual(JSON.parse(attachmentOf(service.of('workbench.prepare_turn')[1].draft)).items.map(item => item.text), [first]);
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

test('Remove, Restore and Forget keep the filter, and only active items go to the service', options, async () => {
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
    await user.type(MESSAGE, 'Check it.');
    await user.press(CHAT('Preview outgoing turn'));
    await user.see(MAIN_HAS('You removed it'));
    assert.equal(service.of('workbench.prepare_turn')[0].draft.evidence.length, 1, 'a removed item takes no place in the packet');
    await user.press(`[...document.querySelectorAll('main .review button')].find(el => el.textContent === 'Restore')`);
    await user.see(COUNT(2));
    await user.press(MENU_ENTRY('Context'));
    await user.press(FILTER('All'));
    await user.press(IN_ENTRY(1, 'Remove item'));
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

test('pinned evidence over the limit opens Context with the size of each item and a way to make it fit', options, async () => {
  let over = true;
  const service = turnService({ alter: (reply, body) => over ? { ...reply, click_id: null, outcome: { status: 'blocked', reason: 'oversized_pins',
    pin_ids: body.draft.evidence.map(row => row.id), required_bytes: 4318, attachment_budget_bytes: 4096, omissions: [] } } : reply });
  await withTurns(service, async ({ browser, user }) => {
    await addPassages(user);
    await user.type(MESSAGE, 'Check it.');
    await user.press(CHAT('Preview outgoing turn'));
    await user.see(MAIN_HAS('Pinned evidence needs 4,318 bytes. This turn allows 4,096 bytes. Trim an excerpt, or unpin or remove a pinned item, then preview again.'));
    await captureScene(browser, 'browser-over-limit');
    await user.see(`(${ENTRIES}).length === 1 && /[\\d,]+ bytes in the attachment/.test((${ENTRIES})[0].innerText)`);
    const evidence = service.of('workbench.prepare_turn')[0].draft.evidence[0];
    const size = Buffer.byteLength(JSON.stringify({ origin: evidence.origin, lines: evidence.lines, state: 'original', text: evidence.original_text }));
    assert.equal(await browser.evaluate(MAIN_HAS(size.toLocaleString('en-US') + ' bytes in the attachment')), true);
    assert.equal(await browser.evaluate(`${CHAT('Send')}.disabled`), true);
    over = false;
    await user.press(IN_ENTRY(0, 'Edit excerpt'));
    await user.type(`(${ENTRIES})[0].querySelector('textarea')`, 'short');
    await user.press(IN_ENTRY(0, 'Save excerpt'));
    await user.see(MAIN_HAS('The evidence changed. Preview the turn again to check its size.'));
    await user.press(CHAT('Preview outgoing turn'));
    await user.see(MAIN_HAS('Included evidence'));
    await user.press(MENU_ENTRY('Context'));
    await user.see(MAIN_LACKS('Outgoing evidence'));
  });
});

test('a turn that is too large for one request stays on the page, which names that limit, the size of each item and what helps', options, async () => {
  const service = turnService();
  const large = (op, body) => {
    if (op !== 'search.call' || body.method.tools_call.tool !== 'airk_read_file') return service.answer(op, body);
    const reply = structuredClone(respond(op, body));
    reply.result.structuredContent.members[0].result.structuredContent.hits[0].text = 'x'.repeat(40_000);
    return reply;
  };
  await withTurns({ ...service, answer: large }, async ({ browser, user }) => {
    await addPassages(user, ['Exporter', 'Importer']);
    await user.type(MESSAGE, 'Check both.');
    await user.press(CHAT('Preview outgoing turn'));
    await user.see(MAIN_HAS('The browser can send 64 KB at once.'));
    await captureScene(browser, 'browser-request-limit');
    const said = await browser.evaluate('document.querySelector("main section[aria-label=\'Outgoing evidence\'] [role=status]").innerText');
    const size = Number(/^This turn needs ([\d.]+) KB to prepare\./.exec(said)?.[1]);
    assert.ok(size > 78 && size < 82, said);
    for (const part of ['The evidence, your message and the instructions all count.', 'This limit cannot be changed.', 'It is not the 4 KB of evidence that the agent receives.',
      'Remove an item, then preview again.']) assert.ok(said.includes(part), part + ' / ' + said);
    assert.doesNotMatch(said, /trim|unpin|413|too_large/i, 'only what makes the request smaller is offered');
    assert.equal(service.of('workbench.prepare_turn').length, 0, 'nothing left the page');
    assert.equal(await browser.evaluate(`(${ENTRIES}).length === 2 && (${ENTRIES}).every(row => /3\\d(\\.\\d)? KB in the request|4\\d(\\.\\d)? KB in the request/.test(row.innerText))`), true);
    assert.equal(await browser.evaluate(`(${MESSAGE}).value`), 'Check both.');
    await user.press(IN_ENTRY(1, 'Remove item'));
    await user.see(MAIN_HAS('The evidence changed. Preview the turn again to check its size.'));
    // One large item fits in the request. What the agent gets of it is the matter of the other limit.
    await user.press(CHAT('Preview outgoing turn'));
    for (const until = Date.now() + 15_000; !service.of('workbench.prepare_turn').length && Date.now() < until;) await new Promise(resolve => setTimeout(resolve, 50));
    assert.equal(service.of('workbench.prepare_turn')[0].draft.evidence.length, 1);
  });
});

test('a request that the service finds too large gives the same guidance, and without evidence says to shorten the message', options, async () => {
  const refuse = { 'workbench.prepare_turn': 'admin_request_too_large' };
  const service = turnService({ refuse });
  const inChat = text => `document.querySelector('#project-chat').innerText.includes(${JSON.stringify(text)})`;
  await withTurns(service, async ({ browser, user }) => {
    await user.type(MESSAGE, 'Check it.');
    await user.press(CHAT('Preview outgoing turn'));
    await user.see(inChat('This turn is too large to prepare. The browser can send 64 KB at once. Your message and the instructions count. Shorten the message, then preview again.'));
    await addPassages(user);
    await user.press(CHAT('Preview outgoing turn'));
    await user.see(MAIN_HAS('This turn is too large to prepare. The browser can send 64 KB at once. The evidence, your message and the instructions all count.'));
    assert.equal(await browser.evaluate(`document.body.innerText.includes('admin_request_too_large')`), false);
    await user.press(MAIN_BUTTON('Back to Context'));
    await user.see(`${MAIN_LACKS('Outgoing evidence')} && ${MAIN_HAS('1 in context')}`);
    assert.equal(await browser.evaluate(`(${ENTRIES}).length === 1 && (${MESSAGE}).value === 'Check it.'`), true);
    delete refuse['workbench.prepare_turn'];
    await user.press(CHAT('Preview outgoing turn'));
    await user.see(MAIN_HAS('Included evidence'));
  });
});

test('the attach switch of the page and of the conversation is one switch', options, async () => {
  const service = turnService();
  await withTurns(service, async ({ browser, user }) => {
    await user.press(MENU_ENTRY('Context'));
    const onPage = `document.querySelector('main .wk-context-summary input[type=checkbox]')`, inChat = `document.querySelector('#project-chat label.attach input')`;
    await user.see(MAIN_HAS('No evidence in this draft'));
    await captureScene(browser, 'browser-context-empty');
    assert.equal(await browser.evaluate(`${onPage}.disabled && !${onPage}.checked`), true);
    await user.press(MAIN_BUTTON('Find evidence'));
    await user.see(`${MENU_ENTRY('Evidence')}?.getAttribute('aria-current') === 'page' && !!${MAIN_BUTTON('Find passages')}`);
    await user.press(MENU_ENTRY('Search'));
    await addPassages(user);
    await user.press(MENU_ENTRY('Context'));
    await user.check(onPage, false);
    await user.see(`!${inChat}.checked`);
    await user.type(MESSAGE, 'Check it.');
    await user.press(CHAT('Preview outgoing turn'));
    await user.see(MAIN_HAS('No evidence goes with this message.'));
    await captureScene(browser, 'browser-attach-off');
    assert.equal(service.of('workbench.prepare_turn')[0].draft.context_enabled, false);
    assert.deepEqual(service.of('workbench.prepare_turn')[0].draft.evidence, [], 'no excerpt leaves the page');
    await user.press(MAIN_BUTTON('Edit selection'));
    await user.see(MAIN_HAS('1 in context'));
  });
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

test('earlier messages are offered only after a finished turn, and the kept ones go with the next', options, async () => {
  const service = turnService();
  service.state.phase = 'terminal';
  service.state.terminal = 'completed';
  await withTurns(service, async ({ browser, user }) => {
    assert.equal(await browser.evaluate(`Boolean(${CHAT('Curate messages')})`), false);
    await user.type(MESSAGE, 'Which pages use it?');
    await user.press(CHAT('Preview outgoing turn'));
    await user.press(CHAT('Send'));
    await user.press(CHAT('Curate messages'));
    const keep = `[...document.querySelectorAll('#project-chat .earlier label')].find(el => el.textContent.includes('Keep my previous question'))?.querySelector('input')`;
    await user.check(keep);
    await user.see(`document.querySelector('#project-chat .earlier').innerText.includes('Which pages use it?')`);
    await captureScene(browser, 'browser-curate');
    await user.press(CHAT('Done'));
    await user.see(`!document.querySelector('#project-chat .earlier')`);
    await user.type(MESSAGE, 'And now?');
    await user.press(CHAT('Preview outgoing turn'));
    await user.see(MAIN_HAS('Earlier messages'));
    await captureScene(browser, 'browser-history');
    assert.deepEqual(service.of('workbench.prepare_turn')[1].draft.history.map(row => [row.choice, row.entry.role, row.entry.text]), [['keep', 'user', 'Which pages use it?']]);
  });
});
