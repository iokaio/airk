// SPDX-License-Identifier: Apache-2.0
// Check 11 (SCR-02): the project menu, Browse files, and the folders of a project that are not indexed
// or not ready yet. Changing the project never loses a message without asking.
import assert from 'node:assert/strict';
import test from 'node:test';
import { captureScene } from '../../../scripts/ui-review/capture-fixture.mjs';
import { browserSkip } from '../../ui/test/browserHarness.mjs';
import { agentMatrix, matrixClient } from '../../ui/test/fixtures/workbenchAgentMatrix.mjs';
import { describe, indexes, namespace, project, query, workspace } from '../../ui/test/fixtures/workbenchSearch.mjs';
import { projectBase } from './projectShellFixture.mjs';
import { CARD, CARD_BUTTON, CARD_LINE, CARD_SAYS, indexedFile, retryPath } from './workbenchFileFixture.mjs';
import { MAIN_BUTTON, MAIN_HEADING, MENU_ENTRY, MESSAGE_BOX, NAME_OF, PANE_BUTTON, PANE_MENU, PANE_SAYS, passages, SEARCH_BOX, withWorkbench } from './workbenchFixture.mjs';
import { addPassages, searchPage, turnService } from './workbenchTurnFixture.mjs';

const options = { skip: browserSkip, timeout: 90_000 };
const other = 'prj_' + '20'.repeat(16), otherSearch = '/admin/spaces/' + other + '/workbench/search';
const message = 'Where is the retry limit?';

const SHOWN = `[...document.querySelectorAll('body *')].filter(node => node.checkVisibility())`;
const MENU = `[...document.querySelectorAll('aside[aria-label="Workbench menu"] *')].filter(node => node.checkVisibility())`;
const PROJECT = `(${MENU}.find(node => node.matches('select') && ${NAME_OF}(node) === 'Project'))`;
const CHOSEN = `${PROJECT}?.selectedOptions[0]?.textContent.trim()`;
// A folder of the tree can carry a badge after its name.
const SIDE = name => `(${MENU}.find(node => node.matches('button, summary, a') && (${NAME_OF}(node) === ${JSON.stringify(name)}
  || node.matches('summary') && [...node.children].some(part => part.textContent.trim() === ${JSON.stringify(name)}))))`;
const SIDE_SAYS = text => `document.querySelector('aside[aria-label="Workbench menu"]').innerText.replace(/\\s+/g, ' ').includes(${JSON.stringify(text)})`;
const MAIN_SAYS = text => `document.querySelector('main').innerText.replace(/\\s+/g, ' ').includes(${JSON.stringify(text)})`;
const MAIN_LINK = name => `([...document.querySelectorAll('main a')].find(node => node.checkVisibility() && ${NAME_OF}(node) === ${JSON.stringify(name)}))`;
const APPEARANCE = `document.querySelector('.airk-appearance-toggle[role=switch]')`;
const MAIN_FIELD = name => `([...document.querySelectorAll('main input')].find(node => node.checkVisibility() && ${NAME_OF}(node) === ${JSON.stringify(name)}))`;
const ROWS = `([...document.querySelectorAll('main ul[aria-label="Search results"] > li')].filter(node => node.checkVisibility()))`;
const IN_DIALOG = (tag, name) => `(${SHOWN}.find(node => node.closest('[role=dialog]') && node.matches(${JSON.stringify(tag)}) && ${NAME_OF}(node).replace(/^\\W+/, '') === ${JSON.stringify(name)}))`;
const COUNT = number => `/\\b${number}$/.test(${MENU_ENTRY('Context')}?.innerText.trim() ?? '')`;

/** Opens the list and moves to the wanted project with the arrow keys. Nothing changes before Enter. */
async function chooseProject({ browser, user }, name) {
  await user.press(PROJECT);
  const down = await browser.evaluate(`(() => { const names = [...${PROJECT}.options].map(option => option.textContent.trim()); return names.indexOf(${JSON.stringify(name)}) - ${PROJECT}.selectedIndex; })()`);
  for (let at = 0; at < Math.abs(down); at++) await user.key(down > 0 ? 'ArrowDown' : 'ArrowUp');
  await user.key('Enter');
}

/** Two projects, each on its own page of the catalogue. `hold` delays the second page; `refuse` drops the list once. */
function projects({ hold, refuse = 0, turns } = {}) {
  const lists = [];
  const exchange = async call => {
    const { operation, body, path } = call;
    if (operation === 'project.describe' && path.includes(other)) {
      return { envelope: { result: describe(indexes.slice(2), { project_id: other, name: 'Payments desk' }) } };
    }
    if (operation === 'catalog.page' && body.catalog_page.request.kind === 'projects') {
      lists.push(body.catalog_page);
      if (refuse-- > 0) return { status: 503, envelope: { ok: false, error: { class: 'unavailable', code: 'service_unavailable', retryable: true } } };
      const second = body.catalog_page.request.after !== null && body.catalog_page.request.after !== undefined;
      if (second) await hold;
      const item = (id, name) => ({ kind: 'project', value: { id, name } });
      return { envelope: { result: { status: 'catalog_page', page: { namespace, revision: 7,
        items: [second ? item(other, 'Payments desk') : item(project, 'Developer fixtures')],
        continuation: second ? null : { namespace, revision: 7, after: project } } } } };
    }
    return turns?.exchange(call);
  };
  return { lists, exchange };
}

