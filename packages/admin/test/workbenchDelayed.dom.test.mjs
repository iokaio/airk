// SPDX-License-Identifier: Apache-2.0
// Check 12 (SCR-02): delayed replies for every Workbench page read not yet covered elsewhere.
// Each read shows that it is working, keeps the rest of the page usable, settles on reply,
// and changes nothing if its reply arrives after the person moved on.
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserSkip } from '../../ui/test/browserHarness.mjs';
import { captureScene } from '../../../scripts/ui-review/capture-fixture.mjs';
import { describe, indexes, namespace, passages, project, query, respond } from '../../ui/test/fixtures/workbenchSearch.mjs';
import { CARD, CARD_BUTTON, CARD_SAYS, indexedFile, retryPath } from './workbenchFileFixture.mjs';
import {
  DARK_SWITCH, MAIN_BUTTON, MAIN_HEADING, MENU_ENTRY, MESSAGE_BOX, NAME_OF,
  PANE_BUTTON, PANE_SAYS, SEARCH_BOX, withWorkbench,
} from './workbenchFixture.mjs';
import { addPassages, searchPage, turnService, withTurns } from './workbenchTurnFixture.mjs';

const options = { skip: browserSkip, timeout: 90_000 };
const other = 'prj_' + '20'.repeat(16);
const message = 'Where is the retry limit?';

const MENU = `[...document.querySelectorAll('aside[aria-label="Workbench menu"] *')].filter(node => node.checkVisibility())`;
const PROJECT = `(${MENU}.find(node => node.matches('select') && ${NAME_OF}(node) === 'Project'))`;
const CHOSEN = `${PROJECT}?.selectedOptions[0]?.textContent.trim()`;
const SIDE = name => `(${MENU}.find(node => node.matches('button, summary, a') && (${NAME_OF}(node) === ${JSON.stringify(name)}
  || node.matches('summary') && [...node.children].some(part => part.textContent.trim() === ${JSON.stringify(name)}))))`;
const SIDE_SAYS = text => `document.querySelector('aside[aria-label="Workbench menu"]').innerText.replace(/\\s+/g, ' ').includes(${JSON.stringify(text)})`;
const MAIN_SAYS = text => `document.querySelector('main').innerText.replace(/\\s+/g, ' ').includes(${JSON.stringify(text)})`;
const MAIN_FIELD = name => `([...document.querySelectorAll('main input')].find(node => node.checkVisibility() && ${NAME_OF}(node) === ${JSON.stringify(name)}))`;
const ROWS = `([...document.querySelectorAll('main ul[aria-label="Search results"] > li')].filter(node => node.checkVisibility()))`;
const REVIEW = `document.querySelector('main section[aria-label="Outgoing message"]')`;
const COUNT = number => `/\\b${number}$/.test(${MENU_ENTRY('Context')}?.innerText.trim() ?? '')`;

test('the first project.describe shows loading, keeps Help and the appearance switch usable, and settles on arrival', options, async () => {
  const firstDescribe = Promise.withResolvers();
  let describeCalls = 0;
  try {
    await withWorkbench(searchPage, async ({ browser, user }) => {
      await user.see(`${MAIN_SAYS('Loading project…')} && ${CHOSEN} === 'Loading…'`);
      // The rest of the shell works while the project loads.
      const before = await browser.evaluate(`document.body.dataset.airkAppearance`);
      await user.press(DARK_SWITCH);
      await user.see(`document.body.dataset.airkAppearance !== ${JSON.stringify(before)}`);
      await user.press(MENU_ENTRY('Help'));
      await user.see(`${MAIN_HEADING} === 'Help'`);

      firstDescribe.resolve();
      await user.see(`${CHOSEN} === 'Developer fixtures' && ${SIDE_SAYS('2 indexed folders')}`);
      assert.equal(await browser.evaluate(MAIN_HEADING), 'Help', 'settling keeps the page the person moved to');
      assert.equal(describeCalls, 1);

      await user.press(MENU_ENTRY('Search'));
      await user.see(`${MAIN_HEADING} === 'Search' && !!${SEARCH_BOX}`);
    }, async operation => {
      if (operation === 'project.describe') {
        describeCalls++;
        await firstDescribe.promise;
        return describe();
      }
      return undefined;
    });
  } finally {
    firstDescribe.resolve();
  }
});

test('a delayed workbench.prepare_turn keeps Search usable, drops its review if the person moved to another page, and settles when staying', options, async () => {
  let held;
  const service = turnService({
    alter: reply => held ? held.promise.then(() => reply) : reply,
  });
  try {
    await withTurns(service, async ({ browser, user }) => {
      await addPassages(user);
      await user.type(MESSAGE_BOX, message);

      held = Promise.withResolvers();
      await user.press(PANE_BUTTON('Preview outgoing turn'));
      await user.see(`!!${PANE_BUTTON('Preparing preview…')} && ${PANE_BUTTON('Preparing preview…')}.disabled === true`);
      // Search and navigation stay usable while the preview is prepared.
      await user.type(SEARCH_BOX, 'still typing');
      assert.equal(await browser.evaluate(`${SEARCH_BOX}.value`), 'still typing');

      // Moving to Records before the reply arrives means the late preview must not take over the page.
      await user.press(MENU_ENTRY('Records'));
      await user.see(`${MAIN_HEADING} === 'Records'`);
      const done = held;
      held = undefined;
      done.resolve();
      await user.see(`!${PANE_BUTTON('Preparing preview…')}`);
      assert.equal(await browser.evaluate(MAIN_HEADING), 'Records');
      assert.equal(await browser.evaluate(`!${REVIEW}`), true, 'a late preview must not open over Records');
      await user.see(PANE_SAYS('You left the page before the preview was ready. Preview this turn again.'));
      assert.equal(await browser.evaluate(`${PANE_BUTTON('Send')}.disabled`), true, 'nothing goes out that nobody reviewed');
      assert.equal(await browser.evaluate(`${MESSAGE_BOX}.value`), message);

      // Coming back before the reply arrives is another visit. The person saw another page meanwhile.
      await user.press(MENU_ENTRY('Search'));
      await user.see(`${MAIN_HEADING} === 'Search'`);
      held = Promise.withResolvers();
      await user.press(PANE_BUTTON('Preview outgoing turn'));
      await user.see(`!!${PANE_BUTTON('Preparing preview…')}`);
      await user.press(MENU_ENTRY('Records'));
      await user.see(`${MAIN_HEADING} === 'Records'`);
      await user.press(MENU_ENTRY('Search'));
      await user.see(`${MAIN_HEADING} === 'Search'`);
      held.resolve();
      await user.see(`!${PANE_BUTTON('Preparing preview…')}`);
      await user.see(PANE_SAYS('You left the page before the preview was ready. Preview this turn again.'));
      assert.equal(await browser.evaluate(MAIN_HEADING), 'Search');
      assert.equal(await browser.evaluate(`!${REVIEW} && ${PANE_BUTTON('Send')}.disabled`), true);

      // Returning to Search and staying settles into the review once the delayed reply arrives.
      await user.press(MENU_ENTRY('Search'));
      await user.see(`${MAIN_HEADING} === 'Search'`);
      held = Promise.withResolvers();
      await user.press(PANE_BUTTON('Preview outgoing turn'));
      await user.see(`!!${PANE_BUTTON('Preparing preview…')}`);
      held.resolve();
      await user.see(`${MAIN_HEADING} === 'Review outgoing message' && !!${REVIEW} && ${PANE_BUTTON('Send')}.disabled === false`);
    });
  } finally {
    held?.resolve();
  }
});

