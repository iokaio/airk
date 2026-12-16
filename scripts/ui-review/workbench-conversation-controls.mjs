// SPDX-License-Identifier: Apache-2.0
// Uses the Search and conversation controls of the browser Workbench as a person does, against the
// private I4 service. Each result is read back by another route: the request that reached the service,
// its reply, or another page. No agent CLI starts; the deterministic owner prepares the messages.
import assert from 'node:assert/strict';
import { mkdir } from 'node:fs/promises';
import { dirname, join } from 'node:path';
import { person } from '../../packages/admin/test/person.mjs';
import { CARD, CARD_BUTTON, CARD_SAYS } from '../../packages/admin/test/workbenchFileFixture.mjs';
import { MAIN_BUTTON, MAIN_HEADING, MENU_ENTRY, MESSAGE_BOX, NAME_OF, PANE_BUTTON, PANE_CHECKBOX, PANE_MENU, PANE_SAYS, PANE_TEXT,
  SEARCH_BOX } from '../../packages/admin/test/workbenchFixture.mjs';

const q = JSON.stringify;
const message = 'Check the isolated fixture.';
const SAYS = text => `document.querySelector('main').innerText.replace(/\\s+/g, ' ').includes(${q(text)})`;
const MENU = `[...document.querySelectorAll('aside[aria-label="Workbench menu"] *')].filter(node => node.checkVisibility())`;
const SIDE = name => `(${MENU}.find(node => node.matches('button, summary') && (${NAME_OF}(node) === ${q(name)}
  || node.matches('summary') && [...node.children].some(part => part.textContent.trim() === ${q(name)}))))`;
const PROJECT = `(${MENU}.find(node => node.matches('select') && ${NAME_OF}(node) === 'Project'))`;
const CHOSEN = `${PROJECT}?.selectedOptions[0]?.textContent.trim()`;
const ROWS = `([...document.querySelectorAll('main ul[aria-label="Search results"] > li')].filter(node => node.checkVisibility()))`;
const ROW = path => `(${ROWS}.find(node => node.querySelector('.wb-locator')?.textContent.includes(${q(path)})))`;
const IN_ROW = (path, name) => `([...(${ROW(path)}?.querySelectorAll('button') ?? [])].find(node => node.checkVisibility() && ${NAME_OF}(node) === ${q(name)}))`;
const TITLE = path => `${ROW(path)}?.querySelector('[data-help-action=open-citation]')`;
const ADD = path => `${ROW(path)}?.querySelector('[data-help-action=add-to-context]')`;
const COUNT = number => `(${MENU_ENTRY('Context')} && (${MENU_ENTRY('Context')}.querySelector('.wk-count')?.textContent ?? '0') === '${number}')`;
const REVIEW = `[...document.querySelectorAll('main section[aria-label="Outgoing message"]')].find(node => node.checkVisibility())`;
const REVIEW_SAYS = text => `(${REVIEW}?.innerText.replace(/\\s+/g, ' ') ?? '').includes(${q(text)})`;
const REVIEW_BUTTON = name => `([...(${REVIEW}?.querySelectorAll('button') ?? [])].find(node => node.checkVisibility() && ${NAME_OF}(node) === ${q(name)}))`;
const DIALOG = `document.querySelector('[role=dialog]')`;
const FIELD = name => `([...document.querySelectorAll('main input')].find(node => node.checkVisibility() && ${NAME_OF}(node) === ${q(name)}))`;

const MENU_LIST = name => `([...document.querySelectorAll('main form[role=search] select')].find(node => ${NAME_OF}(node) === ${q(name)}))`;