test('the project menu names every project while its list loads, and changes at once when nothing is waiting', options, async () => {
  const gate = Promise.withResolvers(), service = projects({ hold: gate.promise });
  try {
    await withWorkbench(searchPage, async page => {
      const { browser, user } = page;
      // The slow list holds back nothing else.
      await user.see(`${CHOSEN} === 'Developer fixtures' && ${SIDE_SAYS('Loading projects…')}`);
      assert.ok(await browser.evaluate(SIDE_SAYS('2 indexed folders')));
      await user.type(SEARCH_BOX, query);
      await user.key('Enter');
      await user.see(`${ROWS}.length === 2`);
      gate.resolve();
      await user.see(`[...${PROJECT}.options].some(option => option.textContent.trim() === 'Payments desk')`);
      assert.deepEqual(await browser.evaluate(`[...${PROJECT}.options].map(option => option.textContent.trim())`), ['Developer fixtures', 'Payments desk']);
      assert.equal(await browser.evaluate(SIDE_SAYS('Loading projects…')), false);

      // A key on the closed list opens it. It does not change the project.
      await browser.evaluate(`${PROJECT}.focus()`);
      await user.key('ArrowDown');
      await user.see(`${PROJECT}.matches(':open')`);
      await user.key('Escape');
      await user.see(`!${PROJECT}.matches(':open') && ${CHOSEN} === 'Developer fixtures'`);
      assert.equal(await browser.evaluate('location.pathname'), searchPage);

      await chooseProject(page, 'Payments desk');
      await user.see(`location.pathname === ${JSON.stringify(otherSearch)} && ${CHOSEN} === 'Payments desk' && ${SIDE_SAYS('1 indexed folder')}`);
      await user.see(`${MAIN_HEADING} === 'Search' && ${SEARCH_BOX}.value === ''`);
    }, undefined, service.exchange);
  } finally {
    gate.resolve();
  }
});

test('browser project changes keep the chosen agent and re-read the conversation permission', options, async () => {
  const service = projects();
  const agent = PANE_MENU('Agent'), permission = PANE_MENU('Permission');
  let saved = 'full_access', revision = 'first', foldersChanged = false;
  let installed = ['codex', 'claude'];
  const reads = [];
  const review = (agent, draft) => ({
    policy: { agent, settings_revision: revision, saved_level: saved, full_access_acknowledged: revision === 'first' },
    requested: { level: draft ?? saved, source: draft ? 'draft' : 'saved' },
    effective: draft ?? saved, warning: 'Fixture warning', acknowledgement_required: false,
  });
  await withWorkbench(searchPage, async page => {
    const { browser, user } = page;
    await user.see(`[...(${PROJECT}?.options ?? [])].length === 2 && ${agent}?.value === 'codex'`);
    await user.choose(agent, 'claude');
    await user.choose(permission, 'ask_before_editing');
    await user.see(`${permission}?.value === 'ask_before_editing'`);
    for (const name of ['Payments desk', 'Developer fixtures']) {
      await chooseProject(page, name);
      if (name === 'Developer fixtures') await user.press(MAIN_BUTTON('Switch and discard'));
      await user.see(`${CHOSEN} === ${JSON.stringify(name)} && ${agent}?.value === 'claude' && ${permission}?.value === 'ask_before_editing' && !${permission}.disabled`);
      assert.deepEqual(reads.at(-1), { agent: 'claude', draft: 'ask_before_editing' });
      assert.equal(await browser.evaluate(`${MESSAGE_BOX}.value`), '');
      if (name === 'Payments desk') await user.type(MESSAGE_BOX, message);
    }
    await user.choose(permission, 'automatic');
    await user.see(`${permission}?.value === 'automatic'`);
    revision = 'second';
    saved = 'ask_before_editing';
    foldersChanged = true;
    await user.press(MENU_ENTRY('Management'));
    await user.press(MAIN_BUTTON('Refresh project'));
    await user.press(MENU_ENTRY('Search'));
    await user.see(PANE_SAYS('Permission changed. Now using Ask before editing.'));
    assert.equal(await browser.evaluate(`${permission}.value`), 'ask_before_editing');
    assert.deepEqual(reads.at(-1), { agent: 'claude', draft: 'ask_before_editing' });

    installed = ['codex'];
    revision = 'third';
    saved = 'full_access';
    await user.press(PANE_BUTTON('Refresh agents'));
    await user.see(PANE_SAYS('Claude Code is no longer available. Choose an agent.'));
    await user.choose(agent, 'codex');
    await user.see(PANE_SAYS('Claude Code is no longer available. You chose Codex.'));
    assert.equal(await browser.evaluate(`${permission}.value`), 'ask_before_editing');
    assert.deepEqual(reads.at(-1), { agent: 'codex', draft: 'ask_before_editing' });

    const instructions = 'document.querySelector(".wk-conversation-options > summary")';
    await user.press(instructions);
    await user.choose(PANE_MENU('Activity skill'), 'Help chat');
    await chooseProject(page, 'Payments desk');
    await user.see(`${CHOSEN} === 'Payments desk' && ${agent}?.value === 'codex' && ${permission}?.value === 'read_only'`);
  }, (operation, body) => {
    if (operation === 'project.describe' && foldersChanged) return describe(indexes.slice(1, 2), { catalog_revision: 8 });
    if (operation === 'workbench.capabilities') return { status: 'capabilities', owner_generation: 'aa'.repeat(16),
      clients: installed.map(id => ({ adapter_id: id, adapter_version: '1', available: true,
        executable: 'C:\\fixture\\' + id + '.exe', destination: id, edit_modes: ['full_access', 'automatic', 'ask_before_editing'],
        write_root_enforced: false, status_label: 'Ready', permission: review(id) })) };
    if (operation === 'workbench.permission.review') {
      reads.push(body);
      return review(body.agent, body.draft);
    }
  }, service.exchange);
});

test('a project list that cannot be read says so beside the menu, and only that read is repeated', options, async () => {
  const service = projects({ refuse: 1 });
  await withWorkbench(searchPage, async ({ browser, user }) => {
    await user.see(SIDE_SAYS('The other projects could not be listed.'));
    assert.equal(await browser.evaluate(CHOSEN), 'Developer fixtures');
    await user.type(MESSAGE_BOX, message);
    await user.press(SIDE('Try again'));
    await user.see(`[...${PROJECT}.options].length === 2`);
    assert.equal(await browser.evaluate(SIDE_SAYS('could not be listed')), false);
    assert.equal(await browser.evaluate(`${MESSAGE_BOX}.value`), message);
    assert.equal(service.lists.length, 3, 'one refused page, then both pages');
  }, undefined, service.exchange);
});