test('a delayed passage open shows it is opening, keeps the rest of the page usable, ignores a late reply after a new search, and settles on reply', options, async () => {
  let holdRead;
  let reads = 0;
  try {
    await withWorkbench(searchPage, async ({ browser, user }) => {
      await user.type(SEARCH_BOX, query);
      await user.key('Enter');
      await user.see(`${ROWS}.length === 2`);

      holdRead = Promise.withResolvers();
      await user.press(`${ROWS}[0].querySelector('.wk-result-title')`);
      await user.see(`${ROWS}[0].querySelector('.wk-result-title').disabled === true && /opening|loading/i.test(${ROWS}[0].innerText)`);
      // Message box stays usable while the passage loads.
      await user.type(MESSAGE_BOX, message);
      assert.equal(await browser.evaluate(`${MESSAGE_BOX}.value`), message);

      // Moving on to a new search drops the late passage reply.
      await user.choose(`document.querySelector('main select[aria-label="Scope"]')`, indexes[1].id);
      await user.see(`${ROWS}.length === 1 && ${ROWS}[0].innerText.includes('Importer')`);
      const stale = holdRead;
      holdRead = undefined;
      stale.resolve();
      await user.see(`${ROWS}.length === 1`);
      assert.equal(await browser.evaluate(`${ROWS}[0].innerText.includes('Indexed passage')`), false);

      // Opening a passage and waiting settles cleanly when its reply arrives.
      holdRead = Promise.withResolvers();
      await user.press(`${ROWS}[0].querySelector('.wk-result-title')`);
      await user.see(`/opening|loading/i.test(${ROWS}[0].innerText)`);
      holdRead.resolve();
      await user.see(`${ROWS}[0].innerText.includes('Indexed passage') && !${ROWS}[0].innerText.includes('Opening…')`);
      assert.equal(reads, 2);

      // Adding a passage says that it is at work, and then that it is done.
      await user.choose(`document.querySelector('main select[aria-label="Scope"]')`, '');
      await user.see(`${ROWS}.length === 2`);
      holdRead = Promise.withResolvers();
      await user.press(`${ROWS}[0].querySelector('.wk-result-add')`);
      await user.see(`${ROWS}[0].querySelector('.wk-result-add').innerText === 'Adding…'`);
      holdRead.resolve();
      await user.see(`${COUNT(1)} && ${ROWS}[0].querySelector('.wk-result-add').innerText === '✓ In context · Remove'`);
    }, async (operation, body) => {
      if (operation === 'search.call' && body.method?.tools_call?.tool === 'airk_read_file') {
        reads++;
        if (holdRead) await holdRead.promise;
      }
      return undefined;
    });
  } finally {
    holdRead?.resolve();
  }
});

const filePath = retryPath;

test('a delayed file open shows loading, keeps Search and Message usable, ignores a late reply after Close, and settles on reply', options, async () => {
  let gate = Promise.withResolvers();
  const file = indexedFile({ before: kind => kind === 'info' ? gate?.promise : undefined });
  try {
    await withWorkbench(searchPage, async ({ browser, user }) => {
      await user.press(SIDE('Browse files'));
      await user.press(SIDE('Exporter'));
      await user.press(SIDE(filePath));
      await user.see(`${CARD_SAYS('Loading file…')}`);
      // Search and Message remain usable while the file loads.
      await user.type(MESSAGE_BOX, message);
      assert.equal(await browser.evaluate(`${MESSAGE_BOX}.value`), message);

      // Closing before the reply arrives drops the late open.
      await user.press(CARD_BUTTON('Close'));
      await user.see(`!${CARD}`);
      const stale = gate;
      gate = undefined;
      stale.resolve();
      await user.type(SEARCH_BOX, query);
      await user.key('Enter');
      await user.see(`${ROWS}.length === 2`);
      assert.equal(await browser.evaluate(`!${CARD}`), true, 'a closed file must not reopen on its late reply');

      // Opening again and waiting settles cleanly.
      gate = Promise.withResolvers();
      await user.press(SIDE(filePath));
      await user.see(`${CARD_SAYS('Loading file…')}`);
      gate.resolve();
      await user.see(`${CARD_SAYS('pub const RETRY_LIMIT: u32 = 3;')} && document.activeElement === ${CARD}.querySelector('h2')`);

      // A file that arrives while the person writes does not take the keyboard from the message.
      await user.press(CARD_BUTTON('Close'));
      gate = Promise.withResolvers();
      await user.press(SIDE(filePath));
      await user.see(`${CARD_SAYS('Loading file…')}`);
      await user.type(MESSAGE_BOX, 'Meanwhile');
      gate.resolve();
      await user.see(CARD_SAYS('pub const RETRY_LIMIT: u32 = 3;'));
      assert.equal(await browser.evaluate(`document.activeElement === ${MESSAGE_BOX}`), true);
    }, file.answer);
  } finally {
    gate?.resolve();
  }
});

