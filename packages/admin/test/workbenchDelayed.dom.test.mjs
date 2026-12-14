// SPDX-License-Identifier: Apache-2.0
// Check 12 (SCR-02): delayed replies for every Workbench page read not yet covered elsewhere.
// Each read shows that it is working, keeps the rest of the page usable, settles on reply,
// and changes nothing if its reply arrives after the person moved on.
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserSkip } from '../../ui/test/browserHarness.mjs';
import { describe, indexes, namespace, project, query } from '../../ui/test/fixtures/workbenchSearch.mjs';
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
      assert.equal(await browser.evaluate(MAIN_SAYS('2 items were removed from your context')), true);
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
      await user.press(MAIN_BUTTON('Remove from context'));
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