test('a message and evidence that wait are named before the project changes, and the person decides', options, async () => {
  const service = projects();
  await withWorkbench(searchPage, async page => {
    const { browser, user } = page;
    await user.see(`[...(${PROJECT}?.options ?? [])].length === 2`);
    await user.type(MESSAGE_BOX, message);
    await addPassages(user);

    await chooseProject(page, 'Payments desk');
    await user.see(MAIN_SAYS('Your message and 1 item belong to Developer fixtures. Open Payments desk in a new tab, or switch and discard them.'));
    assert.equal(await browser.evaluate('location.pathname'), searchPage);
    assert.equal(await browser.evaluate(CHOSEN), 'Developer fixtures', 'the menu names the project on view');
    assert.deepEqual(await browser.evaluate(`(() => { const link = ${MAIN_LINK('Open Payments desk in a new tab')}; return [link.pathname, link.target, link.rel]; })()`),
      [otherSearch, '_blank', 'noopener']);
    // In both appearances the link has the colour of the other Workbench links.
    for (const [appearance, colour] of [['dark', 'rgb(193, 182, 255)'], ['light', 'rgb(81, 67, 177)']]) {
      if (appearance === 'light') await user.press(APPEARANCE);
      await user.see(`${APPEARANCE}.getAttribute('aria-checked') === '${appearance === 'dark'}'`);
      assert.equal(await browser.evaluate(`getComputedStyle(${MAIN_LINK('Open Payments desk in a new tab')}).color`), colour, appearance);
    }

    await user.press(MAIN_BUTTON('Stay here'));
    await user.see(`!${MAIN_SAYS('belong to Developer fixtures')}`);
    assert.equal(await browser.evaluate(`document.activeElement === ${PROJECT}`), true);
    assert.equal(await browser.evaluate(`${MESSAGE_BOX}.value`), message);
    assert.equal(await browser.evaluate(COUNT(1)), true);
    assert.equal(await browser.evaluate(`${ROWS}.length`), 2);

    await chooseProject(page, 'Payments desk');
    await user.press(MAIN_BUTTON('Switch and discard'));
    await user.see(`location.pathname === ${JSON.stringify(otherSearch)} && ${CHOSEN} === 'Payments desk'`);
    await user.see(`${MESSAGE_BOX}?.value === ''`);
    assert.equal(await browser.evaluate(COUNT(1)), false);
    assert.equal(await browser.evaluate(`JSON.stringify([...Array(localStorage.length)].map((_, at) => localStorage.getItem(localStorage.key(at)))).includes(${JSON.stringify(message)})`), false,
      'the message is not stored');
  }, undefined, service.exchange);
});

for (const agent of agentMatrix) {
test('a stream stays stoppable in its own project after Switch anyway · ' + agent.name, options, async () => {
  const held = Promise.withResolvers(), checkingStop = Promise.withResolvers();
  const reply = 'Private reply from Developer fixtures';
  const turns = turnService({
    clients: [matrixClient(agent, 'ask_before_editing')],
    stream: async ({ event }) => { event({ kind: 'output', text: reply }); await held.promise; },
    refuse: { 'workbench.turn.stop': () => checkingStop.promise },
  }), service = projects({ turns });
  try {
    await withWorkbench(searchPage, async page => {
      const { browser, user } = page;
      await user.see(`[...(${PROJECT}?.options ?? [])].length === 2`);
      await user.type(MESSAGE_BOX, message);
      await user.press(PANE_BUTTON('Preview outgoing turn'));
      await user.press(PANE_BUTTON('Send'));
      await user.see(PANE_BUTTON('Stop'));
      await chooseProject(page, 'Payments desk');
      await user.see(MAIN_SAYS(agent.name + ' is still working in Developer fixtures. Its answer will not show in Payments desk.'));
      await user.press(MAIN_BUTTON('Stay here'));
      assert.ok(await browser.evaluate(PANE_BUTTON('Stop') + ' !== undefined'));
      assert.equal(turns.of('workbench.turn.stop').length, 0);
      await chooseProject(page, 'Payments desk');
      await user.see(PANE_SAYS(reply));
      await user.press(MAIN_BUTTON('Switch anyway'));
      await user.see(`location.pathname === ${JSON.stringify(otherSearch)}`);
      await user.see(MAIN_SAYS(agent.name + ' is still working in Developer fixtures'));
      assert.equal(await browser.evaluate(PANE_SAYS(reply)), false);

      await chooseProject(page, 'Developer fixtures');
      await user.see(`location.pathname === ${JSON.stringify(searchPage)} && ${PANE_BUTTON('Stop')}`);
      await user.see(PANE_SAYS(reply));
      await chooseProject(page, 'Payments desk');
      await user.press(MAIN_BUTTON('Switch anyway'));
      await user.see(MAIN_BUTTON('Stop previous turn'));
      await user.press(MAIN_BUTTON('Stop previous turn'));
      await user.see(`${MAIN_BUTTON('Stop previous turn')}.disabled`);
      checkingStop.resolve();
      await user.see(MAIN_SAYS('The turn in Developer fixtures stopped.'));
      assert.equal(await browser.evaluate(PANE_SAYS(reply)), false);
      const stops = turns.calls.filter(call => call.operation === 'workbench.turn.stop');
      assert.equal(stops.length, 1);
      assert.ok(stops[0].path.endsWith('/' + project + '/call/workbench.turn.stop'));
    }, turns.answer, service.exchange);
  } finally {
    checkingStop.resolve();
    held.resolve();
  }
});
}

const path = retryPath;

const notFound = { status: 'tool_result', result: { isError: true, structuredContent: { error: { code: 'not_found', message: 'The file is not in the index.' } }, content: [] } };
/** The index has a newer version at the first press, and the second finds no lines. */
const refuseFirstReads = () => {
  let facts = 1, lines = 1;
  return (kind, _first, _last, version) => kind === 'info' ? facts-- > 0 ? { publication: { token: 'c5'.repeat(32) } } : undefined : version && lines-- > 0 ? notFound : undefined;
};