test('delayed adding of file lines shows progress, keeps the page usable, and finishes what was asked for after the range changed or the file was closed', options, async () => {
  let addGate;
  const file = indexedFile({
    before: (kind, start, end) => (start === 3 && end === 4 || start === 6 && end === 8) ? addGate?.promise : undefined,
  });
  try {
    await withWorkbench(searchPage, async ({ browser, user }) => {
      await user.press(SIDE('Browse files'));
      await user.press(SIDE('Exporter'));
      await user.press(SIDE(filePath));
      await user.see(CARD_SAYS('pub const RETRY_LIMIT: u32 = 3;'));

      await user.type(MAIN_FIELD('From line'), '3');
      await user.type(MAIN_FIELD('To line'), '4');
      addGate = Promise.withResolvers();
      await user.press(CARD_BUTTON('+ Add lines to context'));
      await user.see(`${CARD_SAYS('Adding lines…')}`);
      // Message stays usable while lines are read.
      await user.type(MESSAGE_BOX, message);
      assert.equal(await browser.evaluate(`${MESSAGE_BOX}.value`), message);

      // The person asked for lines 3 and 4. A new range is the next question, so it does not cancel that add.
      await user.type(MAIN_FIELD('From line'), '6');
      await user.type(MAIN_FIELD('To line'), '8');
      addGate.resolve();
      await user.see(`${COUNT(1)} && ${CARD_SAYS('Lines 3–4 are in context.')}`);
      assert.deepEqual(await browser.evaluate(`[${MAIN_FIELD('From line')}.value, ${MAIN_FIELD('To line')}.value]`), ['6', '8']);

      // A closed file does not cancel it either.
      addGate = Promise.withResolvers();
      await user.press(CARD_BUTTON('+ Add lines to context'));
      await user.see(`${CARD_SAYS('Adding lines…')}`);
      await user.press(CARD_BUTTON('Close'));
      await user.see(`!${CARD}`);
      addGate.resolve();
      await user.see(COUNT(2));

      // An add that fails after the file was closed still says so.
      addGate = Promise.withResolvers();
      await user.press(SIDE(filePath));
      await user.see(CARD_SAYS('pub const RETRY_LIMIT: u32 = 3;'));
      await user.type(MAIN_FIELD('From line'), '3');
      await user.type(MAIN_FIELD('To line'), '4');
      await user.press(CARD_BUTTON('+ Add lines to context'));
      await user.see(`${CARD_SAYS('Adding lines…')}`);
      await user.press(CARD_BUTTON('Close'));
      addGate.resolve({ status: 'tool_result', result: { isError: true, structuredContent: { error: { code: 'not_found', message: 'Gone.' } }, content: [] } });
      await user.see(MAIN_SAYS(`Not added to context: ${filePath}, lines 3–4.`));
      assert.equal(await browser.evaluate(COUNT(2)), true);
    }, file.answer);
  } finally {
    addGate?.resolve();
  }
});

test('file lines that are being added arrive after another search and after a refresh, and say so if their folder has left the project', options, async () => {
  let addGate, described = 0, left = false;
  const file = indexedFile({ before: (kind, start, end) => start === 3 && end === 4 || start === 6 && end === 8 || start === 2 && end === 2 ? addGate?.promise : undefined });
  // The list of files stays open after a search. A refresh empties a folder that is open, and opening it again reads its files.
  const start = async (user, browser, from, to) => {
    if (!await browser.evaluate(`!!${SIDE('Exporter')}`)) await user.press(SIDE('Browse files'));
    await user.see(SIDE('Exporter'));
    if (!await browser.evaluate(`!!${SIDE(filePath)}`)) {
      if (await browser.evaluate(`${SIDE('Exporter')}.closest('details').open`)) await user.press(SIDE('Exporter'));
      await user.press(SIDE('Exporter'));
    }
    await user.press(SIDE(filePath));
    await user.see(CARD_SAYS('pub const RETRY_LIMIT: u32 = 3;'));
    await user.type(MAIN_FIELD('From line'), from);
    await user.type(MAIN_FIELD('To line'), to);
    addGate = Promise.withResolvers();
    await user.press(CARD_BUTTON('+ Add lines to context'));
    await user.see(CARD_SAYS('Adding lines…'));
  };
  const refresh = async user => {
    const before = described;
    await user.press(MENU_ENTRY('Management'));
    await user.press(MAIN_BUTTON('Refresh project'));
    for (const until = Date.now() + 15_000; described === before;) {
      assert.ok(Date.now() < until, 'the project is read again');
      await new Promise(resolve => setTimeout(resolve, 20));
    }
    await user.press(MENU_ENTRY('Search'));
    await user.see(`!${CARD}`);
  };
  try {
    await withWorkbench(searchPage, async ({ browser, user }) => {
      await start(user, browser, '3', '4');
      await user.type(SEARCH_BOX, query);
      await user.key('Enter');
      await user.see(`${ROWS}.length === 2`);
      addGate.resolve();
      await user.see(COUNT(1));

      await start(user, browser, '6', '8');
      await refresh(user);
      addGate.resolve();
      await user.see(COUNT(2));
      assert.equal(await browser.evaluate(MAIN_SAYS('Not added to context')), false);

      await start(user, browser, '2', '2');
      left = true;
      await refresh(user);
      await user.see(SIDE_SAYS('1 indexed folder'));
      addGate.resolve();
      await user.see(MAIN_SAYS(`Not added to context: ${filePath}, line 2. Its folder is no longer in this project.`));
      assert.equal(await browser.evaluate(MAIN_SAYS('The folders of this project changed. Removed: Exporter. 2 context items from the old folders were removed. Search again.')), true);
    }, async (operation, body) => {
      if (operation === 'project.describe') { described++; if (left) return describe(indexes.slice(1, 2), { catalog_revision: 8 }); }
      return file.answer(operation, body);
    });
  } finally {
    addGate?.resolve();
  }
});

test('file lines that arrive after the same lines were removed stay removed, and a new add restores them', options, async () => {
  const gates = [];
  const file = indexedFile({ before: (kind, start, end) => {
    if (start !== 3 || end !== 4) return undefined;
    const gate = Promise.withResolvers();
    gates.push(gate);
    return gate.promise;
  } });
  const reads = async count => { while (gates.length < count) await new Promise(resolve => setTimeout(resolve, 20)); };
  const add = async user => {
    await user.press(SIDE(filePath));
    await user.see(CARD_SAYS('pub const RETRY_LIMIT: u32 = 3;'));
    await user.type(MAIN_FIELD('From line'), '3');
    await user.type(MAIN_FIELD('To line'), '4');
    await user.press(CARD_BUTTON('+ Add lines to context'));
    await user.see(CARD_SAYS('Adding lines…'));
  };
  const none = `!/\\d$/.test(${MENU_ENTRY('Context')}.innerText.trim())`;
  try {
    await withWorkbench(searchPage, async ({ browser, user }) => {
      await user.press(SIDE('Browse files'));
      await user.press(SIDE('Exporter'));
      await add(user);
      await reads(1);
      await user.press(CARD_BUTTON('Close'));
      await add(user);
      await reads(2);
      gates[1].resolve();
      await user.see(`${COUNT(1)} && ${CARD_SAYS('Lines 3–4 are in context.')}`);
      await user.press(MENU_ENTRY('Context'));
      await user.press(MAIN_BUTTON('Remove item'));
      await user.see(none);
      await user.press(MENU_ENTRY('Search'));

      // The next read of the page goes out after the late one has come in.
      gates[0].resolve();
      await user.type(SEARCH_BOX, query);
      await user.key('Enter');
      await user.see(`${ROWS}.length === 2`);
      assert.equal(await browser.evaluate(none), true);

      await user.press(CARD_BUTTON('Close'));
      await add(user);
      await reads(3);
      gates[2].resolve();
      await user.see(`${COUNT(1)} && ${CARD_SAYS('Lines 3–4 are in context.')}`);
    }, file.answer);
  } finally {
    for (const gate of gates) gate.resolve();
  }
});