export async function verifyConversationControls(ctx) {
  const { browser, entry, project, folder, check, compareRead, requests, publicCase, source, needle, startOwner } = ctx;
  const user = person(browser);
  await browser.call('Emulation.setDeviceMetricsOverride', { width: 1280, height: 800, deviceScaleFactor: 1, mobile: false });
  const searchPath = '/admin/spaces/' + project + '/workbench/search';
  const open = async () => {
    await browser.call('Page.navigate', { url: entry.origin + searchPath });
    await user.see(`location.pathname === ${q(searchPath)} && ${SEARCH_BOX}`);
  };
  const searchFor = async text => {
    const after = requests.length;
    await user.type(SEARCH_BOX, text);
    await user.key('Enter');
    await user.see(`${ROWS}.length > 0 && !document.querySelector('[data-help-action=search]:disabled')`);
    return after;
  };
  /** Presses Preview and returns what the service prepared for exactly this draft. */
  async function preview(action) {
    const after = requests.length;
    await user.press(PANE_BUTTON('Preview outgoing turn'));
    const reply = await compareRead(action, row => row.operation === 'workbench.prepare_turn', undefined, after);
    await user.see(`${MAIN_HEADING} === 'Review outgoing message'`);
    const { outcome } = reply;
    assert.equal(outcome.status, 'ready');
    return { receipt: outcome.receipt, text: outcome.attachment_utf8, items: outcome.attachment_utf8 ? JSON.parse(outcome.attachment_utf8).items : [],
      draft: JSON.parse(requests.slice(after).find(row => row.operation === 'workbench.prepare_turn').payload).draft };
  }
  async function chooseProject(name) {
    await user.press(PROJECT);
    await user.see(`[...${PROJECT}.options].some(option => option.textContent.trim() === ${q(name)})`);
    const down = await browser.evaluate(`(() => { const names = [...${PROJECT}.options].map(option => option.textContent.trim()); return names.indexOf(${q(name)}) - ${PROJECT}.selectedIndex; })()`);
    for (let at = 0; at < Math.abs(down); at++) await user.key(down > 0 ? 'ArrowDown' : 'ArrowUp');
    await user.key('Enter');
  }
  const offline = value => browser.call('Network.emulateNetworkConditions', { offline: value, latency: 0, downloadThroughput: -1, uploadThroughput: -1 });

  await check('Missing helper, Copy command and Check again', async () => {
    await open();
    const command = 'airk workbench --web --project ' + project;
    await user.see(PANE_SAYS(command));
    assert.equal(await browser.evaluate(`Boolean(${PANE_BUTTON('Preview outgoing turn')} || ${PANE_BUTTON('Send')})`), false, 'nothing can be sent yet');
    await user.press(PANE_BUTTON('Copy command'));
    await user.see(`${PANE_SAYS('Copied.')} || getSelection().toString() === ${q(command)}`);
    publicCase('Copy command copies the command, or selects it and says so');
    await user.press(PANE_BUTTON('Check again'));
    await user.see(`${PANE_BUTTON('Check again')}?.disabled === false && ${PANE_SAYS(command)}`);
    await startOwner();
    await user.press(PANE_BUTTON('Check again'));
    await user.see(`[...(${PANE_MENU('Agent')}?.options ?? [])].some(option => option.value === 'claude')`);
    publicCase('Check again finds the helper that started, without a reload');
  });

  await check('Collapse keeps the message, and the choice outlives a reload', async () => {
    await user.type(MESSAGE_BOX, message);
    await user.press(PANE_BUTTON('› Collapse'));
    const chat = `([...document.querySelectorAll('.chat-closed button')].find(node => node.checkVisibility()))`;
    await user.see(`${chat}?.innerText.includes('draft') && !${MESSAGE_BOX}`);
    await user.press(MENU_ENTRY('Records'));
    await user.see(`${MAIN_HEADING} === 'Records' && ${chat}`);
    await user.press(MENU_ENTRY('Search'));
    await user.press(chat);
    await user.see(`${MESSAGE_BOX}?.value === ${q(message)}`);
    await user.press(PANE_BUTTON('› Collapse'));
    await user.see(chat);
    await open();
    await user.see(`${chat} && !${MESSAGE_BOX}`);
    await user.press(chat);
    await user.see(MESSAGE_BOX);
    publicCase('Collapse hides the conversation, keeps its message between pages, and is remembered for this browser');
  });

  await check('Passage, Pin, file lines, Restore, the switch and the ways out of the review', async () => {
    await open();
    const searched = await searchFor(needle);
    await compareRead('Search asks for the typed words', '"query":"' + needle + '"', source, searched);
    const read = requests.length;
    await user.press(TITLE(source));
    await compareRead('The result title reads the indexed lines', '"airk_read_file"', needle, read);
    await user.see(`${ROW(source)}.innerText.includes('Indexed passage') && ${TITLE(source)}.getAttribute('aria-expanded') === 'true'`);
    await user.press(IN_ROW(source, 'Pin to brief'));
    await user.see(`${IN_ROW(source, 'Unpin from brief')} && ${COUNT(1)}`);
    await user.press(IN_ROW(source, 'Close'));
    await user.see(`${TITLE(source)}.getAttribute('aria-expanded') === 'false'`);

    // A second item: lines that the person chooses in the file itself.
    await user.press(SIDE('Browse files'));
    await user.press(SIDE('combined2'));
    await user.press(SIDE(source));
    await user.see(`${CARD}?.querySelector('h2')?.textContent === ${q(source)}`);
    await user.type(FIELD('From line'), '1');
    await user.type(FIELD('To line'), '1');
    const lines = requests.length;
    await user.press(CARD_BUTTON('+ Add lines to context'));
    await compareRead('Add lines reads exactly the chosen line', '"end_line":1', undefined, lines);
    await user.see(`${COUNT(2)} && ${CARD_SAYS('in context')}`);
    const inside = requests.length;
    await user.press(CARD_BUTTON('Search inside this file'));
    await user.see(`${MAIN_BUTTON('Search whole project')}`);
    await user.type(SEARCH_BOX, needle);
    await user.key('Enter');
    await compareRead('Search inside this file limits the search to it', row => row.payload.includes('"query":"' + needle + '"') && row.payload.includes(source), source, inside);
    await user.see(`${ROWS}.length > 0 && ${ROWS}.every(node => node.querySelector('.wb-locator').textContent.includes(${q(source)}))`);
    await user.press(MAIN_BUTTON('Search whole project'));
    await searchFor(needle);

    await user.see(`${PANE_MENU('Agent')}?.disabled === false`);
    await user.choose(PANE_MENU('Permission'), 'ask_before_editing');
    await user.see(`${PANE_MENU('Permission')}?.disabled === false && ${PANE_MENU('Permission')}.value === 'ask_before_editing'`);
    await user.type(MESSAGE_BOX, message);
    const both = await preview('Preview carries the passage and the chosen line');
    assert.equal(both.draft.prompt, message);
    assert.deepEqual(both.draft.evidence.map(row => row.pinned), [true, false]);
    assert.equal(both.items.length, 2);
    assert.ok(both.text.includes(needle));
    assert.deepEqual(both.items.map(row => row.origin.source_relative_path), [source, source]);
    await user.see(REVIEW_SAYS(both.receipt.attachment_bytes.toLocaleString('en-US')));

    await user.press(REVIEW_BUTTON('Back to search'));
    await user.see(`${MAIN_HEADING} === 'Search' && ${ROWS}.length > 0`);
    await user.press(ADD(source));
    await user.see(`${ADD(source)}.getAttribute('aria-pressed') !== 'true' && ${COUNT(1)}`);
    const one = await preview('Preview leaves out the removed passage');
    assert.equal(one.items.length, 1);
    await user.see(REVIEW_SAYS('You removed it'));
    await user.press(REVIEW_BUTTON('Restore'));
    await user.see(REVIEW_SAYS('The draft changed after this preview.'));
    assert.equal(await browser.evaluate(`${PANE_BUTTON('Send')}.disabled`), true);
    assert.equal((await preview('Preview carries the restored passage again')).items.length, 2);

    await user.press(REVIEW_BUTTON('Edit selection'));
    await user.see(`${MAIN_HEADING} === 'Context'`);
    // The restored passage now comes after the added line. The edited text of the line goes to the agent, and the indexed text stays beside it.
    const shorter = 'A shorter excerpt.', added = `[...document.querySelectorAll('main section.wk-context-entry')].find(el => el.innerText.includes('· line 1 ·') || el.querySelector('textarea'))`;
    await user.press(`${added}?.querySelector('[data-help-action=edit-item]')`);
    await user.type(`${added}?.querySelector('textarea')`, shorter);
    await user.press(MAIN_BUTTON('Save excerpt'));
    await user.see(`${added}?.innerText.includes(${q(shorter)}) && !${added}.querySelector('textarea')`);
    await user.open(`document.querySelector('.wk-agent details.wk-conversation-options')`);
    await user.check(PANE_CHECKBOX('Include base instruction'), false);
    const edited = await preview('Preview carries the edited excerpt and no base instruction');
    assert.deepEqual(edited.draft.evidence.map(row => row.edit), [{ replace: shorter }, 'original']);
    assert.ok(edited.text.includes(shorter) && edited.text.includes(needle));
    assert.ok(!edited.draft.skill?.text);
    await user.press(REVIEW_BUTTON('Back to search'));
    await user.check(PANE_CHECKBOX('Attach selected evidence'), false);
    await user.see(PANE_SAYS('0 bytes will be sent'));
    const bare = await preview('Preview sends no evidence when the switch is off');
    assert.equal(bare.draft.context_enabled, false);
    assert.equal(bare.receipt.attachment_bytes, 0);
    await user.press(REVIEW_BUTTON('Back to search'));
    await user.check(PANE_CHECKBOX('Attach selected evidence'), true);
    publicCase('The prepared message follows every choice', { bytes: [both, one, edited, bare].map(row => row.receipt.attachment_bytes) });
  });

  await check('The Project menu asks before it discards, and then changes the project', async () => {
    const here = await browser.evaluate(CHOSEN), there = 'Fictional Project 0';
    await chooseProject(there);
    await user.see(SAYS('Your message and 2 items belong to ' + here + '. Open ' + there + ' in a new tab, or switch and discard them.'));
    await user.press(MAIN_BUTTON('Stay here'));
    await user.see(`!${MAIN_BUTTON('Stay here')} && ${CHOSEN} === ${q(here)} && ${MESSAGE_BOX}?.value === ${q(message)}`);
    await chooseProject(there);
    const after = requests.length;
    await user.press(MAIN_BUTTON('Switch and discard'));
    await user.see(`!location.pathname.includes(${q(project)}) && ${CHOSEN} === ${q(there)} && ${MAIN_HEADING} === 'Search'`);
    const described = await compareRead('The service describes the chosen project', row => row.operation === 'project.describe', undefined, after);
    assert.notEqual(described.project_id, project);
    await user.see(COUNT(0));
    // Nothing waits now, so the way back asks nothing.
    await chooseProject(here);
    await user.see(`location.pathname === ${q(searchPath)} && ${CHOSEN} === ${q(here)}`);
    publicCase('Stay here keeps the draft, and Switch and discard opens the other project', { from: here, to: there });
  });

  await check('Find unindexed folders and Index this folder', async () => {
    const place = join(dirname(folder), 'finder'), missing = join(place, 'not-indexed');
    await mkdir(missing, { recursive: true });
    await open();
    await user.press(SIDE('Browse files'));
    await user.press(SIDE('Find unindexed folders…'));
    const path = `${DIALOG}?.querySelector('form input')`;
    await user.press(path);
    // A person pastes a path of this length.
    await browser.call('Input.insertText', { text: place });
    await user.press(`[...${DIALOG}.querySelectorAll('button')].find(node => node.textContent.trim() === 'Go')`);
    await user.see(`[...${DIALOG}.querySelectorAll('ul.folders button')].some(node => node.textContent.includes('not-indexed'))`);
    await user.press(`[...${DIALOG}.querySelectorAll('button')].find(node => node.textContent.trim() === 'Use this folder')`);
    await user.see(SAYS('1 folder is not indexed'));
    await user.press(MAIN_BUTTON('Index this folder'));
    await user.see(`${MAIN_HEADING} === 'Add a folder'`);
    const filled = await user.see(`[...document.querySelectorAll('main input')].find(node => node.checkVisibility() && node.value.endsWith('not-indexed'))?.value`);
    const plain = path => path.replaceAll('/', '\\').replace(/^\\\\\?\\/, '').toLowerCase();
    assert.equal(plain(filled), plain(missing));
    publicCase('Add a folder opens with the folder that was found');
  });

  await check('A search, a passage and an added row fail in place and recover without a reload', async () => {
    await open();
    await user.see(`${PANE_TEXT} !== ''`);
    await offline(true);
    try {
      await user.type(SEARCH_BOX, needle);
      await user.key('Enter');
      await user.see(`${SAYS('Search failed.')} && ${SAYS('airk service start')}`);
    } finally { await offline(false); }
    const again = requests.length;
    await user.press(MAIN_BUTTON('Try again'));
    await compareRead('Try again repeats the same search', '"query":"' + needle + '"', source, again);
    await user.see(`${ROW(source)} && !${SAYS('Search failed.')}`);
    await offline(true);
    try {
      await user.press(TITLE(source));
      await user.see(`${ROW(source)}.innerText.includes('Could not open this passage.')`);
    } finally { await offline(false); }
    await user.press(IN_ROW(source, 'Try again'));
    await user.see(`${ROW(source)}.innerText.includes('Indexed passage')`);
    await user.press(IN_ROW(source, 'Close'));
    await offline(true);
    try {
      await user.press(ADD(source));
      await user.see(`${ROW(source)}.querySelector('[role=alert]') && ${COUNT(0)}`);
    } finally { await offline(false); }
    await user.press(ADD(source));
    await user.see(`${ADD(source)}.getAttribute('aria-pressed') === 'true' && ${COUNT(1)}`);
    publicCase('Each failure stays with its control and the same control works afterwards');
  });

  await check('Load more results, opening a far row, and the order of the results', async () => {
    await open();
    const passages = await searchFor('wb_page');
    const reply = await compareRead('Many passages', '"query":"wb_page"', 'workbench-sweep/', passages);
    publicCase('What the service says about a long list of passages', { partial: reply.partial, truncated: reply.truncated, cursor: typeof reply.cursor,
      continuation_unavailable: reply.continuation_unavailable, member: { ...reply.members[0], result: undefined } });
    // The service pages Documents. Long Passages and Code replies end at the result limit, which the page says instead.
    await user.see(SAYS('cut short'));
    await openFar();
    const ORDER = `([...document.querySelectorAll('main button')].find(node => node.checkVisibility() && /^Show (ordinary|scored) order$/.test(node.textContent.trim())))`;
    if (await browser.evaluate(`Boolean(${ORDER})`)) {
      const name = await browser.evaluate(`${ORDER}.textContent.trim()`);
      await user.press(ORDER);
      await user.see(`${ORDER}.textContent.trim() !== ${q(name)}`);
      publicCase('The order button changes between scored and ordinary order', { pressed: name });
    } else publicCase('The service did not score these results, so there is no order to change');

    await user.type(SEARCH_BOX, 'checklist step');
    await user.choose(MENU_LIST('Type'), 'documents');
    await user.press(MAIN_BUTTON('Search'));
    await user.see(`${ROWS}.length > 0 && !document.querySelector('[data-help-action=search]:disabled') && ${SAYS('more available')}`);
    const first = await browser.evaluate(`${ROWS}.length`);
    const after = requests.length;
    await user.press(MAIN_BUTTON('Load more results'));
    await compareRead('Load more results asks for the next page', row => row.payload.includes('"cursor":"'), 'Checklist step 40', after);
    await user.see(`${ROWS}.length === 40 && !${MAIN_BUTTON('Load more results')}`);
    await openFar();
    publicCase('Load more results adds the rest of the list', { first, rows: 40 });
  });

  /** Opens the last row, whose passage must be in view with the focus on its heading. */
  async function openFar() {
    const far = `${ROWS}.at(-1)`;
    await user.press(`${far}.querySelector('[data-help-action=open-citation]')`);
    await user.see(`${far}.innerText.includes('Indexed passage')`);
    assert.equal(await browser.evaluate(`${far}.contains(document.activeElement) && /^H[2-4]$/.test(document.activeElement.tagName)`), true, 'the passage heading has the focus');
    const box = await browser.evaluate(`(() => { const { top, bottom } = document.activeElement.getBoundingClientRect(); return { top, bottom, height: innerHeight }; })()`);
    assert.ok(box.top >= 0 && box.bottom <= box.height, 'the opened passage is in view: ' + q(box));
    publicCase('A passage far down the list opens in view with the focus on its heading', { rows: await browser.evaluate(`${ROWS}.length`), box });
  }
}