test('Browse files lists the files of an index, opens one in view, and adds the lines that the person chooses', options, async () => {
  const listing = Promise.withResolvers(), file = indexedFile({ listing: listing.promise, before: refuseFirstReads() });
  try {
    await withWorkbench(searchPage, async ({ browser, user }) => {
      await user.type(MESSAGE_BOX, message);
      await user.type(SEARCH_BOX, query);
      await user.key('Enter');
      await user.see(`${ROWS}.length === 2`);
      await user.press(SIDE('Browse files'));
      await user.see(`${SIDE('Hide files')} && ${SIDE('Exporter')} && ${SIDE('Importer')}`);
      // An ordinary index has only its name. A badge is kept for an index that needs attention.
      assert.deepEqual(await browser.evaluate(`[...document.querySelectorAll('aside .wk-project-tree .wk-badge')].map(node => node.textContent)`), []);
      // One press on the index shows its files, and a slow list says so.
      await user.press(SIDE('Exporter'));
      await user.see(SIDE_SAYS('Loading…'));
      assert.equal(await browser.evaluate(`${ROWS}.length`), 2);
      listing.resolve();
      await user.press(SIDE(path));

      // The index changed after its files were listed. The card says so, and Details has the full text.
      await user.see(CARD_SAYS('Could not open this file. The indexed version changed after AIRK showed this. Search again, then use the new result.'));
      assert.equal(await browser.evaluate(`/publication|originating|source hash/.test(${CARD}.innerText)`), false);
      await captureScene(browser, 'browser-file-version-changed');
      await user.press(`${CARD}.querySelector('.airk-failure-details summary')`);
      await user.see(CARD_SAYS('The originating member publication changed.'));
      await user.press(CARD_BUTTON('Try again'));

      // The read was refused once: the file's card says so and repeats only that read.
      await user.see(CARD_SAYS('Could not open this file. AIRK did not find this in the index. Search again, then use the new result.'));
      assert.equal(await browser.evaluate(CARD_SAYS('The file is not in the index.')), false);
      await user.press(CARD_BUTTON('Try again'));
      await user.see(CARD_SAYS('pub const RETRY_LIMIT: u32 = 3;'));
      assert.ok(await browser.evaluate(CARD_SAYS('Exporter · src/retry.rs · 8 lines')));
      assert.equal(await browser.evaluate(`document.activeElement === ${CARD}.querySelector('h2') && document.activeElement.textContent`), 'src/retry.rs');
      // A path may go to the next line after a separator, not inside a name.
      assert.deepEqual(await browser.evaluate(`[...${SIDE('src/retry.rs')}.querySelector('span').childNodes].map(node => node.nodeName === 'WBR' ? '|' : node.textContent)`),
        ['src/', '|', 'retry.rs']);
      // The first press also asked which version the index holds now.
      assert.deepEqual(file.asked, [[1, 1], [1, 8], [1, 8]]);
      // Opening a file adds nothing, and the results are still there.
      assert.equal(await browser.evaluate(COUNT(1)), false);
      assert.equal(await browser.evaluate(`${ROWS}.length`), 2);

      assert.deepEqual(await browser.evaluate(`[${MAIN_FIELD('From line')}.value, ${MAIN_FIELD('To line')}.value]`), ['1', '8']);
      await user.type(MAIN_FIELD('To line'), '9');
      await user.see(CARD_SAYS('Choose lines from 1 to 8.'));
      assert.equal(await browser.evaluate(`${CARD_BUTTON('+ Add lines to context')}.disabled`), true);
      await user.type(MAIN_FIELD('From line'), '3');
      await user.type(MAIN_FIELD('To line'), '4');
      await user.press(CARD_BUTTON('+ Add lines to context'));
      await user.see(`${COUNT(1)} && ${CARD_SAYS('Lines 3–4 are in context.')}`);
      assert.deepEqual(file.asked.slice(3), [[3, 4]]);
      // "pub const RETRY_LIMIT: u32 = 3;" and "pub const RETRY_WAIT: u64 = 500;", each with its line break.
      await user.see(PANE_SAYS('65 bytes of selected text'));

      await user.press(CARD_BUTTON('Close'));
      await user.see(`!${CARD}`);
      assert.equal(await browser.evaluate(`document.activeElement === ${SIDE(path)}`), true);
      assert.equal(await browser.evaluate(`${MESSAGE_BOX}.value`), message);
      await user.press(SIDE('Hide files'));
      await user.see(`${SIDE('Browse files')} && !${SIDE('Exporter')}`);
    }, file.answer);
  } finally {
    listing.resolve();
  }
});

test('Jobs and logs in the tree opens the logs of that index', options, async () => {
  await withWorkbench(searchPage, async ({ browser, user }) => {
    await user.type(MESSAGE_BOX, message);
    await user.press(SIDE('Browse files'));
    await user.press(SIDE('Importer'));
    await user.press(`[...${SIDE('Importer')}.closest('details').querySelectorAll('button[aria-label="Jobs and logs"]')].find(node => node.checkVisibility())`);
    await user.see(`${MAIN_HEADING} === 'Logs' && [...document.querySelectorAll('main select')].some(node => node.checkVisibility() && node.selectedOptions[0]?.textContent.includes('Importer'))`);
    await user.press(MENU_ENTRY('Search'));
    await user.see(`${MAIN_HEADING} === 'Search'`);
    assert.equal(await browser.evaluate(`${MESSAGE_BOX}.value`), message);
  });
});