test('a delayed workbench.turn.read shows checking, keeps Search and Stop usable, ignores a late reply after Stop, and settles on reply', options, async () => {
  const firstRead = Promise.withResolvers();
  const secondRead = Promise.withResolvers();
  const streamHeld = Promise.withResolvers();
  // The conversation and its Tool activity both read the turn, in no fixed order. Every read that starts in a stage waits for it.
  let stage = firstRead;
  const service = turnService({ stream: async () => streamHeld.promise });
  try {
    await withWorkbench(searchPage, async ({ browser, user }) => {
      await user.type(MESSAGE_BOX, message);
      await user.press(PANE_BUTTON('Preview outgoing turn'));
      await user.press(PANE_BUTTON('Send'));
      await user.see(PANE_SAYS('Checking turn status…'));
      // Search and Stop stay usable while the initial turn read is pending.
      await user.type(SEARCH_BOX, query);
      await user.key('Enter');
      await user.see(`${ROWS}.length === 2`);
      assert.equal(await browser.evaluate(`${PANE_BUTTON('Stop')}.disabled`), false);

      stage = undefined;
      firstRead.resolve();
      await user.see(PANE_SAYS('Responding'));

      // Pressing Check turn status shows that it is checking while that turn read is pending.
      stage = secondRead;
      await user.press(PANE_BUTTON('Check turn status'));
      await user.see(`(${PANE_BUTTON('Check turn status')}?.disabled === true || !!${PANE_BUTTON('Checking…')} || ${PANE_SAYS('Checking turn status…')})`);
      // Stopping moves on; when the stale running turn read arrives later, the stopped state stays.
      stage = undefined;
      await user.press(PANE_BUTTON('Stop'));
      await user.see(PANE_SAYS('Stopped'));
      secondRead.resolve();
      await user.see(`!${PANE_BUTTON('Stop')}`);
      assert.equal(await browser.evaluate(PANE_SAYS('Stopped')), true);
      assert.equal(await browser.evaluate(PANE_SAYS('Responding')), false);
    }, service.answer, async call => {
      if (call.operation === 'workbench.turn.read') {
        const held = stage;
        await held?.promise;
        if (held === secondRead) {
          return { envelope: { result: { turn: { phase: 'running', receipt: { owner_id: 'aa'.repeat(16), conversation_id: call.body.conversation_id, click_id: call.body.click_id } }, events: [], gap: false } } };
        }
      }
      return service.exchange(call);
    });
  } finally {
    firstRead.resolve();
    secondRead.resolve();
    streamHeld.resolve();
  }
});

test('Try again on a failed project list shows loading, keeps the message and Search usable, and settles on reply', options, async () => {
  let refuse = 1;
  const retryGate = Promise.withResolvers();
  try {
    await withWorkbench(searchPage, async ({ browser, user }) => {
      await user.see(SIDE_SAYS('The other projects could not be listed.'));
      await user.type(MESSAGE_BOX, message);

      await user.press(SIDE('Try again'));
      await user.see(`${SIDE_SAYS('Loading projects…')} && !${SIDE_SAYS('could not be listed')}`);
      // Search and Message remain usable while Try again waits.
      await user.type(SEARCH_BOX, query);
      await user.key('Enter');
      await user.see(`${ROWS}.length === 2`);
      assert.equal(await browser.evaluate(`${MESSAGE_BOX}.value`), message);

      retryGate.resolve();
      await user.see(`[...${PROJECT}.options].some(option => option.textContent.trim() === 'Payments desk')`);
      assert.equal(await browser.evaluate(SIDE_SAYS('Loading projects…')), false);
      assert.equal(await browser.evaluate(`${MESSAGE_BOX}.value`), message);
    }, undefined, async ({ operation, body }) => {
      if (operation === 'catalog.page' && body.catalog_page.request.kind === 'projects') {
        if (refuse-- > 0) return { status: 503, envelope: { ok: false, error: { class: 'unavailable', code: 'service_unavailable', retryable: true } } };
        await retryGate.promise;
        const item = (id, name) => ({ kind: 'project', value: { id, name } });
        return { envelope: { result: { status: 'catalog_page', page: { namespace, revision: 7,
          items: [item(project, 'Developer fixtures'), item(other, 'Payments desk')], continuation: null } } } };
      }
      return undefined;
    });
  } finally {
    retryGate.resolve();
  }
});

const savedRow = (id, title) => ({ status: 'found', index_id: indexes[0].id, ref: { id, class: 'decision' }, owner: 'Maya',
  record: { title, decision_owner: 'Maya', citations: [], full_text: null } });
const packet = value => ({ status: 'tool_result', result: { structuredContent: value, content: [], isError: false } });
const recordsPage = (rows, next = null) => packet({ schema: 'airk.workbench.read-work-list/2', result: {
  project_id: project, disclosure: 'titles_only', records: rows, next_cursor: next,
} });
const activityAddress = '/admin/spaces/' + project + '/workbench/activity';
const recordsAddress = '/admin/spaces/' + project + '/workbench/records';

test('a late Records list stays off Activity, and a failed continuation preserves shown rows and Details', options, async () => {
  const stale = Promise.withResolvers();
  let lists = 0;
  try {
    await withWorkbench(recordsAddress, async ({ browser, user }) => {
      await user.see(MAIN_SAYS('Loading project records…'));
      await user.press(MENU_ENTRY('Activity'));
      await user.see(`${MAIN_HEADING} === 'Activity'`);
      await user.press(MENU_ENTRY('Records'));
      await user.see(MAIN_SAYS('Current decision'));
      stale.resolve();
      await user.press(MAIN_BUTTON('Load more records'));
      await user.see(MAIN_SAYS('This continuation expired. Reload the first page.'));
      assert.equal(await browser.evaluate(MAIN_SAYS('Current decision')), true);
      assert.equal(await browser.evaluate(MAIN_SAYS('Former decision')), false);
      assert.equal(await browser.evaluate(`document.querySelector('details.airk-technical-details').checkVisibility()`), true);
      await user.press(MAIN_BUTTON('Back to first page'));
      await user.see(`!${MAIN_SAYS('This continuation expired. Reload the first page.')}`);
    }, async (operation, body) => {
      const call = body.method?.tools_call;
      if (operation !== 'search.call' || call?.arguments.view !== 'project_list') return;
      if (call.arguments.cursor) throw Error('Use fixture exchange for scoped refusal');
      if (++lists === 1) {
        await stale.promise;
        return recordsPage([savedRow('aa'.repeat(16), 'Former decision')]);
      }
      return recordsPage([savedRow('bb'.repeat(16), 'Current decision')], 'opaque-next');
    }, call => {
      if (call.operation === 'search.call' && call.body.method?.tools_call?.arguments.cursor === 'opaque-next') return {
        envelope: { result: { status: 'tool_result', result: { structuredContent: { schema: 'airk.workbench.read-work-list/2',
          result: { reason: 'cursor_expired' } }, content: [], isError: false } } },
      };
    });
  } finally { stale.resolve(); }
});

test('Activity discards an old session read after a newer selection and retains its roster on failed activity', options, async () => {
  const stale = Promise.withResolvers();
  const first = '31'.repeat(16), second = '32'.repeat(16);
  const chosen = value => `[...document.querySelectorAll('table[aria-label="Recorded sessions"] button')].find(node => node.textContent === ${JSON.stringify(value)})`;
  function trail(session, error) {
    return packet({ schema: 'airk.workbench.trail-query/1', result: {
      status: 'found', index_id: indexes[0].id, session_id: session, client_coverage: 'supported', recording: 'on', disclosed_capture: 'outline',
      gaps: [], unavailable: [], next_cursor: null, events: error ? null : [{ row: {
        id: session, sequence: 1, status: 'observed', observed_at_ms: 1796820000000,
        witness: { kind: 'client_stream', client: 'codex' },
        event: { kind: 'test_receipt', runner: 'cargo', completion: 'finished_tests', capture_state: 'unknown',
          counts: { passed: 0, failed: 1, ignored: 0 }, failing_names: [session === first ? 'old_run' : 'current_run'] },
      } }],
    } });
  }
  let secondReads = 0;
  try {
    await withWorkbench(activityAddress, async ({ browser, user }) => {
      await user.press(chosen('Session 1'));
      await user.see(MAIN_SAYS('Reading recorded activity…'));
      await user.press(chosen('Session 2'));
      await user.see(MAIN_SAYS('The service returned activity for a different session.'));
      assert.equal(await browser.evaluate(`${chosen('Session 2')}.getAttribute('aria-pressed')`), 'true');
      await user.press(MAIN_BUTTON('Try again'));
      await user.see(MAIN_SAYS('current_run'));
      stale.resolve();
      await user.press(MAIN_BUTTON('Back to Activity'));
      await user.see(`!document.querySelector('[aria-label="Activity timeline"]')`);
      assert.equal(await browser.evaluate(MAIN_SAYS('old_run')), false);
    }, async (operation, request) => {
      if (operation !== 'search.call') return;
      const { tool, arguments: args } = request.method.tools_call;
      if (tool === 'workbench_trail_sessions') return packet({ schema: 'airk.workbench.trail-sessions/1',
        index_id: indexes[0].id, sessions: [first, second], next_after: null, scan_limited: false });
      if (tool !== 'trail_query') return;
      if (args.limit === 1) return trail(args.session);
      if (args.session === first) await stale.promise;
      return trail(args.session, args.session === second && ++secondReads === 1);
    });
  } finally { stale.resolve(); }
});

test('a decision save with a missing reply checks its exact record and never resends while the check fails', options, async () => {
  const requests = [];
  let openReads = 0;
  const field = name => `document.querySelector('[data-decision-field="${name}"]')`;
  await withWorkbench(recordsAddress, async ({ browser, user }) => {
    await user.press(MAIN_BUTTON('New decision'));
    await user.see(MAIN_SAYS('Enter the reviewer name.'));
    await user.press(MAIN_BUTTON('Enter the reviewer name.'));
    await user.see(`document.activeElement === ${field('author')}`);
    await user.type(field('author'), 'Maya');
    await user.type(field('note'), 'Check retry limits.');
    await user.press(`document.querySelector('[aria-label="Review decisions"] form button.wk-primary')`);
    await user.see(MAIN_SAYS('AIRK could not confirm the save.'));
    await user.press(MAIN_BUTTON('Close decision form'));
    await user.press(MAIN_BUTTON('New decision'));
    await user.see(`${field('note')}.value === 'Check retry limits.'`);
    await user.press(MAIN_BUTTON('Check Records'));
    await user.see(`${MAIN_BUTTON('Check Records')} && !${MAIN_BUTTON('Check Records')}.disabled`);
    assert.equal(requests.length, 2);
    assert.deepEqual(requests.map(({ request }) => request.action), ['save', 'reopen']);
    await user.press(MAIN_BUTTON('Check Records'));
    await user.see(MAIN_SAYS('The decision is saved in Records.'));
    await user.see(MAIN_BUTTON('Open saved decision'));
    assert.equal(await browser.evaluate(`${field('note')}.value`), 'Check retry limits.');
    assert.deepEqual(requests.map(({ request }) => request.action), ['save', 'reopen', 'reopen']);
    assert.equal(new Set(requests.map(row => row.id)).size, 1);
    assert.equal(new Set(requests.map(row => row.index_id)).size, 1);
  }, undefined, ({ operation, body }) => {
    if (operation !== 'workbench.record.disposition') return;
    requests.push(body);
    if (body.request.action === 'save' || ++openReads === 1) {
      return { status: 503, envelope: { ok: false, error: { code: 'workbench_records_request_failed', class: 'unavailable', retryable: false } } };
    }
    return { envelope: { result: { status: 'found', id: body.id, author: 'Maya', disposition: 'request_owner_approval',
      saved_at_ms: 1796820000000, retention: { mode: 'until_removed' }, citations: [] } } };
  });
});