test('Find unindexed folders names each one, and indexing it keeps the question, the results, the message and the evidence', options, async () => {
  const gate = Promise.withResolvers();
  let indexed = false, asked = 0;
  const answer = async (operation, body) => {
    if (operation === 'files.browse' && body.folder_browse.path === workspace && ++asked === 2) await gate.promise;
    if (!indexed) return undefined;
    if (operation === 'project.describe') return describe(indexes, { catalog_revision: 8 });
    return undefined;
  };
  try {
    await withWorkbench(searchPage, async ({ browser, user }) => {
      await user.type(MESSAGE_BOX, message);
      await addPassages(user);
      await user.press(SIDE('Browse files'));
      await user.press(SIDE('Find unindexed folders…'));
      await user.see(`document.querySelector('[role=dialog]')?.innerText.includes('Find unindexed folders')`);
      await user.press(IN_DIALOG('button', 'Home: Fixture workspace'));
      await user.see(IN_DIALOG('button', 'payments'));
      // The service may name a folder outside the one on view. The page never offers it.
      for (const name of ['escape', 'foreign']) assert.equal(await browser.evaluate(`!${IN_DIALOG('button', name)}`), true, name);
      await user.press(IN_DIALOG('button', 'Use this folder'));

      await user.see(MAIN_SAYS('Looking for unindexed folders in C:\\workbench-fixture…'));
      assert.equal(await browser.evaluate(`${ROWS}.length`), 2, 'the results stay while the folder is read');
      gate.resolve();
      await user.see(MAIN_SAYS('1 folder is not indexed · C:\\workbench-fixture\\payments'));
      assert.equal(await browser.evaluate(`${ROWS}.length`), 2);

      await user.press(MAIN_BUTTON('Index this folder'));
      await user.see(`${MAIN_HEADING} === 'Add a folder' && [...document.querySelectorAll('main input')].some(node => node.checkVisibility() && node.value === 'C:\\\\workbench-fixture\\\\payments')`);
      assert.equal(await browser.evaluate(`${MESSAGE_BOX}.value`), message);

      indexed = true;
      await user.press(MAIN_BUTTON('Return to project'));
      await user.see(`${MAIN_HEADING} === 'Search' && ${SIDE_SAYS('3 indexed folders')}`);
      assert.equal(await browser.evaluate(`${SEARCH_BOX}.value`), query);
      assert.equal(await browser.evaluate(`${MESSAGE_BOX}.value`), message);
      assert.equal(await browser.evaluate(COUNT(1)), true, 'evidence from a folder that is still in the project stays');
      assert.equal(await browser.evaluate(MAIN_SAYS('is not indexed')), false);
    }, answer);
  } finally {
    gate.resolve();
  }
});

test('evidence from a folder that left the project is removed, and the page says so', options, async () => {
  let left = false;
  await withWorkbench(searchPage, async ({ browser, user }) => {
    await user.type(MESSAGE_BOX, message);
    await addPassages(user, ['Exporter', 'Importer']);
    left = true;
    await user.press(MENU_ENTRY('Management'));
    await user.press(MAIN_BUTTON('Refresh project'));
    await user.see(MAIN_SAYS('The folders of this project changed. Removed: Exporter. Your message was kept; 1 context item from the old folders was removed. Search again.'));
    assert.equal(await browser.evaluate(COUNT(1)), true);
    assert.equal(await browser.evaluate(`${MESSAGE_BOX} === undefined || ${MESSAGE_BOX}.value === ${JSON.stringify(message)}`), true);
    await user.press(MENU_ENTRY('Search'));
    await user.see(`${MESSAGE_BOX}?.value === ${JSON.stringify(message)}`);
  }, operation => left && operation === 'project.describe' ? describe(indexes.slice(1, 2), { catalog_revision: 8 }) : undefined);
});

const binding = '5c'.repeat(32), jobId = '7e'.repeat(32);
/** Importer has no published index. `progress` is what the service says about its jobs. */
const unpublished = progress => async (operation, body) => {
  if (operation === 'catalog.detail' && body.catalog_detail.entity.id === indexes[1].id) {
    return { detail: { namespace, revision: 7, item: { kind: 'index', value: { id: indexes[1].id, name: 'Importer', tombstone: false, source_import: 'complete',
      backing: { root: indexes[1].root, collection: 'importer', binding } } } } };
  }
  if (operation === 'indexes.progress') {
    assert.deepEqual(body, { progress: { project: binding } });
    return progress();
  }
  if (operation !== 'search.call' || body.method.tools_call.tool !== 'airk_search') return undefined;
  const value = passages(operation, body), reply = value.result.structuredContent;
  reply.partial = true;
  reply.ranking = reply.ranking.slice(0, 1);
  reply.publication_vector.members[1] = { index_id: indexes[1].id, state: 'unpublished' };
  Object.assign(reply.members[1], { outcome: 'unavailable', is_error: false, result: {} });
  value.result.content = [{ type: 'text', text: JSON.stringify(reply) }];
  return value;
};
const job = (kind, state) => ({ status: 'progress', project: binding, project_paused: false, pending_job: null, queued_jobs: [],
  observation: { job: { id: jobId, kind, state }, progress: { phase: 'extracting', captured_files: 5, total_files: 12 } } });

test('an index that is still indexing says so after the search, with the way to its progress', options, async () => {
  const gate = Promise.withResolvers();
  try {
    await withWorkbench(searchPage, async ({ browser, user }) => {
      await user.type(SEARCH_BOX, query);
      await user.key('Enter');
      // The results do not wait for this second read.
      await user.see(`${ROWS}.length === 1 && ${MAIN_SAYS('Partial coverage · Importer was not searched: it has no published index yet.')}`);
      gate.resolve();
      await user.see(MAIN_SAYS('Partial coverage · Importer is still indexing.'));
      assert.equal(await browser.evaluate(MAIN_SAYS('Importer was not searched')), false);
      assert.ok(await browser.evaluate(MAIN_SAYS('Details · 1 index searched · 1 still indexing')));
      assert.deepEqual(await browser.evaluate(`(() => { const link = ${MAIN_LINK('View progress')}; return [link.pathname + link.hash, link.target, link.rel]; })()`),
        ['/admin/spaces/service/manage/activity#activity?job=' + jobId, '_blank', 'noopener']);
    }, unpublished(async () => { await gate.promise; return job('index', 'running'); }));
  } finally {
    gate.resolve();
  }
});

test('an index with no indexing at work keeps the reason that the search gave', options, async () => {
  for (const [label, progress] of [['a check that only reads', () => job('verify', 'running')], ['a finished job', () => job('index', 'succeeded')],
    ['a paused index', () => ({ ...job('index', 'succeeded'), project_paused: true, pending_job: { id: jobId, kind: 'index', state: 'pending' } })],
    ['an answer for another index', () => ({ ...job('index', 'running'), project: '6d'.repeat(32) })]]) {
    let answered = 0;
    await withWorkbench(searchPage, async ({ browser, user }) => {
      await user.type(SEARCH_BOX, query);
      await user.key('Enter');
      await user.see(MAIN_SAYS('Importer was not searched: it has no published index yet.'));
      const until = Date.now() + 5_000;
      while (!answered && Date.now() < until) await new Promise(resolve => setTimeout(resolve, 20));
      assert.equal(answered, 1, label);
      // Another action settles on the page after the answer arrived.
      await user.press(`${ROWS}[0].querySelector('.wk-result-title')`);
      await user.see(`${ROWS}[0].innerText.includes('Indexed passage')`);
      assert.equal(await browser.evaluate(MAIN_SAYS('is still indexing')), false, label);
      assert.equal(await browser.evaluate(`!${MAIN_LINK('View progress')}`), true, label);
    }, unpublished(() => { answered++; return progress(); }));
  }
});

test('an address of an earlier conversation says that it was not saved here, and starts a new one', options, async () => {
  await withWorkbench(projectBase + '/workbench/compose/' + '3e'.repeat(16), async ({ browser, user }) => {
    await user.see(MAIN_SAYS('This conversation was not saved in this browser. Records has what AIRK kept of it.'));
    assert.equal(await browser.evaluate(MAIN_HEADING), 'Search');
    await user.type(MESSAGE_BOX, message);
    await user.press(MAIN_LINK('Open Records'));
    await user.see(`${MAIN_HEADING} === 'Records' && location.pathname === ${JSON.stringify(projectBase + '/workbench/records')}`);
    assert.equal(await browser.evaluate(`${MESSAGE_BOX}.value`), message);
    assert.equal(await browser.evaluate(MAIN_SAYS('was not saved in this browser')), false);
  });
});

test('a file longer than 200 lines loads 200 at a time, and each line keeps its number', options, async () => {
  const longPath = 'src/long.rs', lines = Array.from({ length: 240 }, (_, at) => `const LINE_${at + 1}: usize = ${at + 1};`);
  const file = indexedFile({ path: longPath, lines });
  await withWorkbench(searchPage, async ({ browser, user }) => {
    await user.press(SIDE('Browse files'));
    await user.press(SIDE('Exporter'));
    await user.press(SIDE(longPath));
    await user.see(CARD_SAYS('Exporter · src/long.rs · 240 lines'));
    assert.deepEqual(await browser.evaluate(CARD_LINE(200)), ['200', 'const LINE_200: usize = 200;']);
    assert.equal(await browser.evaluate(CARD_LINE(201)), undefined);
    // The range covers the lines on view, not the ones that nobody has seen.
    assert.deepEqual(await browser.evaluate(`[${MAIN_FIELD('From line')}.value, ${MAIN_FIELD('To line')}.value]`), ['1', '200']);

    await user.press(CARD_BUTTON('Show more lines'));
    await user.see(CARD_SAYS('const LINE_240: usize = 240;'));
    assert.deepEqual(await browser.evaluate(CARD_LINE(201)), ['201', 'const LINE_201: usize = 201;']);
    assert.deepEqual(await browser.evaluate(CARD_LINE(240)), ['240', 'const LINE_240: usize = 240;']);
    assert.equal(await browser.evaluate(`!${CARD_BUTTON('Show more lines')}`), true);
    assert.equal(await browser.evaluate(`${MAIN_FIELD('To line')}.value`), '240');

    await user.type(MAIN_FIELD('From line'), '210');
    await user.type(MAIN_FIELD('To line'), '212');
    await user.press(CARD_BUTTON('+ Add lines to context'));
    await user.see(`${COUNT(1)} && ${CARD_SAYS('Lines 210–212 are in context.')}`);
    assert.deepEqual(file.asked, [[1, 200], [201, 240], [210, 212]]);
  }, file.answer);
});

test('lines that do not fit one read come with the next one, and a line that fits none is shown in part', options, async () => {
  // Each line is 10,000 bytes with its line break, so three and a part fit in 32,768 bytes. Line 5 fits in no read.
  const letter = at => 'abcdef'[at], lines = [0, 1, 2, 3].map(at => letter(at).repeat(9_999)).concat('e'.repeat(40_000), 'the last line');
  const file = indexedFile({ lines });
  await withWorkbench(searchPage, async ({ browser, user }) => {
    await user.press(SIDE('Browse files'));
    await user.press(SIDE('Exporter'));
    await user.press(SIDE(path));
    const shown = `[...(${CARD}?.querySelectorAll('.wk-file-line') ?? [])].map(row => [row.children[0].innerText, row.children[1].innerText[0], row.children[1].innerText.length])`;
    await user.see(`${shown}.length === 3`);
    assert.deepEqual(await browser.evaluate(shown), [['1', 'a', 9_999], ['2', 'b', 9_999], ['3', 'c', 9_999]]);
    assert.equal(await browser.evaluate(`${MAIN_FIELD('To line')}.value`), '3');

    await user.press(CARD_BUTTON('Show more lines'));
    await user.see(`${shown}.length === 4`);
    assert.deepEqual(await browser.evaluate(`${shown}[3]`), ['4', 'd', 9_999]);
    await user.press(CARD_BUTTON('Show more lines'));
    await user.see(`${shown}.length === 5 && ${CARD_SAYS('… This line is too long to show whole.')}`);
    await user.press(CARD_BUTTON('Show more lines'));
    await user.see(`${shown}.length === 6`);
    assert.deepEqual(await browser.evaluate(CARD_LINE(6)), ['6', 'the last line']);
    assert.deepEqual(file.asked, [[1, 6], [4, 6], [5, 6], [6, 6]]);

    // All six lines are too long to go together. The range stays, and fewer lines can be added.
    await user.press(CARD_BUTTON('+ Add lines to context'));
    await user.see(CARD_SAYS('These lines are too long to add together. Choose fewer lines.'));
    assert.equal(await browser.evaluate(COUNT(1)), false);
    await user.type(MAIN_FIELD('From line'), '6');
    await user.press(CARD_BUTTON('+ Add lines to context'));
    await user.see(`${COUNT(1)} && ${CARD_SAYS('Line 6 is in context.')}`);
  }, file.answer);
});