test('SCR-05 browser decision checks the same save after an unrelated folder leaves', options, async () => {
  const requests = [], destination = indexes[1];
  let narrowed = false;
  await withWorkbench(searchPage, async ({ browser, user }) => {
    await user.press(MENU_ENTRY('Records'));
    await user.press(MAIN_BUTTON('New decision'));
    const field = name => `document.querySelector('[data-decision-field="${name}"]')`;
    await user.choose(field('index'), destination.id);
    await user.type(field('author'), 'Harbor QA');
    await user.type(field('note'), 'Keep this save in the same folder');
    await user.press(MAIN_BUTTON('Save recommendation'));
    await user.see(MAIN_BUTTON('Check Records'));
    narrowed = true;
    await browser.evaluate('window.dispatchEvent(new PageTransitionEvent("pageshow", { persisted: true }))');
    await user.see(`JSON.stringify([...${field('index')}.options].map(option => option.value).filter(Boolean)) === ${JSON.stringify(JSON.stringify([destination.id]))}`);
    await user.press(MAIN_BUTTON('Check Records'));
    await user.see(MAIN_SAYS('The decision was not found in Records.'));
    assert.deepEqual(requests.map(row => row.request.action), ['save', 'reopen']);
    const [write, read] = requests;
    assert.equal(write.index_id, destination.id);
    assert.deepEqual([read.id, read.index_id, read.selection.project_ids], [write.id, write.index_id, write.selection.project_ids]);
  }, operation => {
    if (operation === 'project.describe' && narrowed) return describe([destination], { catalog_revision: 8 });
  }, ({ operation, body }) => {
    if (operation !== 'workbench.record.disposition') return;
    requests.push(body);
    if (body.request.action === 'reopen') return { envelope: { result: { status: 'missing' } } };
    return { status: 503, envelope: { ok: false, error: { code: 'workbench_records_request_failed', class: 'unavailable', retryable: false } } };
  });
});

for (const confirmed of [true, false]) test(`a ${confirmed ? 'confirmed' : 'lost'} save into another folder leaves the first unconfirmed save to its own Check Records`, options, async () => {
  const requests = [], [original, replacement] = indexes;
  let folders = [original, replacement], revision = 7;
  const field = name => `document.querySelector('[data-decision-field="${name}"]')`;
  const SAVE = `document.querySelector('[aria-label="Review decisions"] form > button.wk-primary')`;
  await withWorkbench(searchPage, async ({ browser, user }) => {
    const refresh = async members => {
      folders = members;
      revision++;
      await browser.evaluate('window.dispatchEvent(new PageTransitionEvent("pageshow", { persisted: true }))');
      await user.see(`JSON.stringify([...${field('index')}.options].map(option => option.value).filter(Boolean)) === ${JSON.stringify(JSON.stringify(members.map(row => row.id)))}`);
    };
    await user.press(MENU_ENTRY('Records'));
    await user.press(MAIN_BUTTON('New decision'));
    await user.choose(field('index'), original.id);
    await user.type(field('author'), 'Harbor QA');
    await user.type(field('note'), 'Keep tide data');
    await user.press(MAIN_BUTTON('Save recommendation'));
    await user.see(MAIN_BUTTON('Check Records'));
    await refresh([replacement]);
    await user.see(MAIN_SAYS('The folder where the save went is not in this project now.'));
    await user.choose(field('index'), replacement.id);
    await user.press(MAIN_BUTTON('Save recommendation'));
    if (confirmed) await user.see(MAIN_SAYS('Decision saved.'));
    else await user.see(`${MAIN_BUTTON('Check Records')} && !${SAVE}.disabled`);

    // A change of project names every save that still needs its check.
    await user.see(`${PROJECT}?.options.length === 2`);
    await user.press(PROJECT);
    await user.key('ArrowDown');
    await user.key('Enter');
    await user.see(MAIN_SAYS(`AIRK could not confirm ${confirmed ? '1 review save' : '2 review saves'} in Developer fixtures. Use Check Records there.`));
    await captureScene(browser, confirmed ? 'browser-switch-unconfirmed-save' : 'browser-switch-unconfirmed-saves');
    await user.press(MAIN_BUTTON('Stay here'));

    await refresh([original, replacement]);
    const [first, second] = requests;
    assert.deepEqual([first.index_id, second.index_id], [original.id, replacement.id]);
    assert.notEqual(first.id, second.id);
    for (const save of confirmed ? [first] : [second, first]) {
      await user.choose(field('index'), save.index_id);
      await user.see(`!${SAVE}.disabled && ${SAVE}.textContent === 'Check Records'`);
      await user.press(SAVE);
      await user.see(MAIN_SAYS('The decision was not found in Records.'));
      const check = requests.at(-1);
      assert.deepEqual([check.request.action, check.index_id, check.id], ['reopen', save.index_id, save.id]);
    }
    assert.equal(requests.filter(row => row.request.action === 'save').length, 2, 'nothing was saved again before its check');
    await user.see(`${SAVE}.textContent === 'Save recommendation' && !${SAVE}.disabled`);
  }, operation => operation === 'project.describe' && revision > 7 ? describe(folders, { catalog_revision: revision }) : undefined, ({ operation, body }) => {
    const request = body?.catalog_page?.request;
    if (request?.kind === 'projects') {
      const item = (id, name) => ({ kind: 'project', value: { id, name } });
      return { envelope: { result: { status: 'catalog_page', page: { namespace, revision: 7, items: [item(project, 'Developer fixtures'), item(other, 'Payments desk')], continuation: null } } } };
    }
    if (operation !== 'workbench.record.disposition') return;
    requests.push(body);
    if (body.request.action === 'reopen') return { envelope: { result: { status: 'missing' } } };
    if (confirmed && requests.length === 2) return { envelope: { result: { status: 'saved', id: body.id, evidence: [], evidence_omitted: false } } };
    return { status: 503, envelope: { ok: false, error: { code: 'workbench_records_request_failed', class: 'unavailable', retryable: false } } };
  });
});