test('an opened file says whether the original changed, and Details names its version and folder', options, async () => {
  const index = indexes[0], hash = '4d'.repeat(32), receipt = {
    schema: 'airk.saved-source-verification/1', method: 'sha256-full-saved-source/1', references: [],
    origins: [{ id: 'one', publication: index.publication.token }],
    sources: [{ origin_id: 'one', expected_hash: hash, original_root: index.root, source_relative_path: path, state: 'mismatch' }],
  };
  const file = indexedFile({ info: { source_verification: receipt } });
  await withWorkbench(searchPage, async ({ browser, user }) => {
    await user.press(SIDE('Browse files'));
    await user.press(SIDE('Exporter'));
    await user.press(SIDE(path));
    await user.see(CARD_SAYS('Exporter · src/retry.rs · 8 lines · Original changed since indexing'));
    assert.equal(await browser.evaluate(CARD_SAYS(index.root)), false);
    await user.press(`${CARD}.querySelector('details > summary')`);
    await user.see(CARD_SAYS(index.root));
    assert.ok(await browser.evaluate(CARD_SAYS('File facts as JSON')));
  }, file.answer);
});

test('a file that AIRK has not compared reads like any indexed text, and Details gives the reason', options, async () => {
  const index = indexes[0], hash = '4d'.repeat(32), receipt = state => ({
    schema: 'airk.saved-source-verification/1', method: 'sha256-full-saved-source/1', references: [],
    origins: [{ id: 'one', publication: index.publication.token }],
    sources: [{ origin_id: 'one', expected_hash: hash, original_root: index.root, source_relative_path: path, state }],
  });
  for (const [info, meta, reason] of [
    [{}, 'Read from the indexed version.', 'AIRK has not compared the original file with this version.'],
    [{ source_verification: receipt('unreadable') }, 'Read from the indexed version.', 'AIRK could not read the original file to compare it.'],
    [{ source_verification: receipt('budget_exhausted') }, 'Read from the indexed version.', 'AIRK stopped at its limit before it compared the original file.'],
    [{ source_verification: receipt('missing') }, 'Original file is missing', undefined],
  ]) await withWorkbench(searchPage, async ({ browser, user }) => {
    await user.press(SIDE('Browse files'));
    await user.press(SIDE('Exporter'));
    await user.press(SIDE(path));
    await user.see(CARD_SAYS('Exporter · src/retry.rs · 8 lines · ' + meta));
    // The file's name has the focus, and it draws no ring: it cannot be operated.
    assert.deepEqual(await browser.evaluate(`[document.activeElement.tagName, document.activeElement.textContent, getComputedStyle(document.activeElement).outlineStyle]`),
      ['H2', 'src/retry.rs', 'none']);
    await user.press(`${CARD}.querySelector('details > summary')`);
    await user.see(CARD_SAYS('File facts as JSON'));
    assert.equal(await browser.evaluate(`/AIRK (has not|could not|stopped)/.test(${CARD}.innerText)`), reason !== undefined);
    if (reason) assert.ok(await browser.evaluate(CARD_SAYS(reason)));
  }, indexedFile({ info }).answer);
});

test('a document that is read by page says so, and its passages are a search away', options, async () => {
  const file = indexedFile({ path: 'guide/retries.pdf', pages: true });
  await withWorkbench(searchPage, async ({ browser, user }) => {
    await user.press(SIDE('Browse files'));
    await user.press(SIDE('Exporter'));
    await user.press(SIDE('guide/retries.pdf'));
    await user.see(CARD_SAYS('AIRK reads this document one page or section at a time, so it cannot show the whole text here.'));
    assert.equal(await browser.evaluate(`!${CARD_BUTTON('Try again')} && !${CARD_BUTTON('+ Add lines to context')}`), true);
    await user.type(SEARCH_BOX, query);
    await user.press(CARD_BUTTON('Search inside this file'));
    await user.see(`${MAIN_SAYS('Searching within guide/retries.pdf')}`);
  }, file.answer);
});

test('Find unindexed folders handles several folders with partial marks, none, and a failed read', options, async () => {
  let mode = 'several';
  const root = { name: 'Fixture workspace', path: workspace, kind: 'folder', start: 'home' };
  const browseAnswer = async ({ operation, body }) => {
    if (operation !== 'files.browse') return undefined;
    const requested = body.folder_browse.path;
    if (!requested) return { envelope: { result: { listing: { schema: 1, path: null, breadcrumb: [], entries: [root], truncated: false, marks_complete: true } } } };
    if (mode === 'fail') {
      mode = 'none';
      return { status: 503, envelope: { ok: false, error: { class: 'unavailable', code: 'service_unavailable', retryable: true } } };
    }
    const extra = mode === 'several'
      ? ['alpha', 'beta', 'gamma'].map(name => ({ name, path: workspace + '\\' + name, kind: 'folder' }))
      : [];
    return { envelope: { result: { listing: {
      schema: 1, path: workspace, breadcrumb: [root],
      entries: [...indexes.slice(0, 2).map(index => ({ name: index.collection, path: index.root, kind: 'folder' })), ...extra],
      truncated: false, marks_complete: mode !== 'several',
    } } } };
  };
  await withWorkbench(searchPage, async ({ browser, user }) => {
    const pickWorkspace = async () => {
      await user.press(SIDE('Find unindexed folders…'));
      await user.press(IN_DIALOG('button', 'Home: Fixture workspace'));
      await user.press(IN_DIALOG('button', 'Use this folder'));
    };
    await user.press(SIDE('Browse files'));
    await pickWorkspace();
    await user.see(MAIN_SAYS(`3 folders in ${workspace} are not indexed`));
    assert.ok(await browser.evaluate(MAIN_SAYS(`3 folders in ${workspace} are not indexed · Some folders could not be checked.`)));
    assert.equal(await browser.evaluate(`[...document.querySelectorAll('main button')].filter(node => node.checkVisibility() && ${NAME_OF}(node) === 'Index this folder').length`), 3);
    await user.press(MAIN_BUTTON('Close'));
    await user.see(`!${MAIN_SAYS('are not indexed')}`);

    mode = 'none';
    await pickWorkspace();
    await user.see(MAIN_SAYS(`Every folder in ${workspace} is indexed.`));
    await user.press(MAIN_BUTTON('Close'));
    await user.see(`!${MAIN_SAYS('is indexed.')}`);

    mode = 'fail';
    // Browse succeeds in the picker while mode switches to fail right before Use this folder.
    await user.press(SIDE('Find unindexed folders…'));
    mode = 'none';
    await user.press(IN_DIALOG('button', 'Home: Fixture workspace'));
    mode = 'fail';
    await user.press(IN_DIALOG('button', 'Use this folder'));
    await user.see(MAIN_SAYS(`Could not check unindexed folders in ${workspace}.`));
    await user.press(MAIN_BUTTON('Try again'));
    await user.see(MAIN_SAYS(`Every folder in ${workspace} is indexed.`));
  }, undefined, browseAnswer);
});