test('browser run and editorial recoveries keep the same record after a scope refresh', options, async () => {
  const requests = [];
  let scopeRevision = 0;
  await withWorkbench(searchPage, async ({ browser, user }) => {
    await addPassages(user, ['Exporter', 'Importer', 'Payments']);
    const chooser = `[...document.querySelectorAll('main details')].find(node => node.checkVisibility() && node.querySelector('summary')?.textContent === 'New review')`;
    async function open(name) {
      await user.open(chooser);
      await user.press(MAIN_BUTTON(name));
    }
    const visibleField = (family, field) =>
      `[...document.querySelectorAll('[data-${family}-field="${field}"]')].find(node => node.checkVisibility())`;
    async function choose(family, field, option) {
      const select = visibleField(family, field);
      const value = await user.see(`${select}?.options[${option}]?.value`);
      await user.choose(select, value);
    }
    const journeys = [
      { name: 'Review a change against its evidence', action: 'Record change review', family: 'run', candidate: true },
      { name: 'Check a recorded run’s result', action: 'Record run review', family: 'run' },
      { name: 'Compare two options and record a decision', action: 'Save recommendation', family: 'review' },
      { name: 'Review documentation wording', action: 'Accept wording', family: 'review', wording: true },
    ];
    for (const journey of journeys) {
      await user.press(MENU_ENTRY('Records'));
      await open(journey.name);
      const { family } = journey;
      const fields = family === 'run'
        ? { title: 'Retry check', scope: 'Build 7', followup: 'Check delay', author: 'Harbor QA' }
        : { subject: 'Retry scope', firstText: 'Switch now', secondText: 'Wait for Stop', owner: 'Harbor QA', rationale: 'Keep scope', author: 'Harbor QA' };
      for (const [name, value] of Object.entries(fields)) await user.type(visibleField(family, name), value);
      await choose(family, 'source', 1);
      if (family === 'run') {
        await choose(family, 'log', 2);
        if (journey.candidate) await choose(family, 'candidate', 3);
      } else {
        if (journey.wording) {
          const preview = MAIN_BUTTON('Review draft');
          await user.see(`${preview}.disabled && ${MAIN_BUTTON('Choose the edited source from this project.')}`);
          await user.press(MAIN_BUTTON('Choose the edited source from this project.'));
          assert.equal(await browser.evaluate(`document.activeElement === ${visibleField(family, 'editedSource')}`), true);
          await choose(family, 'editedSource', 2);
        }
        await user.press(MAIN_BUTTON('Review draft'));
      }
      const count = requests.length;
      await user.press(MAIN_BUTTON(journey.action));
      await user.see(MAIN_SAYS('AIRK could not confirm the save.'));
      assert.equal(requests.length, count + 1);
      const save = requests.at(-1);
      const renamed = 'Review scope ' + ++scopeRevision;
      await browser.evaluate('window.dispatchEvent(new PageTransitionEvent("pageshow", { persisted: true }))');
      await user.see(CHOSEN + ' === ' + JSON.stringify(renamed));
      await user.press(MENU_ENTRY('Search'));
      await user.press(MENU_ENTRY('Records'));
      await open('Check expected output');
      await user.press(MENU_ENTRY('Search'));
      await user.press(MENU_ENTRY('Records'));
      await open(journey.name);
      await user.press(MAIN_BUTTON('Check Records'));
      await user.see(MAIN_SAYS('The review was not found in Records.'));
      const check = requests.at(-1);
      assert.deepEqual([check.index_id, check.id, check.request.action], [save.index_id, save.id, 'reopen']);
      assert.equal(requests.length, count + 2);
    }
  }, (operation, body) => {
    if (operation === 'search.call' && body.method?.tools_call?.tool === 'airk_search') return passages(operation, body, true);
    if (operation === 'project.describe' && scopeRevision)
      return describe(indexes, { catalog_revision: 7 + scopeRevision, name: 'Review scope ' + scopeRevision });
    if (['project.describe', 'catalog.detail', 'catalog.page'].includes(operation) ||
      (operation === 'search.call' && /^airk_(read_file|query_scope)$/.test(body.method?.tools_call?.tool) &&
        Array.isArray(body.method.tools_call.arguments.index_ids))) {
      const reply = respond(operation, body, true);
      // The folders of a project come from the same version of the catalog as the project itself.
      if (operation === 'catalog.page') reply.page.revision = 7 + scopeRevision;
      return reply;
    }
  }, ({ operation, body }) => {
    if (operation !== 'workbench.record.disposition') return;
    requests.push(body);
    if (body.request.action === 'reopen') return { envelope: { result: { status: 'missing' } } };
    return { status: 503, envelope: { ok: false, error: { code: 'workbench_records_request_failed',
      class: 'unavailable', retryable: false } } };
  });
});

test('a browser case review reads witnesses in its chosen recording folder and keeps a newer list after a late reply', options, async () => {
  const delayed = Promise.withResolvers();
  const session = '41'.repeat(16), run = '42'.repeat(16), caseId = '45'.repeat(32);
  const [folder] = indexes;
  const executable = '12'.repeat(32), fixtureHash = '34'.repeat(32);
  const fixture = { index_id: folder.id, source_root_id: folder.rootId, source_relative_path: 'src/csv.rs',
    publication: folder.publication.token, content_sha256: fixtureHash, lines: null };
  let reads = 0;
  const request = [], dispositions = [];
  let revoked = false, narrowed = false;
  const runButton = `[...document.querySelectorAll('[data-case-field="run"]')].find(node => node.checkVisibility()&&node.textContent.includes("src/csv.rs"))`;
  try {
    await withWorkbench(searchPage, async ({ browser, user }) => {
      await addPassages(user);
      await user.press(MENU_ENTRY('Records'));
      await user.open(`[...document.querySelectorAll('main details')].find(node => node.querySelector('summary')?.textContent === 'New review')`);
      await user.press(MAIN_BUTTON('Review a witnessed test case'));
      await user.press(MAIN_BUTTON('Find recorded sessions'));
      await user.press(MAIN_BUTTON('Session 1'));
      await user.press(MAIN_BUTTON('Find saved decisions'));
      await user.see('document.querySelector("section[aria-label=Records] select")?.value === "decision"');
      await user.open(`[...document.querySelectorAll('main details')].find(node => node.querySelector('summary')?.textContent === 'New review')`);
      await user.press(MAIN_BUTTON('Review a witnessed test case'));
      await user.press(MAIN_BUTTON('Find witnessed runs'));
      await user.see(MAIN_SAYS('Finding witnessed runs…'));
      await user.press(MAIN_BUTTON('Close witnessed runs'));
      await user.press(MAIN_BUTTON('Find witnessed runs'));
      await user.see(runButton);
      delayed.resolve();
      assert.equal(await browser.evaluate(`document.querySelector('input[data-case-field="run"]')`), null);
      assert.deepEqual(request, [
        { session, recording_index: indexes[0].id, capture: 'outline', kinds: ['case_witness'] },
        { session, recording_index: indexes[0].id, capture: 'outline', kinds: ['case_witness'] },
      ]);
      await user.press(runButton);
      const field = name => `document.querySelector('[data-case-field="${name}"]')`;
      await user.see(`${field('build')}?.value === '' && ${field('fixture')}?.value === ''`);
      await user.see(`${field('index')}?.labels[0].firstChild.textContent.trim() === "Save under"`);
      await user.choose(field('source'), await user.see(`${field('source')}?.options[1]?.value`));
      for (const [name, hash] of [['build', executable], ['fixture', fixtureHash]]) {
        await user.press(field(name));
        await browser.call('Input.insertText', { text: hash });
        await user.see(`${field(name)}.value === ${JSON.stringify(hash)}`);
      }
      await user.type(field('present'), 'Harbor');
      await user.type(field('absent'), 'Unsafe');
      await user.type(field('author'), 'Harbor QA');
      await user.type(field('note'), 'One fixture');
      await user.press(MAIN_BUTTON('Check this case'));
      await user.press(MAIN_BUTTON('Accept this case'));
      await user.see(MAIN_SAYS('AIRK could not confirm the save.'));
      narrowed = true;
      await browser.evaluate('window.dispatchEvent(new PageTransitionEvent("pageshow", { persisted: true }))');
      await user.see(CHOSEN + ' === "Narrowed witness project"');
      await user.press(MAIN_BUTTON('Find saved decisions'));
      await user.see('document.querySelector("section[aria-label=Records] select")?.value === "decision"');
      await user.open(`[...document.querySelectorAll('main details')].find(node => node.querySelector('summary')?.textContent === 'New review')`);
      await user.press(MAIN_BUTTON('Check expected output'));
      await user.press(MENU_ENTRY('Search'));
      await user.press(MENU_ENTRY('Records'));
      await user.open(`[...document.querySelectorAll('main details')].find(node => node.querySelector('summary')?.textContent === 'New review')`);
      await user.press(MAIN_BUTTON('Review a witnessed test case'));
      await user.press(MAIN_BUTTON('Check Records'));
      await user.see(MAIN_SAYS('The decision was not found in Records.'));
      assert.deepEqual(dispositions.map(value => value.request.action), ['read_case_run', 'qualify_case', 'accept_case', 'reopen_case']);
      assert.equal(dispositions.at(-2).id, dispositions.at(-1).id);
      assert.equal(dispositions.at(-2).index_id, dispositions.at(-1).index_id);
      revoked = true;
      await browser.evaluate('window.dispatchEvent(new PageTransitionEvent("pageshow", { persisted: true }))');
      await user.see(CHOSEN + ' === "Replacement witness project"');
      await user.see(MAIN_SAYS('Choose a current recorded session.'));
      assert.equal(await browser.evaluate(MAIN_SAYS('src/csv.rs')), false);
      assert.equal(await browser.evaluate(field('note') + '?.value'), 'One fixture');
      assert.equal(await browser.evaluate(MAIN_BUTTON('Find witnessed runs') + '?.disabled'), true);
    }, async (operation, body) => {
      if (operation === 'project.describe' && revoked) return describe(indexes.slice(1, 2), { catalog_revision: 9, name: 'Replacement witness project' });
      if (operation === 'project.describe' && narrowed) return describe([folder], { catalog_revision: 8, name: 'Narrowed witness project' });
      if (operation !== 'search.call') return;
      const { tool, arguments: args } = body.method.tools_call;
      if (tool === 'workbench_trail_sessions') return packet({ schema: 'airk.workbench.trail-sessions/1',
        index_id: indexes[0].id, sessions: [session], next_after: null, scan_limited: false });
      if (tool !== 'trail_query') return;
      const witness = { row: { id: run, index_id: indexes[0].id, session_id: session, status: 'observed',
        observed_at_ms: 1796820000000, witness: { kind: 'workbench_host', observation_id: run },
        event: { kind: 'case_witness', project_id: project, fixture, format: 'manuscript_docx' } } };
      let events = [witness];
      if (args.kinds) {
        request.push(args);
        if (++reads === 1) { await delayed.promise; events = []; }
      }
      return packet({ schema: 'airk.workbench.trail-query/1', result: { status: events.length ? 'found' : 'empty',
        index_id: indexes[0].id, session_id: session, events, gaps: [], next_cursor: null } });
    }, ({ operation, body }) => {
      if (operation !== 'workbench.record.disposition') return;
      dispositions.push(body);
      switch (body.request.action) {
        case 'read_case_run': return { envelope: { result: { status: 'case_run_detail', run_id: run, availability: { status: 'qualified' },
          receipt: { case_id: caseId, project_id: project, format: 'manuscript_docx',
            build: { artifact_sha256: executable, relative_path: 'render' }, fixture,
            output: { locator: 'run-output.docx', content_sha256: '56'.repeat(32) }, exit_code: 0, assertions: [] } } } };
        case 'qualify_case': return { envelope: { result: { status: 'case_qualified', case_id: caseId, run_id: run } } };
        case 'accept_case': return { status: 503, envelope: { ok: false, error: { code: 'workbench_records_request_failed',
          class: 'unavailable', retryable: false } } };
        case 'reopen_case': return { envelope: { result: { status: 'missing' } } };
      }
    });
  } finally { delayed.resolve(); }
});

test('old Search and Review addresses preserve their named tool after the person opens a project', options, async () => {
  const initial = '/admin/spaces/service/manage/search';
  const requested = Promise.withResolvers();
  const waiting = Promise.withResolvers();
  let held = false;
  try {
    await withWorkbench(initial + '#docs/facts', async ({ browser, fixture, user }) => {
      await requested.promise;
      await user.see(MAIN_SAYS('Loading projects…'));
      waiting.resolve();
      const link = `[...document.querySelectorAll('main a')].find(node => node.checkVisibility() && node.href.endsWith('/workbench/evidence#docs/facts'))`;
      await user.press(link);
      await user.see(MAIN_BUTTON('Find document facts'));
      assert.equal(await browser.evaluate('location.hash'), '#docs/facts');
      await browser.call('Page.navigate', { url: fixture.origin + initial + '#review/tests' });
      await user.press(`[...document.querySelectorAll('main a')].find(node => node.checkVisibility() && node.href.endsWith('/workbench/activity#review/tests'))`);
      await user.see(`document.querySelector('main').innerText.includes('Test candidates')`);
      assert.equal(await browser.evaluate('location.hash'), '#review/tests');
      await browser.call('Page.navigate', { url: fixture.origin + '/admin/spaces/service/manage/records' });
      await user.press(`[...document.querySelectorAll('main a')].find(node => node.checkVisibility() && node.href.endsWith('/workbench/records'))`);
      await user.see(`${MAIN_HEADING} === 'Records'`);
    }, async (operation, body) => {
      if (operation === 'search.call' && body.method.tools_call.arguments.view === 'project_list') return recordsPage([]);
      if (!held && operation === 'catalog.page' && body.catalog_page.request.kind === 'projects') {
        held = true; requested.resolve(); await waiting.promise;
      }
    });
  } finally { waiting.resolve(); }
});