test('an open file whose index has a newer version keeps its lines, and says so when its text changed', options, async () => {
  const lines = Array.from({ length: 240 }, (_, at) => `const LINE_${at + 1}: usize = ${at + 1};`), file = indexedFile({ lines });
  await withWorkbench(searchPage, async ({ browser, user }) => {
    await user.press(SIDE('Browse files'));
    await user.press(SIDE('Exporter'));
    await user.see(SIDE(path));
    // The list names a file and no text of it, so the file opens as it is now.
    file.publish();
    await user.press(SIDE(path));
    await user.see(CARD_SAYS('Exporter · src/retry.rs · 240 lines'));

    // The same content in a newer version is the same file.
    file.publish();
    await user.press(CARD_BUTTON('Show more lines'));
    await user.see(CARD_SAYS('const LINE_240: usize = 240;'));
    assert.equal(await browser.evaluate(CARD_SAYS('out of date')), false);

    file.publish({ lines: lines.map(line => line.replace('const', 'static')), hash: '5e'.repeat(32) });
    await user.type(MAIN_FIELD('From line'), '3');
    await user.type(MAIN_FIELD('To line'), '4');
    await user.press(CARD_BUTTON('+ Add lines to context'));
    await user.see(`${COUNT(1)} && ${CARD_SAYS('Lines 3–4 are in context. They may be out of date.')}`);
    assert.ok(await browser.evaluate(CARD_SAYS('The index has a newer version of this file. These lines are from the older version and may be out of date.')));
    assert.deepEqual(await browser.evaluate(CARD_LINE(3)), ['3', 'const LINE_3: usize = 3;']);

    await user.press(CARD_BUTTON('Open the current version'));
    await user.see(CARD_SAYS('static LINE_3: usize = 3;'));
    assert.equal(await browser.evaluate(CARD_SAYS('out of date')), false);
    await user.press(MENU_ENTRY('Context'));
    await user.see(MAIN_SAYS('const LINE_3: usize = 3;'));
  }, file.answer);
});

test('a file opened from Context says when the version of the item is gone, and opens the current one when asked', options, async () => {
  const file = indexedFile();
  await withWorkbench(searchPage, async ({ browser, user }) => {
    await user.press(SIDE('Browse files'));
    await user.press(SIDE('Exporter'));
    await user.press(SIDE(path));
    await user.press(CARD_BUTTON('+ Add lines to context'));
    await user.see(COUNT(1));
    await user.press(CARD_BUTTON('Close'));
    file.publish({ lines: ['// Rewritten.'], hash: '5e'.repeat(32) });
    await user.press(MENU_ENTRY('Context'));
    await user.press(`[...document.querySelectorAll('main button')].find(node => node.checkVisibility() && /^Open file/.test(${NAME_OF}(node)))`);
    await user.see(CARD_SAYS('Could not open this file. The index has a newer version of this file, and the version that you chose can no longer be read.'));
    assert.equal(await browser.evaluate(CARD_SAYS('// Rewritten.')), false);
    await user.press(CARD_BUTTON('Open the current version'));
    await user.see(CARD_SAYS('// Rewritten.'));
  }, file.answer);
});

test('A1 Back and Forward ask before switching a project with a draft', options, async () => {
  const service = projects();
  await withWorkbench(searchPage, async page => {
    const { browser, user } = page;
    await user.see(PROJECT + '?.options.length === 2');
    await chooseProject(page, 'Payments desk');
    await user.see(CHOSEN + " === 'Payments desk'");
    await user.type(MESSAGE_BOX, message);
    await browser.evaluate('history.back()');
    await user.see(MAIN_BUTTON('Switch and discard'));
    assert.equal(await browser.evaluate('location.pathname'), otherSearch);
    await user.press(MAIN_BUTTON('Stay here'));
    assert.equal(await browser.evaluate(MESSAGE_BOX + '?.value'), message);

    await browser.evaluate('history.back()');
    await user.see(MAIN_BUTTON('Switch and discard'));
    await user.press(MAIN_BUTTON('Switch and discard'));
    await user.see(CHOSEN + " === 'Developer fixtures'");
    await user.type(MESSAGE_BOX, 'Keep my second draft.');
    await browser.evaluate('history.forward()');
    await user.see(MAIN_BUTTON('Switch and discard'));
    assert.equal(await browser.evaluate('location.pathname'), searchPage);
    await user.press(MAIN_BUTTON('Stay here'));
    assert.equal(await browser.evaluate(MESSAGE_BOX + '?.value'), 'Keep my second draft.');
  }, undefined, service.exchange);
});

for (const visitLogs of [false, true]) {
  test('A4 retains the Workbench draft through ' + (visitLogs ? 'Logs Back to project' : 'Open Workbench'), options, async () => {
    await withWorkbench(searchPage, async ({ browser, user }) => {
      await user.type(MESSAGE_BOX, message);
      await addPassages(user);
      await user.press(MENU_ENTRY('Management'));
      if (visitLogs) {
        await user.press(MAIN_BUTTON('Project logs'));
        await user.press('(' + MAIN_LINK('Back to Developer fixtures') + ' || ' + MAIN_BUTTON('Back to Developer fixtures') + ')');
      }
      await user.press('(' + MAIN_LINK('Open Workbench') + ' || ' + MAIN_BUTTON('Open Workbench') + ')');
      await user.see(MESSAGE_BOX + '?.value === ' + JSON.stringify(message) + ' && ' + COUNT(1));
      assert.equal(await browser.evaluate('location.pathname'), searchPage);
    });
  });
}
